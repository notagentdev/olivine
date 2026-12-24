//! How a card is painted: its shape, its colours and its text.

use super::*;

impl Board<'_> {
    pub(super) fn node(&mut self, node: &Node, selected: bool, window: &mut Window, cx: &mut App) {
        let area = self.area(node.rect());
        let background = fill(&self.palette, node);
        let outline = border(&self.palette, node, selected);
        let radius = RADIUS_M * self.camera.zoom;
        window.paint_quad(quad(area, radius, background, px(CARD_BORDER), outline, BorderStyle::default()));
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
                self.block(paragraph, top, window, cx);
            }
            NodeType::Link => {
                let (paragraph, top) = above(area, cards::host(body), small, faint, true, zoom);
                self.block(paragraph, top, window, cx);
            }
            NodeType::Group => {
                let (paragraph, top) = above(area, body, medium, muted, false, zoom);
                self.block(paragraph, top, window, cx);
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
                let note = self
                    .messages
                    .get(key.as_ref())
                    .map(String::as_str)
                    .unwrap_or_else(|| texts.get(key.as_ref()).map_or("", |text| card_body(text)));
                self.block(
                    Paragraph { text: note, font_size, wrap, color: muted, bold: false, inner },
                    top,
                    window,
                    cx,
                );
            }
            NodeType::Text | NodeType::Link => {
                self.block(Paragraph { text: body, font_size, wrap, color: text, bold: false, inner }, top, window, cx);
            }
            NodeType::Group => {}
        }
    }

    /// Shapes and paints one paragraph at `top`, and returns the height it
    /// took. What hangs below the card is clipped away.
    fn block(&mut self, paragraph: Paragraph<'_>, top: Pixels, window: &mut Window, cx: &mut App) -> Pixels {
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
        window.with_content_mask(Some(ContentMask { bounds: paragraph.inner }), |window| {
            let mut y = top;
            for line in &shaped.lines {
                // Failing to paint one line must not take the frame down.
                let _ = line.paint(point(paragraph.inner.origin.x, y), line_height, TextAlign::Left, None, window, cx);
                y += line_height;
            }
        });
        line_height * shaped.lines.len() as f32
    }
}
