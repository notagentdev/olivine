//! Headless tests on gpui's test platform: a real window that lays the button
//! out and hit-tests it, and switches the theme without a screen.
//!
//! What a frame draws can only be checked through what painting leaves behind,
//! so the click test asserts the button's bounds and that its handler ran, not
//! the colours.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyView, ClickEvent, Context, Entity, Modifiers, Render, TestAppContext, VisualTestContext, Window,
    WindowAppearance, div, point, px, size,
};

use super::*;

#[test]
fn pixel_conversion_preserves_fractional_negative_positions() {
    let position = Vec2::new(-1.25, 30.5);
    assert_eq!(to_vec2(to_point(position)), position);
}

const VIEW_WIDTH: f32 = 200.0;
const VIEW_HEIGHT: f32 = 200.0;

/// A view whose only content is one icon button, counting its clicks.
struct ButtonView {
    clicks: Rc<Cell<usize>>,
}

impl Render for ButtonView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clicks = self.clicks.clone();
        div().size_full().child(
            icon_button("add", IconName::Add, cx)
                .debug_selector(|| "add".to_string())
                .on_click(move |_: &ClickEvent, _window, _cx| clicks.set(clicks.get() + 1)),
        )
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<ButtonView>, &mut VisualTestContext, Rc<Cell<usize>>) {
    cx.update(init);
    let clicks = Rc::new(Cell::new(0));
    let (view, cx) = cx.add_window_view(|_, _| ButtonView { clicks: clicks.clone() });
    cx.simulate_resize(size(px(VIEW_WIDTH), px(VIEW_HEIGHT)));
    (view, cx, clicks)
}

/// Paints one frame, the view filling the window from its origin.
fn paint(view: &Entity<ButtonView>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(VIEW_WIDTH), px(VIEW_HEIGHT)), |_, _| AnyView::from(view.clone()));
    // The window completes this frame on its next effect cycle. Finishing it
    // here keeps one mouse listener per element: a frame left dirty shares its
    // listeners with the frame the window draws over it, and every click then
    // arrives twice.
    cx.update(|window, _| window.refresh());
}

#[gpui::test]
fn clicking_the_icon_button_runs_its_handler(cx: &mut TestAppContext) {
    let (view, cx, clicks) = open(cx);
    paint(&view, cx);

    let button = cx.debug_bounds("add").expect("the button is in the frame");
    assert_eq!(button.size, size(px(26.0), px(26.0)));

    cx.simulate_click(button.center(), Modifiers::none());
    paint(&view, cx);
    assert_eq!(clicks.get(), 1);

    // A click beside the button reaches nothing.
    cx.simulate_click(point(px(150.0), px(150.0)), Modifiers::none());
    paint(&view, cx);
    assert_eq!(clicks.get(), 1);
}

#[gpui::test]
fn the_accent_outlasts_a_change_of_the_theme(cx: &mut TestAppContext) {
    cx.update(init);
    cx.update(|cx| {
        let catalog = ThemeCatalog::default();
        let dark = catalog.get("dark").expect("built-in dark");
        let light = catalog.get("light").expect("built-in light");
        assert_eq!(accent(cx), None);

        set_accent(Some(Hue::Blue), cx);
        assert_eq!(accent(cx), Some(Hue::Blue));
        assert_eq!(theme(cx), &dark.with_accent(Hue::Blue));

        // Another pick keeps the accent, from the palette of the next theme.
        set_theme_mode(ThemeMode::Light, cx);
        assert_eq!(theme(cx), &light.with_accent(Hue::Blue));
        set_theme_mode(ThemeMode::Named("dracula".into()), cx);
        assert_eq!(theme(cx), &catalog.get("dracula").expect("built-in dracula").with_accent(Hue::Blue));

        set_theme_mode(ThemeMode::System, cx);
        system_appearance_changed(WindowAppearance::Dark, cx);
        assert_eq!(theme(cx), &dark.with_accent(Hue::Blue));
        system_appearance_changed(WindowAppearance::Light, cx);
        assert_eq!(theme(cx), &light.with_accent(Hue::Blue));

        // The same pick again leaves the theme as it is.
        set_accent(Some(Hue::Blue), cx);
        assert_eq!(theme(cx), &light.with_accent(Hue::Blue));

        // The default accent is the accent of the theme again.
        set_accent(None, cx);
        assert_eq!(accent(cx), None);
        assert_eq!(theme(cx), light);
    });
}

#[gpui::test]
fn the_theme_follows_the_mode_and_the_system(cx: &mut TestAppContext) {
    cx.update(init);
    cx.update(|cx| {
        let catalog = ThemeCatalog::default();
        let dark = catalog.get("dark").expect("built-in dark");
        let light = catalog.get("light").expect("built-in light");
        assert_eq!(theme_mode(cx), ThemeMode::Dark);
        assert_eq!(theme(cx), dark);

        set_theme_mode(ThemeMode::Light, cx);
        assert_eq!(theme_mode(cx), ThemeMode::Light);
        assert_eq!(theme(cx), light);

        // A theme the user picked ignores the system.
        system_appearance_changed(WindowAppearance::Dark, cx);
        assert_eq!(theme(cx), light);
        set_theme_mode(ThemeMode::Named("dracula".into()), cx);
        system_appearance_changed(WindowAppearance::Light, cx);
        assert_eq!(Some(theme(cx)), catalog.get("dracula"));

        set_theme_mode(ThemeMode::System, cx);
        system_appearance_changed(WindowAppearance::Dark, cx);
        assert_eq!(theme(cx), dark);
        system_appearance_changed(WindowAppearance::Light, cx);
        assert_eq!(theme(cx), light);
    });
}
