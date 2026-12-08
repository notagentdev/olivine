//! What dragging a node does to its rectangle, in world units.

use olivin_core::Vec2;

/// The smallest a node can be made by dragging its handle, in world units.
pub const MIN_SIZE: i64 = 40;

/// Where a node that started at `start` goes when the pointer moves from
/// `grab` to `pointer`, both in world units.
pub fn moved(start: (i64, i64), grab: Vec2, pointer: Vec2) -> (i64, i64) {
    let delta = pointer - grab;
    (start.0 + whole(delta.x), start.1 + whole(delta.y))
}

/// The size a node takes when the pointer moves from `grab` to `pointer`, both
/// in world units, after starting at `start`.
pub fn resized(start: (i64, i64), grab: Vec2, pointer: Vec2) -> (i64, i64) {
    let delta = pointer - grab;
    ((start.0 + whole(delta.x)).max(MIN_SIZE), (start.1 + whole(delta.y)).max(MIN_SIZE))
}

/// World coordinates are stored as whole units; `as` saturates, so a wild
/// pointer cannot wrap them around.
fn whole(value: f32) -> i64 {
    value.round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_core::Camera;

    #[test]
    fn a_move_follows_the_pointer() {
        let grab = Vec2::new(100.0, 100.0);
        assert_eq!(moved((0, 0), grab, Vec2::new(130.0, 80.0)), (30, -20));
        assert_eq!(moved((400, -50), grab, grab), (400, -50));
        // Half units land on the nearer whole one.
        assert_eq!(moved((0, 0), grab, Vec2::new(100.6, 100.4)), (1, 0));
    }

    #[test]
    fn a_move_is_the_same_at_any_zoom() {
        let viewport = Vec2::new(800.0, 600.0);
        let mut camera = Camera::default();
        let start_view = Vec2::new(100.0, 100.0);
        let end_view = Vec2::new(200.0, 100.0);
        for zoom in [0.5, 1.0, 4.0] {
            camera.zoom = zoom;
            let grab = camera.view_to_world(start_view, viewport);
            let pointer = camera.view_to_world(end_view, viewport);
            // 100 view pixels: 200, 100 and 25 world units.
            let expected = (100.0 / zoom) as i64;
            assert_eq!(moved((0, 0), grab, pointer), (expected, 0), "at zoom {zoom}");
        }
    }

    #[test]
    fn a_resize_stops_at_the_minimum() {
        let viewport = Vec2::new(800.0, 600.0);
        let camera = Camera::default();
        let grab = camera.view_to_world(Vec2::new(250.0, 160.0), viewport);
        let bigger = camera.view_to_world(Vec2::new(300.0, 200.0), viewport);
        assert_eq!(resized((250, 60), grab, bigger), (300, 100));

        let smaller = camera.view_to_world(Vec2::new(-100.0, -400.0), viewport);
        assert_eq!(resized((250, 60), grab, smaller), (MIN_SIZE, MIN_SIZE));
    }

    #[test]
    fn a_resize_is_the_same_at_any_zoom() {
        let viewport = Vec2::new(800.0, 600.0);
        let mut camera = Camera::default();
        let grab_view = Vec2::new(400.0, 300.0);
        let pointer_view = Vec2::new(500.0, 350.0);
        for zoom in [0.5, 1.0, 2.0] {
            camera.zoom = zoom;
            let grab = camera.view_to_world(grab_view, viewport);
            let pointer = camera.view_to_world(pointer_view, viewport);
            let expected = ((100.0 / zoom) as i64 + 250, (50.0 / zoom) as i64 + 160);
            assert_eq!(resized((250, 160), grab, pointer), expected, "at zoom {zoom}");
        }
    }
}
