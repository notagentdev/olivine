//! Placeholder content shown until a real vault is wired in.

use olivin_canvas::CanvasDoc;
use olivin_core::{GraphData, GraphEdge, GraphNode, NodeKind};

pub const NOTE: &str = "# Welcome to Olivin\n\nThis note is a placeholder.\n\nLinks look like [[Another note]].";

/// A connected pseudo-random graph: every node links to an earlier one, and
/// earlier nodes are picked more often, which gives hubs like a real vault.
pub fn graph(node_count: u32) -> GraphData {
    let mut state = 0x2545_f491u32;
    let mut next = move || {
        // xorshift32: deterministic, no dependency.
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let mut nodes: Vec<GraphNode> = (0..node_count)
        .map(|i| GraphNode { id: format!("note-{i}.md"), label: format!("Note {i}"), kind: NodeKind::Note, degree: 0 })
        .collect();
    let mut edges = Vec::new();
    for source in 1..node_count {
        let target = (next() % source).min(next() % source);
        edges.push(GraphEdge { source, target });
        nodes[source as usize].degree += 1;
        nodes[target as usize].degree += 1;
    }
    GraphData { nodes, edges }
}

pub fn canvas() -> CanvasDoc {
    let json = r#"{"nodes":[
        {"id":"g","x":-40,"y":-60,"width":640,"height":340,"type":"group","label":"Ideas"},
        {"id":"a","x":0,"y":0,"width":250,"height":60,"type":"text","text":"A card"},
        {"id":"b","x":320,"y":0,"width":250,"height":160,"type":"text","text":"Another card"},
        {"id":"c","x":0,"y":160,"width":250,"height":60,"type":"text","text":"A third card"}
    ],"edges":[{"id":"e","fromNode":"a","toNode":"b"}]}"#;
    CanvasDoc::from_json(json).unwrap_or_default()
}
