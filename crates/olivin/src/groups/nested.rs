//! Layouts that split one row of a column horizontally. The group list stays in
//! reading order for tab lookup and as a fallback for older layout readers.

use super::splits::{Area, Flat, FlatNode, Geometry, Splits};
use super::*;
use std::collections::HashMap;

impl Groups {
    pub(super) fn start_nesting(&mut self, group: GroupId, direction: Direction) {
        if self.nested.is_some() || direction.vertical() {
            return;
        }
        let Some(column) = self.column_of(group) else { return };
        if self.column(column).len() < 2 {
            return;
        }
        let columns = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| splits::Column {
                share: column.share,
                groups: self.column(index).iter().map(|row| (row.id, row.height)).collect(),
            })
            .collect::<Vec<_>>();
        self.nested = Splits::from_columns(&columns, self.focused);
    }

    pub(super) fn order_nested(&mut self) {
        let Some(tree) = self.nested.as_ref() else { return };
        let ids = tree.ids();
        self.focused = tree.focused();
        let mut existing: HashMap<_, _> = self.ordered.drain(..).map(|group| (group.id, group)).collect();
        self.columns.clear();
        let share = 1. / ids.len().max(1) as f32;
        for id in ids {
            let Some(mut group) = existing.remove(&id) else { continue };
            group.column = self.columns.len();
            group.height = 1.;
            self.columns.push(Column::new(share));
            self.ordered.push(group);
        }
        if self.ordered.len() <= 1 {
            self.nested = None;
        }
        self.reveal = true;
    }

    pub(super) fn geometry(&self, width: f32, height: f32) -> Option<Geometry> {
        Some(self.nested.as_ref()?.geometry(Area::new(0., 0., width, height), SPLITTER_WIDTH, MIN_WIDTH, MIN_HEIGHT))
    }

    pub(super) fn reveal_nested(&self, geometry: &Geometry) {
        let Some((_, area)) = geometry.leaves.iter().find(|(id, _)| *id == self.focused) else { return };
        let (width, height) = self.viewport;
        let offset = |start: f32, span: f32, visible: f32, current: Pixels| {
            let end = (start + span - visible).clamp(0., start);
            px(-(-f32::from(current)).clamp(end, start))
        };
        self.scroll.set_offset(gpui::point(offset(area.x, area.width, width, self.scroll.offset().x), px(0.)));
        self.nested_scroll
            .set_offset(gpui::point(px(0.), offset(area.y, area.height, height, self.nested_scroll.offset().y)));
    }

    /// Save stable group positions, never the transient window ids.
    pub(in crate::workspace) fn nested_layout(&self) -> Option<serde_json::Value> {
        let tree = self.nested.as_ref()?;
        let positions: HashMap<_, _> = self.ids().into_iter().enumerate().map(|(i, id)| (id.0, i)).collect();
        let mut flat = tree.encode();
        flat.focused = *positions.get(&self.focused.0)?;
        for node in &mut flat.nodes {
            if let FlatNode::Leaf { group } = node {
                *group = *positions.get(group)?;
            }
        }
        serde_json::to_value(flat).ok()
    }

    /// A missing file can leave a group empty. Prune that leaf before remapping
    /// positions to this window's ids. Invalid trees fall back to the saved columns.
    pub(in crate::workspace) fn restore_nested(&mut self, value: Option<serde_json::Value>, ids: &[Option<GroupId>]) {
        self.nested = None;
        let Some(mut flat) = value.and_then(|value| serde_json::from_value::<Flat>(value).ok()) else { return };
        let Ok(mut tree) = Splits::decode(&flat, |id| id < ids.len()) else { return };
        if !tree.ids().into_iter().map(|id| id.0).eq(0..ids.len()) {
            return;
        }
        for (index, group) in ids.iter().enumerate() {
            if group.is_none() && !tree.remove(GroupId(index)) {
                return;
            }
        }
        flat = tree.encode();
        for node in &mut flat.nodes {
            if let FlatNode::Leaf { group } = node {
                let Some(Some(id)) = ids.get(*group) else { return };
                *group = id.0;
            }
        }
        flat.focused = self.focused.0;
        self.nested = Splits::decode(&flat, |id| self.has(GroupId(id))).ok();
        self.order_nested();
    }
}

impl Workspace {
    pub(super) fn nested_strips(&self, geometry: Geometry, right_inset: f32, cx: &mut Context<Self>) -> AnyElement {
        let mut strip_row = div().relative().flex_none().h_full().w(px((geometry.frame.width - right_inset).max(0.)));
        for (index, (_, area)) in geometry.leaves.iter().enumerate().filter(|(_, (_, area))| area.y == 0.) {
            let Some(group) = self.groups.ordered.get(index) else { continue };
            let last = (area.x + area.width - geometry.frame.width).abs() <= 0.5;
            let width = area.width - if last { right_inset } else { 0. };
            let strip = self.tab_drag.strip_bounds(
                group.id,
                group.bar.clone(),
                div().flex().absolute().left(px(area.x)).w(px(width.max(0.))).h_full(),
            );
            let strip = named(strip, format!("group-{index}-strip")).child(group.bar.clone());
            strip_row = strip_row.child(self.group_focus_listener(strip, group.id, cx));
        }
        self.scroll_group_row(div().flex().flex_1().min_w(px(0.)).h_full().child(strip_row), "group-strips")
    }

    pub(super) fn nested_documents(&self, geometry: Geometry, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut plane = div().relative().flex_none().w(px(geometry.frame.width)).h(px(geometry.frame.height));
        for (index, (_, area)) in geometry.leaves.iter().enumerate() {
            let Some(group) = self.groups.ordered.get(index) else { continue };
            let pane = self
                .group_document(group, index, area.y > 0., window, cx)
                .absolute()
                .left(px(area.x))
                .top(px(area.y))
                .w(px(area.width))
                .h(px(area.height));
            plane = plane.child(pane);
        }
        for (index, boundary) in geometry.boundaries.iter().enumerate() {
            let area = boundary.area;
            plane = plane.child(
                div().absolute().left(px(area.x)).top(px(area.y)).w(px(area.width)).h(px(area.height)).child(
                    self.splitter(Splitter::Nested(index, boundary.row), format!("group-nested-splitter-{index}"), cx),
                ),
            );
        }
        let mut body = div()
            .relative()
            .flex_none()
            .w(px(geometry.frame.width))
            .h_full()
            .id("nested-rows")
            .overflow_y_scroll()
            .track_scroll(&self.groups.nested_scroll)
            .child(plane);
        body.style().restrict_scroll_to_axis = Some(true);
        self.scroll_group_row(
            div().relative().flex().flex_1().min_w(px(0.)).min_h(px(0.)).h_full().child(body),
            "group-documents",
        )
    }

    pub(in crate::workspace) fn nested_size(&self, index: usize) -> f32 {
        let (width, height) = self.groups.viewport;
        self.groups
            .geometry(width, height)
            .and_then(|geometry| geometry.boundaries.get(index).map(|boundary| boundary.before))
            .unwrap_or_default()
    }

    pub(in crate::workspace) fn resize_nested(&mut self, index: usize, requested: Option<f32>, cx: &mut Context<Self>) {
        let (width, height) = self.groups.viewport;
        let Some(geometry) = self.groups.geometry(width, height) else { return };
        let Some(boundary) = geometry.boundaries.get(index) else { return };
        let room = boundary.pair - boundary.first_min - boundary.second_min;
        if room <= 0. {
            return;
        }
        let fraction = requested.map_or(0.5, |size| (size - boundary.first_min) / room);
        if let Some(tree) = self.groups.nested.as_mut()
            && tree.resize(&boundary.divider, fraction)
        {
            self.layout_changed(cx);
            cx.notify();
        }
    }
}
