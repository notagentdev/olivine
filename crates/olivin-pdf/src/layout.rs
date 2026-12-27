//! Continuous PDF layout. Page indices are zero-based; document pixels grow right and down.

use olivin_core::{Rect, Vec2};

use crate::{Destination, PageInfo};

const GAP: f32 = 12.0;
const TILE: u32 = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spread {
    #[default]
    Single,
    OddLeft,
    EvenLeft,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Zoom {
    #[default]
    FitWidth,
    FitHeight,
    /// Pixels per point, clamped to 25%–500%.
    Scale(f32),
}

impl Zoom {
    /// Apply before laying out a destination. A PDF zoom of zero keeps the current zoom.
    pub fn for_destination(self, target: &Destination) -> Self {
        target.zoom.filter(|z| z.is_finite() && *z > 0.0).map_or(self, Self::Scale)
    }
}

/// Page-local pixel bounds on a stable grid, clipped only at the page edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub page: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
pub struct Layout {
    pages: Vec<Rect>,
    viewport: Vec2,
    pub size: Vec2,
    pub scale: f32,
}

fn dimension(points: f32) -> f32 {
    if points.is_finite() && points > 0.0 { points } else { 1.0 }
}

impl Layout {
    /// The sizes between which places and pictures can still be computed.
    pub const MIN_SCALE: f32 = 0.01;
    pub const MAX_SCALE: f32 = 64.0;

    /// Fit uses one scale for the document so scrolling never changes the zoom.
    pub fn new(pages: &[PageInfo], viewport: Vec2, spread: Spread, zoom: Zoom) -> Self {
        let cover = usize::from(spread == Spread::EvenLeft && !pages.is_empty());
        let (first, rest) = pages.split_at(cover);
        let columns = if spread == Spread::Single { 1 } else { 2 };
        let rows = first.chunks(1).chain(rest.chunks(columns)).map(|row| {
            let width = row.iter().map(|p| dimension(p.width)).sum::<f32>();
            let height = row.iter().map(|p| dimension(p.height)).fold(0.0, f32::max);
            let gap = if row.len() == 2 { GAP } else { 0.0 };
            (row, width, height, gap)
        });
        let scale = match zoom {
            Zoom::Scale(z) => {
                if z.is_nan() {
                    1.0
                } else {
                    z.clamp(Self::MIN_SCALE, Self::MAX_SCALE)
                }
            }
            Zoom::FitWidth | Zoom::FitHeight => rows
                .clone()
                .map(|(_, w, h, gap)| if zoom == Zoom::FitWidth { (viewport.x - gap) / w } else { viewport.y / h })
                .reduce(f32::min)
                .filter(|z| z.is_finite() && *z > 0.0)
                .unwrap_or(1.0),
        };
        let width = rows.clone().map(|(_, w, _, gap)| w * scale + gap).fold(viewport.x, f32::max);
        let mut bounds = Vec::with_capacity(pages.len());
        let mut y = 0.0;
        for (row, w, h, gap) in rows {
            let mut x = (width - (w * scale + gap)) * 0.5;
            for page in row {
                let size = Vec2::new(dimension(page.width), dimension(page.height)) * scale;
                bounds.push(Rect::from_origin_size(Vec2::new(x, y), size));
                x += size.x + GAP;
            }
            y += h * scale + GAP;
        }
        Self { pages: bounds, viewport, size: Vec2::new(width, (y - GAP).max(viewport.y)), scale }
    }

    pub fn zoom_in(&self) -> Zoom {
        let next = ((self.scale * 4.0).floor() + 1.0) / 4.0;
        Zoom::Scale(if self.scale < 0.25 { (self.scale * 2.0).min(0.25) } else { next.min(Self::MAX_SCALE) })
    }

    pub fn zoom_out(&self) -> Zoom {
        let next = ((self.scale * 4.0).ceil() - 1.0) / 4.0;
        Zoom::Scale(if self.scale <= 0.25 { (self.scale / 2.0).max(Self::MIN_SCALE) } else { next })
    }

    pub fn page(&self, index: usize) -> Option<Rect> {
        self.pages.get(index).copied()
    }

    pub fn clamp_scroll(&self, scroll: Vec2) -> Vec2 {
        let end = self.size - self.viewport;
        Vec2::new(scroll.x.max(0.0).min(end.x), scroll.y.max(0.0).min(end.y))
    }

    pub fn scroll_to_page(&self, index: usize) -> Option<Vec2> {
        Some(self.clamp_scroll(self.page(index)?.min))
    }

    /// The PDF origin is at the bottom left of the already rotated crop box.
    pub fn scroll_to_destination(&self, target: &Destination) -> Option<Vec2> {
        let page = self.page(target.page)?;
        let x = page.min.x + target.left.unwrap_or_default() * self.scale;
        let y = target.top.map_or(page.min.y, |top| page.max.y - top * self.scale);
        Some(self.clamp_scroll(Vec2::new(x.clamp(page.min.x, page.max.x), y.clamp(page.min.y, page.max.y))))
    }

    /// Only the last row starting above the viewport can still intersect it.
    fn intersections(&self, scroll: Vec2) -> impl Iterator<Item = (usize, Rect, Rect)> {
        let view = Rect::from_origin_size(scroll, self.viewport);
        let start = self.pages.partition_point(|p| p.min.y < scroll.y).saturating_sub(2);
        self.pages.iter().copied().enumerate().skip(start).take_while(move |(_, p)| p.min.y < view.max.y).filter_map(
            move |(i, p)| {
                let clip = Rect::new(
                    Vec2::new(p.min.x.max(view.min.x), p.min.y.max(view.min.y)),
                    Vec2::new(p.max.x.min(view.max.x), p.max.y.min(view.max.y)),
                );
                (clip.width() > 0.0 && clip.height() > 0.0).then_some((i, p, clip))
            },
        )
    }

    pub fn visible_pages(&self, scroll: Vec2) -> impl Iterator<Item = usize> {
        self.intersections(scroll).map(|(i, _, _)| i)
    }

    /// Largest visible area; ties go to the first page in reading order.
    pub fn page_at(&self, scroll: Vec2) -> Option<usize> {
        self.intersections(scroll)
            .map(|(i, _, clip)| (i, clip.width() * clip.height()))
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
            .map(|(i, _)| i)
    }

    pub fn visible_tiles(&self, scroll: Vec2) -> impl Iterator<Item = Tile> {
        self.intersections(scroll).flat_map(|(page, bounds, clip)| {
            let from = clip.min - bounds.min;
            let to = clip.max - bounds.min;
            let cells = |a: f32, b: f32| ((a as u32 / TILE * TILE)..b.ceil() as u32).step_by(TILE as usize);
            let xs = cells(from.x, to.x);
            cells(from.y, to.y).flat_map(move |y| {
                xs.clone().map(move |x| Tile {
                    page,
                    x,
                    y,
                    width: (bounds.width().ceil() as u32 - x).min(TILE),
                    height: (bounds.height().ceil() as u32 - y).min(TILE),
                })
            })
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position {
    pub page: usize,
    pub zoom: Zoom,
    pub scroll: Vec2,
}

#[derive(Debug, Default)]
pub struct History {
    back: Vec<Position>,
    forward: Vec<Position>,
}

impl History {
    /// Record the location being left, even for jumps within the same page.
    pub fn record(&mut self, current: Position) {
        self.back.push(current);
        self.forward.clear();
    }

    pub fn back(&mut self, current: Position) -> Option<Position> {
        let previous = self.back.pop()?;
        self.forward.push(current);
        Some(previous)
    }

    pub fn forward(&mut self, current: Position) -> Option<Position> {
        let next = self.forward.pop()?;
        self.back.push(current);
        Some(next)
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    fn page(width: f32, height: f32) -> PageInfo {
        PageInfo { width, height, ..PageInfo::default() }
    }

    #[test]
    fn spreads_center_rows_and_advance_by_the_tallest_page() {
        let pages = [page(100.0, 200.0), page(80.0, 100.0), page(120.0, 150.0)];
        let layout = |mode| Layout::new(&pages, Vec2::new(300.0, 100.0), mode, Zoom::Scale(1.0));
        let odd = layout(Spread::OddLeft);
        assert_eq!(odd.page(0).unwrap().min, Vec2::new(54.0, 0.0));
        assert_eq!(odd.page(1).unwrap().min, Vec2::new(166.0, 0.0));
        assert_eq!(odd.page(2).unwrap().min, Vec2::new(90.0, 212.0));
        let even = layout(Spread::EvenLeft);
        assert_eq!(even.page(0).unwrap().min, Vec2::new(100.0, 0.0));
        assert_eq!(even.page(1).unwrap().min, Vec2::new(44.0, 212.0));
        assert_eq!(even.page(2).unwrap().min, Vec2::new(136.0, 212.0));
        assert_eq!(layout(Spread::Single).size.y, 474.0);
    }

    #[test]
    fn fit_and_step_from_nonstandard_scale() {
        let pages = [page(100.0, 200.0), page(100.0, 100.0)];
        let layout = |zoom| Layout::new(&pages, Vec2::new(312.0, 220.0), Spread::OddLeft, zoom);
        assert_eq!(layout(Zoom::default()).scale, 1.5);
        assert_eq!(layout(Zoom::Scale(f32::NAN)).scale, 1.0);
        let fit = layout(Zoom::FitHeight);
        assert_eq!(fit.scale, 1.1);
        assert_eq!(fit.zoom_in(), Zoom::Scale(1.25));
        assert_eq!(fit.zoom_out(), Zoom::Scale(1.0));
        assert_eq!(layout(Zoom::Scale(9.0)).scale, 9.0);
        assert_eq!(layout(Zoom::Scale(9.0)).zoom_in(), Zoom::Scale(9.25));
        assert_eq!(layout(Zoom::Scale(0.1)).scale, 0.1);
        assert!(layout(Zoom::Scale(0.0)).scale > 0.0);
        // Below a quarter a step halves or doubles the size.
        assert_eq!(layout(Zoom::Scale(0.25)).zoom_out(), Zoom::Scale(0.125));
        assert_eq!(layout(Zoom::Scale(0.1)).zoom_in(), Zoom::Scale(0.2));
        assert_eq!(layout(Zoom::Scale(0.2)).zoom_in(), Zoom::Scale(0.25));
    }

    #[test]
    fn page_and_destination_jumps_respect_scale_origin_and_scroll_limits() {
        let pages = [page(200.0, 300.0), page(300.0, 200.0)];
        let mut target = Destination { page: 1, left: Some(50.0), top: Some(150.0), zoom: Some(2.0) };
        let zoom = Zoom::FitWidth.for_destination(&target);
        let layout = Layout::new(&pages, Vec2::new(100.0, 100.0), Spread::Single, zoom);
        assert_eq!(layout.scroll_to_page(1), Some(Vec2::new(0.0, 612.0)));
        assert_eq!(layout.scroll_to_destination(&target), Some(Vec2::new(100.0, 712.0)));
        target.top = Some(0.0);
        assert_eq!(layout.scroll_to_destination(&target), Some(Vec2::new(100.0, 912.0)));
        target.page = 2;
        assert_eq!(layout.scroll_to_destination(&target), None);
        assert_eq!(layout.page_at(Vec2::new(100.0, 570.0)), Some(1));
    }

    #[test]
    fn visible_tiles_exclude_touching_edges_and_clip_last_cells() {
        let pages = [page(600.0, 700.0), page(600.0, 700.0)];
        let layout = Layout::new(&pages, Vec2::new(512.0, 512.0), Spread::OddLeft, Zoom::Scale(1.0));
        assert_eq!(layout.visible_tiles(Vec2::ZERO).count(), 1);
        let scroll = Vec2::new(512.0, 512.0);
        assert_eq!(layout.visible_pages(scroll).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(layout.page_at(scroll), Some(1));
        assert_eq!(
            layout.visible_tiles(scroll).collect::<Vec<_>>(),
            [
                Tile { page: 0, x: 512, y: 512, width: 88, height: 188 },
                Tile { page: 1, x: 0, y: 512, width: 512, height: 188 },
            ]
        );
    }

    #[test]
    fn empty_document_and_zero_viewport_have_no_visible_pages() {
        let empty = Layout::new(&[], Vec2::ZERO, Spread::EvenLeft, Zoom::FitWidth);
        assert_eq!(empty.scroll_to_page(0), None);
        assert_eq!(empty.page_at(Vec2::ZERO), None);
        let layout = Layout::new(&[PageInfo::default()], Vec2::ZERO, Spread::Single, Zoom::FitHeight);
        assert_eq!(layout.visible_tiles(Vec2::ZERO).count(), 0);
        assert!(layout.scale.is_finite());
    }

    #[test]
    fn same_page_history_restores_zoom_and_scroll_and_branches() {
        let mut history = History::default();
        let a = Position::default();
        let b = Position { zoom: Zoom::Scale(2.0), scroll: Vec2::new(30.0, 50.0), ..a };
        history.record(a);
        assert_eq!(history.back(b), Some(a));
        assert_eq!(history.back(a), None);
        assert_eq!(history.forward(a), Some(b));
        assert_eq!(history.back(b), Some(a));
        history.record(a);
        assert_eq!(history.forward(b), None);
    }
}
