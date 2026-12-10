//! Every colour, the type, the metrics and all icons: `cargo run -p olivin-ui
//! --example gallery -- [seconds]`. The dark theme on the left, the light one on
//! the right, both drawn by the same function. The example quits by itself after
//! the number of seconds given, and does not take focus from the user.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Application, Bounds, Context, Hsla, IntoElement, Pixels, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, px, size,
};
use olivin_ui::{
    Appearance, Assets, FONT_TEXT, FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, Hue, ICON_SIZE, IconName,
    LINE_HEIGHT_TEXT, RADIUS_L, RADIUS_M, RADIUS_S, Theme, ThemeMode, icon, icon_button, init, set_theme_mode, theme,
    theme_mode, tooltip,
};

const WIDTH: f32 = 1200.0;
const HEIGHT: f32 = 800.0;

struct Gallery;

impl Render for Gallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = Theme::dark();
        let light = Theme::light();
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme(cx).background)
            .child(header(cx))
            .child(div().flex().flex_1().child(half(&dark)).child(half(&light)))
    }
}

/// The bar above the halves: the title, and a button that switches the theme of
/// the window around them.
fn header(cx: &App) -> impl IntoElement {
    let theme = theme(cx);
    let next = match theme_mode(cx) {
        ThemeMode::Light => ThemeMode::Dark,
        _ => ThemeMode::Light,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .h(px(40.0))
        .px(px(12.0))
        .bg(theme.tab_strip)
        .text_color(theme.text)
        .text_size(FONT_UI_MEDIUM)
        .child("Olivine ui: the dark and the light theme")
        .child(
            icon_button("switch-theme", IconName::ColorMode, cx)
                .tooltip(tooltip("Switch the theme"))
                .on_click(move |_, _, cx| set_theme_mode(next.clone(), cx)),
        )
}

/// One half of the window, in `theme`.
fn half(theme: &Theme) -> impl IntoElement {
    let name = match theme.appearance {
        Appearance::Dark => "Dark",
        Appearance::Light => "Light",
    };
    div()
        .id(name)
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .overflow_y_scroll()
        .gap_3()
        .p_4()
        .bg(theme.background)
        .text_color(theme.text)
        .text_size(FONT_UI_SMALL)
        .child(div().text_size(FONT_UI_MEDIUM).child(name))
        .child(swatches(theme))
        .child(type_samples(theme))
        .child(metrics(theme))
        .child(buttons(theme))
        .child(selected_row(theme))
        .child(canvas_cards(theme))
        .child(hues(theme))
        .child(icon_grid(theme))
}

/// Every colour of the theme, named.
fn swatches(theme: &Theme) -> impl IntoElement {
    let colors = [
        ("background", theme.background),
        ("surface", theme.surface),
        ("surface_hover", theme.surface_hover),
        ("tab_strip", theme.tab_strip),
        ("control", theme.control),
        ("control_hover", theme.control_hover),
        ("badge", theme.badge),
        ("border", theme.border),
        ("text", theme.text),
        ("text_muted", theme.text_muted),
        ("text_faint", theme.text_faint),
        ("accent", theme.accent),
        ("accent_hover", theme.accent_hover),
        ("accent_text", theme.accent_text),
        ("on_accent", theme.on_accent),
        ("selection", theme.selection),
        ("highlight", theme.highlight),
        ("error", theme.error),
        ("warning", theme.warning),
        ("success", theme.success),
        ("scrim", theme.scrim),
        ("shadow", theme.shadow),
        ("graph_node", theme.graph_node),
        ("graph_node_unresolved", theme.graph_node_unresolved),
        ("graph_node_tag", theme.graph_node_tag),
        ("graph_node_attachment", theme.graph_node_attachment),
        ("graph_node_focused", theme.graph_node_focused),
        ("graph_edge", theme.graph_edge),
        ("graph_edge_highlight", theme.graph_edge_highlight),
        ("graph_text", theme.graph_text),
        ("canvas_dot", theme.canvas_dot),
        ("canvas_card_border", theme.canvas_card_border),
    ];
    let canvas_names = ["canvas 1", "canvas 2", "canvas 3", "canvas 4", "canvas 5", "canvas 6"];

    div().flex().flex_wrap().gap_2().children(
        colors.into_iter().chain(canvas_names.into_iter().zip(theme.canvas_colors)).map(move |(name, color)| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .w(px(170.0))
                .child(
                    div().flex_none().size(px(16.0)).rounded(RADIUS_S).bg(color).border_1().border_color(theme.border),
                )
                .child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_muted).child(name))
        }),
    )
}

/// Normal, muted, faint and accent text on the background and on the surface.
fn type_samples(theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .text_size(FONT_TEXT)
        .line_height(px(f32::from(FONT_TEXT) * LINE_HEIGHT_TEXT))
        .child(type_sample(theme, theme.background))
        .child(type_sample(theme, theme.surface))
}

fn type_sample(theme: &Theme, background: Hsla) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .gap_4()
        .p_2()
        .rounded(RADIUS_M)
        .bg(background)
        .child(div().text_color(theme.text).child("normal"))
        .child(div().text_color(theme.text_muted).child("muted"))
        .child(div().text_color(theme.text_faint).child("faint"))
        .child(div().text_color(theme.accent_text).child("accent"))
}

/// The metrics of the contract: the three radii and the four font sizes.
fn metrics(theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .items_end()
        .gap_3()
        .child(radius(theme, RADIUS_S, "RADIUS_S"))
        .child(radius(theme, RADIUS_M, "RADIUS_M"))
        .child(radius(theme, RADIUS_L, "RADIUS_L"))
        .child(sized(theme, FONT_UI_SMALLER, "FONT_UI_SMALLER"))
        .child(sized(theme, FONT_UI_SMALL, "FONT_UI_SMALL"))
        .child(sized(theme, FONT_UI_MEDIUM, "FONT_UI_MEDIUM"))
        .child(sized(theme, FONT_TEXT, "FONT_TEXT"))
}

fn radius(theme: &Theme, radius: Pixels, name: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(div().size(px(32.0)).rounded(radius).bg(theme.control).border_1().border_color(theme.border))
        .child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_muted).child(name))
}

fn sized(theme: &Theme, size: Pixels, name: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(size).child("Aa"))
        .child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_muted).child(name))
}

/// A plain button, a hovered plain button and an accent button.
fn buttons(theme: &Theme) -> impl IntoElement {
    let button = |background: Hsla, text: Hsla, label: &'static str| {
        div().px_3().py_1().rounded(RADIUS_S).bg(background).text_color(text).child(label)
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(button(theme.control, theme.text, "Plain"))
        .child(button(theme.control_hover, theme.text, "Hovered"))
        .child(button(theme.accent, theme.on_accent, "Accent"))
}

fn selected_row(theme: &Theme) -> impl IntoElement {
    div()
        .w_full()
        .px_3()
        .py_1()
        .rounded(RADIUS_S)
        .bg(theme.surface_hover)
        .text_color(theme.text)
        .child("A selected row")
}

/// The six JSON Canvas presets: border in the colour at 70 %, fill at 7 %.
fn canvas_cards(theme: &Theme) -> impl IntoElement {
    div().flex().gap_2().children(theme.canvas_colors.into_iter().enumerate().map(|(index, color)| {
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(80.0))
            .rounded(RADIUS_M)
            .bg(color.opacity(0.07))
            .border_1()
            .border_color(color.opacity(0.7))
            .text_color(color)
            .child((index + 1).to_string())
    }))
}

/// The eight hues of the palette, each with its name.
fn hues(theme: &Theme) -> impl IntoElement {
    div().flex().flex_wrap().gap_2().children(Hue::ALL.into_iter().map(move |hue| {
        let color = theme.hue(hue);
        div()
            .flex()
            .items_center()
            .gap_2()
            .w(px(170.0))
            .child(div().flex_none().size(px(16.0)).rounded(RADIUS_S).bg(color))
            .child(div().text_size(FONT_UI_SMALLER).text_color(theme.text_muted).child(hue.as_str()))
    }))
}

/// Every icon of the set, in a grid.
fn icon_grid(theme: &Theme) -> impl IntoElement {
    div().flex().flex_wrap().gap_1().children(IconName::ALL.iter().map(move |&name| {
        div().flex().items_center().justify_center().size(ICON_SIZE).child(icon(name).text_color(theme.text_muted))
    }))
}

fn main() {
    let seconds: Option<u64> = std::env::args().nth(1).and_then(|argument| argument.parse().ok());

    Application::new().with_assets(Assets).run(move |cx: &mut App| {
        init(cx);
        eprintln!("gallery example: dark on the left, light on the right");

        // Without an argument the window stays; with one it closes itself and
        // the user keeps working in their own window.
        if let Some(seconds) = seconds {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                let _ = cx.update(|app| app.quit());
            })
            .detach();
        }

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivine ui gallery".into()), ..Default::default() }),
            ..Default::default()
        };
        if let Err(error) = cx.open_window(options, |_, cx| cx.new(|_| Gallery)) {
            eprintln!("gallery example: cannot open the window: {error}");
            cx.quit();
        }
    });
}
