//! How a card is painted: its shape, its colours and its text.

use olivin_canvas::Shape;

use super::*;

/// Paints `shape` into `area`: the fill, then a border `width` wide inside it, as a card has it. `scale` is the
/// length of one board unit in view pixels. A card is one quad, so a board of thousands of cards stays fast.
pub(crate) fn paint_shape(
    window: &mut Window,
    shape: Shape,
    area: Bounds<Pixels>,
    scale: f32,
    fill: Hsla,
    border: Hsla,
    width: f32,
) {
    let (w, h) = (f32::from(area.size.width), f32::from(area.size.height));
    let radius = match shape {
        Shape::Card => RADIUS_M * scale,
        Shape::Pill => px(w.min(h) / 2.0),
        _ => {
            // A stroke stands on both sides of its line: half a border in, it stays inside as a quad's border does.
            let half = Vec2::new(width / 2.0, width / 2.0);
            let (min, max) = (to_vec2(area.origin) + half, to_vec2(area.bottom_right()) - half);
            if max.x <= min.x || max.y <= min.y {
                return;
            }
            let outline = shapes::outline(shape, Rect::new(min, max), scale);
            let edge: Vec<_> = outline.edge.iter().copied().map(to_point).collect();
            if fill.a > 0.0 {
                let mut path = PathBuilder::fill();
                path.add_polygon(&edge, true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, fill);
                }
            }
            let mut path = PathBuilder::stroke(px(width));
            path.add_polygon(&edge, true);
            for line in &outline.lines {
                let line: Vec<_> = line.iter().copied().map(to_point).collect();
                path.add_polygon(&line, false);
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, border);
            }
            return;
        }
    };
    window.paint_quad(quad(area, radius, fill, px(width), border, BorderStyle::default()));
}

impl Board<'_> {
    pub(super) fn node(&mut self, node: &Node, selected: bool, window: &mut Window, cx: &mut App) {
        let area = self.area(node.rect());
        let background = fill(&self.palette, node);
        let outline = border(&self.palette, node, selected);
        paint_shape(window, node.shape(), area, self.camera.zoom, background, outline, CARD_BORDER);
        self.card_text(node, window, cx);
    }

    fn card_text(&mut self, node: &Node, window: &mut Window, cx: &mut App) {
        let zoom = self.camera.zoom;
        let padding = CARD_PADDING * zoom;
        let area = self.area(node.rect());
        let width = f32::from(area.size.width) - 2.0 * padding;
        let height = f32::from(area.size.height) - 2.0 * padding;
        let small = px((f32::from(FONT_UI_SMALL) * zoom).max(MIN_FONT_SIZE));
        let medium = px((f32::from(FONT_UI_MEDIUM) * zoom).max(MIN_FONT_SIZE));
        let (text, muted, faint) = (self.palette.text, self.palette.text_muted, self.palette.text_faint);
        let body = body(node);
        // The name of a file card, the host of a web card and the label of a
        // group stand above the card, where even a card too small for a line
        // still has room.
        match node.kind {
            NodeType::File => {
                let name = cards::file_label(body, node.subpath.as_deref());
                let (paragraph, top) = above(area, &name, small, faint, true, zoom);
                self.block(paragraph, top, false, window, cx);
            }
            NodeType::Link => {
                let (paragraph, top) = above(area, cards::host(body), small, faint, true, zoom);
                self.block(paragraph, top, false, window, cx);
            }
            NodeType::Group => {
                let (paragraph, top) = above(area, body, medium, muted, false, zoom);
                self.block(paragraph, top, false, window, cx);
            }
            NodeType::Text => {}
        }
        if width < 1.0 || height < 1.0 {
            return;
        }
        let font_size = px((FONT_SIZE * zoom).max(MIN_FONT_SIZE));
        let wrap = Some(px(width));
        let inner = Bounds {
            origin: point(area.origin.x + px(padding), area.origin.y + px(padding)),
            size: size(px(width), px(height)),
        };
        let top = inner.origin.y;
        match node.kind {
            NodeType::File => {
                // The texts live as long as the board, so the note outlives the
                // mutable use of the shape cache below.
                let texts = self.texts;
                let key = cards::text_key(body, node.subpath.as_deref());
                if let Some(image) = self.images.get(key.as_ref()) {
                    let bounds = gpui::ObjectFit::Contain.get_bounds(inner, image.size(0));
                    let _ = window.paint_image(bounds, Default::default(), image.clone(), 0, false);
                    return;
                }
                let note =
                    self.messages.get(key.as_ref()).map(String::as_str).unwrap_or_else(|| {
                        texts.get(key.as_ref()).map_or("", |text| card_body(text, node.rect().size()))
                    });
                self.block(
                    Paragraph { text: note, font_size, wrap, color: muted, bold: false, inner },
                    top,
                    false,
                    window,
                    cx,
                );
            }
            NodeType::Text if node.centered() => {
                let inner = self.area(shapes::text_area(node.shape(), node.rect(), 1.0)).inset(px(padding));
                if inner.size.width < px(1.0) || inner.size.height < px(1.0) {
                    return;
                }
                let wrap = Some(inner.size.width);
                let paragraph = Paragraph { text: body, font_size, wrap, color: text, bold: false, inner };
                self.block(paragraph, inner.origin.y, true, window, cx);
            }
            NodeType::Text | NodeType::Link => {
                let paragraph = Paragraph { text: body, font_size, wrap, color: text, bold: false, inner };
                self.block(paragraph, top, false, window, cx);
            }
            NodeType::Group => {}
        }
    }

    /// Shapes and paints one paragraph at `top`, or `centered` in the middle of
    /// its area in both directions, and returns the height it took. What hangs
    /// below the card is clipped away.
    fn block(
        &mut self,
        paragraph: Paragraph<'_>,
        top: Pixels,
        centered: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Pixels {
        if paragraph.text.is_empty() {
            return px(0.0);
        }
        let line_height = paragraph.font_size * LINE_HEIGHT;
        let shaped = shape(
            self.text,
            paragraph.text,
            paragraph.font_size,
            paragraph.wrap,
            paragraph.color,
            paragraph.bold,
            window,
        );
        let Some(shaped) = shaped else {
            return px(0.0);
        };
        // A paragraph that wraps takes a line for every piece.
        let height = shaped.lines.iter().fold(px(0.0), |sum, line| sum + line.size(line_height).height);
        let inner = paragraph.inner;
        let (mut y, align, bounds) = if centered {
            // Text taller than its area starts at the top and is cut at the bottom, as in a card.
            let free = f32::from(inner.size.height - height).max(0.0);
            (top + px(free / 2.0), TextAlign::Center, Some(inner))
        } else {
            (top, TextAlign::Left, None)
        };
        window.with_content_mask(Some(ContentMask { bounds: inner }), |window| {
            for line in &shaped.lines {
                // Failing to paint one line must not take the frame down.
                let _ = line.paint(point(inner.origin.x, y), line_height, align, bounds, window, cx);
                y += line.size(line_height).height;
            }
        });
        height
    }
}
