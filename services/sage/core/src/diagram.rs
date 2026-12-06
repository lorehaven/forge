//! Diagrams in the mermaid notation, drawn as SVG: flowcharts, sequence diagrams and pie charts.
//!
//! This is a small reader of the common parts of the notation, not the mermaid library (which is too large to ship and wants the
//! network). What it does not know it says so, and the canvas still shows the text. Every piece of text goes into the drawing
//! escaped, so a diagram cannot put markup in the page.

// Drawing is floating-point geometry on small counts: the casts cannot lose anything that matters, and fused multiply-add or
// midpoint forms would only make the layout arithmetic harder to read.
#![allow(
    clippy::cast_precision_loss,
    clippy::suboptimal_flops,
    clippy::manual_midpoint,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::type_complexity
)]

use std::fmt::Write as _;

/// Most nodes, edges, messages and slices a drawing takes: a model's diagram, not a data set.
const MAX_ITEMS: usize = 80;

const UNKNOWN: &str = "This kind of diagram is not drawn yet. The canvas draws flowcharts (graph / flowchart), sequence diagrams and pie charts; the text is in the Code tab.";

/// Text made safe for an SVG text node or attribute.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// The diagram as an SVG document.
///
/// # Errors
/// A sentence for the person when the kind of diagram is not known or has nothing to draw.
pub fn render_svg(code: &str) -> Result<String, String> {
    let lines: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"))
        .collect();
    let Some(first) = lines.first() else {
        return Err("The diagram is empty.".to_string());
    };
    let word = first
        .split(|c: char| c.is_whitespace() || c == ';')
        .next()
        .unwrap_or("")
        .to_lowercase();
    match word.as_str() {
        "graph" | "flowchart" => flowchart(first, &lines[1..]),
        "sequencediagram" => sequence(&lines[1..]),
        "pie" => pie(first, &lines[1..]),
        _ => Err(UNKNOWN.to_string()),
    }
}

// ---------------------------------------------------------------- shared drawing

const FONT: &str =
    "font-family=\"system-ui, -apple-system, 'Segoe UI', sans-serif\" font-size=\"14\"";
const INK: &str = "#1e1b4b";
const LINE: &str = "#475569";
const FILL: &str = "#eef2ff";
const STROKE: &str = "#6366f1";

/// A width for a line of text, without font metrics: wide letters and capitals count more.
fn text_width(line: &str) -> f64 {
    line.chars()
        .map(|c| match c {
            'i' | 'l' | 'j' | 't' | 'f' | 'I' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | ' ' => {
                4.2
            }
            'm' | 'w' | 'M' | 'W' | '@' => 11.5,
            c if c.is_uppercase() => 9.2,
            c if c.is_ascii() => 7.4,
            _ => 12.0,
        })
        .sum()
}

fn text_size(text: &str) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let width = lines.iter().map(|l| text_width(l)).fold(0.0, f64::max);
    (width, lines.len() as f64 * 18.0)
}

/// Text centered on (x, y), one `tspan` per line.
fn text_at(out: &mut String, text: &str, x: f64, y: f64, extra: &str) {
    let lines: Vec<&str> = text.split('\n').collect();
    let top = y - (lines.len() as f64 - 1.0) * 9.0;
    let _ = write!(
        out,
        "<text x=\"{x:.1}\" y=\"{top:.1}\" text-anchor=\"middle\" dominant-baseline=\"central\" fill=\"{INK}\" {FONT} {extra}>"
    );
    for (i, line) in lines.iter().enumerate() {
        let _ = write!(
            out,
            "<tspan x=\"{x:.1}\" dy=\"{}\">{}</tspan>",
            if i == 0 { "0" } else { "18" },
            escape(line)
        );
    }
    out.push_str("</text>");
}

fn svg_open(width: f64, height: f64) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width:.0} {height:.0}\" width=\"{width:.0}\" height=\"{height:.0}\">\
         <rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\
         <defs><marker id=\"arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto-start-reverse\">\
         <path d=\"M0 0L10 5L0 10z\" fill=\"{LINE}\"/></marker>\
         <marker id=\"open\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto-start-reverse\">\
         <path d=\"M0 0L10 5L0 10\" fill=\"none\" stroke=\"{LINE}\" stroke-width=\"1.5\"/></marker></defs>"
    );
    out
}

/// A node's or label's text with `<br>` as a line break and quotes taken off.
fn clean_label(raw: &str) -> String {
    let mut text = raw.trim().to_string();
    for br in ["<br/>", "<br />", "<br>", "\\n"] {
        text = text.replace(br, "\n");
    }
    let text = text.trim().trim_matches('"').trim();
    text.chars().take(120).collect()
}

// ---------------------------------------------------------------- flowchart

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Rect,
    Round,
    Stadium,
    Circle,
    Diamond,
}

struct Node {
    id: String,
    text: String,
    shape: Shape,
}

struct Edge {
    from: usize,
    to: usize,
    label: String,
    dashed: bool,
    thick: bool,
    arrow: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    Down,
    Up,
    Right,
    Left,
}

/// An id, then optionally a shape and its text: `A`, `A[Text]`, `A{Is it?}`. Returns the node and what is left.
fn parse_node(s: &str) -> Option<(String, Option<(Shape, String)>, &str)> {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    let (id, rest) = s.split_at(end);
    let opens: [(&str, &str, Shape); 7] = [
        ("([", "])", Shape::Stadium),
        ("((", "))", Shape::Circle),
        ("[[", "]]", Shape::Rect),
        ("[", "]", Shape::Rect),
        ("(", ")", Shape::Round),
        ("{", "}", Shape::Diamond),
        (">", "]", Shape::Rect),
    ];
    for (open, close, shape) in opens {
        if let Some(inner) = rest.strip_prefix(open) {
            // the closing mark outside any quotes
            let mut quoted = false;
            let mut at = None;
            for (i, c) in inner.char_indices() {
                if c == '"' {
                    quoted = !quoted;
                }
                if !quoted && inner[i..].starts_with(close) {
                    at = Some(i);
                    break;
                }
            }
            if let Some(i) = at {
                return Some((
                    id.to_string(),
                    Some((shape, clean_label(&inner[..i]))),
                    &inner[i + close.len()..],
                ));
            }
        }
    }
    Some((id.to_string(), None, rest))
}

/// An edge at the start of `s`: (dashed, thick, arrow, label, rest).
fn parse_edge(s: &str) -> Option<(bool, bool, bool, String, &str)> {
    let s = s.trim_start();
    let plain: [(&str, bool, bool, bool); 8] = [
        ("-.->", true, false, true),
        ("==>", false, true, true),
        ("-->", false, false, true),
        ("--x", false, false, true),
        ("--o", false, false, true),
        ("-.-", true, false, false),
        ("===", false, true, false),
        ("---", false, false, false),
    ];
    for (op, dashed, thick, arrow) in plain {
        if let Some(rest) = s.strip_prefix(op) {
            let rest = rest.trim_start();
            if let Some(labelled) = rest.strip_prefix('|')
                && let Some(end) = labelled.find('|')
            {
                return Some((
                    dashed,
                    thick,
                    arrow,
                    clean_label(&labelled[..end]),
                    &labelled[end + 1..],
                ));
            }
            return Some((dashed, thick, arrow, String::new(), rest));
        }
    }
    // text in the edge: `-- text -->`, `== text ==>`, `-. text .->`
    let texted: [(&str, [(&str, bool); 2], bool, bool); 3] = [
        ("-- ", [("-->", true), ("---", false)], false, false),
        ("== ", [("==>", true), ("===", false)], false, true),
        ("-. ", [(".->", true), (".-", false)], true, false),
    ];
    for (open, closes, dashed, thick) in texted {
        if let Some(rest) = s.strip_prefix(open) {
            for (close, arrow) in closes {
                if let Some(end) = rest.find(close) {
                    return Some((
                        dashed,
                        thick,
                        arrow,
                        clean_label(&rest[..end]),
                        &rest[end + close.len()..],
                    ));
                }
            }
        }
    }
    None
}

fn node_index(nodes: &mut Vec<Node>, id: &str, shape: Option<(Shape, String)>) -> usize {
    if let Some(i) = nodes.iter().position(|n| n.id == id) {
        if let Some((shape, text)) = shape {
            nodes[i].shape = shape;
            nodes[i].text = text;
        }
        return i;
    }
    let (shape, text) = shape.unwrap_or_else(|| (Shape::Rect, id.to_string()));
    nodes.push(Node {
        id: id.to_string(),
        text,
        shape,
    });
    nodes.len() - 1
}

fn flowchart(header: &str, lines: &[&str]) -> Result<String, String> {
    let dir = match header
        .split_whitespace()
        .nth(1)
        .map(str::to_uppercase)
        .as_deref()
    {
        Some("LR") => Dir::Right,
        Some("RL") => Dir::Left,
        Some("BT") => Dir::Up,
        _ => Dir::Down,
    };
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges: Vec<Edge> = Vec::new();
    let skipped = [
        "subgraph",
        "end",
        "style",
        "classdef",
        "class",
        "click",
        "linkstyle",
        "direction",
    ];
    for line in lines {
        let first = line.split_whitespace().next().unwrap_or("").to_lowercase();
        if skipped.contains(&first.as_str()) {
            continue;
        }
        for statement in line.split(';') {
            let mut rest = statement.trim();
            let Some((id, shape, after)) = parse_node(rest) else {
                continue;
            };
            let mut previous = node_index(&mut nodes, &id, shape);
            rest = after;
            while let Some((dashed, thick, arrow, label, after)) = parse_edge(rest) {
                let Some((id, shape, after)) = parse_node(after) else {
                    break;
                };
                let next = node_index(&mut nodes, &id, shape);
                edges.push(Edge {
                    from: previous,
                    to: next,
                    label,
                    dashed,
                    thick,
                    arrow,
                });
                previous = next;
                rest = after;
            }
        }
        if nodes.len() > MAX_ITEMS || edges.len() > MAX_ITEMS * 2 {
            return Err("The diagram is too large to draw here.".to_string());
        }
    }
    if nodes.is_empty() {
        return Err("The diagram has nothing to draw.".to_string());
    }
    Ok(draw_flowchart(&nodes, &edges, dir))
}

fn visit(v: usize, out: &[Vec<usize>], state: &mut [u8], forward: &mut [Vec<usize>]) {
    state[v] = 1;
    for &w in &out[v] {
        if state[w] != 1 {
            forward[v].push(w);
            if state[w] == 0 {
                visit(w, out, state, forward);
            }
        }
    }
    state[v] = 2;
}

/// Layers: the longest path from a node with no way in, back edges (to a node still being visited) left out.
fn ranks(count: usize, edges: &[Edge]) -> Vec<usize> {
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); count];
    for e in edges {
        if e.from != e.to {
            out_edges[e.from].push(e.to);
        }
    }
    // 0 = new, 1 = on the path, 2 = done
    let mut state = vec![0u8; count];
    let mut forward: Vec<Vec<usize>> = vec![Vec::new(); count];
    for v in 0..count {
        if state[v] == 0 {
            visit(v, &out_edges, &mut state, &mut forward);
        }
    }
    let mut rank = vec![0usize; count];
    // relax along forward edges until nothing moves (the graph without back edges has no cycle)
    for _ in 0..count {
        let mut moved = false;
        for v in 0..count {
            for &w in &forward[v] {
                if rank[w] < rank[v] + 1 {
                    rank[w] = rank[v] + 1;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    rank
}

struct Placed {
    /// Centre, on the layer axis and across it.
    main: f64,
    cross: f64,
    /// Size on each axis.
    size_main: f64,
    size_cross: f64,
}

#[allow(clippy::too_many_lines)]
fn draw_flowchart(nodes: &[Node], edges: &[Edge], dir: Dir) -> String {
    let horizontal = matches!(dir, Dir::Right | Dir::Left);
    let rank = ranks(nodes.len(), edges);
    let layers = rank.iter().copied().max().unwrap_or(0) + 1;
    let mut layer_nodes: Vec<Vec<usize>> = vec![Vec::new(); layers];
    for (i, r) in rank.iter().enumerate() {
        layer_nodes[*r].push(i);
    }
    // order within layers: sweeps by the mean place of the neighbours
    let mut position = vec![0.0f64; nodes.len()];
    for layer in &layer_nodes {
        for (i, &n) in layer.iter().enumerate() {
            position[n] = i as f64;
        }
    }
    for sweep in 0..4 {
        let down = sweep % 2 == 0;
        let order: Vec<usize> = if down {
            (1..layers).collect()
        } else {
            (0..layers.saturating_sub(1)).rev().collect()
        };
        for l in order {
            let mut keyed: Vec<(f64, usize)> = layer_nodes[l]
                .iter()
                .map(|&n| {
                    let neighbours: Vec<f64> = edges
                        .iter()
                        .filter_map(|e| {
                            if down && e.to == n && rank[e.from] < l {
                                Some(position[e.from])
                            } else if !down && e.from == n && rank[e.to] > l {
                                Some(position[e.to])
                            } else {
                                None
                            }
                        })
                        .collect();
                    let key = if neighbours.is_empty() {
                        position[n]
                    } else {
                        neighbours.iter().sum::<f64>() / neighbours.len() as f64
                    };
                    (key, n)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            layer_nodes[l] = keyed.into_iter().map(|(_, n)| n).collect();
            for (i, &n) in layer_nodes[l].iter().enumerate() {
                position[n] = i as f64;
            }
        }
    }
    // sizes
    let mut placed: Vec<Placed> = nodes
        .iter()
        .map(|n| {
            let (tw, th) = text_size(&n.text);
            let (mut w, mut h) = ((tw + 28.0).max(64.0), (th + 18.0).max(40.0));
            match n.shape {
                Shape::Diamond => {
                    w = w * 1.5 + 10.0;
                    h = h * 1.7 + 6.0;
                }
                Shape::Circle => {
                    w = w.max(h) + 10.0;
                    h = w.min(h + 30.0).max(h + 10.0);
                }
                Shape::Stadium => w += 12.0,
                _ => {}
            }
            let (size_main, size_cross) = if horizontal { (w, h) } else { (h, w) };
            Placed {
                main: 0.0,
                cross: 0.0,
                size_main,
                size_cross,
            }
        })
        .collect();
    let (gap_main, gap_cross) = (if horizontal { 90.0 } else { 56.0 }, 36.0);
    let mut main_at = 0.0;
    let mut layer_extent = Vec::new();
    for layer in &layer_nodes {
        let thickness = layer
            .iter()
            .map(|&n| placed[n].size_main)
            .fold(0.0, f64::max);
        let extent: f64 = layer.iter().map(|&n| placed[n].size_cross).sum::<f64>()
            + gap_cross * layer.len().saturating_sub(1) as f64;
        layer_extent.push(extent);
        for &n in layer {
            placed[n].main = main_at + thickness / 2.0;
        }
        main_at += thickness + gap_main;
    }
    let total_main = main_at - gap_main;
    let total_cross = layer_extent.iter().copied().fold(0.0, f64::max);
    for (l, layer) in layer_nodes.iter().enumerate() {
        let mut at = (total_cross - layer_extent[l]) / 2.0;
        for &n in layer {
            placed[n].cross = at + placed[n].size_cross / 2.0;
            at += placed[n].size_cross + gap_cross;
        }
    }
    let margin = 24.0;
    let (width, height) = if horizontal {
        (total_main + margin * 2.0, total_cross + margin * 2.0)
    } else {
        (total_cross + margin * 2.0, total_main + margin * 2.0)
    };
    // axis -> page, with the reversed directions flipped
    let to_page = |main: f64, cross: f64| -> (f64, f64) {
        let main = if matches!(dir, Dir::Up | Dir::Left) {
            total_main - main
        } else {
            main
        };
        if horizontal {
            (margin + main, margin + cross)
        } else {
            (margin + cross, margin + main)
        }
    };
    let mut out = svg_open(width.max(120.0), height.max(80.0));
    // edges first, under the nodes
    for e in edges {
        let (a, b) = (&placed[e.from], &placed[e.to]);
        let forward = rank[e.to] > rank[e.from];
        let (pa, pb, c1, c2);
        if e.from == e.to {
            let (x, y) = to_page(a.main, a.cross);
            let (w, h) = if horizontal {
                (a.size_main, a.size_cross)
            } else {
                (a.size_cross, a.size_main)
            };
            pa = (x + w / 2.0, y - h / 4.0);
            pb = (x + w / 2.0, y + h / 4.0);
            c1 = (x + w / 2.0 + 40.0, y - h / 2.0 - 10.0);
            c2 = (x + w / 2.0 + 40.0, y + h / 2.0 + 10.0);
        } else if forward {
            pa = to_page(a.main + a.size_main / 2.0, a.cross);
            pb = to_page(b.main - b.size_main / 2.0, b.cross);
            let mid = (a.main + a.size_main / 2.0 + b.main - b.size_main / 2.0) / 2.0;
            c1 = to_page(mid, a.cross);
            c2 = to_page(mid, b.cross);
        } else {
            // against the flow, round the side
            let side = total_cross.max(a.cross.max(b.cross) + 60.0) + 30.0;
            pa = to_page(a.main, a.cross + a.size_cross / 2.0);
            pb = to_page(b.main, b.cross + b.size_cross / 2.0);
            c1 = to_page(a.main, side);
            c2 = to_page(b.main, side);
        }
        let mut style = format!(
            "stroke=\"{LINE}\" stroke-width=\"{}\" fill=\"none\"",
            if e.thick { 3.0 } else { 1.6 }
        );
        if e.dashed {
            style.push_str(" stroke-dasharray=\"6 4\"");
        }
        if e.arrow {
            style.push_str(" marker-end=\"url(#arrow)\"");
        }
        let _ = write!(
            out,
            "<path d=\"M{:.1} {:.1}C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}\" {style}/>",
            pa.0, pa.1, c1.0, c1.1, c2.0, c2.1, pb.0, pb.1
        );
        if !e.label.is_empty() {
            let (mx, my) = (
                (pa.0 + 3.0 * c1.0 + 3.0 * c2.0 + pb.0) / 8.0,
                (pa.1 + 3.0 * c1.1 + 3.0 * c2.1 + pb.1) / 8.0,
            );
            let (tw, th) = text_size(&e.label);
            let _ = write!(
                out,
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"4\" fill=\"#ffffff\" fill-opacity=\"0.92\"/>",
                mx - tw / 2.0 - 4.0,
                my - th / 2.0 - 2.0,
                tw + 8.0,
                th + 4.0
            );
            text_at(&mut out, &e.label, mx, my, "");
        }
    }
    for (n, p) in nodes.iter().zip(&placed) {
        let (x, y) = to_page(p.main, p.cross);
        let (w, h) = if horizontal {
            (p.size_main, p.size_cross)
        } else {
            (p.size_cross, p.size_main)
        };
        let paint = format!("fill=\"{FILL}\" stroke=\"{STROKE}\" stroke-width=\"1.6\"");
        match n.shape {
            Shape::Rect => {
                let _ = write!(
                    out,
                    "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"4\" {paint}/>",
                    x - w / 2.0,
                    y - h / 2.0
                );
            }
            Shape::Round => {
                let _ = write!(
                    out,
                    "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"12\" {paint}/>",
                    x - w / 2.0,
                    y - h / 2.0
                );
            }
            Shape::Stadium => {
                let _ = write!(
                    out,
                    "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"{:.1}\" {paint}/>",
                    x - w / 2.0,
                    y - h / 2.0,
                    h / 2.0
                );
            }
            Shape::Circle => {
                let _ = write!(
                    out,
                    "<ellipse cx=\"{x:.1}\" cy=\"{y:.1}\" rx=\"{:.1}\" ry=\"{:.1}\" {paint}/>",
                    w / 2.0,
                    h / 2.0
                );
            }
            Shape::Diamond => {
                let _ = write!(
                    out,
                    "<polygon points=\"{x:.1},{:.1} {:.1},{y:.1} {x:.1},{:.1} {:.1},{y:.1}\" {paint}/>",
                    y - h / 2.0,
                    x + w / 2.0,
                    y + h / 2.0,
                    x - w / 2.0
                );
            }
        }
        text_at(&mut out, &n.text, x, y, "");
    }
    out.push_str("</svg>");
    out
}

// ---------------------------------------------------------------- sequence diagram

struct Message {
    from: usize,
    to: usize,
    text: String,
    dashed: bool,
    head: Head,
}

#[derive(Clone, Copy)]
enum Head {
    Filled,
    Open,
    Cross,
    None,
}

enum Row {
    Message(Message),
    /// Spans participants `from..=to`.
    Note {
        from: usize,
        to: usize,
        text: String,
    },
}

fn participant(names: &mut Vec<(String, String)>, id: &str, title: Option<&str>) -> usize {
    if let Some(i) = names.iter().position(|(n, _)| n == id) {
        if let Some(t) = title {
            names[i].1 = t.to_string();
        }
        return i;
    }
    names.push((id.to_string(), title.unwrap_or(id).to_string()));
    names.len() - 1
}

/// The arrow of a message line, longest first: (text, dashed, head).
const ARROWS: [(&str, bool, Head); 8] = [
    ("-->>", true, Head::Filled),
    ("->>", false, Head::Filled),
    ("--)", true, Head::Open),
    ("-)", false, Head::Open),
    ("--x", true, Head::Cross),
    ("-x", false, Head::Cross),
    ("-->", true, Head::None),
    ("->", false, Head::None),
];

fn sequence(lines: &[&str]) -> Result<String, String> {
    let mut names: Vec<(String, String)> = Vec::new();
    let mut rows: Vec<Row> = Vec::new();
    for line in lines {
        let lower = line.to_lowercase();
        if let Some(rest) = lower
            .strip_prefix("participant ")
            .or_else(|| lower.strip_prefix("actor "))
        {
            let original = &line[line.len() - rest.len()..];
            match original.split_once(" as ") {
                Some((id, title)) => participant(&mut names, id.trim(), Some(&clean_label(title))),
                None => participant(&mut names, original.trim(), None),
            };
            continue;
        }
        if lower.starts_with("note ") {
            let body = &line[5..];
            let Some((head, text)) = body.split_once(':') else {
                continue;
            };
            let head_l = head.to_lowercase();
            let (kind, who) = if let Some(w) = head_l.strip_prefix("over ") {
                ("over", &head[head.len() - w.len()..])
            } else if let Some(w) = head_l.strip_prefix("left of ") {
                ("left", &head[head.len() - w.len()..])
            } else if let Some(w) = head_l.strip_prefix("right of ") {
                ("right", &head[head.len() - w.len()..])
            } else {
                continue;
            };
            let ids: Vec<usize> = who
                .split(',')
                .map(|id| participant(&mut names, id.trim(), None))
                .collect();
            let (a, b) = (
                *ids.iter().min().unwrap_or(&0),
                *ids.iter().max().unwrap_or(&0),
            );
            let _ = kind;
            rows.push(Row::Note {
                from: a,
                to: b,
                text: clean_label(text),
            });
            continue;
        }
        if [
            "activate",
            "deactivate",
            "autonumber",
            "loop",
            "alt",
            "else",
            "opt",
            "par",
            "and",
            "end",
            "rect",
            "break",
            "critical",
            "title",
        ]
        .iter()
        .any(|k| lower == *k || lower.starts_with(&format!("{k} ")))
        {
            continue;
        }
        let (route, text) = line.split_once(':').map_or((*line, ""), |(a, b)| (a, b));
        let found = ARROWS.iter().find_map(|(arrow, dashed, head)| {
            route.find(arrow).map(|at| (at, *arrow, *dashed, *head))
        });
        // the earliest arrow wins, and among those starting there the longest
        let found = ARROWS
            .iter()
            .filter_map(|(arrow, dashed, head)| {
                route.find(arrow).map(|at| (at, *arrow, *dashed, *head))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(b.1.len().cmp(&a.1.len())))
            .or(found);
        let Some((at, arrow, dashed, head)) = found else {
            continue;
        };
        let from = route[..at].trim().trim_end_matches(['+', '-']).trim();
        let to = route[at + arrow.len()..]
            .trim()
            .trim_start_matches(['+', '-'])
            .trim();
        if from.is_empty() || to.is_empty() {
            continue;
        }
        let from = participant(&mut names, from, None);
        let to = participant(&mut names, to, None);
        rows.push(Row::Message(Message {
            from,
            to,
            text: clean_label(text),
            dashed,
            head,
        }));
        if rows.len() > MAX_ITEMS * 2 || names.len() > 20 {
            return Err("The diagram is too large to draw here.".to_string());
        }
    }
    if names.is_empty() || rows.is_empty() {
        return Err("The diagram has nothing to draw.".to_string());
    }
    Ok(draw_sequence(&names, &rows))
}

fn draw_sequence(names: &[(String, String)], rows: &[Row]) -> String {
    let box_w: Vec<f64> = names
        .iter()
        .map(|(_, t)| (text_size(t).0 + 28.0).max(96.0))
        .collect();
    // columns wide enough for the longest label between neighbours
    let mut gap = vec![0.0f64; names.len()];
    for row in rows {
        if let Row::Message(m) = row {
            let (a, b) = (m.from.min(m.to), m.from.max(m.to));
            let need = text_size(&m.text).0 + 40.0;
            if a != b {
                let share = need / (b - a) as f64;
                for g in gap.iter_mut().take(b).skip(a) {
                    *g = g.max(share);
                }
            }
        }
    }
    let mut centre = Vec::new();
    let mut x = 24.0 + box_w[0] / 2.0;
    for i in 0..names.len() {
        centre.push(x);
        if i + 1 < names.len() {
            x += (box_w[i] / 2.0 + box_w[i + 1] / 2.0 + 24.0)
                .max(gap[i])
                .max(150.0);
        }
    }
    let width = centre[names.len() - 1] + box_w[names.len() - 1] / 2.0 + 24.0 + 40.0;
    let top = 24.0;
    let box_h = 38.0;
    let mut y = top + box_h + 34.0;
    let mut body = String::new();
    for row in rows {
        match row {
            Row::Message(m) => {
                let (x1, x2) = (centre[m.from], centre[m.to]);
                let mut style = format!("stroke=\"{LINE}\" stroke-width=\"1.6\" fill=\"none\"");
                if m.dashed {
                    style.push_str(" stroke-dasharray=\"6 4\"");
                }
                match m.head {
                    Head::Filled => style.push_str(" marker-end=\"url(#arrow)\""),
                    Head::Open => style.push_str(" marker-end=\"url(#open)\""),
                    _ => {}
                }
                if m.from == m.to {
                    let _ = write!(body, "<path d=\"M{x1:.1} {y:.1}h38v22h-38\" {style}/>");
                    if !m.text.is_empty() {
                        text_at(
                            &mut body,
                            &m.text,
                            x1 + 20.0 + text_size(&m.text).0 / 2.0,
                            y - 12.0,
                            "",
                        );
                    }
                    y += 54.0;
                } else {
                    let _ = write!(
                        body,
                        "<line x1=\"{x1:.1}\" y1=\"{y:.1}\" x2=\"{x2:.1}\" y2=\"{y:.1}\" {style}/>"
                    );
                    if matches!(m.head, Head::Cross) {
                        let dir = if x2 > x1 { -1.0 } else { 1.0 };
                        let cx = x2 + 8.0 * dir;
                        let _ = write!(
                            body,
                            "<path d=\"M{:.1} {:.1}l10 10m0 -10l-10 10\" stroke=\"{LINE}\" stroke-width=\"1.6\"/>",
                            cx - 5.0,
                            y - 5.0
                        );
                    }
                    if !m.text.is_empty() {
                        text_at(&mut body, &m.text, (x1 + x2) / 2.0, y - 13.0, "");
                    }
                    y += 44.0;
                }
            }
            Row::Note { from, to, text } => {
                let (tw, th) = text_size(text);
                let span = (centre[*to] - centre[*from]) + box_w[*from].min(box_w[*to]);
                let w = (tw + 24.0).max(span.min(tw + 60.0)).max(90.0);
                let cx = (centre[*from] + centre[*to]) / 2.0;
                let _ = write!(
                    body,
                    "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{w:.1}\" height=\"{:.1}\" fill=\"#fef9c3\" stroke=\"#ca8a04\"/>",
                    cx - w / 2.0,
                    y - 12.0,
                    th + 16.0
                );
                text_at(&mut body, text, cx, y - 12.0 + (th + 16.0) / 2.0, "");
                y += th + 34.0;
            }
        }
    }
    let bottom = y + 6.0;
    let height = bottom + box_h + 24.0;
    let mut out = svg_open(width, height);
    for (i, (_, title)) in names.iter().enumerate() {
        let _ = write!(
            out,
            "<line x1=\"{c:.1}\" y1=\"{:.1}\" x2=\"{c:.1}\" y2=\"{bottom:.1}\" stroke=\"#94a3b8\" stroke-dasharray=\"4 4\"/>",
            top + box_h,
            c = centre[i]
        );
        for at in [top, bottom] {
            let _ = write!(
                out,
                "<rect x=\"{:.1}\" y=\"{at:.1}\" width=\"{:.1}\" height=\"{box_h}\" rx=\"4\" fill=\"{FILL}\" stroke=\"{STROKE}\" stroke-width=\"1.6\"/>",
                centre[i] - box_w[i] / 2.0,
                box_w[i]
            );
            text_at(&mut out, title, centre[i], at + box_h / 2.0, "");
        }
    }
    out.push_str(&body);
    out.push_str("</svg>");
    out
}

// ---------------------------------------------------------------- pie chart

const SLICES: [&str; 8] = [
    "#6366f1", "#14b8a6", "#f59e0b", "#ef4444", "#8b5cf6", "#22c55e", "#0ea5e9", "#ec4899",
];

fn pie(header: &str, lines: &[&str]) -> Result<String, String> {
    let mut title = String::new();
    let header_l = header.to_lowercase();
    if let Some(at) = header_l.find("title ") {
        title = clean_label(&header[at + 6..]);
    }
    let mut slices: Vec<(String, f64)> = Vec::new();
    for line in lines {
        if let Some(t) = line.strip_prefix("title ") {
            title = clean_label(t);
            continue;
        }
        let Some((label, value)) = line.rsplit_once(':') else {
            continue;
        };
        let Ok(value) = value.trim().parse::<f64>() else {
            continue;
        };
        if value > 0.0 && value.is_finite() {
            slices.push((clean_label(label), value));
        }
    }
    slices.truncate(MAX_ITEMS);
    let total: f64 = slices.iter().map(|(_, v)| v).sum();
    if slices.is_empty() || total <= 0.0 {
        return Err("The pie chart has no slices to draw.".to_string());
    }
    let radius = 110.0;
    let legend_w = slices
        .iter()
        .map(|(l, v)| text_width(&format!("{l} ({:.0}%)", v / total * 100.0)))
        .fold(0.0, f64::max)
        + 40.0;
    let title_h = if title.is_empty() { 0.0 } else { 40.0 };
    let width = 40.0 + radius * 2.0 + 30.0 + legend_w + 20.0;
    let height = (title_h + radius * 2.0 + 48.0).max(title_h + slices.len() as f64 * 24.0 + 48.0);
    let (cx, cy) = (40.0 + radius, title_h + 24.0 + radius);
    let mut out = svg_open(width, height);
    if !title.is_empty() {
        text_at(&mut out, &title, width / 2.0, 26.0, "font-weight=\"600\"");
    }
    let mut angle = -std::f64::consts::FRAC_PI_2;
    for (i, (_, value)) in slices.iter().enumerate() {
        let sweep = value / total * std::f64::consts::TAU;
        let colour = SLICES[i % SLICES.len()];
        if slices.len() == 1 {
            let _ = write!(
                out,
                "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{radius}\" fill=\"{colour}\"/>"
            );
        } else {
            let (x1, y1) = (cx + radius * angle.cos(), cy + radius * angle.sin());
            let end = angle + sweep;
            let (x2, y2) = (cx + radius * end.cos(), cy + radius * end.sin());
            let large = i32::from(sweep > std::f64::consts::PI);
            let _ = write!(
                out,
                "<path d=\"M{cx:.1} {cy:.1}L{x1:.1} {y1:.1}A{radius} {radius} 0 {large} 1 {x2:.1} {y2:.1}z\" fill=\"{colour}\" stroke=\"#ffffff\" stroke-width=\"2\"/>"
            );
        }
        angle += sweep;
    }
    let lx = 40.0 + radius * 2.0 + 30.0;
    for (i, (label, value)) in slices.iter().enumerate() {
        let y = title_h + 40.0 + i as f64 * 24.0;
        let _ = write!(
            out,
            "<rect x=\"{lx:.1}\" y=\"{:.1}\" width=\"14\" height=\"14\" rx=\"3\" fill=\"{}\"/>",
            y - 7.0,
            SLICES[i % SLICES.len()]
        );
        let _ = write!(
            out,
            "<text x=\"{:.1}\" y=\"{y:.1}\" dominant-baseline=\"central\" fill=\"{INK}\" {FONT}>{}</text>",
            lx + 22.0,
            escape(&format!("{label} ({:.0}%)", value / total * 100.0))
        );
    }
    out.push_str("</svg>");
    Ok(out)
}
