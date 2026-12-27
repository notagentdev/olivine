//! The embedded Codicon set, the [`Assets`] source that serves it, and the
//! three ways a view uses it: an [`icon`], an [`icon_button`] and a
//! [`tooltip`].

use std::borrow::Cow;

use gpui::prelude::*;
use gpui::{
    AnyView, App, AssetSource, Context, Div, ElementId, Pixels, Render, SharedString, Stateful, Svg, Window, div, px,
    svg,
};

use crate::{FONT_UI_SMALL, ICON_SIZE, RADIUS_S, theme};

/// The group `icon_button` styles its icon through, so the icon takes the
/// hover colour of the whole button and not only of its middle.
const HOVER_GROUP: &str = "icon-button";

const BUTTON_SIZE: Pixels = px(26.);

macro_rules! icons {
    ($(($file:literal => $variant:ident)),* $(,)?) => {
        /// Every icon in `assets/icons`, one variant per file, named after it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum IconName {
            $($variant),*
        }

        impl IconName {
            /// Every icon, in file-name order.
            pub const ALL: &'static [IconName] = &[$(IconName::$variant),*];

            /// The path [`Assets`] serves this icon at: `icons/search.svg`.
            pub fn path(self) -> &'static str {
                match self {
                    $(IconName::$variant => concat!("icons/", $file, ".svg")),*
                }
            }

            /// The SVG itself, `include_bytes!`d, so no icon can go missing.
            fn bytes(self) -> &'static [u8] {
                match self {
                    $(IconName::$variant => include_bytes!(concat!("../assets/icons/", $file, ".svg"))),*
                }
            }
        }
    };
}

icons![
    ("add" => Add),
    ("archive" => Archive),
    ("arrow-down" => ArrowDown),
    ("arrow-left" => ArrowLeft),
    ("arrow-right" => ArrowRight),
    ("arrow-swap" => ArrowSwap),
    ("arrow-up" => ArrowUp),
    ("bold" => Bold),
    ("book" => Book),
    ("bell" => Bell),
    ("bookmark" => Bookmark),
    ("bug" => Bug),
    ("calendar" => Calendar),
    ("case-sensitive" => CaseSensitive),
    ("check" => Check),
    ("checklist" => Checklist),
    ("chevron-down" => ChevronDown),
    ("chevron-left" => ChevronLeft),
    ("chevron-right" => ChevronRight),
    ("chevron-up" => ChevronUp),
    ("chip" => Chip),
    ("circle-filled" => CircleFilled),
    ("circle-large" => CircleLarge),
    ("circle-small-filled" => CircleSmallFilled),
    ("circuit-board" => CircuitBoard),
    ("clear-all" => ClearAll),
    ("close" => Close),
    ("code" => Code),
    ("collapse-all" => CollapseAll),
    ("color-mode" => ColorMode),
    ("combine" => Combine),
    ("copy" => Copy),
    ("cursor" => Cursor),
    ("dash" => Dash),
    ("discard" => Discard),
    ("edit" => Edit),
    ("ellipsis" => Ellipsis),
    ("eraser" => Eraser),
    ("error" => Error),
    ("expand-all" => ExpandAll),
    ("extensions" => Extensions),
    ("eye-closed" => EyeClosed),
    ("eye" => Eye),
    ("file-media" => FileMedia),
    ("file-text" => FileText),
    ("file" => File),
    ("files" => Files),
    ("filter" => Filter),
    ("flame" => Flame),
    ("fold" => Fold),
    ("folder-opened" => FolderOpened),
    ("folder" => Folder),
    ("gear" => Gear),
    ("git-merge" => GitMerge),
    ("globe" => Globe),
    ("go-to-file" => GoToFile),
    ("go-to-search" => GoToSearch),
    ("grabber" => Grabber),
    ("graph-scatter" => GraphScatter),
    ("gripper" => Gripper),
    ("group-by-ref-type" => GroupByRefType),
    ("history" => History),
    ("home" => Home),
    ("info" => Info),
    ("italic" => Italic),
    ("kebab-vertical" => KebabVertical),
    ("layers" => Layers),
    ("layout-sidebar-left-off" => LayoutSidebarLeftOff),
    ("layout-sidebar-left" => LayoutSidebarLeft),
    ("layout-sidebar-right-off" => LayoutSidebarRightOff),
    ("layout-sidebar-right" => LayoutSidebarRight),
    ("layout" => Layout),
    ("library" => Library),
    ("lightbulb" => Lightbulb),
    ("link-external" => LinkExternal),
    ("link" => Link),
    ("list-flat" => ListFlat),
    ("list-ordered" => ListOrdered),
    ("list-tree" => ListTree),
    ("list-unordered" => ListUnordered),
    ("lock" => Lock),
    ("markdown" => Markdown),
    ("mention" => Mention),
    ("menu" => Menu),
    ("move" => Move),
    ("new-file" => NewFile),
    ("new-folder" => NewFolder),
    ("note" => Note),
    ("notebook" => Notebook),
    ("open-preview" => OpenPreview),
    ("organization" => Organization),
    ("paintcan" => Paintcan),
    ("pin" => Pin),
    ("pinned" => Pinned),
    ("preview" => Preview),
    ("question" => Question),
    ("quote" => Quote),
    ("redo" => Redo),
    ("references" => References),
    ("refresh" => Refresh),
    ("regex" => Regex),
    ("remove" => Remove),
    ("rename" => Rename),
    ("replace" => Replace),
    ("repo-forked" => RepoForked),
    ("right-panel-show" => RightPanelShow),
    ("robot" => Robot),
    ("root-folder" => RootFolder),
    ("save" => Save),
    ("screen-full" => ScreenFull),
    ("screen-normal" => ScreenNormal),
    ("search-fuzzy" => SearchFuzzy),
    ("search" => Search),
    ("settings-gear" => SettingsGear),
    ("settings" => Settings),
    ("share" => Share),
    ("sort-precedence" => SortPrecedence),
    ("source-control" => SourceControl),
    ("split-horizontal" => SplitHorizontal),
    ("split-vertical" => SplitVertical),
    ("star-empty" => StarEmpty),
    ("star-full" => StarFull),
    ("strikethrough" => Strikethrough),
    ("symbol-color" => SymbolColor),
    ("symbol-file" => SymbolFile),
    ("symbol-structure" => SymbolStructure),
    ("sync" => Sync),
    ("table" => Table),
    ("tag" => Tag),
    ("target" => Target),
    ("tasklist" => Tasklist),
    ("terminal" => Terminal),
    ("text-size" => TextSize),
    ("three-bars" => ThreeBars),
    ("trash" => Trash),
    ("triangle-down" => TriangleDown),
    ("triangle-right" => TriangleRight),
    ("type-hierarchy-sub" => TypeHierarchySub),
    ("type-hierarchy" => TypeHierarchy),
    ("unfold" => Unfold),
    ("unpin" => Unpin),
    ("versions" => Versions),
    ("wand" => Wand),
    ("warning" => Warning),
    ("whole-word" => WholeWord),
    ("window" => Window),
    ("word-wrap" => WordWrap),
    ("zoom-in" => ZoomIn),
    ("zoom-out" => ZoomOut),
];

/// The icon set of the app. Start the app with
/// `Application::new().with_assets(olivin_ui::Assets)`, or no icon is drawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path.starts_with("file-icons/") {
            let asset = crate::file_icons::ASSETS.iter().find(|(name, _)| *name == path);
            return Ok(asset.map(|(_, bytes)| Cow::Borrowed(*bytes)));
        }
        let icon = IconName::ALL.iter().find(|icon| icon.path() == path);
        Ok(icon.map(|icon| Cow::Borrowed(icon.bytes())))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(IconName::ALL
            .iter()
            .map(|icon| icon.path())
            .chain(crate::file_icons::ASSETS.iter().map(|(name, _)| *name))
            .filter(|icon_path| icon_path.starts_with(path))
            .map(SharedString::from)
            .collect())
    }
}

/// An icon at [`ICON_SIZE`], square and not shrinkable. It has no colour of its
/// own: the caller sets one with `.text_color(…)`, or the icon is invisible.
pub fn icon(name: IconName) -> Svg {
    svg().path(name.path()).size(ICON_SIZE).flex_none()
}

/// A square button holding one icon: 26 by 26, [`RADIUS_S`], the icon in
/// [`theme::Theme::text_muted`], and on hover the surface and the text colour.
pub fn icon_button(id: impl Into<ElementId>, name: IconName, cx: &App) -> Stateful<Div> {
    let theme = theme::theme(cx);
    div()
        .id(id)
        .group(HOVER_GROUP)
        .flex()
        .items_center()
        .justify_center()
        .size(BUTTON_SIZE)
        .rounded(RADIUS_S)
        .hover(|style| style.bg(theme.surface_hover))
        .child(icon(name).text_color(theme.text_muted).group_hover(HOVER_GROUP, |style| style.text_color(theme.text)))
}

/// The tooltip a view shows with `.tooltip(tooltip("…"))`: one short line on
/// the surface.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_window, cx| AnyView::from(cx.new(|_| TooltipText { text: text.clone() }))
}

struct TooltipText {
    text: SharedString,
}

impl Render for TooltipText {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::theme(cx);
        div()
            .px(px(6.0))
            .py(px(3.0))
            .rounded(RADIUS_S)
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .text_size(FONT_UI_SMALL)
            .text_color(theme.text)
            .child(self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use gpui::AssetSource;

    use super::*;

    #[test]
    fn every_icon_has_its_own_name_and_path() {
        let mut paths = HashSet::new();
        let mut names = HashSet::new();

        for icon in IconName::ALL {
            assert!(paths.insert(icon.path()), "{} is listed twice", icon.path());
            assert!(names.insert(*icon), "{icon:?} is listed twice");
            assert!(icon.path().starts_with("icons/"), "{}", icon.path());
            assert!(icon.path().ends_with(".svg"), "{}", icon.path());
        }

        assert_eq!(IconName::ALL.len(), files_on_disk());
        assert_eq!(IconName::Search.path(), "icons/search.svg");
        assert_eq!(IconName::ChevronRight.path(), "icons/chevron-right.svg");
        assert_eq!(IconName::LayoutSidebarLeftOff.path(), "icons/layout-sidebar-left-off.svg");
    }

    /// The SVGs in `assets/icons`, counted on disk so a new file cannot be
    /// forgotten in the list above.
    fn files_on_disk() -> usize {
        let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons");
        std::fs::read_dir(directory)
            .expect("the icons are in the crate")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "svg"))
            .count()
    }

    #[test]
    fn the_assets_serve_the_icons_and_nothing_else() {
        let assets = Assets;

        for icon in IconName::ALL {
            let bytes = assets.load(icon.path()).expect("the source does not fail").expect("the icon exists");
            assert_eq!(&*bytes, icon.bytes());
            assert!(bytes.starts_with(b"<svg"), "{} is not an SVG", icon.path());
        }

        assert_eq!(assets.load("icons/not-an-icon.svg").expect("the source does not fail"), None);
        assert_eq!(assets.load("other/add.svg").expect("the source does not fail"), None);

        let listed = assets.list("icons/").expect("the source does not fail");
        assert_eq!(listed.len(), IconName::ALL.len());
        assert!(listed.contains(&"icons/search.svg".into()));
        assert_eq!(assets.list("icons/search.svg").expect("the source does not fail").len(), 1);
        assert!(assets.list("nothing/").expect("the source does not fail").is_empty());
    }
}
