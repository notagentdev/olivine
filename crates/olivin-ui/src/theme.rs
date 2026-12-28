//! The theme bases and the mode that picks a theme file.

use std::sync::LazyLock;

use gpui::{App, Global, Hsla, Task, WindowAppearance, rgb};

mod files;
mod roles;
mod watch;

pub use files::{ThemeCatalog, ThemeFault};
pub use roles::OPTIONAL_ROLES;

/// Which of the two themes a window is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}

impl From<WindowAppearance> for Appearance {
    /// The system's appearance as one of the two themes: a vibrant window is
    /// still light or dark.
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
        }
    }
}

/// What the user picked: one theme, or the one the system uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
    Named(String),
}

impl ThemeMode {
    pub fn as_str(&self) -> &str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Named(name) => name,
        }
    }

    /// Picks a built-in theme or system mode by name.
    pub fn from_name(name: &str) -> Option<Self> {
        DEFAULT_CATALOG.find_mode(name)
    }
}

/// One of the eight colours of [`Theme::palette`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hue {
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Purple,
    Pink,
}

impl Hue {
    /// Every hue, the order of [`Theme::palette`].
    pub const ALL: [Hue; 8] =
        [Hue::Red, Hue::Orange, Hue::Yellow, Hue::Green, Hue::Cyan, Hue::Blue, Hue::Purple, Hue::Pink];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Cyan => "cyan",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
        }
    }

    /// The named hue, ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|hue| hue.as_str().eq_ignore_ascii_case(name))
    }
}

/// The colours of the app. Read it with [`theme`]; never hard-code colours in
/// a view.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Which of the two this is.
    pub appearance: Appearance,
    /// Page: editor, graph, whiteboard.
    pub background: Hsla,
    /// Sidebars, menus, popovers, the status bar.
    pub surface: Hsla,
    /// A hovered or selected row.
    pub surface_hover: Hsla,
    /// Behind the tabs and the window header.
    pub tab_strip: Hsla,
    /// A plain button, a pressed toolbar button.
    pub control: Hsla,
    /// A hovered plain button.
    pub control_hover: Hsla,
    /// Small labels such as a file type.
    pub badge: Hsla,
    /// Every divider and outline.
    pub border: Hsla,
    /// Normal text.
    pub text: Hsla,
    /// Secondary text, icons at rest.
    pub text_muted: Hsla,
    /// Markdown markup, placeholders, card labels.
    pub text_faint: Hsla,
    /// Filled accent: default button, checked box, active mark.
    pub accent: Hsla,
    /// The filled accent, hovered.
    pub accent_hover: Hsla,
    /// Links, tags, an active icon.
    pub accent_text: Hsla,
    /// Text and icons on [`Theme::accent`].
    pub on_accent: Hsla,
    /// Selected text.
    pub selection: Hsla,
    /// A search match in text.
    pub highlight: Hsla,
    pub error: Hsla,
    pub warning: Hsla,
    pub success: Hsla,
    /// Behind a modal.
    pub scrim: Hsla,
    /// The shadow of a menu or modal.
    pub shadow: Hsla,
    /// A note.
    pub graph_node: Hsla,
    /// A link target that does not exist.
    pub graph_node_unresolved: Hsla,
    /// A tag.
    pub graph_node_tag: Hsla,
    /// A file that is not a note.
    pub graph_node_attachment: Hsla,
    /// The hovered node and its neighbours.
    pub graph_node_focused: Hsla,
    pub graph_edge: Hsla,
    /// Edges of the hovered node.
    pub graph_edge_highlight: Hsla,
    /// Node labels.
    pub graph_text: Hsla,
    /// The dot grid of a whiteboard.
    pub canvas_dot: Hsla,
    /// A card without a colour.
    pub canvas_card_border: Hsla,
    /// Presets 1 to 6: red, orange, yellow, green, cyan, purple.
    pub canvas_colors: [Hsla; 6],
    /// The eight hues, in the order of [`Hue::ALL`].
    pub palette: [Hsla; 8],
    /// Markdown in a note: the roles `md…` of a theme file.
    pub markdown: MarkdownColours,
    /// Code: the roles `syntax…` of a theme file.
    pub syntax: SyntaxColours,
    /// The Markdown roles the theme file set, so a new accent keeps them.
    markdown_from_file: u16,
    /// The code roles the theme file set, so a new accent keeps them.
    syntax_from_file: u16,
}

/// The colours of Markdown, the roles `md…` of a theme file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MarkdownColours {
    pub heading: Hsla,
    pub link: Hsla,
    /// The address of a link, where it is shown.
    pub link_url: Hsla,
    /// Inline code.
    pub code: Hsla,
    /// The text of a code block that has no language.
    pub code_block: Hsla,
    pub code_block_border: Hsla,
    pub quote: Hsla,
    /// The bar beside a quote.
    pub quote_border: Hsla,
    /// A horizontal rule.
    pub hr: Hsla,
    pub list_bullet: Hsla,
}

/// The colours of code, the roles `syntax…` of a theme file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SyntaxColours {
    pub comment: Hsla,
    pub keyword: Hsla,
    pub function: Hsla,
    pub variable: Hsla,
    pub string: Hsla,
    pub number: Hsla,
    pub type_name: Hsla,
    pub operator: Hsla,
    pub punctuation: Hsla,
}

impl Global for Theme {}

impl Theme {
    pub fn dark() -> Self {
        Self {
            appearance: Appearance::Dark,
            background: rgb(0x1e1e1e).into(),
            surface: rgb(0x262626).into(),
            surface_hover: rgb(0x343434).into(),
            tab_strip: rgb(0x363636).into(),
            control: rgb(0x2d2d2d).into(),
            control_hover: rgb(0x363636).into(),
            badge: rgb(0x424242).into(),
            border: rgb(0x363636).into(),
            text: rgb(0xdadada).into(),
            text_muted: rgb(0xb3b3b3).into(),
            text_faint: rgb(0x666666).into(),
            accent: rgb(0xa5c848).into(),
            accent_hover: rgb(0xacd35c).into(),
            accent_text: rgb(0xacd35c).into(),
            on_accent: rgb(0x1e1e1e).into(),
            selection: faded(0xa5c848, 0.3),
            highlight: faded(0xe0de71, 0.35),
            error: rgb(0xfb464c).into(),
            warning: rgb(0xe9973f).into(),
            success: rgb(0x44cf6e).into(),
            scrim: Hsla::black().opacity(0.5),
            shadow: Hsla::black().opacity(0.45),
            graph_node: rgb(0xb3b3b3).into(),
            graph_node_unresolved: rgb(0x666666).into(),
            graph_node_tag: rgb(0xa882ff).into(),
            graph_node_attachment: rgb(0xe0de71).into(),
            graph_node_focused: rgb(0xacd35c).into(),
            graph_edge: rgb(0x3f3f3f).into(),
            graph_edge_highlight: rgb(0xa5c848).into(),
            graph_text: rgb(0xdadada).into(),
            canvas_dot: rgb(0x363636).into(),
            canvas_card_border: rgb(0x555555).into(),
            canvas_colors: [
                rgb(0xfb464c).into(),
                rgb(0xe9973f).into(),
                rgb(0xe0de71).into(),
                rgb(0x44cf6e).into(),
                rgb(0x53dfdd).into(),
                rgb(0xa882ff).into(),
            ],
            palette: [
                rgb(0xfb464c).into(),
                rgb(0xe9973f).into(),
                rgb(0xe0de71).into(),
                rgb(0x44cf6e).into(),
                rgb(0x53dfdd).into(),
                rgb(0x027aff).into(),
                rgb(0xa882ff).into(),
                rgb(0xfa99cd).into(),
            ],
            markdown: MarkdownColours::default(),
            syntax: SyntaxColours::default(),
            markdown_from_file: 0,
            syntax_from_file: 0,
        }
        .derived()
    }

    pub fn light() -> Self {
        Self {
            appearance: Appearance::Light,
            background: rgb(0xffffff).into(),
            surface: rgb(0xf6f6f6).into(),
            surface_hover: rgb(0xe6e6e6).into(),
            tab_strip: rgb(0xfcfcfc).into(),
            control: rgb(0xeeeeee).into(),
            control_hover: rgb(0xe0e0e0).into(),
            badge: rgb(0xd6d6d6).into(),
            border: rgb(0xe0e0e0).into(),
            text: rgb(0x222222).into(),
            text_muted: rgb(0x5c5c5c).into(),
            text_faint: rgb(0xababab).into(),
            accent: rgb(0x4c6928).into(),
            accent_hover: rgb(0x5a7a2e).into(),
            accent_text: rgb(0x4c6928).into(),
            on_accent: rgb(0xffffff).into(),
            selection: faded(0x4c6928, 0.25),
            highlight: rgb(0xf7f8a5).into(),
            error: rgb(0xe93147).into(),
            warning: rgb(0xec7500).into(),
            success: rgb(0x08b94e).into(),
            scrim: Hsla::black().opacity(0.3),
            shadow: Hsla::black().opacity(0.15),
            graph_node: rgb(0x5c5c5c).into(),
            graph_node_unresolved: rgb(0xababab).into(),
            graph_node_tag: rgb(0x7852ee).into(),
            graph_node_attachment: rgb(0xe0ac00).into(),
            graph_node_focused: rgb(0x4c6928).into(),
            graph_edge: rgb(0xdadada).into(),
            graph_edge_highlight: rgb(0x4c6928).into(),
            graph_text: rgb(0x222222).into(),
            canvas_dot: rgb(0xc0c0c0).into(),
            canvas_card_border: rgb(0xbdbdbd).into(),
            canvas_colors: [
                rgb(0xe93147).into(),
                rgb(0xec7500).into(),
                rgb(0xe0ac00).into(),
                rgb(0x08b94e).into(),
                rgb(0x00bfbc).into(),
                rgb(0x7852ee).into(),
            ],
            palette: [
                rgb(0xe93147).into(),
                rgb(0xec7500).into(),
                rgb(0xe0ac00).into(),
                rgb(0x08b94e).into(),
                rgb(0x00bfbc).into(),
                rgb(0x086ddd).into(),
                rgb(0x7852ee).into(),
                rgb(0xd53984).into(),
            ],
            markdown: MarkdownColours::default(),
            syntax: SyntaxColours::default(),
            markdown_from_file: 0,
            syntax_from_file: 0,
        }
        .derived()
    }

    pub fn for_appearance(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Dark => Self::dark(),
            Appearance::Light => Self::light(),
        }
    }

    /// This theme with the Markdown and code colours derived from its other
    /// fields, as the editor coloured them before theme files had a say: text
    /// colours that do not read on the page are moved until they do.
    pub(crate) fn derived(mut self) -> Self {
        let readable = |color| self.readable(color);
        let mut markdown = MarkdownColours {
            heading: readable(self.text),
            link: readable(self.accent_text),
            link_url: readable(self.text_faint),
            code: readable(self.text),
            code_block: readable(self.text),
            // A code block is drawn without a frame; a theme file adds one.
            code_block_border: Hsla::transparent_black(),
            quote: readable(self.text_muted),
            quote_border: self.accent,
            hr: self.border,
            list_bullet: self.text_faint,
        };
        let mut syntax = SyntaxColours {
            comment: readable(self.text_faint),
            keyword: readable(self.hue(Hue::Pink)),
            function: readable(self.hue(Hue::Yellow)),
            variable: readable(self.hue(Hue::Cyan)),
            string: readable(self.hue(Hue::Green)),
            number: readable(self.hue(Hue::Purple)),
            type_name: readable(self.hue(Hue::Red)),
            operator: readable(self.text_muted),
            punctuation: readable(self.text_muted),
        };
        // A role the theme file set keeps the colour of the file.
        for (index, field) in roles::MARKDOWN.iter().enumerate() {
            if roles::is_set(self.markdown_from_file, index) {
                field.set(&mut markdown, field.get(&self.markdown));
            }
        }
        for (index, field) in roles::SYNTAX.iter().enumerate() {
            if roles::is_set(self.syntax_from_file, index) {
                field.set(&mut syntax, field.get(&self.syntax));
            }
        }
        self.markdown = markdown;
        self.syntax = syntax;
        self
    }

    /// Preset `1` to `6`, the colours of JSON Canvas; `None` outside that.
    pub fn canvas_color(&self, preset: u8) -> Option<Hsla> {
        self.canvas_colors.get(usize::from(preset).checked_sub(1)?).copied()
    }

    /// The colour of `hue`.
    pub fn hue(&self, hue: Hue) -> Hsla {
        let [red, orange, yellow, green, cyan, blue, purple, pink] = self.palette;
        match hue {
            Hue::Red => red,
            Hue::Orange => orange,
            Hue::Yellow => yellow,
            Hue::Green => green,
            Hue::Cyan => cyan,
            Hue::Blue => blue,
            Hue::Purple => purple,
            Hue::Pink => pink,
        }
    }

    /// This theme with the accent `hue`: the four accent fields are replaced,
    /// nothing else.
    pub fn with_accent(&self, hue: Hue) -> Theme {
        let accent = self.hue(hue);
        // Black or white, whichever reads better on the accent.
        let (on_accent, shift) = if contrast(Hsla::black(), accent) >= contrast(Hsla::white(), accent) {
            (Hsla::black(), 0.05)
        } else {
            (Hsla::white(), -0.05)
        };
        // The hover moves away from the text on the accent.
        let accent_hover = Hsla { l: (accent.l + shift).clamp(0.0, 1.0), ..accent };
        // The two Markdown colours that take from the accent follow it, unless
        // the theme file chose them itself.
        let from_file =
            |role: &str| roles::markdown_index(role).is_some_and(|index| roles::is_set(self.markdown_from_file, index));
        let mut theme = Theme { accent, on_accent, accent_hover, accent_text: self.readable(accent), ..self.clone() };
        if !from_file("mdLink") {
            theme.markdown.link = theme.readable(theme.accent_text);
        }
        if !from_file("mdQuoteBorder") {
            theme.markdown.quote_border = accent;
        }
        theme
    }

    /// `accent` moved in steps of 0.02 towards the lightness of the text until it
    /// reads on the page, at most as far as the text itself.
    pub(crate) fn readable(&self, accent: Hsla) -> Hsla {
        let delta = self.text.l - accent.l;
        let steps = (delta.abs() / 0.02).ceil();
        let mut accent_text = accent;
        let mut step = 0.0;
        while contrast(accent_text, self.background) < 4.5 && step < steps {
            step += 1.0;
            accent_text.l = accent.l + (step * 0.02).min(delta.abs()).copysign(delta);
        }
        accent_text
    }
}

/// A palette colour at `alpha`, for the ones the contract fades.
fn faded(hex: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(hex)).opacity(alpha)
}

/// The mode the user picked, so [`system_appearance_changed`] knows whether to
/// re-resolve.
struct CurrentMode(ThemeMode);

impl Global for CurrentMode {}

/// The accent the user picked, so [`install`] keeps it while the theme changes.
struct CurrentAccent(Option<Hue>);

impl Global for CurrentAccent {}

static DEFAULT_CATALOG: LazyLock<ThemeCatalog> = LazyLock::new(ThemeCatalog::default);
static DEFAULT_THEME: LazyLock<Theme> =
    LazyLock::new(|| DEFAULT_CATALOG.get("dark").cloned().unwrap_or_else(Theme::dark));

/// Installs the theme. Call once at startup.
pub fn init(cx: &mut App) {
    cx.set_global(DEFAULT_THEME.clone());
    cx.set_global(CurrentMode(ThemeMode::Dark));
}

/// The startup catalog; until the app supplies one, only built-ins are available.
pub fn theme_catalog(cx: &App) -> &ThemeCatalog {
    cx.try_global::<ThemeCatalog>().unwrap_or(&DEFAULT_CATALOG)
}

/// The current theme; the dark theme if [`init`] was not called.
pub fn theme(cx: &App) -> &Theme {
    cx.try_global::<Theme>().unwrap_or(&DEFAULT_THEME)
}

pub fn theme_mode(cx: &App) -> ThemeMode {
    cx.try_global::<CurrentMode>().map(|mode| mode.0.clone()).unwrap_or(ThemeMode::Dark)
}

/// The accent the user picked; `None` is the accent of the theme.
pub fn accent(cx: &App) -> Option<Hue> {
    cx.try_global::<CurrentAccent>().and_then(|accent| accent.0)
}

/// Picks the accent and redraws every window. `None` gives the accent of the
/// theme back.
pub fn set_accent(accent: Option<Hue>, cx: &mut App) {
    if self::accent(cx) == accent {
        return;
    }
    cx.set_global(CurrentAccent(accent));
    let mode = theme_mode(cx);
    install(resolved(&mode, cx.window_appearance()), cx);
}

/// Picks a theme. [`ThemeMode::System`] follows the system's appearance.
pub fn set_theme_mode(mode: ThemeMode, cx: &mut App) {
    let mode = theme_catalog(cx).mode(mode.as_str());
    install(resolved(&mode, cx.window_appearance()), cx);
    cx.set_global(CurrentMode(mode));
}

/// Follows the system when the mode is [`ThemeMode::System`], and does nothing
/// otherwise.
pub fn system_appearance_changed(appearance: WindowAppearance, cx: &mut App) {
    if theme_mode(cx) != ThemeMode::System {
        return;
    }
    install(resolved(&ThemeMode::System, appearance), cx);
}

fn resolved(mode: &ThemeMode, appearance: WindowAppearance) -> &str {
    match mode {
        ThemeMode::System => match Appearance::from(appearance) {
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        },
        _ => mode.as_str(),
    }
}

/// Swaps the theme and redraws every window in it.
fn install(name: &str, cx: &mut App) {
    let theme = theme_catalog(cx).get(name).unwrap_or(&DEFAULT_THEME).clone();
    let theme = match accent(cx) {
        Some(hue) => theme.with_accent(hue),
        None => theme,
    };
    cx.set_global(theme);
    // The watch belongs to the folder the catalog names. An app that sets its
    // catalog after it made a window, or a test that replaces one, still gets
    // the watch on the first theme it picks.
    watch_theme_files(cx);
    cx.refresh_windows();
}

/// Keeps the watch on the folder of theme files alive for the life of the app.
struct ThemeWatcher {
    _watcher: notify::RecommendedWatcher,
    _task: Task<()>,
}

impl Global for ThemeWatcher {}

/// How long saves keep arriving as one reload.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(50);

/// Re-reads the folder of theme files and draws the theme again in every
/// window, so a theme file that was just saved shows at once.
///
/// A file that no longer parses keeps the theme it had; its fault waits in
/// [`ThemeCatalog::faults`].
pub fn reload_themes(cx: &mut App) {
    if let Some(mut catalog) = cx.try_global::<ThemeCatalog>().cloned() {
        if catalog.folder().is_some() {
            catalog.refresh();
            cx.set_global(catalog);
        }
    }
    let mode = theme_mode(cx);
    install(resolved(&mode, cx.window_appearance()), cx);
}

/// Follows the folder of theme files: a save reloads the themes.
///
/// Call once, after the catalog was given to [`App::set_global`]. Does nothing
/// on the second call, and nothing at all when the catalog has no folder.
pub fn watch_theme_files(cx: &mut App) {
    if cx.has_global::<ThemeWatcher>() {
        return;
    }
    let Some(folder) = theme_catalog(cx).folder().map(std::path::Path::to_path_buf) else {
        return;
    };
    // A watch on a folder that is not there hears nothing. The folder of the
    // app's themes may not exist yet; it is made now, so that the theme made
    // later is a file in a folder already watched.
    let _ = std::fs::create_dir_all(&folder);
    let (sender, receiver) = async_channel::unbounded();
    // The callback runs on the thread of the watch: hand the save over, nothing more.
    let Some(watcher) = watch::watch(&folder, move || {
        let _ = sender.send_blocking(());
    }) else {
        return;
    };
    let task = cx.spawn(async move |cx| {
        while receiver.recv().await.is_ok() {
            // An editor writes a file in more than one step: one reload per save.
            cx.background_executor().timer(SETTLE).await;
            while receiver.try_recv().is_ok() {}
            // Fails only when the app is gone, and then the task goes with it.
            if cx.update(reload_themes).is_err() {
                return;
            }
        }
    });
    cx.set_global(ThemeWatcher { _watcher: watcher, _task: task });
}

/// Keeps a watch on a folder alive for as long as it is held.
pub struct FolderWatch {
    _watcher: notify::RecommendedWatcher,
    _task: Task<()>,
}

/// Follows a folder: when a file in it is saved, `changed` runs on the app,
/// once per save.
///
/// The folder is made when it is not there, so that a file written into it
/// later is written into a folder that is already watched. `None` when the
/// folder cannot be watched: the files still load, they just do not follow a
/// save by themselves.
pub fn watch_folder(
    folder: &std::path::Path,
    cx: &mut App,
    changed: impl Fn(&mut App) + 'static,
) -> Option<FolderWatch> {
    let _ = std::fs::create_dir_all(folder);
    let (sender, receiver) = async_channel::unbounded();
    // The callback runs on the thread of the watch: hand the save over, nothing more.
    let watcher = watch::watch(folder, move || {
        let _ = sender.send_blocking(());
    })?;
    let task = cx.spawn(async move |cx| {
        while receiver.recv().await.is_ok() {
            // An editor writes a file in more than one step: one call per save.
            cx.background_executor().timer(SETTLE).await;
            while receiver.try_recv().is_ok() {}
            // Fails only when the app is gone, and then the task goes with it.
            if cx.update(&changed).is_err() {
                return;
            }
        }
    });
    Some(FolderWatch { _watcher: watcher, _task: task })
}

/// The WCAG contrast ratio of two opaque colours, 1.0 to 21.0.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (one, other) = (luminance(a), luminance(b));
    let (lighter, darker) = if one > other { (one, other) } else { (other, one) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Relative luminance, WCAG 2.x: sRGB channels back to linear light, weighted.
fn luminance(color: Hsla) -> f32 {
    let color = color.to_rgb();
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn linear(channel: f32) -> f32 {
    if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
}

#[cfg(test)]
mod tests {
    use gpui::{Hsla, rgb};

    use super::*;

    fn hex(value: u32) -> Hsla {
        rgb(value).into()
    }

    fn close(one: f32, other: f32) -> bool {
        (one - other).abs() < 1e-4
    }

    #[test]
    fn both_themes_keep_their_text_readable() {
        for theme in [Theme::dark(), Theme::light()] {
            for background in [theme.background, theme.surface] {
                assert!(contrast(theme.text, background) >= 7.0, "{theme:?}");
                assert!(contrast(theme.text_muted, background) >= 4.5, "{theme:?}");
                assert!(contrast(theme.accent_text, background) >= 4.5, "{theme:?}");
            }
            assert!(contrast(theme.text_muted, theme.surface_hover) >= 4.5, "{theme:?}");
            assert!(contrast(theme.on_accent, theme.accent) >= 4.5, "{theme:?}");
            assert!(contrast(theme.on_accent, theme.accent_hover) >= 4.5, "{theme:?}");
        }
    }

    /// Every colour of a theme, so a test can compare the two.
    fn palette(theme: &Theme) -> Vec<(&'static str, Hsla)> {
        let mut colors = vec![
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
        colors.extend(canvas_names.into_iter().zip(theme.canvas_colors));
        colors
    }

    #[test]
    fn a_theme_uses_the_palette_of_the_contract() {
        let dark = Theme::dark();
        assert_eq!(dark.background, hex(0x1e1e1e));
        assert_eq!(dark.surface, hex(0x262626));
        assert_eq!(dark.border, hex(0x363636));
        assert_eq!(dark.text, hex(0xdadada));
        assert_eq!(dark.accent, hex(0xa5c848));
        assert_eq!(
            dark.canvas_colors,
            [hex(0xfb464c), hex(0xe9973f), hex(0xe0de71), hex(0x44cf6e), hex(0x53dfdd), hex(0xa882ff)]
        );

        let light = Theme::light();
        assert_eq!(light.background, hex(0xffffff));
        assert_eq!(light.surface, hex(0xf6f6f6));
        assert_eq!(light.border, hex(0xe0e0e0));
        assert_eq!(light.text, hex(0x222222));
        assert_eq!(light.accent, hex(0x4c6928));
        assert_eq!(
            light.canvas_colors,
            [hex(0xe93147), hex(0xec7500), hex(0xe0ac00), hex(0x08b94e), hex(0x00bfbc), hex(0x7852ee)]
        );
    }

    #[test]
    fn the_two_themes_share_no_colour() {
        let dark = palette(&Theme::dark());
        let light = palette(&Theme::light());
        assert_eq!(dark.len(), light.len());

        for ((name, one), (other_name, other)) in dark.iter().zip(&light) {
            assert_eq!(name, other_name);
            assert_ne!(one, other, "{name} is the same in both themes");
        }
    }

    #[test]
    fn a_theme_knows_which_one_it_is() {
        assert_eq!(Theme::dark().appearance, Appearance::Dark);
        assert_eq!(Theme::light().appearance, Appearance::Light);
        assert_eq!(Theme::for_appearance(Appearance::Light), Theme::light());
        assert_eq!(Theme::for_appearance(Appearance::Dark), Theme::dark());
    }

    #[test]
    fn the_faded_colours_are_their_colour_at_an_alpha() {
        let dark = Theme::dark();
        assert!(close(dark.selection.a, 0.3));
        assert!(close(dark.highlight.a, 0.35));
        assert!(close(dark.scrim.a, 0.5));
        assert!(close(dark.shadow.a, 0.45));
        assert_eq!(dark.selection.alpha(1.0), dark.accent);
        assert_eq!(dark.highlight.alpha(1.0), hex(0xe0de71));
        assert_eq!(dark.scrim.alpha(1.0), Hsla::black());

        let light = Theme::light();
        assert!(close(light.selection.a, 0.25));
        assert_eq!(light.selection.alpha(1.0), light.accent);
        assert_eq!(light.highlight, hex(0xf7f8a5));
        assert!(close(light.scrim.a, 0.3));
        assert!(close(light.shadow.a, 0.15));
    }

    #[test]
    fn the_canvas_presets_are_one_to_six() {
        let theme = Theme::light();
        assert_eq!(theme.canvas_color(0), None);
        assert_eq!(theme.canvas_color(7), None);
        assert_eq!(theme.canvas_color(255), None);
        for (index, color) in theme.canvas_colors.iter().enumerate() {
            let preset = u8::try_from(index + 1).expect("six presets fit");
            assert_eq!(theme.canvas_color(preset), Some(*color));
        }
        assert_eq!(theme.canvas_color(1), Some(hex(0xe93147)));
        assert_eq!(theme.canvas_color(6), Some(hex(0x7852ee)));
        assert_eq!(Theme::dark().canvas_color(1), Some(hex(0xfb464c)));
    }

    #[test]
    fn the_mode_names_are_the_ones_written_to_settings() {
        for mode in [ThemeMode::System, ThemeMode::Dark, ThemeMode::Light] {
            assert_eq!(ThemeMode::from_name(mode.as_str()), Some(mode));
        }
        assert_eq!(ThemeMode::from_name("dark"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::from_name("Dark"), None);
        assert_eq!(ThemeMode::from_name(""), None);
    }

    #[test]
    fn system_mode_resolves_to_the_systems_appearance() {
        for appearance in [
            WindowAppearance::Light,
            WindowAppearance::VibrantLight,
            WindowAppearance::Dark,
            WindowAppearance::VibrantDark,
        ] {
            let system = if Appearance::from(appearance) == Appearance::Light { "light" } else { "dark" };
            assert_eq!(resolved(&ThemeMode::System, appearance), system);
            assert_eq!(resolved(&ThemeMode::Dark, appearance), "dark");
            assert_eq!(resolved(&ThemeMode::Light, appearance), "light");
            assert_eq!(resolved(&ThemeMode::Named("dracula".into()), appearance), "dracula");
        }
        assert_eq!(Appearance::from(WindowAppearance::VibrantLight), Appearance::Light);
        assert_eq!(Appearance::from(WindowAppearance::VibrantDark), Appearance::Dark);
    }

    #[test]
    fn the_palette_is_the_eight_documented_colours() {
        assert_eq!(
            Theme::dark().palette,
            [
                hex(0xfb464c),
                hex(0xe9973f),
                hex(0xe0de71),
                hex(0x44cf6e),
                hex(0x53dfdd),
                hex(0x027aff),
                hex(0xa882ff),
                hex(0xfa99cd),
            ]
        );
        assert_eq!(
            Theme::light().palette,
            [
                hex(0xe93147),
                hex(0xec7500),
                hex(0xe0ac00),
                hex(0x08b94e),
                hex(0x00bfbc),
                hex(0x086ddd),
                hex(0x7852ee),
                hex(0xd53984),
            ]
        );
    }

    #[test]
    fn a_theme_answers_each_hue_with_its_palette_entry() {
        for theme in [Theme::dark(), Theme::light()] {
            for (index, hue) in Hue::ALL.into_iter().enumerate() {
                assert_eq!(Some(theme.hue(hue)), theme.palette.get(index).copied(), "{hue:?}");
            }
        }
        assert_eq!(Theme::dark().hue(Hue::Blue), hex(0x027aff));
        assert_eq!(Theme::light().hue(Hue::Pink), hex(0xd53984));
    }

    #[test]
    fn the_hues_are_eight_different_ones() {
        let hues: std::collections::HashSet<Hue> = Hue::ALL.into_iter().collect();
        assert_eq!(hues.len(), 8);

        for (index, one) in Hue::ALL.into_iter().enumerate() {
            for other in &Hue::ALL[index + 1..] {
                assert_ne!(one, *other);
                assert_ne!(one.as_str(), other.as_str());
                assert_ne!(Theme::dark().hue(one), Theme::dark().hue(*other));
                assert_ne!(Theme::light().hue(one), Theme::light().hue(*other));
            }
        }
    }

    #[test]
    fn the_hue_names_round_trip_and_ignore_case() {
        for hue in Hue::ALL {
            assert_eq!(Hue::from_name(hue.as_str()), Some(hue));
        }
        assert_eq!(Hue::from_name("blue"), Some(Hue::Blue));
        assert_eq!(Hue::from_name("BLUE"), Some(Hue::Blue));
        assert_eq!(Hue::from_name("Pink"), Some(Hue::Pink));
        assert_eq!(Hue::from_name("teal"), None);
        assert_eq!(Hue::from_name(""), None);
    }

    #[test]
    fn an_accent_follows_the_four_rules() {
        // Blue on the dark theme: the accent is the palette's blue, lightness 0.5039,
        // which reads at 4.15 on the page.
        let theme = Theme::dark();
        let accented = theme.with_accent(Hue::Blue);
        assert_eq!(accented.accent, hex(0x027aff));
        // Black on the blue reaches 5.23, white only 4.01.
        assert_eq!(accented.on_accent, Hsla::black());
        // Lighter under black text, by 0.05.
        assert!(close(accented.accent_hover.l, 0.5539216));
        // Steps of 0.02 towards the text stop at the first that reads: 4.62 at 0.5439,
        // while one step less (0.5239) is 4.38.
        assert!(close(accented.accent_text.l, 0.5439216));
        assert!(contrast(accented.accent_text, theme.background) >= 4.5);
        assert!(contrast(Hsla { l: 0.52392155, ..accented.accent }, theme.background) < 4.5);

        // Blue on the light theme reads on the page as it is; white goes on it, so the
        // hover is darker.
        let theme = Theme::light();
        let accented = theme.with_accent(Hue::Blue);
        assert_eq!(accented.accent, hex(0x086ddd));
        assert_eq!(accented.on_accent, Hsla::white());
        assert!(close(accented.accent_hover.l, accented.accent.l - 0.05));
        assert_eq!(accented.accent_text, accented.accent);
    }

    #[test]
    fn every_theme_takes_any_accent_and_keeps_it_readable() {
        let catalog = ThemeCatalog::default();
        for name in catalog.names() {
            let theme = catalog.get(name).expect("a theme the catalog lists");
            for hue in Hue::ALL {
                let accented = theme.with_accent(hue);
                let case = format!("{name} {hue:?}");
                assert_eq!(accented.accent, theme.hue(hue), "{case}");
                assert!(contrast(accented.on_accent, accented.accent) >= 4.5, "{case}");
                assert!(contrast(accented.on_accent, accented.accent_hover) >= 4.5, "{case}");
                assert!(contrast(accented.accent_text, theme.background) >= 4.5, "{case}");
                assert_eq!(accented.palette, theme.palette, "{case}");
                assert_eq!(accented.appearance, theme.appearance, "{case}");

                for ((field, one), (_, other)) in palette(theme).iter().zip(&palette(&accented)) {
                    if !matches!(*field, "accent" | "accent_hover" | "accent_text" | "on_accent") {
                        assert_eq!(one, other, "{case} changed {field}");
                    }
                }
            }
        }
    }

    #[test]
    fn contrast_is_the_ratio_the_browser_reports() {
        let black = Hsla::black();
        let white = hex(0xffffff);
        assert!(close(contrast(black, white), 21.0));
        assert!(close(contrast(white, black), 21.0));
        assert!(close(contrast(white, white), 1.0));
        assert!(close(contrast(hex(0x777777), hex(0x777777)), 1.0));
        // A mid grey on white, the ratio WCAG calculators report.
        assert!(close(contrast(hex(0x777777), white), 4.478));
        let ratio = contrast(hex(0x1e1e1e), hex(0xdadada));
        assert!((1.0..=21.0).contains(&ratio));
        // Green is the brightest channel, blue the dimmest.
        assert!(contrast(hex(0x00ff00), black) > contrast(hex(0xff0000), black));
        assert!(contrast(hex(0xff0000), black) > contrast(hex(0x0000ff), black));
    }

    const SAVED: &str = r##"{
        "name": "saved",
        "vars": {},
        "colors": { "text": "TEXT", "muted": "#999999", "dim": "#777777", "accent": "#8888FF",
            "error": "#D80000", "warning": "#FFD800", "success": "#00D800" },
        "export": { "pageBg": "#101010", "cardBg": "#101010", "infoBg": "#101010" }
    }"##;

    fn saved_folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("olivin-themes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("failed to create the test folder");
        folder
    }

    fn save_theme(folder: &std::path::Path, text: &str) {
        let json = SAVED.replace("TEXT", text);
        std::fs::write(folder.join("saved.json"), json).expect("failed to write the theme file");
    }

    #[gpui::test]
    fn a_saved_theme_file_shows_at_once_and_a_broken_one_keeps_the_last_good(cx: &mut gpui::TestAppContext) {
        let folder = saved_folder("reload");
        save_theme(&folder, "#204060");
        cx.update(|cx| {
            init(cx);
            cx.set_global(ThemeCatalog::load(&folder));
            set_theme_mode(ThemeMode::Named("saved".into()), cx);
        });
        let saved = |cx: &mut gpui::TestAppContext| cx.read(|cx| (theme(cx).background, theme(cx).text));
        let (page, text) = saved(cx);
        assert_eq!(text, hex(0x204060), "the theme file coloured the text");
        assert_eq!(page, hex(0x101010), "and the page");

        // Saved again while the app runs: the new colour is there without a restart.
        save_theme(&folder, "#408060");
        cx.update(reload_themes);
        assert_eq!(saved(cx).1, hex(0x408060));

        // Broken: the last good theme stays, and the fault names the file and line.
        save_theme(&folder, "#0x4080");
        cx.update(reload_themes);
        assert_eq!(saved(cx).1, hex(0x408060), "a broken file keeps the theme it had");
        let faults = cx.read(|cx| theme_catalog(cx).faults().to_vec());
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert_eq!(faults.first().map(|fault| fault.file.as_str()), Some("saved.json"));
        assert_eq!(faults.first().map(|fault| fault.line), Some(4), "{faults:?}");
        assert!(faults.first().is_some_and(|fault| fault.to_string().starts_with("saved.json:4: ")), "{faults:?}");

        // Fixed: the theme follows again.
        save_theme(&folder, "#6080A0");
        cx.update(reload_themes);
        assert_eq!(saved(cx).1, hex(0x6080A0));
        assert!(cx.read(|cx| theme_catalog(cx).faults().is_empty()));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_folder_that_is_not_there_yet_is_made_and_watched(cx: &mut gpui::TestAppContext) {
        // The app names its themes folder before the folder exists; no theme
        // file has been made yet.
        let folder = saved_folder("watched-later");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(!folder.exists());
        cx.update(|cx| {
            init(cx);
            cx.set_global(ThemeCatalog::load(&folder));
            set_theme_mode(ThemeMode::Named("saved".into()), cx);
        });
        // Picking the theme started the watch, and the watch made the folder it
        // needs: a theme made later is not a theme made blind.
        assert!(folder.is_dir(), "the themes folder is made before the watch starts");

        // A file saved into it now shows, with no restart and no reload of ours.
        // The catalog is what says whether the watch read the file: the mode is
        // Dark by now, because naming a theme the folder did not have yet falls
        // back to Dark.
        save_theme(&folder, "#305070");
        let mut text = None;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            cx.executor().advance_clock(std::time::Duration::from_millis(60));
            cx.run_until_parked();
            text = cx.read(|cx| theme_catalog(cx).get("saved").map(|theme| theme.text));
            if text == Some(hex(0x305070)) {
                break;
            }
        }
        assert_eq!(text, Some(hex(0x305070)), "a theme file saved later is seen");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Without a theme file a note draws exactly the colours it drew before the
    /// roles existed: the text, the readable accent, the muted text, the accent,
    /// the border and the faint dot, and no frame around a code block.
    #[test]
    fn a_note_without_a_theme_file_keeps_the_colours_it_draws_with_today() {
        for theme in [Theme::dark(), Theme::light()] {
            let markdown = theme.markdown;
            assert_eq!(markdown.heading, theme.text, "{theme:?}");
            assert_eq!(markdown.code, theme.text, "{theme:?}");
            assert_eq!(markdown.code_block, theme.text, "{theme:?}");
            assert_eq!(markdown.link, theme.accent_text, "{theme:?}");
            assert_eq!(markdown.quote, theme.text_muted, "{theme:?}");
            assert_eq!(markdown.quote_border, theme.accent, "{theme:?}");
            assert_eq!(markdown.hr, theme.border, "{theme:?}");
            assert_eq!(markdown.list_bullet, theme.text_faint, "{theme:?}");
            assert_eq!(markdown.code_block_border, Hsla::transparent_black(), "{theme:?}");
            assert!(contrast(markdown.link_url, theme.background) >= 4.5, "{theme:?}");

            // Code keeps the hues it always had; the two faint roles are lifted
            // to read on the page.
            let syntax = theme.syntax;
            assert_eq!(syntax.comment, theme.readable(theme.text_faint), "{theme:?}");
            let hue = |hue| theme.readable(theme.hue(hue));
            assert_eq!(syntax.keyword, hue(Hue::Pink), "{theme:?}");
            assert_eq!(syntax.function, hue(Hue::Yellow), "{theme:?}");
            assert_eq!(syntax.variable, hue(Hue::Cyan), "{theme:?}");
            assert_eq!(syntax.string, hue(Hue::Green), "{theme:?}");
            assert_eq!(syntax.number, hue(Hue::Purple), "{theme:?}");
            assert_eq!(syntax.type_name, hue(Hue::Red), "{theme:?}");
            assert_eq!(syntax.operator, theme.readable(theme.text_muted), "{theme:?}");
            assert_eq!(syntax.punctuation, theme.readable(theme.text_muted), "{theme:?}");
        }
    }
}
