//! Resolves a score timestamp using scene-local units and shared node IDs.

use crate::{CompiledScore, NodeId, SceneId};

/// The score state at one timestamp. Repeat and unit indices are zero-based.
#[derive(Debug, PartialEq)]
pub struct ActiveFrame {
    pub scene_id: SceneId,
    pub repeat_index: u64,
    pub unit_index: usize,
    pub active_node_ids: Vec<NodeId>,
    /// Fraction of the entire score's duration that has elapsed.
    pub progress: f64,
}

/// Resolves a finite timestamp in `[0, score.duration_seconds())`.
///
/// Boundaries are evaluated in score time using the compiled `f64` durations.
/// When several boundaries round to the same timestamp, the latest index wins.
pub fn resolve_time(score: &CompiledScore, seconds: f64) -> Option<ActiveFrame> {
    let duration = score.duration_seconds();
    if !(0.0..duration).contains(&seconds) {
        return None;
    }

    let scenes = score.scenes();
    let scene_index = scenes.partition_point(|scene| scene.start_seconds <= seconds) - 1;
    let scene = &scenes[scene_index];

    let repeat_index = latest_boundary(scene.repeat, seconds, |index| {
        scene.start_seconds + index as f64 * scene.iteration_seconds
    });
    let repeat_offset = repeat_index as f64 * scene.iteration_seconds;
    let unit_index = latest_boundary(scene.length_units as u64, seconds, |index| {
        scene.start_seconds + (repeat_offset + index as f64 * scene.unit_seconds)
    }) as usize;

    let mut active_node_ids = vec![scene.root.id, scene.leaves[unit_index].id];
    for rect in scene.rhythms.iter().flat_map(|rhythm| &rhythm.rects) {
        if (rect.start_unit..rect.start_unit + rect.length_units).contains(&unit_index) {
            active_node_ids.push(rect.id);
        }
    }

    Some(ActiveFrame {
        scene_id: scene.id,
        repeat_index,
        unit_index,
        active_node_ids,
        progress: seconds / duration,
    })
}

// Index zero is already active. Search the remaining monotonic boundaries
// without materializing any repeated occurrences.
fn latest_boundary(count: u64, seconds: f64, boundary: impl Fn(u64) -> f64) -> u64 {
    let mut active = 0;
    let mut upper = count;
    while upper - active > 1 {
        let middle = active + (upper - active) / 2;
        if boundary(middle) <= seconds {
            active = middle;
        } else {
            upper = middle;
        }
    }
    active
}
