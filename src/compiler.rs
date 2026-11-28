//! Validates score input and compiles independent rhythm trees into scene geometry.

use std::fmt;
use std::marker::PhantomData;

use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::ToPrimitive;
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use serde_saphyr::Spanned;

use crate::rhythm::{Node, parse_rhythms};

const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_SCORE_NODES: usize = 1_000_000;
const MAX_REPEAT: u64 = 1 << 53;
const MAX_BPM_DIGITS: usize = 512;
const MAX_TIME_BITS: u64 = 16_384;
const MAX_TIMELINE_BITS: u64 = 128 * 1024 * 1024;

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
pub struct GridRect {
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
    pub rects: Vec<GridRect>,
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
    pub root: GridRect,
    pub rhythms: Vec<CompiledRhythm>,
    pub leaves: Vec<GridRect>,
}

/// A validated score. Scene definitions appear once, in input order.
#[derive(Debug)]
pub struct CompiledScore {
    title: Option<String>,
    scenes: Vec<CompiledScene>,
    timings: Vec<SceneTiming>,
    duration_seconds: f64,
    #[cfg(any(test, feature = "render"))]
    exact_duration: BigRational,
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

    pub(crate) fn timing(&self, scene_index: usize) -> &SceneTiming {
        &self.timings[scene_index]
    }

    #[cfg(any(test, feature = "render"))]
    pub(crate) fn timings(&self) -> &[SceneTiming] {
        &self.timings
    }

    #[cfg(any(test, feature = "render"))]
    pub(crate) fn exact_duration(&self) -> &BigRational {
        &self.exact_duration
    }
}

#[derive(Debug)]
pub(crate) struct SceneTiming {
    pub(crate) start: BigRational,
    pub(crate) unit: BigRational,
}

impl SceneTiming {
    pub(crate) fn boundary_seconds(&self, unit_index: u128) -> f64 {
        rounded_seconds(&(&self.start + &self.unit * BigInt::from(unit_index)))
    }
}

// The denominator can grow as tempos change. Bound both the cost of one
// exact timestamp and the combined size of timestamps saved across the score.
#[derive(Default)]
struct Timeline {
    bpm: Option<(f64, BigRational)>,
    elapsed: BigRational,
    timings: Vec<SceneTiming>,
    stored_bits: u64,
}

impl Timeline {
    fn append(&mut self, unit: BigRational, end: BigRational) -> Result<(), CompileError> {
        self.stored_bits += self.elapsed.numer().bits()
            + self.elapsed.denom().bits()
            + unit.numer().bits()
            + unit.denom().bits();
        if end.numer().bits().max(end.denom().bits()) > MAX_TIME_BITS
            || self.stored_bits > MAX_TIMELINE_BITS
        {
            return Err(CompileError::new(CompileErrorKind::Limit(
                "exact score timeline exceeds its precision or storage limit",
            )));
        }
        self.timings.push(SceneTiming {
            start: std::mem::replace(&mut self.elapsed, end),
            unit,
        });
        Ok(())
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
    Yaml(Box<serde_saphyr::Error>),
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
            CompileErrorKind::Yaml(error) => write!(f, "YAML: {error}"),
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
            CompileErrorKind::Yaml(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct ScoreInput<M> {
    #[serde(default, deserialize_with = "present")]
    title: Option<InputString>,
    measures: Vec<M>,
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "B: Deserialize<'de>"))]
struct SceneInput<B> {
    rhythm: InputString,
    #[serde(default, deserialize_with = "present")]
    bpm: Option<B>,
    #[serde(default, deserialize_with = "present")]
    unit: Option<InputString>,
    #[serde(default, deserialize_with = "present_unsigned")]
    repeat: Option<u64>,
}

impl<B> SceneInput<B> {
    fn map_bpm<T>(
        self,
        parse: impl FnOnce(B) -> Result<T, CompileError>,
    ) -> Result<SceneInput<T>, CompileError> {
        Ok(SceneInput {
            rhythm: self.rhythm,
            bpm: self.bpm.map(parse).transpose()?,
            unit: self.unit,
            repeat: self.repeat,
        })
    }
}

struct InputString(String);

impl<'de> Deserialize<'de> for InputString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StringVisitor;

        impl Visitor<'_> for StringVisitor {
            type Value = InputString;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string")
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<InputString, E> {
                Ok(InputString(value.to_owned()))
            }

            fn visit_string<E: serde::de::Error>(self, value: String) -> Result<InputString, E> {
                Ok(InputString(value))
            }
        }

        deserializer.deserialize_any(StringVisitor)
    }
}

// Require YAML mappings explicitly. Serde's derived structs can accept sequences.
struct YamlMapping<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for YamlMapping<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MappingVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for MappingVisitor<T> {
            type Value = YamlMapping<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a YAML mapping")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(YamlMapping)
            }
        }

        deserializer.deserialize_map(MappingVisitor(PhantomData))
    }
}

// An omitted property can inherit or default. An explicit null is an invalid value.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn present_unsigned<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    // YAML's typed integer conversion can coerce quoted scalars. Require a number.
    serde_json::Number::deserialize(deserializer)?
        .as_u64()
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom("repeat must be an unsigned integer"))
}

/// Compiles a complete JSON score. Geometry is independent of playback and pixels.
///
/// Returns a structured error if any scene is invalid. Inputs are limited to
/// 16 MiB of JSON, 1,000,000 expanded rhythm nodes, 128 nodes along a rhythm
/// path, and at most 2^53 repeats per scene. BPM has a 512 significant digit
/// limit. Exact timeline numerators and denominators are limited to 16,384
/// bits each, and their stored payload is limited to 16 MiB per score.
/// Durations are expressed in seconds.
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
    // Derived serde structs also accept positional arrays. The score schema is object-only.
    if input.trim_start().starts_with('[') {
        return Err(CompileError::invalid("score must be a JSON object"));
    }
    let raw: ScoreInput<&RawValue> = serde_json::from_str(input)
        .map_err(|error| CompileError::new(CompileErrorKind::Json(error)))?;
    let measures = raw.measures.into_iter().map(|raw| {
        if raw.get().starts_with('[') {
            return Err(CompileError::invalid("scene must be a JSON object"));
        }
        let scene: SceneInput<&RawValue> = serde_json::from_str(raw.get())
            .map_err(|error| CompileError::new(CompileErrorKind::Json(error)))?;
        scene.map_bpm(|value| Ok(value.get()))
    });
    compile_scenes(raw.title, measures)
}

/// Compiles a complete YAML score using the same timing and validation as JSON.
pub fn compile_score_yaml(input: &str) -> Result<CompiledScore, CompileError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(CompileError::new(CompileErrorKind::Limit(
            "YAML input exceeds 16 MiB",
        )));
    }
    let YamlMapping(raw): YamlMapping<ScoreInput<YamlMapping<SceneInput<Spanned<f64>>>>> =
        serde_saphyr::from_str_with_options(
            input,
            serde_saphyr::options! {
                strict_booleans: true,
            },
        )
        .map_err(|error| CompileError::new(CompileErrorKind::Yaml(Box::new(error))))?;
    let measures = raw
        .measures
        .into_iter()
        .map(|YamlMapping(scene)| scene.map_bpm(|value| yaml_bpm_literal(input, value)));
    compile_scenes(raw.title, measures)
}

fn yaml_bpm_literal(input: &str, bpm: Spanned<f64>) -> Result<&str, CompileError> {
    let invalid = || CompileError::invalid("bpm must be an unquoted decimal number");
    let span = bpm.defined.span();
    let offset = span.byte_offset().ok_or_else(invalid)? as usize;
    let length = span.byte_len().ok_or_else(invalid)? as usize;
    let raw = input.get(offset..offset + length).ok_or_else(invalid)?;
    // Serde checks the scalar type. Timing uses the source token, never the rounded value.
    if !raw.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.')) {
        return Err(invalid());
    }
    Ok(raw)
}

fn compile_scenes<'a>(
    title: Option<InputString>,
    measures: impl ExactSizeIterator<Item = Result<SceneInput<&'a str>, CompileError>>,
) -> Result<CompiledScore, CompileError> {
    if measures.len() == 0 {
        return Err(CompileError::invalid(
            "measures must contain at least one scene",
        ));
    }

    let mut scenes = Vec::new();
    let mut remaining_nodes = MAX_SCORE_NODES;
    let mut timeline = Timeline::default();
    for (index, input) in measures.enumerate() {
        let scene = input
            .and_then(|input| {
                compile_scene(
                    input,
                    index,
                    scenes.last(),
                    &mut timeline,
                    &mut remaining_nodes,
                )
            })
            .map_err(|mut error| {
                error.scene_index = Some(index);
                error
            })?;
        scenes.push(scene);
    }

    Ok(CompiledScore {
        title: title.map(|text| text.0),
        scenes,
        duration_seconds: rounded_seconds(&timeline.elapsed),
        timings: timeline.timings,
        #[cfg(any(test, feature = "render"))]
        exact_duration: timeline.elapsed,
    })
}

fn compile_scene(
    input: SceneInput<&str>,
    id: SceneId,
    previous: Option<&CompiledScene>,
    timeline: &mut Timeline,
    remaining_nodes: &mut usize,
) -> Result<CompiledScene, CompileError> {
    if let Some(value) = input.bpm {
        timeline.bpm = Some(parse_bpm(value)?);
    }
    let (bpm, exact_bpm) = timeline
        .bpm
        .as_ref()
        .ok_or_else(|| CompileError::invalid("the first scene requires bpm"))?;
    let bpm = *bpm;
    let unit = match input.unit {
        Some(text) => parse_unit(&text.0).ok_or_else(|| {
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

    let trees = parse_rhythms(&input.rhythm.0, remaining_nodes)?;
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

    let exact_unit = BigRational::new(
        BigInt::from(240) * unit.numerator,
        BigInt::from(unit.denominator),
    ) / exact_bpm;
    let exact_iteration = &exact_unit * BigInt::from(length_units);
    let exact_duration = &exact_iteration * BigInt::from(repeat);
    let exact_end = &timeline.elapsed + &exact_duration;
    let start_seconds = rounded_seconds(&timeline.elapsed);
    let unit_seconds = rounded_seconds(&exact_unit);
    let iteration_seconds = rounded_seconds(&exact_iteration);
    let duration_seconds = rounded_seconds(&exact_duration);
    let end_seconds = rounded_seconds(&exact_end);
    if !end_seconds.is_finite() || unit_seconds <= 0.0 || end_seconds <= start_seconds {
        return Err(CompileError::invalid(
            "scene duration cannot be represented on the score timeline",
        ));
    }
    timeline.append(exact_unit, exact_end)?;

    let root = GridRect {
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
        .map(|start_unit| GridRect {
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

fn parse_bpm(text: &str) -> Result<(f64, BigRational), CompileError> {
    let invalid = || CompileError::invalid("bpm must be a positive finite decimal number");
    let bpm = text
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(invalid)?;

    let unsigned = text.strip_prefix('+').unwrap_or(text);
    let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
    let exponent = exponent.parse::<i64>().map_err(|_| invalid())?;
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{integer}{fraction}");
    let significant = digits.trim_matches('0');
    if significant.len() > MAX_BPM_DIGITS {
        return Err(CompileError::new(CompileErrorKind::Limit(
            "bpm exceeds 512 significant digits",
        )));
    }
    let trailing_zeros = digits.len() - digits.trim_end_matches('0').len();
    let scale = exponent
        .checked_add(trailing_zeros as i64 - fraction.len() as i64)
        .ok_or_else(invalid)?;
    let numerator = BigInt::parse_bytes(significant.as_bytes(), 10).ok_or_else(invalid)?;
    // The finite, positive f64 check and significant-digit limit bound the decimal scale.
    if scale.unsigned_abs() > 1024 {
        return Err(CompileError::new(CompileErrorKind::Limit(
            "bpm decimal scale exceeds 1024",
        )));
    }
    let power = BigInt::from(10).pow(scale.unsigned_abs() as u32);
    let exact = if scale >= 0 {
        BigRational::from_integer(numerator * power)
    } else {
        BigRational::new(numerator, power)
    };
    Ok((bpm, exact))
}

fn rounded_seconds(seconds: &BigRational) -> f64 {
    seconds.to_f64().unwrap_or(f64::INFINITY)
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
    rects: &mut Vec<GridRect>,
) {
    for node in nodes {
        let children = node.split_children();
        let length_units = node.length_units();
        rects.push(GridRect {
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
