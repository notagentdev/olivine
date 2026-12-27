//! Plain 2D math shared by the layout engine and the canvas-like views.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self::new(0.0, 0.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }
}

impl Add for Vec2 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, factor: f32) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }
}

impl Div<f32> for Vec2 {
    type Output = Self;
    fn div(self, divisor: f32) -> Self {
        Self::new(self.x / divisor, self.y / divisor)
    }
}

impl Neg for Vec2 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

/// Axis-aligned rectangle. `min` is the top-left corner (y grows downwards).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    pub const fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    pub fn from_origin_size(origin: Vec2, size: Vec2) -> Self {
        Self::new(origin, origin + size)
    }

    pub fn from_center_size(center: Vec2, size: Vec2) -> Self {
        Self::new(center - size * 0.5, center + size * 0.5)
    }

    /// The smallest rectangle containing all `points`; `None` without points.
    pub fn bounding(points: impl IntoIterator<Item = Vec2>) -> Option<Self> {
        let mut points = points.into_iter();
        let first = points.next()?;
        Some(points.fold(Self::new(first, first), |rect, p| {
            Self::new(
                Vec2::new(rect.min.x.min(p.x), rect.min.y.min(p.y)),
                Vec2::new(rect.max.x.max(p.x), rect.max.y.max(p.y)),
            )
        }))
    }

    pub fn width(self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn size(self) -> Vec2 {
        self.max - self.min
    }

    pub fn center(self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    pub fn contains(self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    pub fn intersects(self, other: Self) -> bool {
        self.min.x <= other.max.x && self.max.x >= other.min.x && self.min.y <= other.max.y && self.max.y >= other.min.y
    }

    pub fn union(self, other: Self) -> Self {
        Self::new(
            Vec2::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            Vec2::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        )
    }

    /// Grown by `margin` on every side.
    pub fn expand(self, margin: f32) -> Self {
        let margin = Vec2::new(margin, margin);
        Self::new(self.min - margin, self.max + margin)
    }
}

/// The pan and zoom of an infinite 2D surface (graph view, whiteboard).
///
/// "World" is the surface's own coordinate system. "View" is in pixels
/// relative to the top-left corner of the element that shows it; `viewport`
/// is that element's size in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The world point shown at the centre of the viewport.
    pub center: Vec2,
    /// View pixels per world unit.
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { center: Vec2::ZERO, zoom: 1.0 }
    }
}

impl Camera {
    /// The zooms between which places and letters can still be computed and drawn.
    pub const MIN_ZOOM: f32 = 0.001;
    pub const MAX_ZOOM: f32 = 64.0;

    pub fn world_to_view(&self, world: Vec2, viewport: Vec2) -> Vec2 {
        (world - self.center) * self.zoom + viewport * 0.5
    }

    pub fn view_to_world(&self, view: Vec2, viewport: Vec2) -> Vec2 {
        (view - viewport * 0.5) / self.zoom + self.center
    }

    /// Moves the surface by `delta` view pixels, as when dragging it.
    pub fn pan_by_view(&mut self, delta: Vec2) {
        self.center -= delta / self.zoom;
    }

    /// Multiplies the zoom by `factor`, clamped to the zoom limits, keeping
    /// the world point under `anchor` (view pixels, e.g. the cursor) in place.
    pub fn zoom_about(&mut self, anchor: Vec2, viewport: Vec2, factor: f32) {
        let before = self.view_to_world(anchor, viewport);
        self.zoom = (self.zoom * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        let after = self.view_to_world(anchor, viewport);
        self.center += before - after;
    }

    /// The part of the world that is visible in the viewport.
    pub fn visible_world(&self, viewport: Vec2) -> Rect {
        Rect::from_center_size(self.center, viewport / self.zoom)
    }

    /// Centres `world` in the viewport, zoomed so it fits with `padding`
    /// view pixels to spare on every side.
    pub fn fit(&mut self, world: Rect, viewport: Vec2, padding: f32) {
        let available = Vec2::new((viewport.x - 2.0 * padding).max(1.0), (viewport.y - 2.0 * padding).max(1.0));
        let zoom = (available.x / world.width().max(1.0)).min(available.y / world.height().max(1.0));
        self.zoom = zoom.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        self.center = world.center();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn camera_round_trip() {
        let camera = Camera { center: Vec2::new(40.0, -10.0), zoom: 2.5 };
        let viewport = Vec2::new(800.0, 600.0);
        let world = Vec2::new(12.0, 34.0);
        assert!(close(camera.view_to_world(camera.world_to_view(world, viewport), viewport), world));
        assert!(close(camera.world_to_view(camera.center, viewport), viewport * 0.5));
    }

    #[test]
    fn zoom_keeps_anchor_in_place() {
        let mut camera = Camera::default();
        let viewport = Vec2::new(800.0, 600.0);
        let anchor = Vec2::new(100.0, 500.0);
        let world = camera.view_to_world(anchor, viewport);
        camera.zoom_about(anchor, viewport, 3.0);
        assert_eq!(camera.zoom, 3.0);
        assert!(close(camera.world_to_view(world, viewport), anchor));
        camera.zoom_about(anchor, viewport, 1000.0);
        assert_eq!(camera.zoom, Camera::MAX_ZOOM);
        assert!(close(camera.world_to_view(world, viewport), anchor));
    }

    #[test]
    fn the_zoom_goes_past_8_and_below_2_percent() {
        let viewport = Vec2::new(800.0, 600.0);
        let mut camera = Camera::default();
        camera.zoom_about(Vec2::ZERO, viewport, 32.0);
        assert_eq!(camera.zoom, 32.0);
        camera.zoom_about(Vec2::ZERO, viewport, 0.005 / 32.0);
        assert!((camera.zoom - 0.005).abs() < 1e-6);
        // A board of 100,000 units fits whole.
        camera.fit(Rect::new(Vec2::ZERO, Vec2::new(100_000.0, 100.0)), viewport, 0.0);
        assert!(camera.visible_world(viewport).width() >= 99_999.0);
    }

    #[test]
    fn pan_moves_content_with_the_pointer() {
        let mut camera = Camera { center: Vec2::ZERO, zoom: 2.0 };
        let viewport = Vec2::new(800.0, 600.0);
        let before = camera.world_to_view(Vec2::new(5.0, 5.0), viewport);
        camera.pan_by_view(Vec2::new(30.0, -20.0));
        let after = camera.world_to_view(Vec2::new(5.0, 5.0), viewport);
        assert!(close(after - before, Vec2::new(30.0, -20.0)));
    }

    #[test]
    fn fit_shows_the_whole_rect() {
        let mut camera = Camera::default();
        let viewport = Vec2::new(800.0, 600.0);
        let world = Rect::new(Vec2::new(-1000.0, -100.0), Vec2::new(1000.0, 100.0));
        camera.fit(world, viewport, 50.0);
        let visible = camera.visible_world(viewport);
        assert!(visible.contains(world.min) && visible.contains(world.max));
        assert!(close(camera.center, Vec2::ZERO));
    }

    #[test]
    fn rect_basics() {
        let a = Rect::from_origin_size(Vec2::ZERO, Vec2::new(10.0, 10.0));
        let b = Rect::from_center_size(Vec2::new(12.0, 5.0), Vec2::new(6.0, 2.0));
        assert_eq!(b.size(), Vec2::new(6.0, 2.0));
        assert!(a.intersects(b));
        assert!(!a.intersects(Rect::from_origin_size(Vec2::new(11.0, 11.0), Vec2::new(1.0, 1.0))));
        assert_eq!(a.union(b).max, Vec2::new(15.0, 10.0));
        assert_eq!(Rect::bounding([Vec2::new(1.0, 5.0), Vec2::new(-2.0, 3.0)]).unwrap().min, Vec2::new(-2.0, 3.0));
        assert!(Rect::bounding([]).is_none());
        assert!(a.expand(1.0).contains(Vec2::new(-1.0, 11.0)));
    }
}
