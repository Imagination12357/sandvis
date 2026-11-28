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
pub(crate) fn frame_index_at_time(
    score: &CompiledScore,
    frame_count: usize,
    fps: usize,
    seconds: f64,
) -> Option<usize> {
    if frame_count == 0 || fps == 0 || !(0.0..score.duration_seconds()).contains(&seconds) {
        return None;
    }
    // Compare rounded frame timestamps just as resolve_time compares score boundaries.
    Some(latest_boundary(frame_count as u128, seconds, |index| {
        frame_timestamp(index as usize, fps)
    }) as usize)
}

#[cfg(any(test, feature = "render"))]
fn frame_timestamp(index: usize, fps: usize) -> f64 {
    index as f64 / fps as f64
}

#[cfg(any(test, feature = "render"))]
pub(crate) fn frame_range_at_time(
    score: &CompiledScore,
    frame_count: usize,
    fps: usize,
    start: f64,
    end: f64,
) -> Option<std::ops::Range<usize>> {
    let duration = score.duration_seconds();
    if !(start < end && end <= duration) {
        return None;
    }
    let first = frame_index_at_time(score, frame_count, fps, start)?;
    let stop = if end == duration {
        frame_count
    } else {
        let last = frame_index_at_time(score, frame_count, fps, end)?;
        last + usize::from(frame_timestamp(last, fps) < end)
    };
    Some(first..stop)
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
    fn video_time_range_includes_only_frames_that_overlap_the_interval() {
        let score = compile_score(
            r#"{"measures":[{"rhythm":"3","bpm":149.99999999999999999,"unit":"1/16"}]}"#,
        )
        .unwrap();
        let fps = 30;
        let count = frame_count(&score, fps).unwrap();
        let end = score.duration_seconds();
        let range = |start, stop| frame_range_at_time(&score, count, fps, start, stop);

        assert_eq!(range(0.05, 0.08), Some(1..3));
        assert_eq!(range(0.1, 0.2), Some(3..6));
        assert_eq!(range(0.1, 0.2_f64.next_up()), Some(3..7));
        assert_eq!(range(0.1_f64.next_down(), 0.1), Some(2..3));
        assert_eq!(range(0.0, end), Some(0..10));
        assert_eq!(range(0.1, end), Some(3..10));
        for (start, stop) in [
            (-0.1, end),
            (0.0, -0.1),
            (0.0, 0.0),
            (0.2, 0.1),
            (end, end),
            (0.0, end.next_up()),
            (f64::NAN, end),
            (0.0, f64::INFINITY),
        ] {
            assert_eq!(range(start, stop), None, "{start}..{stop}");
        }
    }

    #[test]
    fn yaml_bpm_uses_the_original_decimal_for_frame_sampling() {
        let yaml = "title: 정밀도\nmeasures:\n  - rhythm: '3'\n    bpm: 149.99999999999999999\n    unit: 1/16\n";
        let score = crate::compile_score_yaml(yaml).unwrap();
        assert_eq!(frame_count(&score, 30), Some(10));
        assert!(resolve_frame(&score, 9, 30).is_some());
        let rounded =
            crate::compile_score_yaml(&yaml.replace("149.99999999999999999", "150")).unwrap();
        assert_eq!(frame_count(&rounded, 30), Some(9));

        for bpm in [
            "\"149.99999999999999999\"",
            "'149.99999999999999999'",
            "!!str 150",
        ] {
            assert!(
                crate::compile_score_yaml(&yaml.replace("149.99999999999999999", bpm)).is_err()
            );
        }
    }

    #[test]
    fn yaml_bpm_accepts_decimal_spellings_with_exact_frame_timing() {
        for (yaml_bpm, json_bpm, expected_frames) in [
            ("+120.5", "120.5", 12),
            ("120.", "120", 12),
            (".5", "0.5", 2700),
            ("0120", "120", 12),
            ("+.14999999999999999999e3", "149.99999999999999999", 10),
        ] {
            let yaml = format!("measures: [{{rhythm: '3', bpm: {yaml_bpm}, unit: 1/16}}]");
            let json =
                format!(r#"{{"measures":[{{"rhythm":"3","bpm":{json_bpm},"unit":"1/16"}}]}}"#);
            let yaml_score = crate::compile_score_yaml(&yaml)
                .unwrap_or_else(|error| panic!("{yaml_bpm}: {error}"));
            let json_score = compile_score(&json).unwrap();
            assert_eq!(yaml_score.exact_duration(), json_score.exact_duration());
            assert_eq!(frame_count(&yaml_score, 30), Some(expected_frames));
        }
    }

    #[test]
    fn preview_selects_the_frame_visible_at_the_requested_time() {
        let score =
            compile_score(r#"{"measures":[{"rhythm":"3","bpm":150,"unit":"1/16"}]}"#).unwrap();
        for fps in [24, 30, 60] {
            let count = frame_count(&score, fps).unwrap();
            let at = |seconds| frame_index_at_time(&score, count, fps, seconds);
            assert_eq!(at(0.0), Some(0));
            for index in 1..count {
                let boundary = index as f64 / fps as f64;
                assert_eq!(at(boundary.next_down()), Some(index - 1));
                assert_eq!(at(boundary), Some(index));
            }
            assert_eq!(at(score.duration_seconds().next_down()), Some(count - 1));
            for invalid in [
                -0.01,
                f64::NAN,
                f64::INFINITY,
                score.duration_seconds(),
                1.0,
            ] {
                assert_eq!(at(invalid), None);
            }
        }
    }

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
