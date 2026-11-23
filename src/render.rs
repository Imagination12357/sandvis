//! Draws score frames and writes a silent MP4 through the fframes CPU backend.

use std::collections::HashMap;
use std::fmt::{self, Write};
use std::fs;
use std::io;
use std::path::Path;

use fframes::{
    AudioMap, Duration, FFramesContext, FFramesLoggerVariant, Frame,
    RenderOptions as BackendOptions, Svgr, Video, cpu::CpuRenderingBackend,
};
use tempfile::{Builder, TempPath};

use crate::time::{frame_count, resolve_frame};
use crate::{CompiledScore, LayoutError, SceneId, SceneLayout, Viewport, resolve_layout};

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

/// Controls final output replacement and backend status messages.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderOptions {
    /// Allow replacement of an existing destination after encoding succeeds.
    pub overwrite: bool,
    /// Suppress backend status messages.
    pub quiet: bool,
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
            quiet: false,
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
    let video = ScoreVideo::prepare(score)?;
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
        CpuRenderingBackend::default(),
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
    frames: usize,
}

impl<'a> ScoreVideo<'a> {
    fn prepare(score: &'a CompiledScore) -> Result<Self, RenderError> {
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
        Ok(Self {
            score,
            layouts,
            frames,
        })
    }

    fn draw_frame(&self, index: usize, fps: usize) -> String {
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}"><rect width="{WIDTH}" height="{HEIGHT}" fill="{BACKGROUND}"/>"#,
        );
        if let Some(mut active) = resolve_frame(self.score, index, fps)
            && let Some(layout) = self.layouts.get(&active.scene_id)
        {
            active.active_node_ids.sort_unstable();
            for rect in &layout.rects {
                let is_active = active.active_node_ids.binary_search(&rect.id).is_ok();
                let (fill, text) = if is_active {
                    (ACTIVE_FILL, BACKGROUND)
                } else {
                    (INACTIVE_FILL, "#f5f6f7")
                };
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;
                let stroke = (0.25 * width.min(height)).min(2.0);
                let _ = write!(
                    svg,
                    r#"<rect x="{}" y="{}" width="{width}" height="{height}" fill="{fill}" stroke="{BACKGROUND}" stroke-width="{stroke}"/>"#,
                    rect.left, rect.top,
                );

                let label = rect.label_units.to_string();
                let font_size = 24.0_f64
                    .min(height * 0.55)
                    .min(width / (label.len() as f64 + 1.0));
                if font_size >= 10.0 {
                    let x = (rect.left + rect.right) / 2.0;
                    let baseline = (rect.top + rect.bottom) / 2.0 + font_size * 0.35;
                    let _ = write!(
                        svg,
                        r#"<text x="{x}" y="{baseline}" font-size="{font_size}" text-anchor="middle" fill="{text}">{label}</text>"#,
                    );
                }
            }
            let y = VIEWPORT.y + VIEWPORT.height + 28;
            let width = VIEWPORT.width;
            let x = VIEWPORT.x;
            let progress_width = f64::from(width) * active.progress;
            let _ = write!(
                svg,
                r#"<rect x="{x}" y="{y}" width="{width}" height="12" fill="{INACTIVE_FILL}"/><rect x="{x}" y="{y}" width="{progress_width}" height="12" fill="{ACTIVE_FILL}"/>"#,
            );
        }
        svg.push_str("</svg>");
        svg
    }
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
        self.draw_frame(frame.global_index, frame.fps).into()
    }
}
