//! SandVis stacks layers of musical meter like a sandwich and renders them as a silent video.

mod compiler;
mod layout;
#[cfg(feature = "render")]
mod render;
mod rhythm;
mod time;

pub use compiler::{
    CompileError, CompileErrorKind, CompiledRhythm, CompiledScene, CompiledScore, GridRect, NodeId,
    SceneId, UnitLength, compile_score, compile_score_yaml,
};
pub use layout::{CanvasRect, LayoutError, SceneLayout, Viewport, resolve_layout};
#[cfg(feature = "render")]
pub use render::{
    IslandOptions, PaddingOptions, ProgressBarOptions, RenderError, RenderOptions,
    RenderResolution, RgbColor, SandwichOptions, TempoUnitOptions, TitleOptions, VideoTimeRange,
    render_preview, render_video,
};
pub use rhythm::Node;
pub use time::{ActiveFrame, resolve_time};
