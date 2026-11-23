use sandvis::{compile_score, resolve_time};

const INPUT: &str = r#"{
    "measures": [
        {"rhythm":"(1 ((1 1)));((1 1) 1)","bpm":120,"unit":"1/8","repeat":2},
        {"rhythm":"(1 1)","bpm":150,"unit":"1/16"}
    ]
}"#;

#[test]
fn repeats_reuse_scene_and_node_ids_after_a_unit_becomes_inactive() {
    let score = compile_score(INPUT).unwrap();
    let scene = &score.scenes()[0];
    let unit = &scene.rhythms[0].rects[0];
    assert_eq!(unit.layer_span, 2);
    let first = resolve_time(&score, 0.0).unwrap();
    let between = resolve_time(&score, 0.25).unwrap();
    let second = resolve_time(&score, 0.75).unwrap();

    assert_eq!(first.scene_id, second.scene_id);
    assert_eq!((first.repeat_index, second.repeat_index), (0, 1));
    assert_eq!((first.unit_index, second.unit_index), (0, 0));
    assert_eq!(first.active_node_ids, second.active_node_ids);
    assert!(first.active_node_ids.contains(&scene.root.id));
    assert!(first.active_node_ids.contains(&scene.leaves[0].id));
    assert!(
        first
            .active_node_ids
            .contains(&scene.rhythms[1].rects[0].id)
    );
    assert_eq!(
        first
            .active_node_ids
            .iter()
            .filter(|&&id| id == unit.id)
            .count(),
        1
    );
    assert_eq!(first.active_node_ids.len(), 4);
    assert!(!between.active_node_ids.contains(&unit.id));
    assert_eq!(between.active_node_ids.len(), 5);
    assert!(between.active_node_ids.contains(&scene.leaves[1].id));
    for rect in scene.rhythms[0]
        .rects
        .iter()
        .filter(|rect| rect.start_unit == 1)
    {
        assert!(between.active_node_ids.contains(&rect.id));
    }
    assert_eq!(first.progress, 0.0);
    assert_eq!(second.progress, 0.75 / score.duration_seconds());
}

#[test]
fn boundaries_select_the_following_unit_repeat_or_scene() {
    let score = compile_score(INPUT).unwrap();
    let first = &score.scenes()[0];
    let second = &score.scenes()[1];
    let position = |seconds| {
        let frame = resolve_time(&score, seconds).unwrap();
        (frame.scene_id, frame.repeat_index, frame.unit_index)
    };

    let boundaries = [
        (0.25, (first.id, 0, 0), (first.id, 0, 1)),
        (0.75, (first.id, 0, 2), (first.id, 1, 0)),
        (1.5, (first.id, 1, 2), (second.id, 0, 0)),
        (1.5 + 0.1, (second.id, 0, 0), (second.id, 0, 1)),
    ];
    for (seconds, before, after) in boundaries {
        assert_eq!(position(f64::next_down(seconds)), before);
        assert_eq!(position(seconds), after);
        assert_eq!(position(seconds.next_up()), after);
    }
}

#[test]
fn fractional_boundaries_are_compared_in_score_time() {
    let score = compile_score(
        r#"{"measures":[
        {"rhythm":"1","bpm":120,"unit":"1/8"},
        {"rhythm":"(1 1 1 1)","bpm":150,"unit":"1/16","repeat":3}
    ]}"#,
    )
    .unwrap();
    let scene = &score.scenes()[1];
    let first_unit_boundary = scene.start_seconds + scene.unit_seconds;
    // Subtracting the origin from the rounded 0.35 gives less than 0.1.
    assert!(first_unit_boundary - scene.start_seconds < scene.unit_seconds);
    let before = resolve_time(&score, first_unit_boundary.next_down()).unwrap();
    let exact = resolve_time(&score, first_unit_boundary).unwrap();
    assert_eq!((before.unit_index, exact.unit_index), (0, 1));

    let repeat_boundary = scene.start_seconds + scene.iteration_seconds;
    let before = resolve_time(&score, repeat_boundary.next_down()).unwrap();
    let exact = resolve_time(&score, repeat_boundary).unwrap();
    assert_eq!((before.repeat_index, before.unit_index), (0, 3));
    assert_eq!((exact.repeat_index, exact.unit_index), (1, 0));
}

#[test]
fn queries_are_independent_and_out_of_range_has_no_active_frame() {
    let score = compile_score(INPUT).unwrap();
    let end = score.duration_seconds();
    for seconds in [
        -0.001,
        end,
        end.next_up(),
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert!(resolve_time(&score, seconds).is_none(), "{seconds}");
    }
    let times = [0.0, 0.25, 0.75, 1.5, end.next_down()];
    let forward = times.map(|seconds| resolve_time(&score, seconds).unwrap());
    for (seconds, expected) in times.into_iter().zip(forward).rev() {
        assert_eq!(resolve_time(&score, seconds), Some(expected));
    }
}

#[test]
fn resolves_the_last_iteration_of_a_large_repeat_count() {
    let score = compile_score(
        r#"{"measures":[
        {"rhythm":"1","bpm":60,"unit":"1/4","repeat":9007199254740992}
    ]}"#,
    )
    .unwrap();
    let frame = resolve_time(&score, score.duration_seconds().next_down()).unwrap();
    assert_eq!(frame.repeat_index, (1 << 53) - 1);
    assert_eq!(frame.unit_index, 0);
    assert_eq!(frame.active_node_ids.len(), 3);
}

#[test]
fn coincident_float_boundaries_select_the_latest_unit() {
    let score = compile_score(
        r#"{"measures":[
        {"rhythm":"1","bpm":60,"unit":"1/4","repeat":9007199254740992},
        {"rhythm":"16","bpm":120,"unit":"1/8"}
    ]}"#,
    )
    .unwrap();
    let scene = &score.scenes()[1];
    // At 2^53 seconds, the next representable timestamp is two seconds away.
    assert_eq!(scene.start_seconds.next_up() - scene.start_seconds, 2.0);
    let frame = resolve_time(&score, scene.start_seconds).unwrap();
    assert_eq!(frame.scene_id, scene.id);
    assert_eq!(frame.unit_index, 4);
}
