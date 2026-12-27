//! Menus and resize handles for client-decorated windows.
use super::{Platform, Request, Root, TitleBar};
use crate::workspace::note_menu::{menu_item, menu_surface};
use crate::{chrome_icon_button, keys, named};
use gpui::{
    AnyElement, CursorStyle, Div, MenuItem, MouseButton, Pixels, Point, ResizeEdge, Window, anchored, deferred, div,
    point, prelude::*, px,
};
use olivin_ui::{IconName, Theme, tooltip};

#[derive(Clone, Copy)]
pub(super) enum Popup {
    Sections,
    Commands(usize),
    Window(Point<Pixels>),
}

impl TitleBar {
    pub(crate) fn app_button(&self, theme: &Theme) -> Option<AnyElement> {
        if self.platform == Platform::Mac {
            return None;
        }
        let menu = self.popup.clone();
        Some(
            chrome_icon_button("app-menu-button", IconName::ThreeBars, theme, theme.text_muted, theme.text)
                .tooltip(tooltip("Application menu"))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    menu.set(Some(Popup::Sections));
                    window.refresh();
                })
                .into_any_element(),
        )
    }

    pub(super) fn window_menu(&self, area: Div) -> Div {
        let bar = self.clone();
        area.when(self.platform != Platform::Mac, |area| {
            area.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                bar.pressed.set(false);
                if bar.platform == Platform::Linux {
                    bar.request(Request::Menu(event.position), window);
                } else {
                    bar.popup.set(Some(Popup::Window(event.position)));
                    window.refresh();
                }
                cx.stop_propagation();
            })
        })
    }

    fn popup_rows(&self, popup: Popup, theme: &Theme, window: &Window) -> Vec<AnyElement> {
        let row = |index: usize, name: gpui::SharedString| {
            menu_item(format!("app-menu-item-{index}"), name, theme.text, theme)
        };
        match popup {
            Popup::Window(_) => {
                let zoom = if window.is_maximized() { "Restore" } else { "Maximize" };
                ["Minimize", zoom, "Close window"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, name)| {
                        let bar = self.clone();
                        row(index, name.into())
                            .on_click(move |_, window, cx| {
                                bar.popup.set(None);
                                window.refresh();
                                match index {
                                    0 => bar.request(Request::Minimize, window),
                                    1 => bar.request(Request::Zoom, window),
                                    _ => Root::close_window(window, cx),
                                }
                            })
                            .into_any_element()
                    })
                    .collect()
            }
            Popup::Sections => keys::menus()
                .into_iter()
                .enumerate()
                .map(|(index, section)| {
                    let menu = self.popup.clone();
                    row(index, section.name)
                        .on_click(move |_, window, _| {
                            menu.set(Some(Popup::Commands(index)));
                            window.refresh();
                        })
                        .into_any_element()
                })
                .collect(),
            Popup::Commands(index) => {
                let Some(section) = keys::menus().into_iter().nth(index) else { return Vec::new() };
                let menu = self.popup.clone();
                let mut rows = vec![
                    menu_item("app-menu-back".to_owned(), format!("‹  {}", section.name), theme.accent_text, theme)
                        .on_click(move |_, window, _| {
                            menu.set(Some(Popup::Sections));
                            window.refresh();
                        })
                        .into_any_element(),
                ];
                for (i, item) in section.items.into_iter().enumerate() {
                    match item {
                        MenuItem::Action { name, action, .. } => {
                            let menu = self.popup.clone();
                            rows.push(
                                row(i, name)
                                    .on_click(move |_, window, cx| {
                                        menu.set(None);
                                        window.refresh();
                                        window.dispatch_action(action.boxed_clone(), cx);
                                    })
                                    .into_any_element(),
                            );
                        }
                        MenuItem::Separator => {
                            rows.push(div().h(px(1.)).bg(theme.border).my(px(3.)).into_any_element())
                        }
                        _ => {}
                    }
                }
                rows
            }
        }
    }

    pub(crate) fn popup_element(&self, theme: &Theme, window: &Window) -> Option<AnyElement> {
        let popup = self.popup.get()?;
        let at = match popup {
            Popup::Window(at) => at,
            _ => point(px(6.), px(super::HEADER_HEIGHT)),
        };
        let menu = self.popup.clone();
        let rows = self.popup_rows(popup, theme, window);
        let panel = named(menu_surface(theme), "app-menu-popup")
            .max_h(window.viewport_size().height - px(16.))
            .overflow_y_scroll()
            .on_mouse_down_out(move |_, window, _| {
                menu.set(None);
                window.refresh();
            })
            .children(rows);
        Some(deferred(anchored().position(at).snap_to_window().child(panel)).into_any_element())
    }

    pub(crate) fn resize_edges(&self, window: &Window) -> Option<Div> {
        if self.platform != Platform::Linux
            || !self.client_decorations(window)
            || window.is_fullscreen()
            || window.is_maximized()
        {
            return None;
        }
        use ResizeEdge::*;
        let handles = [Top, TopRight, Right, BottomRight, Bottom, BottomLeft, Left, TopLeft].map(|edge| {
            let cursor = match edge {
                Top | Bottom => CursorStyle::ResizeUpDown,
                Left | Right => CursorStyle::ResizeLeftRight,
                TopLeft | BottomRight => CursorStyle::ResizeUpLeftDownRight,
                TopRight | BottomLeft => CursorStyle::ResizeUpRightDownLeft,
            };
            let bar = self.clone();
            let (corner, side) = (px(8.), px(4.));
            let handle = div().absolute();
            let handle = match edge {
                Top => handle.top_0().left(corner).right(corner).h(side),
                Right => handle.right_0().top(corner).bottom(corner).w(side),
                Bottom => handle.bottom_0().left(corner).right(corner).h(side),
                Left => handle.left_0().top(corner).bottom(corner).w(side),
                TopRight => handle.top_0().right_0().size(corner),
                TopLeft => handle.top_0().left_0().size(corner),
                BottomLeft => handle.bottom_0().left_0().size(corner),
                BottomRight => handle.bottom_0().right_0().size(corner),
            };
            named(handle, format!("resize-{edge:?}")).occlude().cursor(cursor).on_mouse_down(
                MouseButton::Left,
                move |_, window, cx| {
                    bar.request(Request::Resize(edge), window);
                    cx.stop_propagation();
                },
            )
        });
        Some(div().absolute().inset_0().children(handles))
    }
}
