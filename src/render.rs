//! Draws score frames and writes a silent MP4 through the fframes CPU backend.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use fframes::{
    AudioMap, Duration, FFramesContext, FFramesLoggerVariant, Frame,
    RenderOptions as BackendOptions, Svgr, Video, cpu::CpuRenderingBackend, svgr,
};
use tempfile::{Builder, TempPath};

use crate::time::{frame_count, resolve_frame};
use crate::{CompiledScore, LayoutError, NodeId, SceneId, SceneLayout, Viewport, resolve_layout};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const FPS: usize = 30;
const MAX_FRAMES: usize = FPS * 60 * 60;
const VIEWPORT: Viewport = Viewport {
    x: 64,
    y: 64,
    width: WIDTH - 128,
    height: HEIGHT - 164,
};
const BACKGROUND: &str = "#101722";
const ACTIVE_FILL: &str = "#f2c763";
const INACTIVE_FILL: &str = "#34445a";
// Keep enough text outlines per worker to reuse label positions and highlight colors.
const TEXT_CACHE_CAPACITY: usize = 1024;
// svgr 0.46.1 drops groups when its per-worker static cache rejects an insert.
// The CPU backend clips each cached RGBA pixmap to the frame dimensions.
const STATIC_CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_CACHED_STATES: usize = STATIC_CACHE_BYTES / (WIDTH as usize * HEIGHT as usize * 4);

#[derive(Debug)]
pub enum RenderError {
    UnsupportedOutput,
    FrameLimit {
        maximum: usize,
    },
    Layout {
        scene_id: SceneId,
        source: LayoutError,
    },
    Io(io::Error),
    Encoding(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedOutput => f.write_str("output path must end in .mp4"),
            Self::FrameLimit { maximum } => {
                write!(f, "video exceeds {maximum} frames at {FPS} fps")
            }
            Self::Layout { scene_id, source } => write!(f, "layout for Scene {scene_id}: {source}"),
            Self::Io(source) => write!(f, "video output: {source}"),
            Self::Encoding(message) => write!(f, "video encoding: {message}"),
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
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderOptions {
    /// Allow replacement of an existing destination after encoding succeeds.
    pub overwrite: bool,
    /// Suppress backend status messages.
    pub quiet: bool,
    /// Appearance options for the islands drawn in each frame.
    pub islands: IslandOptions,
}

/// Appearance options for the islands drawn in each frame.
#[derive(Clone, Copy, Debug)]
pub struct IslandOptions {
    /// Draw the video's progress bar.
    pub show_progress_bar: bool,
}

impl Default for IslandOptions {
    fn default() -> Self {
        Self {
            show_progress_bar: true,
        }
    }
}

/// Renders a compiled score as a 1920×1080, 30 fps MP4 with no audio track.
/// The score renders up to one hour. The last frame starts before the score ends.
/// An existing destination can be replaced after encoding succeeds.
pub fn render_video(score: &CompiledScore, output: &Path) -> Result<(), RenderError> {
    render_video_with_options(
        score,
        output,
        RenderOptions {
            overwrite: true,
            ..RenderOptions::default()
        },
    )
}

/// Renders a video with explicit output and status-message policies.
pub fn render_video_with_options(
    score: &CompiledScore,
    output: &Path,
    options: RenderOptions,
) -> Result<(), RenderError> {
    if !output
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
    {
        return Err(RenderError::UnsupportedOutput);
    }
    if !options.overwrite {
        match fs::symlink_metadata(output) {
            Ok(_) => return Err(RenderError::Io(io::ErrorKind::AlreadyExists.into())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(RenderError::Io(error)),
        }
    }
    let video = ScoreVideo::prepare(score, options.islands)?;
    let directory = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let scratch = Builder::new()
        .prefix(".sandvis-")
        .tempdir_in(directory)
        .map_err(RenderError::Io)?;
    let scratch_path = scratch.path().to_path_buf();
    let staging_file = scratch_path.join("video.mp4");
    let mut backend = BackendOptions {
        load_system_fonts: true,
        tmp_files_directory: Some(&scratch_path),
        ..Default::default()
    };
    backend.video_encoder_options.preferred_encoder = Some("libx264");
    if options.quiet {
        backend.logger = FFramesLoggerVariant::Silent;
    }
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
    if options.overwrite {
        fs::rename(staging_file, output).map_err(RenderError::Io)
    } else {
        TempPath::try_from_path(staging_file)
            .map_err(RenderError::Io)?
            .persist_noclobber(output)
            .map_err(|error| RenderError::Io(error.error))
    }
}

struct ScoreVideo<'a> {
    score: &'a CompiledScore,
    layouts: HashMap<SceneId, SceneLayout>,
    sandwich_cache_keys: HashMap<(SceneId, usize), u64>,
    frames: usize,
    islands: IslandOptions,
}

impl<'a> ScoreVideo<'a> {
    fn prepare(score: &'a CompiledScore, islands: IslandOptions) -> Result<Self, RenderError> {
        let frames = frame_count(score, FPS)
            .filter(|&frames| (1..=MAX_FRAMES).contains(&frames))
            .ok_or(RenderError::FrameLimit {
                maximum: MAX_FRAMES,
            })?;
        let mut layouts = HashMap::with_capacity(score.scenes().len());
        for scene in score.scenes() {
            let layout = resolve_layout(scene, VIEWPORT).map_err(|source| RenderError::Layout {
                scene_id: scene.id,
                source,
            })?;
            layouts.insert(scene.id, layout);
        }
        let sandwich_cache_keys = score
            .scenes()
            .iter()
            .flat_map(|scene| (0..scene.length_units).map(move |unit| (scene.id, unit)))
            .take(MAX_CACHED_STATES)
            .enumerate()
            .map(|(index, state)| (state, index as u64))
            .collect();
        Ok(Self {
            score,
            layouts,
            sandwich_cache_keys,
            frames,
            islands,
        })
    }

    fn sandwich_cache_key(&self, scene: SceneId, unit: usize) -> Option<u64> {
        self.sandwich_cache_keys.get(&(scene, unit)).copied()
    }

    fn draw_frame(&self, index: usize, fps: usize) -> Svgr<'static> {
        let mut sandwich = Svgr::empty();
        let mut progress = Svgr::empty();
        if let Some(mut active) = resolve_frame(self.score, index, fps)
            && let Some(layout) = self.layouts.get(&active.scene_id)
        {
            let cache_key = self.sandwich_cache_key(active.scene_id, active.unit_index);
            active.active_node_ids.sort_unstable();
            sandwich = draw_sandwich(layout, &active.active_node_ids, cache_key);
            if self.islands.show_progress_bar {
                progress = draw_progress_bar(active.progress);
            }
        }
        svgr!(
            <svg xmlns="http://www.w3.org/2000/svg" width={WIDTH} height={HEIGHT}>
                <rect width={WIDTH} height={HEIGHT} fill={BACKGROUND} />
                {sandwich}
                {progress}
            </svg>
        )
    }
}

fn draw_sandwich(
    layout: &SceneLayout,
    active_node_ids: &[NodeId],
    cache_key: Option<u64>,
) -> Svgr<'static> {
    let tiles: Svgr<'static> = layout
        .rects
        .iter()
        .map(|rect| {
            let is_active = active_node_ids.binary_search(&rect.id).is_ok();
            let (fill, text_color) = if is_active {
                (ACTIVE_FILL, BACKGROUND)
            } else {
                (INACTIVE_FILL, "#f5f6f7")
            };
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            let stroke = (0.25 * width.min(height)).min(2.0);
            let label = rect.label_units.to_string();
            let font_size = 24.0_f64
                .min(height * 0.55)
                .min(width / (label.len() as f64 + 1.0));
            let text = if font_size >= 10.0 {
                let x = (rect.left + rect.right) / 2.0;
                let baseline = (rect.top + rect.bottom) / 2.0 + font_size * 0.35;
                let label = Svgr::from(label);
                svgr!(
                    <text x={x} y={baseline} font-size={font_size}
                        text-anchor="middle" fill={text_color}>{label}</text>
                )
            } else {
                Svgr::empty()
            };
            svgr!(
                <rect x={rect.left} y={rect.top} width={width} height={height}
                    fill={fill} stroke={BACKGROUND} stroke-width={stroke} />
                {text}
            )
        })
        .collect();
    let mut sandwich = svgr!(<g>{tiles}</g>);
    sandwich.svg_tree.nodes[0].as_mut().unwrap().static_hash = cache_key;
    sandwich
}

fn draw_progress_bar(progress: f64) -> Svgr<'static> {
    let y = VIEWPORT.y + VIEWPORT.height + 28;
    let width = VIEWPORT.width;
    let x = VIEWPORT.x;
    let progress_width = f64::from(width) * progress;
    svgr!(
        <g>
            <rect x={x} y={y} width={width} height="12" fill={INACTIVE_FILL} />
            <rect x={x} y={y} width={progress_width} height="12" fill={ACTIVE_FILL} />
        </g>
    )
}

impl Video for ScoreVideo<'_> {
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

    #[test]
    fn sandwich_cache_keys_are_bounded_and_scene_local() {
        let score = crate::compile_score(
            r#"{"measures":[{"rhythm":"3","bpm":150,"unit":"1/16","repeat":2},{"rhythm":"10"}]}"#,
        )
        .unwrap();
        let video = ScoreVideo::prepare(&score, IslandOptions::default()).unwrap();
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
    fn the_progress_bar_changes_independently_of_the_sandwich_cache() {
        use fframes::usvgr;
        use svgr::tiny_skia::{Pixmap, Transform};
        use svgr::{Context, PixmapPool, SvgrCache};

        let score = crate::compile_score(
            r#"{"measures":[{"rhythm":"(1 (1 1));((1 1) 1)","bpm":150,"unit":"1/16","repeat":2},{"rhythm":"10"}]}"#,
        )
        .unwrap();
        let visible = ScoreVideo::prepare(&score, RenderOptions::default().islands).unwrap();
        let mut uncached = ScoreVideo::prepare(&score, IslandOptions::default()).unwrap();
        uncached.sandwich_cache_keys.clear();
        let hidden = ScoreVideo::prepare(
            &score,
            IslandOptions {
                show_progress_bar: false,
            },
        )
        .unwrap();
        let mut cached_pixels = SvgrCache::new(20);
        let mut reference_pixels = SvgrCache::new(20);
        let mut fonts = usvgr::fontdb::Database::new();
        fonts.load_system_fonts();
        let draw = |video: &ScoreVideo<'_>, index, cache: &mut SvgrCache| {
            let tree = video
                .draw_frame(index, FPS)
                .into_svg_tree(
                    &usvgr::Options::default(),
                    &mut usvgr::Cache::new_with_text_cache(10),
                    &fonts,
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
        };

        let first = draw(&visible, 0, &mut cached_pixels);
        let repeated = draw(&visible, 9, &mut cached_pixels);
        assert_eq!(cached_pixels.static_cache_len(), 1);
        assert_ne!(first.pixel(80, 1010), repeated.pixel(80, 1010));
        let without_bar = draw(&hidden, 9, &mut cached_pixels);
        assert_eq!(without_bar.pixel(80, 1010), without_bar.pixel(0, 0));
        let progress_start = (1008 * WIDTH * 4) as usize;
        assert!(without_bar.data()[..progress_start] == repeated.data()[..progress_start]);

        for index in [0, 3, 6, 9].into_iter().chain((18..48).step_by(3)) {
            let actual = draw(&visible, index, &mut cached_pixels);
            let expected = draw(&uncached, index, &mut reference_pixels);
            assert!(
                actual.data() == expected.data(),
                "pixels differ at frame {index}"
            );
        }
        assert_eq!(reference_pixels.static_cache_len(), 0);
        assert_eq!(cached_pixels.static_cache_len(), MAX_CACHED_STATES);
    }
}
