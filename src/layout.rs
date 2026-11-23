//! Projects compiled scene geometry into a viewport, preserving shared edges.

use std::fmt;

use crate::{CompiledScene, NodeId, SceneId};

/// The area available for scene geometry, in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// A node's unrounded pixel bounds and the unit count to display inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasRect {
    pub id: NodeId,
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub label_units: usize,
}

/// The root, rhythm rectangles in declaration order, and leaves for one scene.
#[derive(Debug, PartialEq)]
pub struct SceneLayout {
    pub scene_id: SceneId,
    pub rects: Vec<CanvasRect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    EmptyViewport,
    InvalidSceneGeometry,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyViewport => f.write_str("viewport width and height must be positive"),
            Self::InvalidSceneGeometry => {
                f.write_str("scene contains invalid rectangle dimensions")
            }
        }
    }
}

impl std::error::Error for LayoutError {}

/// Maps compiler-generated rectangles to pixel bounds without rasterizing them.
pub fn resolve_layout(
    scene: &CompiledScene,
    viewport: Viewport,
) -> Result<SceneLayout, LayoutError> {
    if viewport.width == 0 || viewport.height == 0 {
        return Err(LayoutError::EmptyViewport);
    }

    let rows = scene
        .leaves
        .first()
        .and_then(|leaf| leaf.layer.checked_add(1))
        .ok_or(LayoutError::InvalidSceneGeometry)?;
    let x = |unit| project_edge(viewport.x, viewport.width, unit, scene.length_units);
    let y = |row| project_edge(viewport.y, viewport.height, row, rows);
    let nodes = std::iter::once(&scene.root)
        .chain(scene.rhythms.iter().flat_map(|rhythm| &rhythm.rects))
        .chain(&scene.leaves);

    let mut rects = Vec::new();
    for node in nodes {
        let right_unit = extent(node.start_unit, node.length_units, scene.length_units)?;
        let bottom_row = extent(node.layer, node.layer_span, rows)?;
        rects.push(CanvasRect {
            id: node.id,
            left: x(node.start_unit),
            top: y(node.layer),
            right: x(right_unit),
            bottom: y(bottom_row),
            label_units: node.length_units,
        });
    }

    Ok(SceneLayout {
        scene_id: scene.id,
        rects,
    })
}

fn extent(origin: usize, span: usize, limit: usize) -> Result<usize, LayoutError> {
    origin
        .checked_add(span)
        .filter(|&end| span > 0 && end <= limit)
        .ok_or(LayoutError::InvalidSceneGeometry)
}

fn project_edge(origin: u32, size: u32, index: usize, count: usize) -> f64 {
    f64::from(origin) + f64::from(size) * (index as f64 / count as f64)
}
