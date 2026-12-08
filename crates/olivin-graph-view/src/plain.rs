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

#[cfg(test)]
mod tests {
    use super::*;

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
}
