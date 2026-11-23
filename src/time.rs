//! Resolves a score timestamp using scene-local units and shared node IDs.

#[cfg(any(test, feature = "render"))]
use num_bigint::BigInt;
#[cfg(any(test, feature = "render"))]
use num_rational::BigRational;
#[cfg(any(test, feature = "render"))]
use num_traits::ToPrimitive;

use crate::{CompiledScene, CompiledScore, NodeId, SceneId};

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
/// Exact score boundaries are rounded once to the public `f64` time scale.
/// When several boundaries round to the same timestamp, the latest index wins.
pub fn resolve_time(score: &CompiledScore, seconds: f64) -> Option<ActiveFrame> {
    let duration = score.duration_seconds();
    if !(0.0..duration).contains(&seconds) {
        return None;
    }

    let scenes = score.scenes();
    let scene_index = scenes.partition_point(|scene| scene.start_seconds <= seconds) - 1;
    let scene = &scenes[scene_index];

    let timing = score.timing(scene_index);
    let units_per_repeat = scene.length_units as u128;
    let total_units = units_per_repeat * u128::from(scene.repeat);
    let elapsed_units =
        latest_boundary(total_units, seconds, |index| timing.boundary_seconds(index));
    Some(active_frame(scene, elapsed_units, seconds / duration))
}

#[cfg(any(test, feature = "render"))]
pub(crate) fn frame_count(score: &CompiledScore, fps: usize) -> Option<usize> {
    if fps == 0 {
        return None;
    }
    (score.exact_duration() * BigInt::from(fps))
        .ceil()
        .to_integer()
        .to_usize()
}

#[cfg(any(test, feature = "render"))]
pub(crate) fn resolve_frame(
    score: &CompiledScore,
    index: usize,
    fps: usize,
) -> Option<ActiveFrame> {
    if fps == 0 {
        return None;
    }
    let seconds = BigRational::new(BigInt::from(index), BigInt::from(fps));
    let duration = score.exact_duration();
    if &seconds >= duration {
        return None;
    }

    let scene_index = score
        .timings()
        .partition_point(|timing| timing.start <= seconds)
        - 1;
    let timing = score.timing(scene_index);
    let elapsed_units = ((&seconds - &timing.start) / &timing.unit)
        .to_integer()
        .to_u128()?;
    let progress = (seconds / duration).to_f64()?;
    Some(active_frame(
        &score.scenes()[scene_index],
        elapsed_units,
        progress,
    ))
}

fn active_frame(scene: &CompiledScene, elapsed_units: u128, progress: f64) -> ActiveFrame {
    let units_per_repeat = scene.length_units as u128;
    let repeat_index = (elapsed_units / units_per_repeat) as u64;
    let unit_index = (elapsed_units % units_per_repeat) as usize;

    let mut active_node_ids = vec![scene.root.id, scene.leaves[unit_index].id];
    for rect in scene.rhythms.iter().flat_map(|rhythm| &rhythm.rects) {
        if (rect.start_unit..rect.start_unit + rect.length_units).contains(&unit_index) {
            active_node_ids.push(rect.id);
        }
    }

    ActiveFrame {
        scene_id: scene.id,
        repeat_index,
        unit_index,
        active_node_ids,
        progress,
    }
}

// Index zero is already active. Search the remaining monotonic boundaries
// without materializing any repeated occurrences.
fn latest_boundary(count: u128, seconds: f64, boundary: impl Fn(u128) -> f64) -> u128 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile_score;

    #[test]
    fn frame_count_and_sampling_share_the_exact_score_end() {
        for (bpm, count) in [("150", 9), ("149.99999999999999999", 10)] {
            let score = compile_score(&format!(
                r#"{{"measures":[{{"rhythm":"3","bpm":{bpm},"unit":"1/16"}}]}}"#
            ))
            .unwrap();
            assert_eq!(score.duration_seconds(), 0.3);
            assert_eq!(frame_count(&score, 30), Some(count));
            assert_eq!(resolve_frame(&score, count - 1, 30).unwrap().unit_index, 2);
            assert!(resolve_frame(&score, count, 30).is_none());
        }
    }

    #[test]
    fn frame_sampling_reuses_ids_and_transitions_at_exact_boundaries() {
        let score = compile_score(
            r#"{"measures":[
                {"rhythm":"(1 (1 1));((1 1) 1)","bpm":150,"unit":"1/16","repeat":2},
                {"rhythm":"1"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(frame_count(&score, 30), Some(21));
        let first = resolve_frame(&score, 0, 30).unwrap();
        let repeated = resolve_frame(&score, 9, 30).unwrap();
        let next_scene = resolve_frame(&score, 18, 30).unwrap();
        assert_eq!(first.active_node_ids, repeated.active_node_ids);
        assert_eq!(first.scene_id, repeated.scene_id);
        assert_eq!((repeated.repeat_index, repeated.unit_index), (1, 0));
        assert_eq!((next_scene.scene_id, next_scene.unit_index), (1, 0));
        assert!(resolve_frame(&score, 0, 0).is_none());
        assert_eq!(frame_count(&score, 0), None);
    }
}
