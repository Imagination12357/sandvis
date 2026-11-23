//! Validates score input and compiles independent rhythm trees into scene geometry.

use std::fmt;

use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

use crate::rhythm::{Node, parse_rhythms};

const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_SCORE_NODES: usize = 1_000_000;
const MAX_REPEAT: u64 = 1 << 53;

pub type SceneId = usize;
pub type NodeId = usize;

/// A positive fraction of a whole note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitLength {
    pub numerator: u64,
    pub denominator: u64,
}

/// A rectangle in scene-local unit and layer coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogicalRect {
    pub id: NodeId,
    pub start_unit: usize,
    pub length_units: usize,
    pub layer: usize,
    pub layer_span: usize,
}

#[derive(Debug)]
pub struct CompiledRhythm {
    pub tree: Node,
    pub layers: usize,
    pub rects: Vec<LogicalRect>,
}

#[derive(Debug)]
pub struct CompiledScene {
    pub id: SceneId,
    pub bpm: f64,
    pub unit: UnitLength,
    pub repeat: u64,
    pub length_units: usize,
    pub start_seconds: f64,
    pub unit_seconds: f64,
    pub iteration_seconds: f64,
    /// Duration including all repetitions.
    pub duration_seconds: f64,
    pub root: LogicalRect,
    pub rhythms: Vec<CompiledRhythm>,
    pub leaves: Vec<LogicalRect>,
}

/// A validated score. Scene definitions appear once, in input order.
#[derive(Debug)]
pub struct CompiledScore {
    title: Option<String>,
    scenes: Vec<CompiledScene>,
    duration_seconds: f64,
}

impl CompiledScore {
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn scenes(&self) -> &[CompiledScene] {
        &self.scenes
    }

    pub fn duration_seconds(&self) -> f64 {
        self.duration_seconds
    }
}

/// Input indices are zero-based. The byte offset, when present, is within the
/// scene's decoded rhythm string.
#[derive(Debug)]
pub struct CompileError {
    pub scene_index: Option<usize>,
    pub rhythm_index: Option<usize>,
    pub byte_offset: Option<usize>,
    pub kind: CompileErrorKind,
}

#[derive(Debug)]
pub enum CompileErrorKind {
    Json(serde_json::Error),
    InvalidInput(&'static str),
    RhythmSyntax(&'static str),
    LengthMismatch { expected: usize, actual: usize },
    Limit(&'static str),
}

impl CompileError {
    fn new(kind: CompileErrorKind) -> Self {
        Self {
            scene_index: None,
            rhythm_index: None,
            byte_offset: None,
            kind,
        }
    }

    fn invalid(message: &'static str) -> Self {
        Self::new(CompileErrorKind::InvalidInput(message))
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(index) = self.scene_index {
            write!(f, "Scene {}: ", index + 1)?;
        }
        if let Some(index) = self.rhythm_index {
            write!(f, "Rhythm {}: ", index + 1)?;
        }
        if let Some(offset) = self.byte_offset {
            write!(f, "byte {offset}: ")?;
        }
        match &self.kind {
            CompileErrorKind::Json(error) => write!(f, "JSON: {error}"),
            CompileErrorKind::InvalidInput(message)
            | CompileErrorKind::RhythmSyntax(message)
            | CompileErrorKind::Limit(message) => f.write_str(message),
            CompileErrorKind::LengthMismatch { expected, actual } => {
                write!(f, "expected {expected} units, found {actual}")
            }
        }
    }
}

impl std::error::Error for CompileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            CompileErrorKind::Json(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct ScoreInput<'a> {
    #[serde(default, deserialize_with = "present")]
    title: Option<String>,
    // Decode each scene separately so type and missing-field errors get a scene index.
    #[serde(borrow)]
    measures: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct SceneInput {
    rhythm: String,
    #[serde(default, deserialize_with = "present")]
    bpm: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    unit: Option<String>,
    #[serde(default, deserialize_with = "present")]
    repeat: Option<u64>,
}

// An omitted property can inherit or default. An explicit null is an invalid value.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Compiles a complete JSON score. Geometry is independent of playback and pixels.
///
/// Returns a structured error if any scene is invalid. Inputs are limited to
/// 16 MiB of JSON, 1,000,000 expanded rhythm nodes, 128 nodes along a rhythm
/// path, and at most 2^53 repeats per scene. Durations are expressed in seconds.
///
/// ```
/// let input = r#"{"measures":[{"rhythm":"(1 (1 1));((1 1) 1)","bpm":120,"unit":"1/8"}]}"#;
/// let score = sandvis::compile_score(input)?;
/// let scene = &score.scenes()[0];
/// assert_eq!(scene.root.length_units, 3);
/// assert_eq!(scene.rhythms.len(), 2);
/// assert_eq!(scene.leaves.len(), 3);
/// # Ok::<(), sandvis::CompileError>(())
/// ```
pub fn compile_score(input: &str) -> Result<CompiledScore, CompileError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(CompileError::new(CompileErrorKind::Limit(
            "JSON input exceeds 16 MiB",
        )));
    }
    let raw: ScoreInput<'_> = serde_json::from_str(input)
        .map_err(|error| CompileError::new(CompileErrorKind::Json(error)))?;
    if raw.measures.is_empty() {
        return Err(CompileError::invalid(
            "measures must contain at least one scene",
        ));
    }

    let mut scenes = Vec::new();
    let mut remaining_nodes = MAX_SCORE_NODES;
    let mut duration_seconds = 0.0;
    for (index, raw_scene) in raw.measures.iter().enumerate() {
        let scene = compile_scene(
            raw_scene,
            index,
            scenes.last(),
            duration_seconds,
            &mut remaining_nodes,
        )
        .map_err(|mut error| {
            error.scene_index = Some(index);
            error
        })?;
        duration_seconds += scene.duration_seconds;
        scenes.push(scene);
    }

    Ok(CompiledScore {
        title: raw.title,
        scenes,
        duration_seconds,
    })
}

fn compile_scene(
    raw: &RawValue,
    id: SceneId,
    previous: Option<&CompiledScene>,
    start_seconds: f64,
    remaining_nodes: &mut usize,
) -> Result<CompiledScene, CompileError> {
    let input: SceneInput = serde_json::from_str(raw.get())
        .map_err(|error| CompileError::new(CompileErrorKind::Json(error)))?;
    let bpm = input
        .bpm
        .or_else(|| previous.map(|scene| scene.bpm))
        .ok_or_else(|| CompileError::invalid("the first scene requires bpm"))?;
    if !bpm.is_finite() || bpm <= 0.0 {
        return Err(CompileError::invalid("bpm must be positive and finite"));
    }
    let unit = match input.unit {
        Some(text) => parse_unit(&text).ok_or_else(|| {
            CompileError::invalid("unit must be a positive fraction such as '1/8'")
        })?,
        None => previous
            .map(|scene| scene.unit)
            .ok_or_else(|| CompileError::invalid("the first scene requires unit"))?,
    };
    let repeat = input.repeat.unwrap_or(1);
    if repeat == 0 {
        return Err(CompileError::invalid("repeat must be a positive integer"));
    }
    if repeat > MAX_REPEAT {
        return Err(CompileError::new(CompileErrorKind::Limit(
            "repeat exceeds 2^53",
        )));
    }

    let trees = parse_rhythms(&input.rhythm, remaining_nodes)?;
    let length_units = trees[0].length_units();
    for (index, tree) in trees.iter().enumerate().skip(1) {
        let actual = tree.length_units();
        if length_units != actual {
            let mut error = CompileError::new(CompileErrorKind::LengthMismatch {
                expected: length_units,
                actual,
            });
            error.rhythm_index = Some(index);
            return Err(error);
        }
    }

    let unit_seconds = (240.0 * (unit.numerator as f64 / unit.denominator as f64)) / bpm;
    let iteration_seconds = unit_seconds * length_units as f64;
    let duration_seconds = iteration_seconds * repeat as f64;
    let end_seconds = start_seconds + duration_seconds;
    if !end_seconds.is_finite() || unit_seconds <= 0.0 || end_seconds <= start_seconds {
        return Err(CompileError::invalid(
            "scene duration cannot be represented on the score timeline",
        ));
    }

    let root = LogicalRect {
        id: 0,
        start_unit: 0,
        length_units,
        layer: 0,
        layer_span: 1,
    };
    let mut next_layer = 1;
    let mut next_id = length_units + 1;
    let mut rhythms = Vec::new();
    for tree in trees {
        let first_row = match &tree {
            Node::Group { children, .. } => children.as_slice(),
            Node::Unit => std::slice::from_ref(&tree),
        };
        let layers = row_depth(first_row);
        let mut rects = Vec::new();
        emit_row(
            first_row,
            0,
            next_layer,
            next_layer + layers,
            &mut next_id,
            &mut rects,
        );
        next_layer += layers;
        rhythms.push(CompiledRhythm {
            tree,
            layers,
            rects,
        });
    }
    let leaves = (0..length_units)
        .map(|start_unit| LogicalRect {
            id: start_unit + 1,
            start_unit,
            length_units: 1,
            layer: next_layer,
            layer_span: 1,
        })
        .collect();

    Ok(CompiledScene {
        id,
        bpm,
        unit,
        repeat,
        length_units,
        start_seconds,
        unit_seconds,
        iteration_seconds,
        duration_seconds,
        root,
        rhythms,
        leaves,
    })
}

fn parse_unit(text: &str) -> Option<UnitLength> {
    let (numerator, denominator) = text.split_once('/')?;
    if !numerator.bytes().all(|byte| byte.is_ascii_digit())
        || !denominator.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let numerator = numerator.parse().ok()?;
    let denominator = denominator.parse().ok()?;
    (numerator > 0 && denominator > 0).then_some(UnitLength {
        numerator,
        denominator,
    })
}

fn row_depth(nodes: &[Node]) -> usize {
    1 + nodes
        .iter()
        .filter_map(Node::split_children)
        .map(row_depth)
        .max()
        .unwrap_or(0)
}

fn emit_row(
    nodes: &[Node],
    mut start_unit: usize,
    layer: usize,
    leaf_layer: usize,
    next_id: &mut NodeId,
    rects: &mut Vec<LogicalRect>,
) {
    for node in nodes {
        let children = node.split_children();
        let length_units = node.length_units();
        rects.push(LogicalRect {
            id: *next_id,
            start_unit,
            length_units,
            layer,
            layer_span: if children.is_some() {
                1
            } else {
                leaf_layer - layer
            },
        });
        *next_id += 1;
        if let Some(children) = children {
            emit_row(children, start_unit, layer + 1, leaf_layer, next_id, rects);
        }
        start_unit += length_units;
    }
}
