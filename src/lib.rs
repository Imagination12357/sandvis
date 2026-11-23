//! SandVis stacks layers of musical meter like a sandwich and renders them as a silent video.

mod compiler;
mod layout;
mod rhythm;
mod time;

pub use compiler::{
    CompileError, CompileErrorKind, CompiledRhythm, CompiledScene, CompiledScore, LogicalRect,
    NodeId, SceneId, UnitLength, compile_score,
};
pub use layout::{LayoutError, PixelRect, SceneLayout, Viewport, resolve_layout};
pub use rhythm::Node;
pub use time::{ActiveFrame, resolve_time};
