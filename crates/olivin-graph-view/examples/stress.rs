//! A graph view under load: `cargo run -p olivin-graph-view --example stress -- <nodes> [seconds]`.
//!
//! Opens a window with a generated graph, prints what it draws when
//! `OLIVIN_PERF` is set, and quits by itself. It does not take focus from the
//! user.

use std::time::Duration;

use gpui::{App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use olivin_core::{GraphData, GraphEdge, GraphNode, NodeKind};
use olivin_graph_view::GraphView;
use olivin_ui::init;

/// About four links per node; earlier nodes are picked more often, which gives
/// hubs like a real vault.
fn graph(node_count: u32) -> GraphData {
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
    let mut edges = Vec::with_capacity(node_count as usize * 4);
    for source in 1..node_count {
        let mut added: [Option<u32>; 4] = [None; 4];
        for slot in 0..added.len() {
            let target = (next() % source).min(next() % source);
            if added.iter().flatten().any(|&seen| seen == target) {
                continue;
            }
            if let Some(slot) = added.get_mut(slot) {
                *slot = Some(target);
            }
            edges.push(GraphEdge { source, target });
            for end in [source, target] {
                if let Some(node) = nodes.get_mut(end as usize) {
                    node.degree += 1;
                }
            }
        }
    }
    GraphData { nodes, edges }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let nodes: u32 = args.next().and_then(|arg| arg.parse().ok()).unwrap_or(2000);
    let seconds: u64 = args.next().and_then(|arg| arg.parse().ok()).unwrap_or(8);

    Application::new().run(move |cx: &mut App| {
        init(cx);
        let graph = graph(nodes);
        eprintln!("stress: {} nodes, {} edges, {seconds} s", graph.nodes.len(), graph.edges.len());

        // The example closes itself; the user keeps working in their own window.
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            let _ = cx.update(|app| app.quit());
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1200.), px(800.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivin stress".into()), ..Default::default() }),
            ..Default::default()
        };
        let view = cx.open_window(options, move |_, cx| {
            cx.new(|cx| {
                let mut view = GraphView::new(cx);
                view.set_graph(graph, cx);
                view
            })
        });
        if let Err(error) = view {
            eprintln!("stress: cannot open the window: {error}");
            cx.quit();
        }
    });
}
