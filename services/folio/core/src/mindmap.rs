//! Where the parts of a mind map go: a tree laid out left to right, the root at the left, a column for each level, the
//! leaves in rows. The browser draws what this returns as SVG.

use crate::content::MindNode;

/// A box on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub depth: usize,
    /// Which branch of the root it is under (0 for the root), for colour.
    pub branch: usize,
}

/// A map, laid out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub nodes: Vec<Placed>,
    /// `(parent, child)` as indexes of `nodes`.
    pub edges: Vec<(usize, usize)>,
    pub width: f32,
    pub height: f32,
}

const CHAR: f32 = 7.2;
const PAD: f32 = 28.0;
const HEIGHT: f32 = 34.0;
const ROW_GAP: f32 = 12.0;
const COLUMN_GAP: f32 = 56.0;
const MARGIN: f32 = 16.0;

fn width_of(label: &str) -> f32 {
    (label.chars().count() as f32)
        .mul_add(CHAR, PAD)
        .clamp(80.0, 300.0)
}

/// Lays `root` out.
#[must_use]
pub fn layout(root: &MindNode) -> Layout {
    // Column widths: the widest label of each level.
    let mut widths: Vec<f32> = Vec::new();
    measure(root, 0, &mut widths);
    let mut left = vec![MARGIN; widths.len()];
    for i in 1..widths.len() {
        left[i] = left[i - 1] + widths[i - 1] + COLUMN_GAP;
    }
    let mut out = Layout::default();
    let mut row = 0.0_f32;
    place(root, 0, 0, None, &widths, &left, &mut row, &mut out);
    out.width =
        left.last().copied().unwrap_or(MARGIN) + widths.last().copied().unwrap_or(0.0) + MARGIN;
    out.height = row.max(HEIGHT) + MARGIN;
    out
}

fn measure(n: &MindNode, depth: usize, widths: &mut Vec<f32>) {
    if widths.len() <= depth {
        widths.resize(depth + 1, 0.0);
    }
    widths[depth] = widths[depth].max(width_of(&n.label));
    for c in &n.children {
        measure(c, depth + 1, widths);
    }
}

#[allow(clippy::too_many_arguments)]
fn place(
    n: &MindNode,
    depth: usize,
    branch: usize,
    parent: Option<usize>,
    widths: &[f32],
    left: &[f32],
    row: &mut f32,
    out: &mut Layout,
) -> usize {
    let at = out.nodes.len();
    out.nodes.push(Placed {
        label: n.label.clone(),
        x: left[depth],
        y: 0.0,
        w: widths[depth],
        h: HEIGHT,
        depth,
        branch,
    });
    if let Some(p) = parent {
        out.edges.push((p, at));
    }
    let y = if n.children.is_empty() {
        let y = MARGIN + *row;
        *row += HEIGHT + ROW_GAP;
        y
    } else {
        let kids: Vec<usize> = n
            .children
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let b = if depth == 0 { i + 1 } else { branch };
                place(c, depth + 1, b, Some(at), widths, left, row, out)
            })
            .collect();
        let (first, last) = (out.nodes[kids[0]].y, out.nodes[kids[kids.len() - 1]].y);
        f32::midpoint(first, last)
    };
    out.nodes[at].y = y;
    at
}
