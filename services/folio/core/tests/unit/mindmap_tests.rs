use folio_core::content::MindNode;
use folio_core::mindmap::layout;

fn node(label: &str, children: Vec<MindNode>) -> MindNode {
    MindNode {
        label: label.into(),
        children,
    }
}

#[quench_test::test]
fn the_root_is_at_the_left_and_every_level_has_its_own_column() {
    let map = node(
        "Cells",
        vec![
            node(
                "Organelles",
                vec![node("Mitochondria", vec![]), node("Ribosomes", vec![])],
            ),
            node("Membrane", vec![]),
        ],
    );
    let l = layout(&map);
    assert_eq!(l.nodes.len(), 5);
    assert_eq!(l.edges.len(), 4);
    let xs: Vec<f32> = [0, 1, 2]
        .iter()
        .map(|d| l.nodes.iter().find(|n| n.depth == *d).unwrap().x)
        .collect();
    assert!(xs[0] < xs[1] && xs[1] < xs[2], "{xs:?}");
    assert!(l.width > xs[2] && l.height > 0.0);
}

#[quench_test::test]
fn leaves_do_not_overlap_and_a_parent_sits_between_its_children() {
    let map = node(
        "A",
        vec![
            node("B", vec![node("C", vec![]), node("D", vec![])]),
            node("E", vec![]),
        ],
    );
    let l = layout(&map);
    let by = |label: &str| l.nodes.iter().find(|n| n.label == label).unwrap().clone();
    let leaves = [by("C"), by("D"), by("E")];
    for pair in leaves.windows(2) {
        assert!(pair[1].y >= pair[0].y + pair[0].h, "{pair:?}");
    }
    let (c, d, b) = (by("C"), by("D"), by("B"));
    assert!((b.y - f32::midpoint(c.y, d.y)).abs() < 0.01);
}

#[quench_test::test]
fn branches_of_the_root_have_their_own_colour_index() {
    let map = node(
        "A",
        vec![node("B", vec![node("C", vec![])]), node("D", vec![])],
    );
    let l = layout(&map);
    let branch = |label: &str| l.nodes.iter().find(|n| n.label == label).unwrap().branch;
    assert_eq!(
        (branch("A"), branch("B"), branch("C"), branch("D")),
        (0, 1, 1, 2)
    );
}

#[quench_test::test]
fn a_lone_root_still_has_a_size() {
    let l = layout(&node("Only", vec![]));
    assert_eq!(l.nodes.len(), 1);
    assert!(l.width > 0.0 && l.height > 0.0);
}
