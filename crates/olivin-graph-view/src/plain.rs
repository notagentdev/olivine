//! The graph view's geometry and selection logic: plain functions over
//! `Vec2`, `Rect` and `Camera`, so they can be tested without gpui.

use olivin_core::{Camera, Rect, Vec2};

/// Node radius in world units: `RADIUS_BASE + RADIUS_SCALE * sqrt(degree)`.
pub const RADIUS_BASE: f32 = 3.0;
pub const RADIUS_SCALE: f32 = 1.6;
pub const MIN_RADIUS: f32 = 2.5;
pub const MAX_RADIUS: f32 = 18.0;
/// Extra view pixels around a node that still count as a hit.
pub const HIT_TOLERANCE: f32 = 6.0;
/// The visible world is grown by this many view pixels before culling.
pub const CULL_MARGIN: f32 = 64.0;
/// Most labels drawn in one frame.
pub const LABEL_CAP: usize = 220;
/// Labels start to appear at this zoom …
pub const LABEL_ZOOM_MIN: f32 = 0.9;
/// … and are fully faded in at this one.
pub const LABEL_ZOOM_FULL: f32 = 1.5;
pub const LABEL_ALPHA_MAX: f32 = 0.9;
/// How far the cursor may move between press and release and still count as a click.
pub const CLICK_SLOP: f32 = 4.0;
/// Fraction of the remaining distance to the fit that one follow frame covers.
pub const FIT_FOLLOW: f32 = 0.15;
/// The follow snaps to the fit once the camera is this close, in view pixels …
pub const FIT_SNAP_PIXELS: f32 = 0.5;
/// … and this close in zoom, relative to it.
pub const FIT_SNAP_ZOOM: f32 = 0.002;
/// How far from its anchor a node without a previous position starts.
pub const NEW_NODE_OFFSET: f32 = 14.0;
/// Most edges drawn in one frame while the picture moves: a graph with more
/// edges in view has the rest dropped, best first (see [`select_edges`]). A
/// view larger than [`BUDGET_REFERENCE`] gets less (see [`edge_budget`]).
pub const EDGE_BUDGET: usize = 20_000;
/// The largest view that is drawn with the whole [`EDGE_BUDGET`], measured on
/// a 120 Hz display: a view this size or smaller holds the refresh.
pub const BUDGET_REFERENCE: Vec2 = Vec2::new(1600.0, 1000.0);
/// Never fewer edges than this while the picture moves, however large the view.
pub const MIN_EDGE_BUDGET: usize = 2_000;
/// An edge shorter than this many view pixels covers no pixel and is skipped.
pub const MIN_EDGE_PIXELS: f32 = 0.5;
/// Spreads the start positions of new nodes around their anchor.
const GOLDEN_ANGLE: f32 = 2.399_963;

/// The edge budget for a view of `viewport` view pixels.
///
/// Rasterising an edge costs its length in pixels, so a larger view spends
/// more per edge: the budget is the full [`EDGE_BUDGET`] up to
/// [`BUDGET_REFERENCE`] and falls with the square root of the area past it,
/// which kept 120 frames per second at 2624 × 1696.
pub fn edge_budget(viewport: Vec2) -> usize {
    let area = viewport.x * viewport.y;
    let reference = BUDGET_REFERENCE.x * BUDGET_REFERENCE.y;
    // Not larger than the reference, or a size that is no number.
    if !area.is_finite() || area <= reference {
        return EDGE_BUDGET;
    }
    let scaled = EDGE_BUDGET as f32 * (reference / area).sqrt();
    (scaled as usize).clamp(MIN_EDGE_BUDGET, EDGE_BUDGET)
}

/// A node's drawn radius in world units; hubs stand out.
pub fn node_radius(degree: u32) -> f32 {
    (RADIUS_BASE + RADIUS_SCALE * (degree as f32).sqrt()).clamp(MIN_RADIUS, MAX_RADIUS)
}

/// The part of the world to draw, grown by `margin` view pixels.
pub fn visible_world(camera: Camera, viewport: Vec2, margin: f32) -> Rect {
    camera.visible_world(viewport).expand(margin / camera.zoom)
}

pub fn node_visible(position: Vec2, radius: f32, world: Rect) -> bool {
    world.expand(radius).contains(position)
}

/// Whether the segment `a`–`b` touches `world` (Liang–Barsky clipping).
pub fn edge_visible(a: Vec2, b: Vec2, world: Rect) -> bool {
    let delta = b - a;
    let (mut enter, mut leave) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-delta.x, a.x - world.min.x),
        (delta.x, world.max.x - a.x),
        (-delta.y, a.y - world.min.y),
        (delta.y, world.max.y - a.y),
    ] {
        if p == 0.0 {
            // Parallel to this side: everything is outside unless `a` is not.
            if q < 0.0 {
                return false;
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            enter = enter.max(r);
        } else {
            leave = leave.min(r);
        }
        if enter > leave {
            return false;
        }
    }
    true
}

/// The node under `view` (view pixels), nearest first, within its drawn radius
/// plus `tolerance` view pixels.
pub fn hit_test(
    positions: &[Vec2],
    radii: &[f32],
    camera: Camera,
    viewport: Vec2,
    view: Vec2,
    tolerance: f32,
) -> Option<u32> {
    let mut hit: Option<(u32, f32)> = None;
    for (index, &position) in positions.iter().enumerate() {
        let reach = radii.get(index).copied().unwrap_or(MIN_RADIUS).mul_add(camera.zoom, tolerance);
        let distance = (camera.world_to_view(position, viewport) - view).length_squared();
        if distance > reach * reach {
            continue;
        }
        if hit.is_none_or(|(_, best)| distance < best) {
            hit = Some((index as u32, distance));
        }
    }
    hit.map(|(index, _)| index)
}

/// Edge slots (indices into `edges`) best first: an edge whose two ends have
/// the highest degrees comes first, and edges of equal rank keep document
/// order, so the same graph always gives the same order.
pub fn edge_rank(edges: &[(u32, u32)], node_count: usize) -> Vec<u32> {
    let mut degrees = vec![0u32; node_count];
    for &(source, target) in edges {
        for end in [source, target] {
            if let Some(degree) = degrees.get_mut(end as usize) {
                *degree += 1;
            }
        }
    }
    let mut rank: Vec<u32> = (0..edges.len() as u32).collect();
    // Stable, so edges of equal rank keep document order.
    rank.sort_by_key(|&slot| {
        let weight = edges.get(slot as usize).map_or(0, |&(source, target)| {
            degrees.get(source as usize).copied().unwrap_or(0) + degrees.get(target as usize).copied().unwrap_or(0)
        });
        std::cmp::Reverse(weight)
    });
    rank
}

/// The edges to draw this frame, as slots into `edges` in slot order, or
/// `None` when every edge in view fits the budget and all of them are drawn.
///
/// `rank` is [`edge_rank`]: edges are taken best first, so the ones dropped
/// over the budget are the same for the same camera and the picture does not
/// flicker. A visible edge that touches a node `keep` accepts is drawn past
/// the budget too: that is the hovered node's neighbourhood and the marked
/// node.
pub fn select_edges(
    rank: &[u32],
    edges: &[(u32, u32)],
    positions: &[Vec2],
    world: Rect,
    budget: usize,
    keep: impl Fn(u32) -> bool,
) -> Option<Vec<u32>> {
    let mut chosen: Vec<u32> = Vec::with_capacity(budget.min(edges.len()));
    let mut dropped = false;
    for &slot in rank {
        let Some(&(source, target)) = edges.get(slot as usize) else {
            continue;
        };
        let (Some(&a), Some(&b)) = (positions.get(source as usize), positions.get(target as usize)) else {
            continue;
        };
        if !edge_visible(a, b, world) {
            continue;
        }
        if chosen.len() < budget || keep(source) || keep(target) {
            chosen.push(slot);
        } else {
            dropped = true;
        }
    }
    if !dropped {
        return None;
    }
    chosen.sort_unstable();
    Some(chosen)
}

/// Node indices by label priority: highest degree first, then document order.
pub fn label_order(degrees: &[u32]) -> Vec<u32> {
    let mut order: Vec<u32> = (0..degrees.len() as u32).collect();
    // Stable: nodes of equal degree keep document order.
    order.sort_by_key(|&index| std::cmp::Reverse(degrees.get(index as usize).copied().unwrap_or(0)));
    order
}

/// Up to `cap` nodes whose labels to draw: visible, best first, plus the
/// hovered node's label even past the cap.
pub fn select_labels(order: &[u32], positions: &[Vec2], visible: Rect, hovered: Option<u32>, cap: usize) -> Vec<u32> {
    let mut labels = Vec::with_capacity(cap.min(order.len()) + 1);
    for &index in order {
        if labels.len() >= cap {
            break;
        }
        if positions.get(index as usize).is_some_and(|&position| visible.contains(position)) {
            labels.push(index);
        }
    }
    if let Some(hovered) = hovered
        && !labels.contains(&hovered)
        && positions.get(hovered as usize).is_some_and(|&position| visible.contains(position))
    {
        labels.push(hovered);
    }
    labels
}

/// Label opacity at `zoom`: invisible below [`LABEL_ZOOM_MIN`], then fading in.
pub fn label_opacity(zoom: f32) -> f32 {
    ((zoom - LABEL_ZOOM_MIN) / (LABEL_ZOOM_FULL - LABEL_ZOOM_MIN)).clamp(0.0, 1.0) * LABEL_ALPHA_MAX
}

/// Whether a press at `down` and a release at `up` (both view pixels) is a
/// click rather than a drag.
pub fn is_click(down: Vec2, up: Vec2) -> bool {
    (up - down).length_squared() <= CLICK_SLOP * CLICK_SLOP
}

/// Moves `camera` a `fraction` of the way to the fit of `world` (see
/// [`Camera::fit`]), so a following camera glides instead of jumping. Zoom is
/// interpolated geometrically, which stays even far out; a camera that is
/// already close enough snaps onto the fit and stays there.
pub fn approach_fit(camera: &mut Camera, world: Rect, viewport: Vec2, padding: f32, fraction: f32) {
    let mut target = *camera;
    target.fit(world, viewport, padding);
    // Judged in view pixels: what matters is how far the graph is off screen.
    let shift = (target.center - camera.center).length() * camera.zoom;
    let ratio = target.zoom / camera.zoom;
    if shift <= FIT_SNAP_PIXELS && (ratio - 1.0).abs() <= FIT_SNAP_ZOOM {
        *camera = target;
        return;
    }
    let fraction = fraction.clamp(0.0, 1.0);
    camera.center = camera.center + (target.center - camera.center) * fraction;
    camera.zoom *= ratio.powf(fraction);
}

/// Gives every node without a position a start next to a neighbour that has
/// one, or at the centre of the placed nodes. Nodes that have a position keep
/// it exactly, so a graph change does not move what is already on screen.
pub fn seed_positions(positions: &mut [Option<Vec2>], edges: &[(u32, u32)]) {
    let count = positions.len();
    let placed: Vec<Vec2> = positions.iter().flatten().copied().collect();
    // Nothing to start from, or nothing new to place.
    if placed.is_empty() || placed.len() == count {
        return;
    }
    let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); count];
    for &(a, b) in edges {
        let (a, b) = (a as usize, b as usize);
        if a < count && b < count && a != b {
            for (from, to) in [(a, b), (b, a)] {
                if let Some(list) = neighbours.get_mut(from) {
                    list.push(to as u32);
                }
            }
        }
    }
    let mut sum = Vec2::ZERO;
    for position in &placed {
        sum += *position;
    }
    let center = sum / placed.len() as f32;
    // Collected first: a node that is new is not an anchor for another new
    // node, so the start only depends on the positions that were there before.
    let mut starts: Vec<(usize, Vec2)> = Vec::new();
    for index in 0..count {
        if matches!(positions.get(index), Some(Some(_))) {
            continue;
        }
        let list = neighbours.get(index).map_or(&[][..], Vec::as_slice);
        let anchor = list
            .iter()
            .filter_map(|&neighbour| positions.get(neighbour as usize).copied().flatten())
            .next()
            .unwrap_or(center);
        // The angle only depends on the node, so two new nodes never coincide.
        let angle = index as f32 * GOLDEN_ANGLE;
        starts.push((index, anchor + Vec2::new(angle.cos(), angle.sin()) * NEW_NODE_OFFSET));
    }
    for (index, start) in starts {
        if let Some(slot) = positions.get_mut(index) {
            *slot = Some(start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIT_PADDING;

    fn at(center: Vec2, zoom: f32) -> Camera {
        Camera { center, zoom }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn radius_grows_with_degree_and_stays_in_bounds() {
        assert!(close(node_radius(0), RADIUS_BASE));
        assert!(node_radius(50) > node_radius(5));
        let mut previous = 0.0;
        for degree in 0..=100_000 {
            let radius = node_radius(degree);
            assert!(radius >= previous);
            assert!((MIN_RADIUS..=MAX_RADIUS).contains(&radius), "degree {degree} gave {radius}");
            previous = radius;
        }
    }

    #[test]
    fn the_edge_budget_holds_the_reference_view_and_falls_with_a_larger_one() {
        assert_eq!(edge_budget(Vec2::new(1200.0, 800.0)), EDGE_BUDGET);
        assert_eq!(edge_budget(Vec2::new(320.0, 200.0)), EDGE_BUDGET);
        assert_eq!(edge_budget(Vec2::ZERO), EDGE_BUDGET, "an empty view does not divide by zero");
        assert_eq!(edge_budget(BUDGET_REFERENCE), EDGE_BUDGET);
        let big = edge_budget(Vec2::new(2624.0, 1696.0));
        assert!(big < EDGE_BUDGET && big > MIN_EDGE_BUDGET, "a big view is drawn with fewer edges: {big}");
        // Never rises as a view grows, and never reaches zero.
        for aspect in [1.0, 0.5, 2.0] {
            let mut previous = EDGE_BUDGET;
            for step in 0..400 {
                let scale = 1.0 + step as f32 * 0.05;
                let viewport = Vec2::new(1080.0 * scale, 660.0 * scale * aspect);
                let budget = edge_budget(viewport);
                assert!(budget <= previous, "{viewport:?} gave {budget} after {previous}");
                assert!(budget >= MIN_EDGE_BUDGET);
                previous = budget;
            }
        }
    }

    #[test]
    fn hit_test_prefers_the_nearest_node() {
        let camera = at(Vec2::ZERO, 1.0);
        let viewport = Vec2::new(100.0, 100.0);
        let positions = [Vec2::ZERO, Vec2::new(10.0, 0.0)];
        let radii = [3.0, 3.0];
        // World origin sits at view (50, 50), the second node at view (60, 50).
        assert_eq!(hit_test(&positions, &radii, camera, viewport, Vec2::new(50.0, 50.0), HIT_TOLERANCE), Some(0));
        assert_eq!(hit_test(&positions, &radii, camera, viewport, Vec2::new(57.0, 50.0), HIT_TOLERANCE), Some(1));
    }

    #[test]
    fn hit_test_uses_a_tolerance_in_view_pixels() {
        let camera = at(Vec2::ZERO, 1.0);
        let viewport = Vec2::new(100.0, 100.0);
        let positions = [Vec2::ZERO];
        let radii = [3.0];
        // Radius 3 plus tolerance 6 reaches 9 view pixels.
        assert_eq!(hit_test(&positions, &radii, camera, viewport, Vec2::new(58.0, 50.0), HIT_TOLERANCE), Some(0));
        assert_eq!(hit_test(&positions, &radii, camera, viewport, Vec2::new(60.0, 50.0), HIT_TOLERANCE), None);
    }

    #[test]
    fn hit_test_of_empty_space_is_none() {
        let camera = at(Vec2::new(1000.0, 1000.0), 2.0);
        let viewport = Vec2::new(80.0, 60.0);
        let positions = [Vec2::ZERO, Vec2::new(30.0, 30.0)];
        let radii = [2.5, 2.5];
        assert_eq!(hit_test(&positions, &radii, camera, viewport, Vec2::new(40.0, 30.0), HIT_TOLERANCE), None);
        assert_eq!(hit_test(&[], &[], camera, viewport, Vec2::ZERO, HIT_TOLERANCE), None);
    }

    #[test]
    fn visible_world_grows_by_the_margin() {
        let camera = at(Vec2::ZERO, 1.0);
        let viewport = Vec2::new(100.0, 100.0);
        assert_eq!(visible_world(camera, viewport, 0.0), Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(50.0, 50.0)));
        // The margin is in view pixels, so it is divided by the zoom.
        let world = visible_world(at(Vec2::ZERO, 2.0), viewport, 20.0);
        assert_eq!(world, Rect::new(Vec2::new(-35.0, -35.0), Vec2::new(35.0, 35.0)));
    }

    #[test]
    fn node_visibility_includes_the_radius() {
        let world = Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(50.0, 50.0));
        assert!(node_visible(Vec2::ZERO, 5.0, world));
        assert!(node_visible(Vec2::new(54.0, 0.0), 5.0, world));
        assert!(!node_visible(Vec2::new(60.0, 0.0), 5.0, world));
    }

    #[test]
    fn edge_visibility_follows_the_crossing() {
        let world = Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(50.0, 50.0));
        assert!(edge_visible(Vec2::new(-100.0, 0.0), Vec2::new(100.0, 0.0), world));
        assert!(edge_visible(Vec2::new(-100.0, -100.0), Vec2::new(100.0, 100.0), world));
        assert!(!edge_visible(Vec2::new(-100.0, 0.0), Vec2::new(-60.0, 0.0), world));
        assert!(!edge_visible(Vec2::new(-200.0, -20.0), Vec2::new(-200.0, 20.0), world));
        assert!(edge_visible(Vec2::ZERO, Vec2::new(10.0, 10.0), world));
    }

    #[test]
    fn labels_go_by_degree_then_document_order() {
        assert_eq!(label_order(&[1, 5, 3, 5]), vec![1, 3, 2, 0]);
        assert_eq!(label_order(&[]), Vec::<u32>::new());
    }

    #[test]
    fn edges_go_by_the_degree_of_their_ends() {
        // 0–1 (degrees 1 + 2), 1–2 (2 + 2), 2–3 (2 + 1).
        let edges = [(0, 1), (1, 2), (2, 3)];
        assert_eq!(edge_rank(&edges, 4), vec![1, 0, 2]);
        // Ties keep document order, so the same graph ranks the same way twice.
        let tied = [(0, 1), (2, 3)];
        assert_eq!(edge_rank(&tied, 4), vec![0, 1]);
        assert_eq!(edge_rank(&tied, 4), edge_rank(&tied, 4));
        assert_eq!(edge_rank(&[], 0), Vec::<u32>::new());
        // Edges to nodes that are not there keep the rank valid.
        assert_eq!(edge_rank(&[(0, 9)], 1), vec![0]);
    }

    #[test]
    fn a_small_frame_draws_every_edge_in_view() {
        let world = Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(50.0, 50.0));
        let edges = [(0, 1), (1, 2), (2, 3)];
        let positions = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(10.0, 20.0)];
        let rank = edge_rank(&edges, positions.len());
        assert_eq!(select_edges(&rank, &edges, &positions, world, 3, |_| false), None);
        assert_eq!(select_edges(&rank, &edges, &positions, world, 99, |_| false), None);
        // An edge out of view does not spend the budget.
        let apart = [(0, 1), (2, 3)];
        let far = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(5000.0, 5000.0), Vec2::new(5010.0, 5010.0)];
        let apart_rank = edge_rank(&apart, far.len());
        assert_eq!(select_edges(&apart_rank, &apart, &far, world, 1, |_| false), None);
    }

    #[test]
    fn a_big_frame_takes_the_budget_best_first_and_the_same_edges_next_time() {
        let world = Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(50.0, 50.0));
        // A hub at the origin with three leaves; 1–2 is the edge of two
        // middling nodes, so it ranks last.
        let edges = [(0, 1), (0, 2), (0, 3), (1, 2)];
        let positions = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0), Vec2::new(-10.0, 0.0)];
        let rank = edge_rank(&edges, positions.len());
        let chosen = select_edges(&rank, &edges, &positions, world, 3, |_| false);
        assert_eq!(chosen, Some(vec![0, 1, 2]));
        assert_eq!(select_edges(&rank, &edges, &positions, world, 3, |_| false), chosen);
    }

    #[test]
    fn the_hovered_neighbourhood_is_drawn_past_the_budget() {
        let world = Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(50.0, 50.0));
        let edges = [(0, 1), (0, 2), (0, 3), (1, 2)];
        let positions = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0), Vec2::new(-10.0, 0.0)];
        let rank = edge_rank(&edges, positions.len());
        // 1–2 is past the budget, but touches the kept node 2.
        let chosen = select_edges(&rank, &edges, &positions, world, 2, |node| node == 2);
        assert_eq!(chosen, Some(vec![0, 1, 3]));
    }

    #[test]
    fn label_selection_respects_the_cap_and_keeps_the_hovered_node() {
        let world = Rect::new(Vec2::new(-50.0, -50.0), Vec2::new(50.0, 50.0));
        let positions = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(500.0, 500.0)];
        let order = label_order(&[0, 0, 0, 9]);
        // The far node has the highest degree but is off screen.
        assert_eq!(select_labels(&order, &positions, world, None, 2), vec![0, 1]);
        assert_eq!(select_labels(&order, &positions, world, Some(2), 2), vec![0, 1, 2]);
        // Off-screen hovered node: no label.
        assert_eq!(select_labels(&order, &positions, world, Some(3), 4), vec![0, 1, 2]);
    }

    #[test]
    fn label_fade_is_continuous() {
        assert!(label_opacity(LABEL_ZOOM_MIN) <= 0.0);
        assert!(label_opacity(0.5) <= 0.0);
        let half = label_opacity((LABEL_ZOOM_MIN + LABEL_ZOOM_FULL) * 0.5);
        assert!(close(half, LABEL_ALPHA_MAX * 0.5));
        assert!(close(label_opacity(4.0), LABEL_ALPHA_MAX));
    }

    #[test]
    fn a_click_is_a_short_press() {
        assert!(is_click(Vec2::new(10.0, 10.0), Vec2::new(12.0, 11.0)));
        assert!(!is_click(Vec2::new(10.0, 10.0), Vec2::new(10.0, 20.0)));
    }

    fn fitted(world: Rect, viewport: Vec2) -> Camera {
        let mut camera = Camera::default();
        camera.fit(world, viewport, FIT_PADDING);
        camera
    }

    #[test]
    fn the_follow_glides_to_the_fit_without_overshooting() {
        let viewport = Vec2::new(800.0, 600.0);
        let world = Rect::new(Vec2::new(-2000.0, -800.0), Vec2::new(1500.0, 900.0));
        let target = fitted(world, viewport);
        let mut camera = Camera::default();
        let mut previous = camera;
        for _ in 0..200 {
            approach_fit(&mut camera, world, viewport, FIT_PADDING, FIT_FOLLOW);
            // Towards the fit and never past it.
            assert!(camera.zoom <= previous.zoom);
            assert!(camera.zoom >= target.zoom * (1.0 - FIT_SNAP_ZOOM));
            assert!((camera.center - target.center).length() <= (previous.center - target.center).length() + 1e-3);
            previous = camera;
        }
        assert_eq!(camera, target);
    }

    #[test]
    fn the_follow_leaves_a_fitted_camera_alone() {
        let viewport = Vec2::new(800.0, 600.0);
        let world = Rect::new(Vec2::new(-100.0, -100.0), Vec2::new(100.0, 200.0));
        for fraction in [0.05, FIT_FOLLOW, 1.0] {
            let mut camera = fitted(world, viewport);
            approach_fit(&mut camera, world, viewport, FIT_PADDING, fraction);
            assert_eq!(camera, fitted(world, viewport));
        }
    }

    #[test]
    fn a_new_node_starts_next_to_a_placed_neighbour() {
        let anchor = Vec2::new(100.0, -50.0);
        let mut positions = vec![Some(anchor), None];
        seed_positions(&mut positions, &[(0, 1)]);
        let start = positions[1].expect("the new node is placed");
        assert!(close((start - anchor).length(), NEW_NODE_OFFSET));
    }

    #[test]
    fn two_new_nodes_do_not_land_on_one_spot() {
        let mut positions = vec![Some(Vec2::ZERO), None, None, None];
        seed_positions(&mut positions, &[(0, 1), (0, 2), (1, 3)]);
        for (a, b) in [(1, 2), (1, 3), (2, 3)] {
            let (a, b) = (positions[a].unwrap(), positions[b].unwrap());
            assert!((a - b).length() > NEW_NODE_OFFSET, "{a:?} and {b:?} are too close");
        }
    }

    #[test]
    fn a_new_node_without_a_placed_neighbour_starts_at_the_centre() {
        let center = Vec2::new(50.0, 10.0);
        let mut positions = vec![Some(Vec2::ZERO), Some(Vec2::new(100.0, 20.0)), None, None];
        seed_positions(&mut positions, &[(2, 3)]);
        for index in [2, 3] {
            let start = positions[index].unwrap();
            assert!(close((start - center).length(), NEW_NODE_OFFSET));
        }
        assert_ne!(positions[2], positions[3]);
    }

    #[test]
    fn placed_positions_are_kept_untouched() {
        let placed = [Some(Vec2::new(-7.0, 3.0)), Some(Vec2::new(400.0, -900.0))];
        let mut positions = vec![placed[0], None, placed[1]];
        seed_positions(&mut positions, &[(0, 1), (0, 2), (2, 1)]);
        assert_eq!(positions[0], placed[0]);
        assert_eq!(positions[2], placed[1]);
        assert!(positions[1].is_some());
    }

    #[test]
    fn a_graph_without_positions_keeps_the_layout_start() {
        let mut positions = vec![None, None];
        seed_positions(&mut positions, &[(0, 1)]);
        assert_eq!(positions, vec![None, None]);
        // Nothing new: nothing changes either.
        let mut positions = vec![Some(Vec2::ZERO)];
        seed_positions(&mut positions, &[]);
        assert_eq!(positions, vec![Some(Vec2::ZERO)]);
    }
}
