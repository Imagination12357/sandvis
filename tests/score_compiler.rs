use sandvis::{CompileErrorKind, Node, compile_score, compile_score_yaml, resolve_time};

fn score(rhythm: &str) -> String {
    format!(r#"{{"measures":[{{"rhythm":"{rhythm}","bpm":120,"unit":"1/8"}}]}}"#)
}

#[test]
fn yaml_uses_the_same_score_schema_and_inheritance_as_json() {
    let yaml = "title: Demo\nmeasures:\n  - rhythm: (2 3)\n    bpm: 120\n    unit: 1/8\n    repeat: 2\n  - rhythm: '3'\n";
    let json = r#"{"title":"Demo","measures":[{"rhythm":"(2 3)","bpm":120,"unit":"1/8","repeat":2},{"rhythm":"3"}]}"#;
    let yaml_score = compile_score_yaml(yaml).unwrap();
    let json_score = compile_score(json).unwrap();
    assert_eq!(yaml_score.title(), json_score.title());
    assert_eq!(yaml_score.duration_seconds(), json_score.duration_seconds());
    for seconds in [0.0, 1.25, 2.5, 3.0] {
        assert_eq!(
            resolve_time(&yaml_score, seconds),
            resolve_time(&json_score, seconds)
        );
    }

    for invalid in [
        "[Demo, []]",
        "measures: [['3', 120, 1/8]]",
        "measures: [{rhythm: 3, bpm: 120, unit: 1/8}]",
        "measures: [{rhythm: '3', bpm: 120, unit: null}]",
        "measures: [{rhythm: '3', bpm: 120, unit: 1/8, repeat: '2'}]",
        "measures: [{rhythm: '3', bpm: 120, unit: 1/8, repeat: 2.0}]",
        "measures: [{rhythm: '3', bpm: 120, bpm: 130, unit: 1/8}]",
    ] {
        assert!(compile_score_yaml(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn compiles_shared_endpoints_and_independent_rhythms() {
    let compiled = compile_score(&score("((2 3)(2 3));((3 2)(3 2))")).unwrap();
    let scene = &compiled.scenes()[0];
    assert_eq!(scene.length_units, 10);
    assert_eq!((scene.root.id, scene.root.length_units), (0, 10));
    assert_eq!(
        scene.leaves.iter().map(|r| r.id).collect::<Vec<_>>(),
        (1..=10).collect::<Vec<_>>()
    );
    assert_eq!(scene.leaves[0].layer, 5);
    let rows = scene
        .rhythms
        .iter()
        .map(|rhythm| {
            rhythm
                .rects
                .iter()
                .map(|r| (r.layer, r.start_unit, r.length_units))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            vec![
                (1, 0, 5),
                (2, 0, 2),
                (2, 2, 3),
                (1, 5, 5),
                (2, 5, 2),
                (2, 7, 3)
            ],
            vec![
                (3, 0, 5),
                (4, 0, 3),
                (4, 3, 2),
                (3, 5, 5),
                (4, 5, 3),
                (4, 8, 2)
            ],
        ]
    );
    let ids = scene
        .rhythms
        .iter()
        .flat_map(|r| &r.rects)
        .map(|r| r.id)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids, (11..=22).collect());
}

#[test]
fn extends_terminal_rectangles_in_place() {
    let compiled = compile_score(&score("((3 3) (2 (2 2)));(1 (((1))) 10)")).unwrap();
    let scene = &compiled.scenes()[0];
    let first = &scene.rhythms[0];
    assert_eq!(first.layers, 3);
    let extended = first
        .rects
        .iter()
        .filter(|r| r.layer_span > 1)
        .map(|r| (r.start_unit, r.length_units, r.layer, r.layer_span))
        .collect::<Vec<_>>();
    assert_eq!(extended, [(0, 3, 2, 2), (3, 3, 2, 2), (6, 2, 2, 2)]);
    let direct = &scene.rhythms[1].rects[0];
    assert_eq!(
        (direct.start_unit, direct.length_units, direct.layer_span),
        (0, 1, 3)
    );
    assert_ne!(direct.id, scene.leaves[0].id);
}

#[test]
fn preserves_group_structure_and_has_at_least_one_intermediate_row() {
    let compiled = compile_score(&score("1;(1);((1));(((1)))")).unwrap();
    let rhythms = &compiled.scenes()[0].rhythms;
    assert!(matches!(rhythms[0].tree, Node::Unit));
    assert!(matches!(rhythms[1].tree, Node::Group { .. }));
    assert!(rhythms.windows(2).all(|pair| pair[0].tree != pair[1].tree));
    assert_eq!(
        rhythms.iter().map(|r| r.layers).collect::<Vec<_>>(),
        [1, 1, 1, 2]
    );
    let expanded = compile_score(&score("2;(1 1);(2)")).unwrap();
    let rhythms = &expanded.scenes()[0].rhythms;
    assert_eq!(rhythms[0].tree, rhythms[1].tree);
    assert_ne!(rhythms[0].tree, rhythms[2].tree);
}

#[test]
fn resolves_inherited_settings_and_duration_per_scene_definition() {
    let compiled = compile_score(
        r#"{
        "title":"SandVis Demo",
        "measures":[
            {"rhythm":"((3 3 3 3) (2 3 3 3))","bpm":120,"unit":"1/8","repeat":2},
            {"rhythm":"((2 3) (2 3));((3 2) (3 2))","bpm":150},
            {"rhythm":"(1 (1 1));((1 1) 1)","unit":"1/16"}
        ]
    }"#,
    )
    .unwrap();
    assert_eq!(compiled.title(), Some("SandVis Demo"));
    let scenes = compiled.scenes();
    assert_eq!(scenes.len(), 3);
    assert_eq!(
        (
            scenes[0].length_units,
            scenes[0].repeat,
            scenes[0].duration_seconds
        ),
        (23, 2, 11.5)
    );
    assert_eq!(
        (
            scenes[1].bpm,
            scenes[1].unit.denominator,
            scenes[1].repeat,
            scenes[1].start_seconds
        ),
        (150.0, 8, 1, 11.5)
    );
    assert_eq!(
        (
            scenes[2].bpm,
            scenes[2].unit.denominator,
            scenes[2].start_seconds
        ),
        (150.0, 16, 13.5)
    );
    assert!((compiled.duration_seconds() - 13.8).abs() < 1e-12);
    assert!(scenes.windows(2).all(|pair| pair[0].id != pair[1].id));
}

#[test]
fn rejects_invalid_dsl_and_reports_rhythm_location() {
    for bad in [
        "", "()", "(1 ())", "0", "(-1 3)", "(1.5 2)", "(1;2)", "(1);", ";(1)", "1;;1", "1 1",
    ] {
        let error = compile_score(&score(bad)).unwrap_err();
        assert_eq!(error.scene_index, Some(0), "{bad}");
        assert!(
            error.rhythm_index.is_some() && error.byte_offset.is_some(),
            "{bad}"
        );
    }
    let error = compile_score(&score("(2 3);(2 2)")).unwrap_err();
    assert_eq!(error.rhythm_index, Some(1));
    assert!(error.to_string().contains("expected 5 units, found 4"));
}

#[test]
fn rejects_unmatched_parentheses_at_the_correct_offset() {
    for (input, rhythm_index, byte_offset) in [
        ("(1", 0, 2),
        ("((1) 1", 0, 6),
        ("1)", 0, 1),
        ("1;((1) 1))", 1, 9),
    ] {
        let error = compile_score(&score(input)).unwrap_err();
        assert!(
            matches!(error.kind, CompileErrorKind::RhythmSyntax(_)),
            "{input}"
        );
        assert_eq!(error.scene_index, Some(0), "{input}");
        assert_eq!(error.rhythm_index, Some(rhythm_index), "{input}");
        assert_eq!(error.byte_offset, Some(byte_offset), "{input}");
    }
}

#[test]
fn rejects_invalid_input_settings_and_excessive_resources() {
    for bad in [
        "{",
        "{}",
        r#"{"measures":[]}"#,
        r#"{"measures":[{}]}"#,
        r#"{"measures":[{"rhythm":"1","unit":"1/8"}]}"#,
        r#"{"measures":[{"rhythm":"1","bpm":120}]}"#,
        r#"{"measures":[{"rhythm":"1","bpm":0,"unit":"1/8"}]}"#,
        r#"{"measures":[{"rhythm":"1","bpm":120,"unit":"1/0"}]}"#,
        r#"{"measures":[{"rhythm":"1","bpm":120,"unit":"1/8","repeat":0}]}"#,
        r#"{"measures":[{"rhythm":"1","bpm":120,"unit":"1/8","repeat":null}]}"#,
        r#"{"measures":[{"rhythm":"1","bpm":1e-300,"unit":"1/8","repeat":1},{"rhythm":"1","bpm":120}]}"#,
    ] {
        assert!(compile_score(bad).is_err(), "{bad}");
    }
    for bad in [
        "9999999999999999999999".to_owned(),
        "10000000".to_owned(),
        format!("{}1{}", "(".repeat(200), ")".repeat(200)),
    ] {
        assert!(compile_score(&score(&bad)).is_err(), "{bad}");
    }
}

#[test]
fn requires_json_objects_for_the_score_and_each_scene() {
    let score_array = r#"["demo",[{"rhythm":"1","bpm":120,"unit":"1/8"}]]"#;
    assert_eq!(compile_score(score_array).unwrap_err().scene_index, None);

    let scene_array = r#"{"measures":[{"rhythm":"1","bpm":120,"unit":"1/8"},["1",120,"1/8",1]]}"#;
    assert_eq!(compile_score(scene_array).unwrap_err().scene_index, Some(1));
}

#[test]
fn every_intermediate_row_covers_the_unit_axis_exactly_once() {
    let mut trees = vec!["1".to_owned(), "2".to_owned()];
    for _ in 0..3 {
        let smaller = trees.clone();
        for left in &smaller {
            trees.push(format!("({left})"));
            for right in &smaller {
                trees.push(format!("({left} {right})"));
            }
        }
    }
    for tree in trees {
        let compiled = compile_score(&score(&tree)).unwrap();
        let scene = &compiled.scenes()[0];
        let rhythm = &scene.rhythms[0];
        for layer in 1..=rhythm.layers {
            for unit in 0..scene.length_units {
                let count = rhythm
                    .rects
                    .iter()
                    .filter(|r| {
                        (r.layer..r.layer + r.layer_span).contains(&layer)
                            && (r.start_unit..r.start_unit + r.length_units).contains(&unit)
                    })
                    .count();
                assert_eq!(count, 1, "tree {tree}, layer {layer}, unit {unit}");
            }
        }
    }
}
