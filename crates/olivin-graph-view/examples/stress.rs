//! A graph view under load: `cargo run -p olivin-graph-view --example stress -- <nodes> [seconds] [groups] [pan] [--arrows]`.
//!
//! Opens a window with a generated graph, prints what it draws when
//! `OLIVIN_PERF` is set, and quits by itself. It does not take focus from the
//! user. With `groups` the nodes are spread over that many groups of different
//! colours; with `pan` it keeps the camera moving, so frames are drawn also
//! once the layout rests. `--size <width>x<height>` sets the window, `--size
//! max` the size of the display it opens on. `--arrows` shows link directions.

use std::time::{Duration, Instant};

use gpui::{
    App, Application, Bounds, Hsla, Pixels, Size, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};
use olivin_core::{Camera, GraphData, GraphEdge, GraphNode, NodeKind, Vec2};
use olivin_graph_view::{GraphDisplay, GraphView, NodeGroup};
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

/// `count` groups of spread hues with node `i` in group `i % count`.
fn spread_groups(nodes: u32, count: u32) -> Vec<NodeGroup> {
    let Some(count) = std::num::NonZeroU32::new(count) else {
        return Vec::new();
    };
    let mut groups: Vec<NodeGroup> = (0..count.get())
        .map(|index| NodeGroup {
            color: Hsla { h: index as f32 / count.get() as f32, s: 0.7, l: 0.6, a: 1.0 },
            ids: Vec::new(),
        })
        .collect();
    for index in 0..nodes {
        if let Some(group) = groups.get_mut(index as usize % count.get() as usize) {
            group.ids.push(format!("note-{index}.md"));
        }
    }
    groups
}

/// `1200x800`, or `None` for anything else.
fn parse_size(text: &str) -> Option<Size<Pixels>> {
    let (width, height) = text.split_once('x')?;
    Some(size(px(width.parse().ok()?), px(height.parse().ok()?)))
}

fn main() {
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    let arrows = argv.iter().any(|arg| arg == "--arrows");
    argv.retain(|arg| arg != "--arrows");
    let size_arg = argv.iter().position(|arg| arg == "--size").and_then(|at| {
        argv.remove(at);
        (at < argv.len()).then(|| argv.remove(at))
    });
    let mut args = argv.into_iter();
    let nodes: u32 = args.next().and_then(|arg| arg.parse().ok()).unwrap_or(2000);
    let seconds: u64 = args.next().and_then(|arg| arg.parse().ok()).unwrap_or(8);
    let group_count: u32 = args.next().and_then(|arg| arg.parse().ok()).unwrap_or(0);
    let pan = args.next().is_some_and(|arg| arg == "pan");

    Application::new().run(move |cx: &mut App| {
        init(cx);
        let window_size = match size_arg.as_deref() {
            Some("max") => cx.primary_display().map_or(size(px(1200.), px(800.)), |display| display.bounds().size),
            other => other.and_then(parse_size).unwrap_or(size(px(1200.), px(800.))),
        };
        eprintln!("stress: window {}x{}, {nodes} nodes", f32::from(window_size.width), f32::from(window_size.height));
        let graph = graph(nodes);
        eprintln!("stress: {} nodes, {} edges, {seconds} s", graph.nodes.len(), graph.edges.len());
        let groups = spread_groups(nodes, group_count);
        if group_count > 0 {
            eprintln!("stress: {} groups", groups.len());
        }

        // The example closes itself; the user keeps working in their own window.
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            let _ = cx.update(|app| app.quit());
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, window_size, cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivine stress".into()), ..Default::default() }),
            ..Default::default()
        };
        let view = cx.open_window(options, move |_, cx| {
            let view = cx.new(|cx| {
                let mut view = GraphView::new(cx);
                view.set_groups(groups, cx);
                view.set_display(GraphDisplay { arrows, ..GraphDisplay::default() }, cx);
                view.set_graph(graph, cx);
                view
            });
            if pan {
                let view = view.clone();
                cx.spawn(async move |cx| {
                    // The view glides to its fit when the graph arrives; wait until
                    // the camera has been still for half a second, then pan from there.
                    let mut last: Option<Camera> = None;
                    let mut still = 0;
                    let base = loop {
                        let now = view.update(cx, |view, _| view.camera()).ok();
                        still = if now.is_some() && now == last { still + 1 } else { 0 };
                        last = now;
                        if still >= 5
                            && let Some(camera) = now
                        {
                            break camera;
                        }
                        cx.background_executor().timer(Duration::from_millis(100)).await;
                    };
                    let start = Instant::now();
                    loop {
                        let t = start.elapsed().as_secs_f32();
                        let zoom = base.zoom * (0.86 + 0.14 * (t * 0.9).cos());
                        let center = Vec2::new(
                            base.center.x + (t * 0.7).sin() * 60.0 / base.zoom,
                            base.center.y + (t * 0.5).cos() * 40.0 / base.zoom,
                        );
                        let _ = view.update(cx, |view, cx| view.set_camera(Camera { center, zoom }, cx));
                        cx.background_executor().timer(Duration::from_millis(4)).await;
                    }
                })
                .detach();
            }
            view
        });
        if let Err(error) = view {
            eprintln!("stress: cannot open the window: {error}");
            cx.quit();
        }
    });
}
