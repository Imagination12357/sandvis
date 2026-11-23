use sandvis::{
    CanvasRect, LayoutError, NodeId, SceneLayout, Viewport, compile_score, resolve_layout,
};

fn input(rhythm: &str) -> String {
    format!(r#"{{"measures":[{{"rhythm":"{rhythm}","bpm":120,"unit":"1/8"}}]}}"#)
}

fn rect(layout: &SceneLayout, id: NodeId) -> &CanvasRect {
    layout.rects.iter().find(|rect| rect.id == id).unwrap()
}

#[test]
fn horizontally_aligned_nodes_share_the_same_fractional_pixel_boundaries() {
    let score = compile_score(&input("(1 (1 1));((1 1) 1)")).unwrap();
    let scene = &score.scenes()[0];
    let layout = resolve_layout(
        scene,
        Viewport {
            x: 10,
            y: 20,
            width: 100,
            height: 40,
        },
    )
    .unwrap();
    assert_eq!(layout.scene_id, scene.id);
    assert_eq!(layout.rects.len(), 8);

    let root = rect(&layout, scene.root.id);
    assert_eq!(
        (root.left, root.top, root.right, root.bottom),
        (10.0, 20.0, 110.0, 30.0)
    );
    let leaves = scene
        .leaves
        .iter()
        .map(|leaf| rect(&layout, leaf.id))
        .collect::<Vec<_>>();
    assert_eq!(leaves[0].left, root.left);
    assert_eq!(leaves[2].right, root.right);

    for (rhythm, boundary) in scene.rhythms.iter().zip([1, 2]) {
        let left = rect(&layout, rhythm.rects[0].id);
        let right = rect(&layout, rhythm.rects[1].id);
        assert_eq!(left.right, right.left);
        assert_eq!(left.right, leaves[boundary - 1].right);
        assert_eq!(right.left, leaves[boundary].left);
        assert_eq!(
            (left.label_units, right.label_units),
            (boundary, 3 - boundary)
        );
        assert_ne!(left.right.fract(), 0.0);
    }
}

#[test]
fn spans_multiple_rows_without_creating_extra_rectangles() {
    let score = compile_score(&input("((3 3) (2 (2 2)));(6 6)")).unwrap();
    let scene = &score.scenes()[0];
    let layout = resolve_layout(
        scene,
        Viewport {
            x: 0,
            y: 20,
            width: 120,
            height: 60,
        },
    )
    .unwrap();

    let terminal = scene.rhythms[0]
        .rects
        .iter()
        .find(|rect| rect.layer_span == 2)
        .unwrap();
    let terminal_rect = rect(&layout, terminal.id);
    assert_eq!((terminal_rect.top, terminal_rect.bottom), (40.0, 60.0));
    assert_eq!(
        layout
            .rects
            .iter()
            .filter(|rect| rect.id == terminal.id)
            .count(),
        1
    );

    let second_rhythm = rect(&layout, scene.rhythms[1].rects[0].id);
    assert_eq!((second_rhythm.top, second_rhythm.bottom), (60.0, 70.0));
    for leaf in &scene.leaves {
        let leaf_rect = rect(&layout, leaf.id);
        assert_eq!((leaf_rect.top, leaf_rect.bottom), (70.0, 80.0));
    }
}

#[test]
fn tiny_viewport_preserves_every_node_and_label() {
    let score = compile_score(&input("(1 (1 1));((1 1) 1)")).unwrap();
    let scene = &score.scenes()[0];
    let tiny = resolve_layout(
        scene,
        Viewport {
            x: 3,
            y: 5,
            width: 1,
            height: 1,
        },
    )
    .unwrap();
    let large = resolve_layout(
        scene,
        Viewport {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
    )
    .unwrap();
    assert_eq!(tiny.rects.len(), large.rects.len());
    for node in &tiny.rects {
        assert!(node.right > node.left && node.bottom > node.top);
        assert_eq!(node.label_units, rect(&large, node.id).label_units);
    }
    let leaf = rect(&tiny, scene.leaves[0].id);
    assert!(leaf.right - leaf.left < 1.0);
    assert!(leaf.bottom - leaf.top < 1.0);
}

#[test]
fn reports_zero_sized_viewports() {
    let score = compile_score(&input("1")).unwrap();
    let scene = &score.scenes()[0];
    for (width, height) in [(0, 100), (100, 0)] {
        let bounds = Viewport {
            x: 0,
            y: 0,
            width,
            height,
        };
        assert_eq!(
            resolve_layout(scene, bounds).unwrap_err(),
            LayoutError::EmptyViewport
        );
    }
}
