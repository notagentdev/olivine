use super::super::{base_menus::row, note_menu::menu_surface};
use super::rewrite_gate::allows_automatic_rewrite;
use super::*;
use gpui::{anchored, deferred, point};
use olivin_ui::{icon, tooltip};

pub(super) struct Menu {
    scroll: gpui::ScrollHandle,
    group: GroupId,
    position: Point<Pixels>,
    items: Vec<Button>,
    palette: Option<bool>,
}
impl Menu {
    fn new(group: GroupId, position: Point<Pixels>, items: Vec<Button>, palette: Option<bool>) -> Self {
        Self { scroll: gpui::ScrollHandle::new(), group, position, items, palette }
    }
}

struct Strip<'a> {
    group: GroupId,
    bar: &'a Bar,
    key: &'static str,
    width: f32,
}
impl Workspace {
    pub(in crate::workspace) fn toolbar_status(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.toolbar_editor()?.read(cx).mode() == Mode::Reading {
            return None;
        }
        Some(
            named(div(), "toolbar-status")
                .cursor_pointer()
                .child(icon(IconName::Bold).size(px(14.)).text_color(theme(cx).text_muted))
                .tooltip(tooltip("Editing toolbar"))
                .on_click(cx.listener(|this, _, window, cx| {
                    let mut items: Vec<_> = ["toolbar:toggle", "toolbar:top", "toolbar:following", "toolbar:fixed"]
                        .into_iter()
                        .map(|id| Button::new(id, IconName::Bold))
                        .collect();
                    for name in ["Appearance", "Layout"] {
                        items.push(Button { name: name.into(), ..Button::new(name, IconName::Edit) });
                    }
                    this.toolbar.menu = Some(Menu::new(this.groups.focused(), window.mouse_position(), items, None));
                    cx.notify();
                })),
        )
    }
    fn open_toolbar_settings(&mut self, page: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.toolbar.menu = None;
        self.open_settings(window, cx);
        if let Some(view) = &self.settings_view {
            view.update(cx, |v, cx| v.open_toolbar_page(page, window, cx));
        }
    }
    pub(in crate::workspace) fn isolated_note(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut pane = div().flex().flex_col().size_full();
        if let Some(view) = self.toolbar_editor() {
            let group = self.groups.focused();
            pane = pane
                .children(self.toolbar_top(group, &view, window, cx))
                .child(div().relative().flex_1().child(self.toolbar_document(group, &view, window, cx)));
        }
        pane
    }
    pub(in crate::workspace) fn toolbar_top(
        &self,
        group: GroupId,
        view: &Entity<Editor>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let config = &self.toolbar.config;
        let bar = &config.top;
        if !config.enabled || !bar.enabled || view.read(cx).mode() == Mode::Reading {
            return None;
        }
        let width = self.group_width(group, window)?;
        Some(self.strip(Strip { group, bar, key: "top", width }, cx).into_any_element())
    }
    pub(in crate::workspace) fn toolbar_document(
        &self,
        group: GroupId,
        view: &Entity<Editor>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut pane = div()
            .relative()
            .size_full()
            .when_some(self.text_family(), |note, family| note.font_family(family))
            .child(view.clone());
        let editor = view.read(cx);
        let config = &self.toolbar.config;
        if editor.mode() == Mode::Reading {
            return pane;
        }
        let selected = !editor.selection().is_empty();
        let focused = editor.focus_handle(cx).is_focused(window);
        let bounds = editor.selection_bounds();
        let rewrite = config.enabled
            && config.following.enabled
            && focused
            && selected
            && self.toolbar_editor().as_ref() == Some(view)
            && editor.text().get(editor.selection()).is_some_and(|text| allows_automatic_rewrite(&config.ai, text));
        pane = pane.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.focus_group(group, window, cx);
                if this.cancel_brush(window, cx) {
                    return;
                }
                let Some(view) = this.toolbar_editor() else { return };
                let editor = view.read(cx);
                let range = editor.selection();
                let context = if selected { range } else { line(editor.text(), range.start) };
                let mut items = context_tools(editor.text().get(context).unwrap_or_default(), selected);
                items.push(Button::new("toolbar:link", IconName::Link));
                if this.toolbar.config.ai.enabled && this.toolbar.config.ai.selection_menu {
                    items.push(super::ai::menu());
                }
                items.extend(super::super::drawn::menu_items(editor));
                this.toolbar.menu = Some(Menu::new(group, event.position, items, None));
                cx.notify();
            }),
        );
        if !config.enabled {
            return pane;
        }
        let width = self.group_width(group, window).unwrap_or_default();
        let height = self.group_height(group, window).unwrap_or_default();
        if config.fixed.enabled {
            let bar = &config.fixed;
            let fixed = self.strip(Strip { group, bar, key: "fixed", width }, cx);
            let (w, h) = dimensions(bar, width, config.layout(bar).len());
            pane = pane.child(
                div()
                    .absolute()
                    .left(px(((width - w) * 0.5 + bar.x as f32).clamp(0., (width - w).max(0.))))
                    .bottom(px((12. - bar.y as f32).clamp(0., (height - h - 80.).max(0.))))
                    .child(fixed),
            );
        }
        if config.following.enabled {
            pane = pane
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, _, window, cx| {
                        if !this.cancel_brush(window, cx) {
                            this.toolbar.middle = Some(Instant::now());
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Middle,
                    cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                        if this.toolbar.middle.take().is_some_and(|start| start.elapsed() < Duration::from_millis(300))
                        {
                            this.focus_group(group, window, cx);
                            this.focus_active(window, cx);
                            this.toolbar.summon = Some(event.position);
                            cx.notify();
                        }
                    }),
                );
            let bar = &config.following;
            let (w, h) = dimensions(bar, width, config.layout(bar).len());
            if focused && (selected || self.toolbar.summon.is_some()) {
                let mut pos =
                    self.toolbar.summon.or_else(|| bounds.map(|b| b.origin)).unwrap_or_else(|| window.mouse_position());
                let top = self.toolbar.areas.as_ref().borrow().get(&group).copied();
                let origin = top.map(|b| b.origin).unwrap_or_default();
                let x = (f32::from(pos.x - origin.x) - w * 0.5).clamp(0., (width - w).max(0.));
                let y = f32::from(pos.y - origin.y);
                let y =
                    if y >= h + 4. { y - h - 4. } else { y + bounds.map_or(22., |b| f32::from(b.size.height)) + 4. };
                pos = point(px(x), px(y.clamp(0., (top.map_or(height, |b| f32::from(b.size.height)) - h).max(0.))));
                let mut floating = div().absolute().left(pos.x).top(pos.y);
                floating = floating.child(self.strip(Strip { group, bar, key: "following", width }, cx));
                if rewrite {
                    floating = floating.child(self.rewrite_strip(group, cx));
                }
                pane = pane.child(floating);
            }
            let areas = self.toolbar.areas.clone();
            pane = pane.on_children_prepainted(move |children, _, _| {
                if let Some(bounds) = children.first() {
                    areas.borrow_mut().insert(group, *bounds);
                }
            });
        }
        pane
    }
    fn cancel_brush(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.toolbar_editor() else {
            return false;
        };
        if let Some((font, _)) = view.read(cx).color_brush() {
            view.update(cx, |v, cx| v.set_color_brush(font, None, cx));
            true
        } else if view.read(cx).brush_active() {
            self.toolbar_run("editor:format-brush", window, cx);
            true
        } else {
            false
        }
    }
    fn rewrite_strip(&self, group: GroupId, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme(cx).clone();
        let actions = [
            ("improve", "Improve"),
            ("correct", "Correct"),
            ("shorten", "Shorten"),
            ("expand", "Expand"),
            ("simplify", "Simplify"),
        ];
        let mut row =
            named(div().flex().flex_none().items_center().gap(px(2.)).p(px(2.)).bg(colors.surface), "toolbar-rewrite")
                .occlude()
                .rounded(RADIUS_M)
                .shadow_md();
        for (name, title) in actions {
            let id = format!("ai:{name}");
            row = row.child(
                named(div(), format!("toolbar-rewrite-{name}"))
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(RADIUS_S)
                    .cursor_pointer()
                    .tooltip(tooltip(title))
                    .hover(move |surface| surface.bg(colors.surface_hover))
                    .text_color(colors.text)
                    .child(title)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.prevent_default();
                            let eligible = this.toolbar_editor().is_some_and(|view| {
                                let editor = view.read(cx);
                                let selection = editor.text().get(editor.selection()).unwrap_or_default();
                                editor.focus_handle(cx).is_focused(window)
                                    && !selection.trim().is_empty()
                                    && allows_automatic_rewrite(&this.toolbar.config.ai, selection)
                            });
                            let has_path =
                                this.active.and_then(|index| this.tabs.get(index)).and_then(|tab| tab.path()).is_some();
                            if eligible && has_path && this.groups.focused() == group {
                                this.assistant_action(&id, window, cx);
                                this.assistant_send(window, cx);
                            }
                            cx.stop_propagation();
                        }),
                    ),
            );
        }
        row
    }
    fn strip(&self, strip: Strip<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let Strip { group, key, bar, width } = strip;
        let colors = theme(cx).clone();
        let config = &self.toolbar.config;
        let list = config.layout(bar);
        let top = key == "top";
        let (size, cell, cols) = metrics(bar, width);
        let mut items = visible_buttons(list, config.ai.enabled);
        if top && items.len() > cols {
            let rest = items.split_off(cols.saturating_sub(1));
            items.push(Button::menu("More", IconName::Ellipsis, rest));
        }
        let custom = bar.style == "Custom";
        let ink = if custom { color(&bar.ink).unwrap_or(colors.text) } else { colors.text };
        let fill = match bar.style.as_str() {
            "Glass" => colors.surface.opacity(0.8),
            "Custom" => color(&bar.fill).unwrap_or(colors.surface.opacity(0.7)),
            _ => colors.surface,
        };
        let (w, _) = dimensions(bar, width, items.len());
        let mut surface = named(div().flex().flex_none().items_center().p(px(2.)).bg(fill), format!("toolbar-{key}"))
            .when(top, |s| s.w_full().h(px(cell + 4.)).when(bar.center, |s| s.justify_center()))
            .when(!top, |s| s.occlude().w(px(w)).flex_wrap().rounded(RADIUS_M).shadow_md())
            .when(top && bar.hide, |s| {
                s.on_hover(cx.listener(|this, over: &bool, _, cx| {
                    this.toolbar.revealed = *over;
                    cx.notify();
                }))
                .when(!self.toolbar.revealed, |s| s.opacity(0.))
            });
        for (index, button) in items.into_iter().enumerate() {
            let id = button.id.clone();
            let title = button.title();
            if id == "divider" {
                surface = surface.child(
                    div().w(px(cell)).flex().justify_center().child(div().w(px(1.)).h(px(size)).bg(colors.border)),
                );
                continue;
            }
            let palette = palette_kind(&id);
            let active = self.toolbar_editor().is_some_and(|v| {
                let v = v.read(cx);
                match v.color_brush() {
                    Some((font, _)) => palette == Some(font),
                    None => id == "editor:format-brush" && v.brush_active(),
                }
            });
            let tint =
                palette.and_then(|font| color(if font { &config.font } else { &config.background })).unwrap_or(ink);
            let hover = colors.surface_hover;
            let control = named(div(), format!("toolbar-{key}-{index}"))
                .size(px(cell))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_S)
                .cursor_pointer()
                .tooltip(tooltip(title))
                .when(active, |s| s.bg(colors.control))
                .hover(move |s| s.bg(hover))
                .child(icon(button.symbol()).size(px(size)).text_color(tint))
                .when(matches!(id.as_str(), "editor:set-heading-2" | "editor:set-heading-3"), |s| {
                    s.child(id.chars().last().unwrap_or_default().to_string())
                })
                .when_some(palette, |s, font| {
                    s.on_hover(cx.listener(move |this, over: &bool, window, cx| {
                        if *over {
                            let mut position = window.mouse_position();
                            position.y += px(14.);
                            this.toolbar.menu = Some(Menu::new(group, position, Vec::new(), Some(font)));
                            cx.notify();
                        }
                        this.palette_hover(*over, cx);
                    }))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        this.focus_group(group, window, cx);
                        this.activate_button(group, &button, event.position, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, window, cx| {
                        this.cancel_brush(window, cx);
                        cx.stop_propagation();
                    }),
                );
            surface = surface.child(control);
        }
        surface
    }
    fn activate_button(
        &mut self,
        group: GroupId,
        button: &Button,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = ["Appearance", "Layout"].into_iter().find(|name| *name == button.id) {
            self.open_toolbar_settings(page, window, cx);
        } else if let Some(items) = &button.menu {
            self.toolbar.menu =
                Some(Menu::new(group, position, visible_buttons(items, self.toolbar.config.ai.enabled), None));
            cx.notify();
        } else {
            self.toolbar_run(&button.id, window, cx);
        }
    }
    fn palette_hover(&mut self, over: bool, cx: &mut Context<Self>) {
        self.toolbar.hover = self.toolbar.hover.wrapping_add(1);
        let generation = self.toolbar.hover;
        if !over {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                this.update(cx, |this, cx| {
                    if this.toolbar.hover == generation
                        && this.toolbar.menu.as_ref().is_some_and(|m| m.palette.is_some())
                    {
                        this.toolbar.menu = None;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }
    pub(in crate::workspace) fn toolbar_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.toolbar.menu.as_ref()?;
        let group = menu.group;
        let position = menu.position;
        let colors = theme(cx).clone();
        let mut panel = named(menu_surface(&colors).w(px(262.)).max_h(px(420.)), "toolbar-menu")
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.toolbar.menu = None;
                cx.notify();
            }));
        if let Some(font) = menu.palette {
            let mut grid = div().flex().flex_wrap().gap(px(2.));
            for (i, value) in swatches(font, &self.toolbar.config).into_iter().enumerate() {
                let Some(tint) = color(&value) else {
                    continue;
                };
                let border = colors.text;
                grid = grid.child(
                    named(div(), format!("toolbar-swatch-{i}"))
                        .size(px(22.))
                        .rounded(RADIUS_S)
                        .cursor_pointer()
                        .bg(tint)
                        .hover(move |s| s.border_1().border_color(border))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.focus_group(group, window, cx);
                            let config = &mut this.toolbar.config;
                            if font {
                                config.font = value.clone();
                            } else {
                                config.background = value.clone();
                            }
                            this.save_settings(cx);
                            this.toolbar.menu = None;
                            this.paint(font, cx);
                            cx.notify();
                        })),
                );
            }
            panel = panel
                .on_hover(cx.listener(|this, over: &bool, _, cx| this.palette_hover(*over, cx)))
                .child(grid)
                .child(row(
                    "toolbar-brush",
                    "Colour brush",
                    self.toolbar_editor().is_some_and(|v| v.read(cx).color_brush().is_some_and(|(f, _)| f == font)),
                    cx,
                    move |this, window, cx| {
                        this.focus_group(group, window, cx);
                        if let Some(view) = this.toolbar_editor() {
                            let config = &this.toolbar.config;
                            let value = if font { &config.font } else { &config.background };
                            view.update(cx, |v, cx| {
                                let active = v.color_brush().is_some_and(|(f, _)| f == font);
                                v.set_color_brush(font, (!active).then_some(value), cx)
                            });
                        }
                        this.toolbar.menu = None;
                        cx.notify();
                    },
                ))
                .child(row("toolbar-colors", "Custom colours…", false, cx, |this, window, cx| {
                    this.open_toolbar_settings("Colours", window, cx);
                }));
        } else {
            for (index, button) in visible_buttons(&menu.items, self.toolbar.config.ai.enabled).into_iter().enumerate()
            {
                if button.id == "divider" {
                    panel = panel.child(div().my_1().h(px(1.)).bg(colors.border));
                    continue;
                }
                let palette = palette_kind(&button.id);
                let config = &self.toolbar.config;
                let checked = match button.id.as_str() {
                    "toolbar:toggle" => config.enabled,
                    "toolbar:top" => config.top.enabled,
                    "toolbar:following" => config.following.enabled,
                    "toolbar:fixed" => config.fixed.enabled,
                    _ => false,
                };
                panel = panel.child(
                    row(format!("toolbar-menu-{index}"), button.title(), checked, cx, move |this, window, cx| {
                        this.activate_button(group, &button, position, window, cx)
                    })
                    .when_some(palette, |s, font| {
                        s.on_hover(cx.listener(move |this, over: &bool, _, cx| {
                            if *over {
                                this.toolbar.menu = Some(Menu::new(group, position, Vec::new(), Some(font)));
                                cx.notify();
                            }
                        }))
                    }),
                );
            }
        }
        let panel = div().relative().child(panel).child(olivin_ui::scrollbar(
            "toolbar-menu-bar",
            gpui::Axis::Vertical,
            &menu.scroll,
        ));
        Some(deferred(anchored().position(position).snap_to_window().child(panel)).into_any_element())
    }
}
fn visible_buttons(buttons: &[Button], ai_enabled: bool) -> Vec<Button> {
    buttons
        .iter()
        .filter_map(|button| {
            if !ai_enabled && button.id.starts_with("ai:") {
                return None;
            }
            let mut button = button.clone();
            if let Some(items) = &button.menu {
                let visible = visible_buttons(items, ai_enabled);
                if !items.is_empty() && visible.is_empty() {
                    return None;
                }
                button.menu = Some(visible);
            }
            Some(button)
        })
        .collect()
}

fn context_tools(text: &str, selected: bool) -> Vec<Button> {
    let mut items = text_tools();
    let mut numbered = false;
    let list = text.lines().any(|line| {
        let line = line.trim_start();
        let tail = line.trim_start_matches(|c: char| c.is_ascii_digit());
        numbered = tail.len() < line.len() && tail.starts_with(['.', ')']);
        numbered || line.starts_with("- ") || line.starts_with("* ") || line.starts_with("+ ")
    });
    items.retain(|b| match b.id.as_str() {
        "toolbar:wrap" => true,
        "toolbar:blanks" | "toolbar:extract" => !selected,
        "toolbar:to-list" => text.contains('|'),
        "toolbar:to-table" => selected && list,
        "divider" => false,
        _ => selected,
    });
    if numbered {
        items.push(Button::new("editor:renumber-list", IconName::ListOrdered));
    }
    items
}
#[test]
fn context_actions_follow_selection_and_list_syntax() {
    let ids = |text, selected| context_tools(text, selected).into_iter().map(|b| b.id).collect::<Vec<_>>();
    let list = ids("Heading\r\n  12) café", true);
    assert!(list.iter().any(|id| id == "editor:renumber-list"));
    assert!(list.iter().any(|id| id == "toolbar:to-table"));
    assert!(!list.iter().any(|id| id == "toolbar:extract"));
    let table = ids("| A | B |", false);
    assert!(table.iter().any(|id| id == "toolbar:to-list"));
    assert!(table.iter().any(|id| id == "toolbar:extract"));
    assert!(!table.iter().any(|id| id == "toolbar:to-table" || id == "editor:renumber-list"));
}

fn palette_kind(id: &str) -> Option<bool> {
    match id {
        "toolbar:font" => Some(true),
        "toolbar:background" => Some(false),
        _ => None,
    }
}
fn metrics(bar: &Bar, width: f32) -> (f32, f32, usize) {
    let size = match bar.style.as_str() {
        "Tiny" => 12.,
        "Custom" => f32::from(bar.size),
        _ if width < 620. => 15.,
        _ => 18.,
    };
    let cell = size + 10.;
    (size, cell, ((width - 4.) / cell).floor().max(1.) as usize)
}
fn dimensions(bar: &Bar, width: f32, len: usize) -> (f32, f32) {
    let (_, cell, cols) = metrics(bar, width);
    let cols = cols.min(usize::from(bar.columns)).min(len.max(1));
    (cols as f32 * cell + 4., len.div_ceil(cols) as f32 * cell + 4.)
}
fn swatches(font: bool, config: &Config) -> Vec<String> {
    let standard =
        [0x222222_u32, 0xd83931, 0xde7802, 0xf5c242, 0x2dc26b, 0x14b8a6, 0x245bdb, 0x6425d0, 0xd946ef, 0x646a73];
    let mut list = Vec::new();
    if font {
        for percent in [90, 75, 60, 45, 30, 15] {
            for value in standard {
                let tint = |channel: u32| channel + (255 - channel) * percent / 100;
                list.push(format!("#{:02X}{:02X}{:02X}", tint(value >> 16), tint(value >> 8 & 255), tint(value & 255)));
            }
        }
    } else {
        list.extend(standard.map(|value| format!("#{value:06X}8C")));
    }
    list.extend(standard.map(|value| format!("#{value:06X}")));
    list.extend(if font { &config.fonts } else { &config.backgrounds }.iter().cloned());
    list
}
