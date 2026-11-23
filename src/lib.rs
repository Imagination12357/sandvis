//! SandVis stacks layers of musical meter like a sandwich and renders them as a silent video.

mod compiler;
mod rhythm;

pub use compiler::{
    CompileError, CompileErrorKind, CompiledRhythm, CompiledScene, CompiledScore, LogicalRect,
    NodeId, SceneId, UnitLength, compile_score,
};
pub use rhythm::Node;
