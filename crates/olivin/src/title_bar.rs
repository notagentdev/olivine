//! Platform policy and controls for the window's title bar.

mod menus;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Decorations, Div, MouseButton, MouseMoveEvent, MouseUpEvent, Stateful, Window, WindowControlArea, canvas, div,
    prelude::*, px,
};
use olivin_ui::{IconName, Theme, icon};

use crate::named;
use crate::root::Root;
use crate::settings::WindowFrame;
use crate::workspace::HEADER_HEIGHT;

const BUTTON_WIDTH: f32 = 46.;
pub(crate) const CAPTION_GAP: f32 = 12.;
pub(crate) const CAPTION_WIDTH: f32 = 3. * BUTTON_WIDTH;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    pub(crate) fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Layout {
    pub(crate) left_inset: f32,
    pub(crate) captions: bool,
}

pub(crate) fn layout(platform: Platform, frame: WindowFrame, client_decorations: bool, fullscreen: bool) -> Layout {
    Layout {
        left_inset: if platform == Platform::Mac && frame == WindowFrame::Custom && !fullscreen { 80. } else { 0. },
        captions: match frame {
            WindowFrame::Custom => platform == Platform::Windows || platform == Platform::Linux && client_decorations,
            // The system draws its own buttons, except on Linux, which draws none.
            WindowFrame::Native => platform == Platform::Linux && client_decorations,
        },
    }
}

pub(crate) fn content_opacity(active: bool) -> f32 {
    if active { 1. } else { 0.5 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    Move,
    Minimize,
    Zoom,
    TitleBarDoubleClick,
    Menu(gpui::Point<gpui::Pixels>),
    Resize(gpui::ResizeEdge),
}

#[derive(Clone)]
pub(crate) struct TitleBar {
    platform: Platform,
    frame: WindowFrame,
    pressed: Rc<Cell<bool>>,
    popup: Rc<Cell<Option<menus::Popup>>>,
    #[cfg(test)]
    pub(crate) client_decorations: bool,
    #[cfg(test)]
    pub(crate) requests: Rc<std::cell::RefCell<Vec<Request>>>,
    #[cfg(test)]
    pub(crate) drawn_opacity: Rc<Cell<Option<f32>>>,
}

impl TitleBar {
    pub(crate) fn new(platform: Platform, frame: WindowFrame) -> Self {
        Self {
            platform,
            frame,
            pressed: Rc::default(),
            popup: Rc::default(),
            #[cfg(test)]
            client_decorations: false,
            #[cfg(test)]
            requests: Rc::default(),
            #[cfg(test)]
            drawn_opacity: Rc::default(),
        }
    }

    fn client_decorations(&self, window: &Window) -> bool {
        #[cfg(test)]
        if self.client_decorations {
            return true;
        }
        matches!(window.window_decorations(), Decorations::Client { .. })
    }

    pub(crate) fn layout(&self, window: &Window) -> Layout {
        layout(self.platform, self.frame, self.client_decorations(window), window.is_fullscreen())
    }

    pub(crate) fn request(&self, request: Request, window: &Window) {
        #[cfg(not(test))]
        match request {
            Request::Move => window.start_window_move(),
            Request::Menu(at) => window.show_window_menu(at),
            Request::Resize(edge) => window.start_window_resize(edge),
            Request::Minimize => window.minimize_window(),
            Request::Zoom => window.zoom_window(),
            Request::TitleBarDoubleClick => window.titlebar_double_click(),
        }
        #[cfg(test)]
        {
            let _ = window;
            self.requests.borrow_mut().push(request);
        }
    }

    pub(crate) fn drag_area(&self, area: Div) -> Div {
        let area = self.window_menu(area);
        match self.platform {
            Platform::Windows => area.window_control_area(WindowControlArea::Drag),
            Platform::Mac => {
                let title_bar = self.clone();
                area.on_mouse_down(MouseButton::Left, move |event, window, _| {
                    if event.click_count == 2 {
                        title_bar.request(Request::TitleBarDoubleClick, window);
                    }
                })
            }
            Platform::Linux => {
                let title_bar = self.clone();
                area.on_mouse_down(MouseButton::Left, move |event, window, _| {
                    title_bar.pressed.set(event.click_count == 1);
                    if event.click_count == 2 {
                        title_bar.request(Request::Zoom, window);
                    }
                })
            }
        }
    }

    pub(crate) fn strip(&self, theme: &Theme) -> Div {
        div().flex().items_center().flex_none().w_full().h(px(HEADER_HEIGHT)).bg(theme.tab_strip).when(
            self.platform == Platform::Linux,
            |strip| {
                let title_bar = self.clone();
                strip.child(
                    canvas(
                        |_, _, _| {},
                        move |_, (), window, _| {
                            // The first move or release can land outside the filler that received the press.
                            let title_bar = title_bar.clone();
                            let pressed = title_bar.pressed.clone();
                            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
                                if phase.capture() && event.button == MouseButton::Left {
                                    pressed.set(false);
                                }
                            });
                            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                                if phase.capture() && title_bar.pressed.replace(false) && event.dragging() {
                                    title_bar.request(Request::Move, window);
                                }
                            });
                        },
                    )
                    .absolute(),
                )
            },
        )
    }

    /// The controls dim together; the enclosing strip keeps its background.
    pub(crate) fn content(&self, window: &Window) -> Div {
        let opacity = content_opacity(window.is_window_active());
        #[cfg(test)]
        self.drawn_opacity.set(Some(opacity));
        div().flex().size_full().items_center().opacity(opacity)
    }

    pub(crate) fn captions(&self, window: &Window, theme: &Theme) -> Div {
        div()
            .flex()
            .flex_none()
            .child(self.button("window-minimize", WindowControlArea::Min, window, theme))
            .child(self.button("window-maximize", WindowControlArea::Max, window, theme))
            .child(self.button("window-close", WindowControlArea::Close, window, theme))
    }

    fn button(&self, id: &'static str, area: WindowControlArea, window: &Window, theme: &Theme) -> Stateful<Div> {
        let hover_bg = if area == WindowControlArea::Close { theme.error } else { theme.control_hover };
        let (muted, text) = (theme.text_muted, theme.text);
        let outline = |size| {
            div().size(px(size)).border_1().border_color(muted).group_hover(id, move |style| style.border_color(text))
        };
        let sign = match area {
            WindowControlArea::Min => {
                div().w(px(10.)).h(px(1.)).bg(muted).group_hover(id, move |style| style.bg(text)).into_any_element()
            }
            WindowControlArea::Max if window.is_maximized() => div()
                .relative()
                .size(px(10.))
                .child(outline(7.).absolute().top_0().right_0())
                .child(
                    outline(7.)
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .bg(theme.tab_strip)
                        .group_hover(id, move |style| style.bg(hover_bg).border_color(text)),
                )
                .into_any_element(),
            WindowControlArea::Max => outline(10.).into_any_element(),
            _ => icon(IconName::Close)
                .size(px(10.))
                .text_color(muted)
                .group_hover(id, move |style| style.text_color(text))
                .into_any_element(),
        };
        named(
            div()
                .group(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(BUTTON_WIDTH))
                .h(px(HEADER_HEIGHT))
                .hover(move |style| style.bg(hover_bg)),
            id,
        )
        .child(sign)
        .when_else(
            self.platform == Platform::Windows,
            |button| button.window_control_area(area).occlude(),
            |button| {
                let title_bar = self.clone();
                button.on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    match area {
                        WindowControlArea::Min => title_bar.request(Request::Minimize, window),
                        WindowControlArea::Max => title_bar.request(Request::Zoom, window),
                        _ => Root::close_window(window, cx),
                    }
                })
            },
        )
    }
}
