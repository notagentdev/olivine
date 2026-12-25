//! Seti file icons. The SVG provides the mask; the rule supplies its colour.

use gpui::{App, Styled, Svg, rgb, svg};

use crate::{ICON_SIZE, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIcon {
    pub path: &'static str,
    pub color: FileIconColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileIconColor {
    Seti(u32),
    Muted,
}

macro_rules! asset {
    ($name:literal) => {
        (concat!("file-icons/", $name, ".svg"), include_bytes!(concat!("../assets/file-icons/", $name, ".svg")))
    };
}

macro_rules! file {
    ($name:literal, $color:expr) => {
        FileIcon { path: concat!("file-icons/", $name, ".svg"), color: $color }
    };
}

#[path = "seti.rs"]
mod seti;
pub(crate) use seti::ASSETS;
use seti::RULES;

/// Try the whole name first, then each dot suffix, longest first.
pub fn file_icon(file_name: &str) -> FileIcon {
    let name = file_name.to_ascii_lowercase();
    // Our own kind of file, which Seti does not know: the icon a widget has everywhere.
    if name.ends_with(".widget") {
        return FileIcon { path: "icons/extensions.svg", color: FileIconColor::Muted };
    }
    std::iter::once(name.as_str())
        .chain(name.match_indices('.').filter_map(|(i, _)| name.get(i..)))
        .find_map(|key| {
            let index = RULES.binary_search_by_key(&key, |(pattern, _)| *pattern).ok()?;
            RULES.get(index).map(|(_, icon)| *icon)
        })
        .unwrap_or(file!("default", FileIconColor::Muted))
}

pub fn file_icon_element(file_name: &str, cx: &App) -> Svg {
    let icon = file_icon(file_name);
    let color = match icon.color {
        FileIconColor::Seti(value) => rgb(value).into(),
        FileIconColor::Muted => theme(cx).text_muted,
    };
    svg().path(icon.path).size(ICON_SIZE).flex_none().text_color(color)
}

#[cfg(test)]
mod tests {
    use super::{FileIconColor::*, *};
    use crate::Assets;
    use gpui::AssetSource;

    #[test]
    fn markdown_and_unknown_files() {
        assert_eq!(file_icon(".md"), file!("markdown", Seti(0x519aba)));
        assert_eq!(file_icon("Note.MD"), file_icon(".md"));
        assert_eq!(file_icon("unknown"), file!("default", Muted));
        assert_eq!(file_icon("main.rs"), file!("rust", Muted));
        let widget = file_icon("Trip.widget");
        assert!(Assets.load(widget.path).unwrap().is_some(), "{}", widget.path);
        assert_eq!(file_icon("Trip.widget.json"), file_icon("a.json"));
    }

    #[test]
    fn whole_name_then_longest_extension() {
        assert_eq!(file_icon("README.MD"), file!("info", Seti(0x519aba)));
        assert_eq!(file_icon("main.TF.json"), file!("terraform", Seti(0xa074c4)));
        assert_eq!(file_icon("main.json"), file!("json", Seti(0xcbcb41)));
    }

    #[test]
    fn every_seti_name_and_suffix_matches_regardless_of_ascii_case() {
        for (key, icon) in RULES {
            let name = key.to_ascii_uppercase();
            assert_eq!(file_icon(&name), *icon, "{name}");
            if key.starts_with('.') {
                let file = format!("草稿.Über 2{name}");
                assert_eq!(file_icon(&file), *icon, "{file}");
            }
        }
    }

    #[test]
    fn unknown_suffixes_do_not_match_an_earlier_extension() {
        for name in ["", ".", "Notes.md.", "é.pdf.未知", "README.MD.unknown"] {
            assert_eq!(file_icon(name), file!("default", Muted), "{name}");
        }
    }

    #[test]
    fn every_seti_rule_resolves_to_an_embedded_svg() {
        assert_eq!(Assets.list("file-icons/").unwrap().len(), 169);
        for (key, icon) in RULES {
            assert_eq!(file_icon(key), *icon, "{key}");
            assert!(!Assets.load(icon.path).unwrap().unwrap().is_empty());
        }
    }
}
