//! Draws score frames and writes MP4 videos or PNG previews through the fframes CPU backend.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::str::FromStr;

use fframes::usvgr::{
    self, fontdb,
    svgtree::{
        SvgAttributeValue,
        svgrtypes::{Color, Transform},
    },
};
use fframes::{
    AudioMap, CpuFrameRenderer, Duration, FFramesContext, FFramesLoggerVariant, Frame, Previewer,
    RenderOptions as BackendOptions, Svgr, Video, cpu::CpuRenderingBackend, svgr,
};
use serde::Deserialize;
use tempfile::{Builder, TempPath};

use crate::time::{frame_count, frame_index_at_time, frame_range_at_time, resolve_frame};
use crate::{
    CompiledScene, CompiledScore, LayoutError, NodeId, SceneId, SceneLayout, Viewport,
    resolve_layout,
};

const MAX_DURATION_SECONDS: usize = 60 * 60;
const BACKGROUND: RgbColor = RgbColor([0x10, 0x17, 0x22]);
const ACTIVE_FILL: RgbColor = RgbColor([0xf2, 0xc7, 0x63]);
const INACTIVE_FILL: RgbColor = RgbColor([0x34, 0x44, 0x5a]);
const TITLE_COLOR: RgbColor = RgbColor([0xf5, 0xf6, 0xf7]);
const TITLE_HEIGHT: u32 = 40;
const TITLE_FONT_SIZE: u32 = 32;
const TITLE_BOTTOM_PADDING: u32 = 16;
const CANVAS_PADDING: u32 = 64;
const PROGRESS_HEIGHT: u32 = 12;
const PROGRESS_TOP_PADDING: u32 = 28;
const TEMPO_UNIT_HEIGHT: u32 = 32;
const TEMPO_UNIT_TOP_PADDING: u32 = 16;
const DEFAULT_FONT_FAMILIES: &str = "Arial, Liberation Sans, DejaVu Sans, sans-serif";
const TEMPO_UNIT_FONT_SIZE: u32 = 22;
const TITLE_CACHE_KEY: u64 = u64::MAX;
// Keep enough text outlines per worker to reuse label positions and highlight colors.
const TEXT_CACHE_CAPACITY: usize = 1024;
// svgr 0.46.1 drops groups when its per-worker static cache rejects an insert.
// The CPU backend clips each cached RGBA pixmap to the frame dimensions.
const STATIC_CACHE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum RenderError {
    UnsupportedOutput,
    UnsupportedPreviewOutput,
    UnsupportedFrameRate(usize),
    VideoTimeRangeOutOfBounds {
        start: f64,
        end: f64,
        duration: f64,
    },
    EmptyFontFamily,
    FontFamilyNotFound(String),
    PreviewTimeOutOfRange {
        seconds: f64,
        duration: f64,
    },
    FrameLimit {
        maximum: usize,
    },
    InvalidIslandLayout(&'static str),
    ZeroFontSize(&'static str),
    Layout {
        scene_id: SceneId,
        source: LayoutError,
    },
    Io(io::Error),
    Encoding(String),
    Preview(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedOutput => f.write_str("output path must end in .mp4"),
            Self::UnsupportedPreviewOutput => f.write_str("output path must end in .png"),
            Self::UnsupportedFrameRate(fps) => {
                write!(
                    f,
                    "unsupported frame rate {fps}; choose 24, 25, 30, 50, or 60 fps"
                )
            }
            Self::VideoTimeRangeOutOfBounds {
                start,
                end,
                duration,
            } => write!(
                f,
                "invalid render range {start}..{end}; expected 0 <= start < end <= {duration} seconds"
            ),
            Self::EmptyFontFamily => f.write_str("font family must not be empty"),
            Self::FontFamilyNotFound(family) => {
                write!(
                    f,
                    "font family {family:?} was not found in the system fonts"
                )
            }
            Self::FrameLimit { maximum } => {
                write!(f, "video exceeds {maximum} frames")
            }
            Self::InvalidIslandLayout(area) => {
                write!(
                    f,
                    "{area} content does not fit with the configured padding and heights"
                )
            }
            Self::ZeroFontSize(key) => write!(f, "{key} must be greater than zero"),
            Self::PreviewTimeOutOfRange { seconds, duration } => {
                write!(
                    f,
                    "invalid preview time {seconds}; expected seconds in [0, {duration})"
                )
            }
            Self::Layout { scene_id, source } => write!(f, "layout for Scene {scene_id}: {source}"),
            Self::Io(source) => write!(f, "output: {source}"),
            Self::Encoding(message) => write!(f, "video encoding: {message}"),
            Self::Preview(message) => write!(f, "PNG preview: {message}"),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Layout { source, .. } => Some(source),
            Self::Io(source) => Some(source),
            _ => None,
        }
    }
}

/// Controls video appearance, final output replacement, and backend status messages.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RenderOptions {
    /// Allow replacement of an existing destination after encoding succeeds.
    #[serde(skip)]
    pub overwrite: bool,
    /// Suppress backend status messages.
    #[serde(skip)]
    pub quiet: bool,
    /// Optional time range for MP4 output, in seconds.
    #[serde(skip)]
    pub video_range: Option<VideoTimeRange>,
    /// Output dimensions.
    pub resolution: RenderResolution,
    /// Output frame rate. Supported values are 24, 25, 30, 50, and 60.
    pub fps: usize,
    /// Color of the video canvas behind the islands.
    pub background: RgbColor,
    /// Installed font family for the title, tile numbers, and tempo and unit text.
    pub font_family: Option<String>,
    /// Padding measured inward from the edges of the video.
    #[serde(deserialize_with = "deserialize_canvas_padding")]
    pub canvas: PaddingOptions,
    /// Appearance options for the islands drawn in each frame.
    pub islands: IslandOptions,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            overwrite: false,
            quiet: false,
            video_range: None,
            resolution: RenderResolution::FullHd1080,
            fps: 30,
            background: BACKGROUND,
            font_family: None,
            canvas: PaddingOptions::default(),
            islands: IslandOptions::default(),
        }
    }
}

/// Start and exclusive end of a video excerpt on the original score timeline.
#[derive(Clone, Copy, Debug)]
pub struct VideoTimeRange {
    /// Include the frame visible at this timestamp.
    pub start: f64,
    /// Stop before any frame starting at this time. Use `None` for the score end.
    pub end: Option<f64>,
}

impl RenderOptions {
    fn configured_font_family(&self) -> Option<&str> {
        self.font_family.as_deref().map(str::trim)
    }
}

/// Preset output dimensions for video rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum RenderResolution {
    Hd720,
    FullHd1080,
    Qhd1440,
    Uhd2160,
}

impl FromStr for RenderResolution {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "1280x720" => Ok(Self::Hd720),
            "1920x1080" => Ok(Self::FullHd1080),
            "2560x1440" => Ok(Self::Qhd1440),
            "3840x2160" => Ok(Self::Uhd2160),
            _ => Err("resolution must be 1280x720, 1920x1080, 2560x1440, or 3840x2160"),
        }
    }
}

impl TryFrom<String> for RenderResolution {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

/// An opaque RGB color, written as `#RRGGBB` in JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct RgbColor(pub [u8; 3]);

impl TryFrom<String> for RgbColor {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let hex = value
            .strip_prefix('#')
            .filter(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or("color must be #RRGGBB")?;
        let color = u32::from_str_radix(hex, 16).map_err(|_| "color must be #RRGGBB")?;
        let [_, red, green, blue] = color.to_be_bytes();
        Ok(Self([red, green, blue]))
    }
}

impl RgbColor {
    fn svg(self) -> SvgAttributeValue<'static> {
        let [red, green, blue] = self.0;
        SvgAttributeValue::Color(Color::new_rgb(red, green, blue))
    }
}

/// Optional padding in pixels. Each side takes precedence over the all-sides value.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PaddingOptions {
    pub padding: Option<u32>,
    pub padding_top: Option<u32>,
    pub padding_bottom: Option<u32>,
    pub padding_left: Option<u32>,
    pub padding_right: Option<u32>,
}

fn deserialize_canvas_padding<'de, D>(deserializer: D) -> Result<PaddingOptions, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Canvas {
        #[serde(flatten)]
        padding: PaddingOptions,
    }

    Canvas::deserialize(deserializer).map(|canvas| canvas.padding)
}

/// Controls the appearance of each island in the video.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IslandOptions {
    pub title: TitleOptions,
    pub tempo_unit: TempoUnitOptions,
    pub progress_bar: ProgressBarOptions,
    pub sandwich: SandwichOptions,
}

/// Options for the score title.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TitleOptions {
    /// Draw the score title when it contains non-whitespace text.
    pub show: bool,
    /// Color of the title text.
    pub text_color: RgbColor,
    /// Title font size in pixels.
    pub font_size: u32,
    /// Content height in pixels before padding.
    pub height: u32,
    #[serde(flatten)]
    pub padding: PaddingOptions,
}

impl Default for TitleOptions {
    fn default() -> Self {
        Self {
            show: true,
            text_color: TITLE_COLOR,
            font_size: TITLE_FONT_SIZE,
            height: TITLE_HEIGHT,
            padding: PaddingOptions::default(),
        }
    }
}

/// Options for the current scene's tempo and unit row.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TempoUnitOptions {
    /// Show the tempo in quarter notes per minute.
    pub show_tempo: bool,
    /// Show the length of one tile unit as a fraction of a whole note.
    pub show_unit: bool,
    /// Font size in pixels before fitting the row to its width.
    pub font_size: u32,
    /// Shared color of the text and the vector quarter note.
    pub text_color: RgbColor,
    /// Content height in pixels before padding.
    pub height: u32,
    #[serde(flatten)]
    pub padding: PaddingOptions,
}

impl Default for TempoUnitOptions {
    fn default() -> Self {
        Self {
            show_tempo: false,
            show_unit: false,
            font_size: TEMPO_UNIT_FONT_SIZE,
            text_color: TITLE_COLOR,
            height: TEMPO_UNIT_HEIGHT,
            padding: PaddingOptions::default(),
        }
    }
}

/// Options for the overall score progress bar.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProgressBarOptions {
    /// Draw the overall score progress bar.
    pub show: bool,
    /// Color of the elapsed portion of the bar.
    pub fill_color: RgbColor,
    /// Color of the track behind the fill.
    pub track_color: RgbColor,
    /// Content height in pixels before padding.
    pub height: u32,
    #[serde(flatten)]
    pub padding: PaddingOptions,
}

impl Default for ProgressBarOptions {
    fn default() -> Self {
        Self {
            show: false,
            fill_color: ACTIVE_FILL,
            track_color: INACTIVE_FILL,
            height: PROGRESS_HEIGHT,
            padding: PaddingOptions::default(),
        }
    }
}

/// Appearance options for the sandwich tiles and their labels.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SandwichOptions {
    /// Draw the length in units on each tile with room for a label.
    pub show_tile_labels: bool,
    pub active_fill_color: RgbColor,
    pub inactive_fill_color: RgbColor,
    pub active_text_color: RgbColor,
    pub inactive_text_color: RgbColor,
    /// Maximum tile label font size in pixels before fitting to the tile.
    pub max_label_font_size: u32,
    /// Maximum tile border width in pixels. Zero hides the border.
    pub max_border_width: u32,
    /// Color of the borders around tiles.
    pub border_color: RgbColor,
    #[serde(flatten)]
    pub padding: PaddingOptions,
}

impl Default for SandwichOptions {
    fn default() -> Self {
        Self {
            show_tile_labels: true,
            active_fill_color: ACTIVE_FILL,
            inactive_fill_color: INACTIVE_FILL,
            active_text_color: BACKGROUND,
            inactive_text_color: RgbColor([0xf5, 0xf6, 0xf7]),
            max_label_font_size: 24,
            max_border_width: 2,
            border_color: BACKGROUND,
            padding: PaddingOptions::default(),
        }
    }
}

/// Renders a compiled score as a silent MP4 with the selected options.
/// The score renders up to one hour. The last frame starts before the score ends.
pub fn render_video(
    score: &CompiledScore,
    output: &Path,
    options: RenderOptions,
) -> Result<(), RenderError> {
    render_with_options(score, output, options, RenderTarget::Video)
}

/// Saves the video frame visible at `seconds` as a PNG with the selected render options.
/// The time must be finite and in `[0, score.duration_seconds())`.
pub fn render_preview(
    score: &CompiledScore,
    output: &Path,
    seconds: f64,
    options: RenderOptions,
) -> Result<(), RenderError> {
    render_with_options(score, output, options, RenderTarget::Preview(seconds))
}

#[derive(Clone, Copy)]
enum RenderTarget {
    Video,
    Preview(f64),
}

fn render_with_options(
    score: &CompiledScore,
    output: &Path,
    options: RenderOptions,
    target: RenderTarget,
) -> Result<(), RenderError> {
    match options.resolution {
        RenderResolution::Hd720 => {
            render_at_resolution::<1280, 720>(score, output, options, target)
        }
        RenderResolution::FullHd1080 => {
            render_at_resolution::<1920, 1080>(score, output, options, target)
        }
        RenderResolution::Qhd1440 => {
            render_at_resolution::<2560, 1440>(score, output, options, target)
        }
        RenderResolution::Uhd2160 => {
            render_at_resolution::<3840, 2160>(score, output, options, target)
        }
    }
}

fn render_at_resolution<const WIDTH: u32, const HEIGHT: u32>(
    score: &CompiledScore,
    output: &Path,
    options: RenderOptions,
    target: RenderTarget,
) -> Result<(), RenderError> {
    match options.fps {
        24 => render_preset::<WIDTH, HEIGHT, 24>(score, output, options, target),
        25 => render_preset::<WIDTH, HEIGHT, 25>(score, output, options, target),
        30 => render_preset::<WIDTH, HEIGHT, 30>(score, output, options, target),
        50 => render_preset::<WIDTH, HEIGHT, 50>(score, output, options, target),
        60 => render_preset::<WIDTH, HEIGHT, 60>(score, output, options, target),
        fps => Err(RenderError::UnsupportedFrameRate(fps)),
    }
}

fn render_preset<const WIDTH: u32, const HEIGHT: u32, const FPS: usize>(
    score: &CompiledScore,
    output: &Path,
    options: RenderOptions,
    target: RenderTarget,
) -> Result<(), RenderError> {
    let (extension, staging_name) = match target {
        RenderTarget::Video => ("mp4", "video.mp4"),
        RenderTarget::Preview(_) => ("png", "preview.png"),
    };
    if !output
        .extension()
        .is_some_and(|output_extension| output_extension.eq_ignore_ascii_case(extension))
    {
        return Err(match target {
            RenderTarget::Video => RenderError::UnsupportedOutput,
            RenderTarget::Preview(_) => RenderError::UnsupportedPreviewOutput,
        });
    }
    if !options.overwrite {
        match fs::symlink_metadata(output) {
            Ok(_) => return Err(RenderError::Io(io::ErrorKind::AlreadyExists.into())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(RenderError::Io(error)),
        }
    }
    let video = ScoreVideo::<WIDTH, HEIGHT, FPS>::prepare(score, &options)?;
    let preview_frame = match target {
        RenderTarget::Video => None,
        RenderTarget::Preview(seconds) => Some(
            frame_index_at_time(score, video.frames, FPS, seconds).ok_or(
                RenderError::PreviewTimeOutOfRange {
                    seconds,
                    duration: score.duration_seconds(),
                },
            )?,
        ),
    };
    let frame_range = match target {
        RenderTarget::Video => options
            .video_range
            .map(|range| {
                let duration = score.duration_seconds();
                let start = range.start;
                let end = range.end.unwrap_or(duration);
                frame_range_at_time(score, video.frames, FPS, start, end).ok_or(
                    RenderError::VideoTimeRangeOutOfBounds {
                        start,
                        end,
                        duration,
                    },
                )
            })
            .transpose()?,
        RenderTarget::Preview(_) => None,
    };
    let directory = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let scratch = Builder::new()
        .prefix(".sandvis-")
        .tempdir_in(directory)
        .map_err(RenderError::Io)?;
    let scratch_path = scratch.path().to_path_buf();
    let staging_file = scratch_path.join(staging_name);
    let mut backend = BackendOptions {
        load_system_fonts: true,
        frame_range,
        tmp_files_directory: Some(&scratch_path),
        ..Default::default()
    };
    if let Some(family) = options.configured_font_family() {
        backend.default_font = family;
    }
    if options.quiet {
        backend.logger = FFramesLoggerVariant::Silent;
    }
    if let Some(index) = preview_frame {
        let png = Previewer::new(&video, &backend)
            .and_then(|mut preview| preview.render(index, &mut CpuFrameRenderer::default()))
            .and_then(|frame| frame.save_png(&staging_file));
        png.map_err(|error| RenderError::Preview(error.to_string()))?;
    } else {
        backend.video_encoder_options.preferred_encoder = Some("libx264");
        fframes::render(
            &staging_file,
            &video,
            CpuRenderingBackend {
                text_cache_capacity: TEXT_CACHE_CAPACITY,
                ..Default::default()
            },
            &backend,
        )
        .map_err(|error| RenderError::Encoding(error.to_string()))?;
    }
    if options.overwrite {
        fs::rename(staging_file, output).map_err(RenderError::Io)
    } else {
        TempPath::try_from_path(staging_file)
            .map_err(RenderError::Io)?
            .persist_noclobber(output)
            .map_err(|error| RenderError::Io(error.error))
    }
}

#[derive(Clone, Copy, Default)]
struct Padding {
    top: u32,
    bottom: u32,
    left: u32,
    right: u32,
}

impl PaddingOptions {
    fn resolve(self, defaults: Padding) -> Padding {
        let edge = |side: Option<u32>, default| side.or(self.padding).unwrap_or(default);
        Padding {
            top: edge(self.padding_top, defaults.top),
            bottom: edge(self.padding_bottom, defaults.bottom),
            left: edge(self.padding_left, defaults.left),
            right: edge(self.padding_right, defaults.right),
        }
    }
}

impl Padding {
    fn inset(self, rect: Viewport) -> Option<Viewport> {
        let width = rect.width.checked_sub(self.left)?.checked_sub(self.right)?;
        let height = rect
            .height
            .checked_sub(self.top)?
            .checked_sub(self.bottom)?;
        (width > 0 && height > 0).then(|| Viewport {
            x: rect.x + self.left,
            y: rect.y + self.top,
            width,
            height,
        })
    }
}

enum VerticalEdge {
    Top,
    Bottom,
}

fn take_island(
    column: &mut Viewport,
    height: u32,
    padding: Padding,
    edge: VerticalEdge,
    name: &'static str,
) -> Result<Viewport, RenderError> {
    let invalid = || RenderError::InvalidIslandLayout(name);
    let occupied = height
        .checked_add(padding.top)
        .and_then(|height| height.checked_add(padding.bottom))
        .ok_or_else(invalid)?;
    let remaining = column.height.checked_sub(occupied).ok_or_else(invalid)?;
    let y = match edge {
        VerticalEdge::Top => column.y,
        VerticalEdge::Bottom => column.y + remaining,
    };
    let rect = padding
        .inset(Viewport {
            y,
            height: occupied,
            ..*column
        })
        .ok_or_else(invalid)?;
    if matches!(edge, VerticalEdge::Top) {
        column.y += occupied;
    }
    column.height = remaining;
    Ok(rect)
}

struct IslandLayout {
    title: Option<Viewport>,
    sandwich: Viewport,
    tempo_unit: Option<Viewport>,
    progress_bar: Option<Viewport>,
}

impl IslandLayout {
    fn resolve(
        width: u32,
        height: u32,
        show_title: bool,
        canvas: PaddingOptions,
        options: IslandOptions,
    ) -> Result<Self, RenderError> {
        let mut column = canvas
            .resolve(Padding {
                top: CANVAS_PADDING,
                bottom: CANVAS_PADDING,
                left: CANVAS_PADDING,
                right: CANVAS_PADDING,
            })
            .inset(Viewport {
                x: 0,
                y: 0,
                width,
                height,
            })
            .ok_or(RenderError::InvalidIslandLayout("canvas"))?;
        let title = show_title
            .then(|| {
                take_island(
                    &mut column,
                    options.title.height,
                    options.title.padding.resolve(Padding {
                        bottom: TITLE_BOTTOM_PADDING,
                        ..Padding::default()
                    }),
                    VerticalEdge::Top,
                    "title",
                )
            })
            .transpose()?;
        let progress_bar = options
            .progress_bar
            .show
            .then(|| {
                take_island(
                    &mut column,
                    options.progress_bar.height,
                    options.progress_bar.padding.resolve(Padding {
                        top: PROGRESS_TOP_PADDING,
                        ..Padding::default()
                    }),
                    VerticalEdge::Bottom,
                    "progress bar",
                )
            })
            .transpose()?;
        let tempo_unit = (options.tempo_unit.show_tempo || options.tempo_unit.show_unit)
            .then(|| {
                take_island(
                    &mut column,
                    options.tempo_unit.height,
                    options.tempo_unit.padding.resolve(Padding {
                        top: TEMPO_UNIT_TOP_PADDING,
                        ..Padding::default()
                    }),
                    VerticalEdge::Bottom,
                    "tempo and unit",
                )
            })
            .transpose()?;
        let sandwich = options
            .sandwich
            .padding
            .resolve(Padding::default())
            .inset(column)
            .ok_or(RenderError::InvalidIslandLayout("sandwich"))?;
        Ok(Self {
            title,
            tempo_unit,
            progress_bar,
            sandwich,
        })
    }
}

struct ScoreVideo<'a, const WIDTH: u32, const HEIGHT: u32, const FPS: usize> {
    score: &'a CompiledScore,
    island_layout: IslandLayout,
    title: Svgr<'static>,
    tempo_units: HashMap<SceneId, Svgr<'static>>,
    layouts: HashMap<SceneId, SceneLayout>,
    sandwich_cache_keys: HashMap<(SceneId, usize), u64>,
    frames: usize,
    background: RgbColor,
    islands: IslandOptions,
    svg_font_families: &'static str,
}

impl<'a, const WIDTH: u32, const HEIGHT: u32, const FPS: usize> ScoreVideo<'a, WIDTH, HEIGHT, FPS> {
    const MAX_CACHED_STATES: usize = STATIC_CACHE_BYTES / (WIDTH as usize * HEIGHT as usize * 4);

    fn prepare(score: &'a CompiledScore, options: &RenderOptions) -> Result<Self, RenderError> {
        for (size, key) in [
            (options.islands.title.font_size, "islands.title.font_size"),
            (
                options.islands.tempo_unit.font_size,
                "islands.tempo_unit.font_size",
            ),
            (
                options.islands.sandwich.max_label_font_size,
                "islands.sandwich.max_label_font_size",
            ),
        ] {
            if size == 0 {
                return Err(RenderError::ZeroFontSize(key));
            }
        }
        let max_frames = FPS * MAX_DURATION_SECONDS;
        let frames = frame_count(score, FPS)
            .filter(|&frames| (1..=max_frames).contains(&frames))
            .ok_or(RenderError::FrameLimit {
                maximum: max_frames,
            })?;
        let title = score
            .title()
            .map(str::trim)
            .filter(|title| options.islands.title.show && !title.is_empty());
        let island_layout = IslandLayout::resolve(
            WIDTH,
            HEIGHT,
            title.is_some(),
            options.canvas,
            options.islands,
        )?;
        let family = options.configured_font_family();
        if family == Some("") {
            return Err(RenderError::EmptyFontFamily);
        }
        let fonts = (family.is_some() || island_layout.tempo_unit.is_some()).then(|| {
            let mut fonts = fontdb::Database::new();
            fonts.load_system_fonts();
            fonts
        });
        if let Some((family, fonts)) = family.zip(fonts.as_ref())
            && fonts
                .query(&fontdb::Query {
                    families: &[fontdb::Family::Name(family)],
                    ..fontdb::Query::default()
                })
                .is_none()
        {
            return Err(RenderError::FontFamilyNotFound(family.to_owned()));
        }
        // An empty SVG family lets usvgr use the exact configured name from its options.
        let svg_font_families = if family.is_some() {
            ""
        } else {
            DEFAULT_FONT_FAMILIES
        };
        let mut layouts = HashMap::with_capacity(score.scenes().len());
        for scene in score.scenes() {
            let layout = resolve_layout(scene, island_layout.sandwich).map_err(|source| {
                RenderError::Layout {
                    scene_id: scene.id,
                    source,
                }
            })?;
            layouts.insert(scene.id, layout);
        }
        // Reserve one entry for the title in each worker's shared static cache.
        let sandwich_cache_capacity = Self::MAX_CACHED_STATES - usize::from(title.is_some());
        let sandwich_cache_keys = score
            .scenes()
            .iter()
            .flat_map(|scene| (0..scene.length_units).map(move |unit| (scene.id, unit)))
            .take(sandwich_cache_capacity)
            .enumerate()
            .map(|(index, state)| (state, index as u64))
            .collect();
        let title = title
            .zip(island_layout.title)
            .map_or_else(Svgr::empty, |(title, rect)| {
                draw_title(title, rect, options.islands.title, svg_font_families)
            });
        let tempo_units = island_layout
            .tempo_unit
            .zip(fonts.as_ref())
            .map(|(rect, fonts)| {
                let svg_options = usvgr::Options {
                    font_family: family
                        .unwrap_or(BackendOptions::default().default_font)
                        .to_owned(),
                    ..usvgr::Options::default()
                };
                let mut cache = usvgr::Cache::new_with_text_cache(TEXT_CACHE_CAPACITY);
                score
                    .scenes()
                    .iter()
                    .map(|scene| {
                        (
                            scene.id,
                            draw_tempo_unit(
                                scene,
                                rect,
                                options.islands.tempo_unit,
                                fonts,
                                svg_font_families,
                                &svg_options,
                                &mut cache,
                            ),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            score,
            island_layout,
            title,
            tempo_units,
            layouts,
            sandwich_cache_keys,
            frames,
            background: options.background,
            islands: options.islands,
            svg_font_families,
        })
    }

    fn sandwich_cache_key(&self, scene: SceneId, unit: usize) -> Option<u64> {
        self.sandwich_cache_keys.get(&(scene, unit)).copied()
    }

    fn draw_frame(&self, index: usize, fps: usize) -> Svgr<'static> {
        let title = self.title.clone();
        let mut sandwich = Svgr::empty();
        let mut tempo_unit = Svgr::empty();
        let mut progress = Svgr::empty();
        if let Some(mut active) = resolve_frame(self.score, index, fps)
            && let Some(layout) = self.layouts.get(&active.scene_id)
        {
            let cache_key = self.sandwich_cache_key(active.scene_id, active.unit_index);
            active.active_node_ids.sort_unstable();
            sandwich = draw_sandwich(
                layout,
                &active.active_node_ids,
                cache_key,
                self.islands.sandwich,
                self.svg_font_families,
            );
            if let Some(line) = self.tempo_units.get(&active.scene_id) {
                tempo_unit = line.clone();
            }
            if let Some(rect) = self.island_layout.progress_bar {
                progress = draw_progress_bar(rect, active.progress, self.islands.progress_bar);
            }
        }
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" width={WIDTH} height={HEIGHT}>
                <rect width={WIDTH} height={HEIGHT} fill={self.background.svg()} />
                {title}
                {sandwich}
                {tempo_unit}
                {progress}
            </svg>
        )
    }
}

fn draw_title(
    title: &str,
    rect: Viewport,
    options: TitleOptions,
    svg_font_families: &'static str,
) -> Svgr<'static> {
    let label = Svgr::from(title.split_whitespace().collect::<Vec<_>>().join(" "));
    let center = rect.width / 2;
    let baseline = f64::from(rect.height) * 0.5 + f64::from(options.font_size) * 0.375;
    let mut title = svgr!(
        <g>
            <svg x={rect.x} y={rect.y} width={rect.width} height={rect.height} overflow="hidden">
                <text x={center} y={baseline} font-size={options.font_size} font-family={svg_font_families}
                    text-anchor="middle" fill={options.text_color.svg()}>{label}</text>
            </svg>
        </g>
    );
    title.svg_tree.nodes[0].as_mut().unwrap().static_hash = Some(TITLE_CACHE_KEY);
    title
}

fn draw_tempo_unit(
    scene: &CompiledScene,
    rect: Viewport,
    options: TempoUnitOptions,
    fonts: &usvgr::fontdb::Database,
    svg_font_families: &'static str,
    svg_options: &usvgr::Options<'_>,
    cache: &mut usvgr::Cache,
) -> Svgr<'static> {
    let bpm = format!("{:?}", scene.bpm);
    let bpm = bpm.strip_suffix(".0").unwrap_or(&bpm);
    let unit = scene.unit;
    let label = match (options.show_tempo, options.show_unit) {
        (true, true) => format!("= {bpm} | Unit = {}/{}", unit.numerator, unit.denominator),
        (true, false) => format!("= {bpm}"),
        (false, true) => format!("Unit = {}/{}", unit.numerator, unit.denominator),
        (false, false) => return Svgr::empty(),
    };
    let label = Svgr::from(label);
    let color = options.text_color.svg();
    let (note, text_x) = if options.show_tempo {
        let note = svgr!(
            <ellipse cx="5" cy="22" rx="5" ry="3" fill={color.clone()} />
            <line x1="9" x2="9" y1="7" y2="22" stroke={color.clone()} stroke-width="2" />
        );
        (note, 17_u32)
    } else {
        (Svgr::empty(), 0)
    };
    let line = svgr!(
        <g>
            {note}
            <text x={text_x} y="24" font-family={svg_font_families}
                font-size={TEMPO_UNIT_FONT_SIZE} fill={color}>{label}</text>
        </g>
    );
    let measured = svgr!(
        <svg xmlns="http://www.w3.org/2000/svg" width={rect.width} height={rect.height}>
            {line.clone()}
        </svg>
    );
    let Ok(tree) = measured.into_svg_tree(svg_options, cache, fonts) else {
        return Svgr::empty();
    };
    // Measure the composed vector note and shaped text together for visual centering.
    let bounds = tree.root().abs_stroke_bounding_box();
    let requested_scale = f64::from(options.font_size) / f64::from(TEMPO_UNIT_FONT_SIZE);
    let scale = (f64::from(rect.width) / f64::from(bounds.width()).max(1.0)).min(requested_scale);
    let x = (f64::from(rect.width) - f64::from(bounds.width()) * scale) * 0.5
        - f64::from(bounds.x()) * scale;
    let y = (f64::from(rect.height) - f64::from(TEMPO_UNIT_HEIGHT) * scale) * 0.5;
    let transform = SvgAttributeValue::Transform(Transform::new(scale, 0.0, 0.0, scale, x, y));
    svgr!(
        <svg x={rect.x} y={rect.y} width={rect.width} height={rect.height} overflow="hidden">
            <g transform={transform}>{line}</g>
        </svg>
    )
}

fn draw_sandwich(
    layout: &SceneLayout,
    active_node_ids: &[NodeId],
    cache_key: Option<u64>,
    options: SandwichOptions,
    svg_font_families: &'static str,
) -> Svgr<'static> {
    let tiles: Svgr<'static> = layout
        .rects
        .iter()
        .map(|rect| {
            let is_active = active_node_ids.binary_search(&rect.id).is_ok();
            let (fill, text_color) = if is_active {
                (options.active_fill_color, options.active_text_color)
            } else {
                (options.inactive_fill_color, options.inactive_text_color)
            };
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            let stroke = (0.25 * width.min(height)).min(f64::from(options.max_border_width));
            let mut text = Svgr::empty();
            if options.show_tile_labels {
                let label = rect.label_units.to_string();
                let font_size = f64::from(options.max_label_font_size)
                    .min(height * 0.55)
                    .min(width / (label.len() as f64 + 1.0));
                if font_size >= 10.0 {
                    let x = (rect.left + rect.right) / 2.0;
                    let baseline = (rect.top + rect.bottom) / 2.0 + font_size * 0.35;
                    let label = Svgr::from(label);
                    text = svgr!(
                        <text x={x} y={baseline} font-size={font_size} font-family={svg_font_families}
                            text-anchor="middle" fill={text_color.svg()}>{label}</text>
                    );
                }
            }
            svgr!(
                <rect x={rect.left} y={rect.top} width={width} height={height}
                    fill={fill.svg()} stroke={options.border_color.svg()} stroke-width={stroke} />
                {text}
            )
        })
        .collect();
    let mut sandwich = svgr!(<g>{tiles}</g>);
    sandwich.svg_tree.nodes[0].as_mut().unwrap().static_hash = cache_key;
    sandwich
}

fn draw_progress_bar(rect: Viewport, progress: f64, options: ProgressBarOptions) -> Svgr<'static> {
    let progress_width = f64::from(rect.width) * progress;
    svgr!(
        <g>
            <rect x={rect.x} y={rect.y} width={rect.width} height={rect.height}
                fill={options.track_color.svg()} />
            <rect x={rect.x} y={rect.y} width={progress_width} height={rect.height}
                fill={options.fill_color.svg()} />
        </g>
    )
}

impl<const WIDTH: u32, const HEIGHT: u32, const FPS: usize> Video
    for ScoreVideo<'_, WIDTH, HEIGHT, FPS>
{
    const WIDTH: usize = WIDTH as usize;
    const HEIGHT: usize = HEIGHT as usize;
    const FPS: usize = FPS;

    fn duration(&self) -> Duration<'_> {
        Duration::Frames(self.frames)
    }

    fn audio(&self) -> AudioMap<'_> {
        AudioMap::none()
    }

    fn render_frame<'a>(&'a self, frame: Frame, _: &FFramesContext<'a, '_>) -> Svgr<'a> {
        self.draw_frame(frame.global_index, frame.fps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fframes::usvgr;
    use svgr::tiny_skia::{Pixmap, Transform};
    use svgr::{Context, PixmapPool, SvgrCache};

    const WIDTH: u32 = 1920;
    const HEIGHT: u32 = 1080;
    const FPS: usize = 30;
    type TestVideo<'a> = ScoreVideo<'a, WIDTH, HEIGHT, FPS>;

    #[test]
    fn padding_overrides_each_edge_and_adjacent_visible_padding_adds_up() {
        let options: RenderOptions = serde_json::from_str(
            r#"{
                "canvas": {"padding_bottom": 48, "padding": 64, "padding_left": 20},
                "islands": {
                    "title": {"padding": 0, "padding_bottom": 16, "height": 40},
                    "sandwich": {"padding_top": 8},
                    "tempo_unit": {"padding": 4000},
                    "progress_bar": {"show": true, "padding": 0, "height": 10}
                }
            }"#,
        )
        .unwrap();
        let layout =
            IslandLayout::resolve(1280, 720, true, options.canvas, options.islands).unwrap();
        assert_eq!(layout.title.unwrap().x, 20);
        assert_eq!(layout.title.unwrap().y, 64);
        assert_eq!(layout.sandwich.y, 128);
        assert!(layout.tempo_unit.is_none());
        let bar = layout.progress_bar.unwrap();
        assert_eq!((bar.y, bar.width, bar.height), (662, 1196, 10));
        assert_eq!(layout.sandwich.y + layout.sandwich.height, bar.y);
        assert!(serde_json::from_str::<RenderOptions>(
            r#"{"islands":{"title":{"padding-bottom":16}}}"#,
        ).is_err());
    }

    #[test]
    fn invalid_padding_or_heights_report_the_affected_area() {
        for (settings, area) in [
            (r#"{"canvas":{"padding":4294967295}}"#, "canvas"),
            (r#"{"islands":{"title":{"height":0}}}"#, "title"),
            (r#"{"islands":{"title":{"height":4294967295}}}"#, "title"),
            (r#"{"islands":{"title":{"height":576}}}"#, "sandwich"),
        ] {
            let options: RenderOptions = serde_json::from_str(settings).unwrap();
            assert!(matches!(
                IslandLayout::resolve(1280, 720, true, options.canvas, options.islands),
                Err(RenderError::InvalidIslandLayout(name)) if name == area
            ));
        }
        assert!(
            serde_json::from_str::<RenderOptions>(r#"{"canvas":{"padding-bottom":16}}"#).is_err()
        );
    }

    #[test]
    fn island_layout_uses_default_padding() {
        for (width, height) in [(1280, 720), (1920, 1080)] {
            for (title, progress, top, bottom) in [
                (false, false, 64, 64),
                (true, false, 120, 64),
                (false, true, 64, 104),
                (true, true, 120, 104),
            ] {
                let mut options = IslandOptions::default();
                options.progress_bar.show = progress;
                let layout =
                    IslandLayout::resolve(width, height, title, PaddingOptions::default(), options)
                        .unwrap();
                assert_eq!(
                    layout.sandwich,
                    Viewport {
                        x: 64,
                        y: top,
                        width: width - 128,
                        height: height - top - bottom
                    }
                );
                assert_eq!(
                    layout.title,
                    title.then_some(Viewport {
                        x: 64,
                        y: 64,
                        width: width - 128,
                        height: 40
                    })
                );
                assert_eq!(
                    layout.progress_bar,
                    progress.then_some(Viewport {
                        x: 64,
                        y: height - 76,
                        width: width - 128,
                        height: 12,
                    })
                );
            }
        }
    }

    #[test]
    fn tempo_unit_only_reserves_space_when_at_least_one_value_is_visible() {
        for (width, height) in [(1280, 720), (1920, 1080)] {
            for progress in [false, true] {
                for (show_tempo, show_unit) in
                    [(false, false), (true, false), (false, true), (true, true)]
                {
                    let mut options = IslandOptions::default();
                    options.progress_bar.show = progress;
                    options.tempo_unit = TempoUnitOptions {
                        show_tempo,
                        show_unit,
                        ..TempoUnitOptions::default()
                    };
                    let layout = IslandLayout::resolve(
                        width,
                        height,
                        true,
                        PaddingOptions::default(),
                        options,
                    )
                    .unwrap();
                    let bottom = height - if progress { 104 } else { 64 };
                    let shown = show_tempo || show_unit;
                    assert_eq!(
                        layout.tempo_unit,
                        shown.then_some(Viewport {
                            x: 64,
                            y: bottom - 32,
                            width: width - 128,
                            height: 32,
                        }),
                    );
                    assert_eq!(
                        layout.sandwich.y + layout.sandwich.height,
                        bottom - if shown { 48 } else { 0 },
                    );
                }
            }
        }
    }

    fn draw(
        video: &TestVideo<'_>,
        index: usize,
        cache: &mut SvgrCache,
        fonts: &usvgr::fontdb::Database,
    ) -> Pixmap {
        let tree = video
            .draw_frame(index, FPS)
            .into_svg_tree(
                &usvgr::Options::default(),
                &mut usvgr::Cache::new_with_text_cache(10),
                fonts,
            )
            .unwrap();
        let mut pixmap = Pixmap::new(WIDTH, HEIGHT).unwrap();
        let context = Context::new_from_pixmap_unsafe(&pixmap);
        svgr::render(
            &tree,
            Transform::identity(),
            &mut pixmap.as_mut(),
            cache,
            &PixmapPool::new(),
            &context,
        );
        pixmap
    }

    #[test]
    fn title_is_visible_and_cached_across_scenes() {
        let score = crate::compile_score(
            r#"{"title":"SandVis Demo","measures":[{"rhythm":"1","bpm":150,"unit":"1/16"},{"rhythm":"1"}]}"#,
        )
        .unwrap();
        let video = TestVideo::prepare(&score, &RenderOptions::default()).unwrap();
        assert!(
            video.island_layout.sandwich.y > 64,
            "the title should reserve space above the sandwich"
        );

        let mut fonts = usvgr::fontdb::Database::new();
        fonts.load_system_fonts();
        let mut cache = SvgrCache::new(20);
        let first = draw(&video, 0, &mut cache, &fonts);
        assert_eq!(cache.static_cache_len(), 2);
        let last = draw(&video, video.frames - 1, &mut cache, &fonts);
        assert_eq!(cache.static_cache_len(), 3);
        let header_pixels = (video.island_layout.sandwich.y * WIDTH) as usize;
        let header = &first.pixels()[..header_pixels];
        assert!(
            header
                .iter()
                .any(|pixel| *pixel != first.pixel(0, 0).unwrap())
        );
        assert_eq!(header, &last.pixels()[..header_pixels]);
    }

    #[test]
    fn renders_configured_title_and_progress_bar_colors() {
        let score = crate::compile_score(
            r#"{"title":"SandVis Demo","measures":[{"rhythm":"4","bpm":150,"unit":"1/16"}]}"#,
        )
        .unwrap();
        let options = serde_json::from_str(
            r##"{"islands":{"title":{"text_color":"#FF0000"},
                "progress_bar":{"show":true,"fill_color":"#00FF00","track_color":"#0000FF"}}}"##,
        )
        .unwrap();
        let video = TestVideo::prepare(&score, &options).unwrap();
        let mut fonts = usvgr::fontdb::Database::new();
        fonts.load_system_fonts();
        let frame = draw(&video, video.frames / 2, &mut SvgrCache::new(20), &fonts);
        let header_pixels = (video.island_layout.sandwich.y * WIDTH) as usize;
        assert!(
            frame.pixels()[..header_pixels]
                .iter()
                .any(|pixel| pixel.red() == 255 && pixel.green() == 0 && pixel.blue() == 0)
        );
        let fill = frame.pixel(80, 1014).unwrap();
        let track = frame.pixel(1840, 1014).unwrap();
        assert_eq!([fill.red(), fill.green(), fill.blue()], [0, 255, 0]);
        assert_eq!([track.red(), track.green(), track.blue()], [0, 0, 255]);
    }

    #[test]
    fn renders_configured_font_sizes_and_tile_borders() {
        let score = crate::compile_score(
            r#"{"title":"SandVis","measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#,
        )
        .unwrap();
        let mut fonts = usvgr::fontdb::Database::new();
        fonts.load_system_fonts();
        let render = |size, border, side_padding| {
            let settings = format!(
                r##"{{"islands":{{
                    "title":{{"font_size":{},"text_color":"#ff0000"}},
                    "tempo_unit":{{"show_tempo":true,"font_size":{},"text_color":"#00ff00"}},
                    "sandwich":{{"max_label_font_size":{},"active_text_color":"#0000ff",
                        "max_border_width":{},"border_color":"#ff00ff",
                        "padding_left":{side_padding},"padding_right":{side_padding}}}
                }}}}"##,
                16 * size,
                11 * size,
                12 * size,
                border
            );
            let options = serde_json::from_str(&settings).unwrap();
            let video = TestVideo::prepare(&score, &options).unwrap();
            draw(&video, 0, &mut SvgrCache::new(20), &fonts)
        };
        let small = render(1, 0, 0);
        let large = render(2, 6, 0);
        for channel in 0..3 {
            let count = |frame: &Pixmap| {
                frame
                    .pixels()
                    .iter()
                    .filter(|pixel| {
                        let rgb = [pixel.red(), pixel.green(), pixel.blue()];
                        rgb[channel] > 100
                            && rgb[(channel + 1) % 3] < 90
                            && rgb[(channel + 2) % 3] < 90
                    })
                    .count()
            };
            assert!(count(&small) > 0, "missing color channel {channel}");
            assert!(count(&large) > count(&small));
        }
        let border_pixel = |frame: &Pixmap| {
            let pixel = frame.pixel(66, 400).unwrap();
            (pixel.red(), pixel.green(), pixel.blue())
        };
        assert_eq!(border_pixel(&large), (255, 0, 255));
        assert_eq!(border_pixel(&small), (242, 199, 99));

        // A tile 32 pixels wide can use at most an 8-pixel border.
        let narrow = render(2, 20, 880);
        let narrow_with_exact_limit = render(2, 8, 880);
        assert!(narrow.pixels() == narrow_with_exact_limit.pixels());
    }

    #[test]
    fn zero_font_sizes_are_rejected() {
        let score =
            crate::compile_score(r#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#)
                .unwrap();
        for (island, key) in [
            ("title", "font_size"),
            ("tempo_unit", "font_size"),
            ("sandwich", "max_label_font_size"),
        ] {
            let settings = format!(r#"{{"islands":{{"{island}":{{"{key}":0}}}}}}"#);
            let options = serde_json::from_str(&settings).unwrap();
            assert!(matches!(
                TestVideo::prepare(&score, &options),
                Err(RenderError::ZeroFontSize(path)) if path == format!("islands.{island}.{key}")
            ));
        }
    }

    #[test]
    fn tempo_unit_centers_each_visible_combination_and_changes_at_scene_boundaries() {
        let score = crate::compile_score(
            r#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16","repeat":2},
                {"rhythm":"1","bpm":90.5,"unit":"1/8"}]}"#,
        )
        .unwrap();
        let mut fonts = usvgr::fontdb::Database::new();
        fonts.load_system_fonts();
        for (show_tempo, show_unit) in [(true, false), (false, true), (true, true)] {
            let mut options = RenderOptions::default();
            options.islands.tempo_unit = TempoUnitOptions {
                show_tempo,
                show_unit,
                ..TempoUnitOptions::default()
            };
            let video = TestVideo::prepare(&score, &options).unwrap();
            let mut cache = SvgrCache::new(20);
            let first = draw(&video, 0, &mut cache, &fonts);
            let repeat = draw(&video, 3, &mut cache, &fonts);
            let next = draw(&video, 6, &mut cache, &fonts);
            let rect = video.island_layout.tempo_unit.unwrap();
            let begin = (rect.y * WIDTH) as usize;
            let end = ((rect.y + rect.height) * WIDTH) as usize;
            let pixels = &first.pixels()[begin..end];
            assert_eq!(pixels, &repeat.pixels()[begin..end]);
            assert!(pixels != &next.pixels()[begin..end]);
            let background = first.pixel(0, 0).unwrap();
            let columns = pixels.iter().enumerate().filter_map(|(index, &pixel)| {
                (pixel != background).then_some((index as u32 % WIDTH) as i32)
            });
            let left = columns.clone().min().unwrap();
            let right = columns.max().unwrap();
            assert!((left + right + 1 - WIDTH as i32).abs() <= 2);
            assert_eq!(cache.static_cache_len(), 2);
        }
    }

    #[test]
    fn missing_blank_and_hidden_titles_leave_no_header_space() {
        for (title, config) in [
            ("", "{}"),
            (r#""title":" \t\n ","#, "{}"),
            (
                r#""title":"SandVis Demo","#,
                r#"{"islands":{"title":{"show":false}}}"#,
            ),
        ] {
            let score = crate::compile_score(&format!(
                r#"{{{title}"measures":[{{"rhythm":"1","bpm":150,"unit":"1/16"}}]}}"#
            ))
            .unwrap();
            let options = serde_json::from_str(config).unwrap();
            let video = TestVideo::prepare(&score, &options).unwrap();
            assert_eq!(video.island_layout.sandwich.y, 64);
            assert!(video.title.svg_tree.nodes.is_empty());
        }
    }

    #[test]
    fn sandwich_cache_keys_are_bounded_and_scene_local() {
        let score = crate::compile_score(
            r#"{"measures":[{"rhythm":"3","bpm":150,"unit":"1/16","repeat":2},{"rhythm":"10"}]}"#,
        )
        .unwrap();
        let video = TestVideo::prepare(&score, &RenderOptions::default()).unwrap();
        let key = |index| {
            let frame = resolve_frame(&score, index, FPS).unwrap();
            video.sandwich_cache_key(frame.scene_id, frame.unit_index)
        };
        assert_eq!(key(0), key(1));
        assert_eq!(key(0), key(9));
        assert!(key(0).is_some());
        assert_ne!(key(0), key(18));
        assert!(key(30).is_some());
        assert_eq!(key(33), None);
    }

    #[test]
    fn hiding_tile_labels_only_removes_text_pixels() {
        let score =
            crate::compile_score(r#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#)
                .unwrap();
        let visible = TestVideo::prepare(&score, &RenderOptions::default()).unwrap();
        let hidden_options =
            serde_json::from_str(r#"{"islands":{"sandwich":{"show_tile_labels":false}}}"#)
                .expect("render config should accept show_tile_labels");
        let hidden = TestVideo::prepare(&score, &hidden_options).unwrap();

        let mut fonts = usvgr::fontdb::Database::new();
        fonts.load_system_fonts();
        let visible = draw(&visible, 0, &mut SvgrCache::new(20), &fonts);
        let hidden = draw(&hidden, 0, &mut SvgrCache::new(20), &fonts);
        let tile_fill = hidden.pixel(80, 100).unwrap();
        let changed = visible
            .pixels()
            .iter()
            .zip(hidden.pixels())
            .filter(|(visible, hidden)| visible != hidden)
            .map(|(_, hidden)| *hidden)
            .collect::<Vec<_>>();
        assert!(!changed.is_empty());
        assert!(changed.iter().all(|pixel| *pixel == tile_fill));
    }

    #[test]
    fn tile_labels_render_with_a_sans_serif_fallback() {
        let score =
            crate::compile_score(r#"{"measures":[{"rhythm":"1","bpm":150,"unit":"1/16"}]}"#)
                .unwrap();
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        let arial: Vec<_> = fonts
            .faces()
            .filter(|face| face.families.iter().any(|(name, _)| name == "Arial"))
            .map(|face| face.id)
            .collect();
        for face in arial {
            fonts.remove_face(face);
        }
        let fallback = ["Liberation Sans", "DejaVu Sans", "Verdana", "Helvetica"]
            .into_iter()
            .find(|name| {
                fonts
                    .query(&fontdb::Query {
                        families: &[fontdb::Family::Name(name)],
                        ..fontdb::Query::default()
                    })
                    .is_some()
            })
            .expect("the test needs an installed sans-serif font besides Arial");
        fonts.set_sans_serif_family(fallback);

        let mut options = RenderOptions::default();
        let visible = TestVideo::prepare(&score, &options).unwrap();
        options.islands.sandwich.show_tile_labels = false;
        let hidden = TestVideo::prepare(&score, &options).unwrap();
        let visible = draw(&visible, 0, &mut SvgrCache::new(20), &fonts);
        let hidden = draw(&hidden, 0, &mut SvgrCache::new(20), &fonts);
        assert!(visible.data() != hidden.data());
    }

    #[test]
    fn the_progress_bar_changes_independently_of_the_sandwich_cache() {
        let score = crate::compile_score(
            r#"{"measures":[{"rhythm":"(1 (1 1));((1 1) 1)","bpm":150,"unit":"1/16","repeat":2},{"rhythm":"10"}]}"#,
        )
        .unwrap();
        let mut options = RenderOptions::default();
        options.islands.progress_bar.show = true;
        let visible = TestVideo::prepare(&score, &options).unwrap();
        let mut uncached = TestVideo::prepare(&score, &options).unwrap();
        uncached.sandwich_cache_keys.clear();
        let hidden = TestVideo::prepare(&score, &RenderOptions::default()).unwrap();
        let mut cached_pixels = SvgrCache::new(20);
        let mut reference_pixels = SvgrCache::new(20);
        let mut fonts = usvgr::fontdb::Database::new();
        fonts.load_system_fonts();
        let first = draw(&visible, 0, &mut cached_pixels, &fonts);
        let repeated = draw(&visible, 9, &mut cached_pixels, &fonts);
        assert_eq!(cached_pixels.static_cache_len(), 1);
        assert_ne!(first.pixel(80, 1010), repeated.pixel(80, 1010));
        let without_bar = draw(&hidden, 9, &mut SvgrCache::new(20), &fonts);
        assert_eq!(repeated.pixel(80, 1000), repeated.pixel(0, 0));
        assert_ne!(without_bar.pixel(80, 1000), without_bar.pixel(0, 0));
        assert_ne!(repeated.pixel(80, 1015), repeated.pixel(0, 0));
        assert_eq!(repeated.pixel(80, 1016), repeated.pixel(0, 0));

        for index in [0, 3, 6, 9].into_iter().chain((18..48).step_by(3)) {
            let actual = draw(&visible, index, &mut cached_pixels, &fonts);
            let expected = draw(&uncached, index, &mut reference_pixels, &fonts);
            assert!(
                actual.data() == expected.data(),
                "pixels differ at frame {index}"
            );
        }
        assert_eq!(reference_pixels.static_cache_len(), 0);
        assert_eq!(
            cached_pixels.static_cache_len(),
            TestVideo::MAX_CACHED_STATES
        );
    }
}
