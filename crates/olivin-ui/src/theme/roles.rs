//! The colour roles of a theme file, and the field of [`Theme`] each one sets.

use gpui::Hsla;

use super::{MarkdownColours, SyntaxColours, Theme};

/// One field of a group of colours, by the role name of a theme file.
pub(crate) struct Field<T> {
    pub name: &'static str,
    set: fn(&mut T, Hsla),
    get: fn(&T) -> Hsla,
}

impl<T> Field<T> {
    /// Writes `color` into the field of `target`.
    pub(crate) fn set(&self, target: &mut T, color: Hsla) {
        (self.set)(target, color);
    }

    /// The colour of the field in `target`.
    pub(crate) fn get(&self, target: &T) -> Hsla {
        (self.get)(target)
    }
}

/// The role names of a theme file that colour the app.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Role {
    /// Markdown, the index of [`MARKDOWN`].
    Markdown(usize),
    /// Code, the index of [`SYNTAX`].
    Syntax(usize),
    /// A hue, the index of [`super::Hue::ALL`].
    Hue(usize),
    /// A whiteboard card colour, 0 to 5.
    Card(usize),
    /// A colour of the graph, the index of [`GRAPH`].
    Graph(usize),
    /// A colour of the app outside the graph, the index of [`LOOK`].
    Look(usize),
}

impl Role {
    /// Sets the field of this role, and remembers that the file had a say, so
    /// a new accent does not overwrite what the file chose.
    pub(crate) fn set(self, theme: &mut Theme, color: Hsla) {
        match self {
            Self::Markdown(index) => {
                if let Some(field) = MARKDOWN.get(index) {
                    field.set(&mut theme.markdown, color);
                    theme.markdown_from_file |= mask_of(index);
                }
            }
            Self::Syntax(index) => {
                if let Some(field) = SYNTAX.get(index) {
                    field.set(&mut theme.syntax, color);
                    theme.syntax_from_file |= mask_of(index);
                }
            }
            Self::Hue(index) => {
                if let Some(slot) = theme.palette.get_mut(index) {
                    *slot = color;
                }
            }
            Self::Card(index) => {
                if let Some(slot) = theme.canvas_colors.get_mut(index) {
                    *slot = color;
                }
            }
            Self::Graph(index) => {
                if let Some(field) = GRAPH.get(index) {
                    field.set(theme, color);
                }
            }
            Self::Look(index) => {
                if let Some(field) = LOOK.get(index) {
                    field.set(theme, color);
                }
            }
        }
    }
}

fn mask_of(index: usize) -> u16 {
    1u16.checked_shl(u32::try_from(index).unwrap_or(u32::MAX)).unwrap_or(0)
}

/// Whether the theme file set the role `index` of `mask`.
pub(crate) fn is_set(mask: u16, index: usize) -> bool {
    mask & mask_of(index) != 0
}

/// The roles `md…`, in the order of [`MarkdownColours`].
pub(crate) const MARKDOWN: [Field<MarkdownColours>; 10] = [
    Field { name: "mdHeading", set: |md, color| md.heading = color, get: |md| md.heading },
    Field { name: "mdLink", set: |md, color| md.link = color, get: |md| md.link },
    Field { name: "mdLinkUrl", set: |md, color| md.link_url = color, get: |md| md.link_url },
    Field { name: "mdCode", set: |md, color| md.code = color, get: |md| md.code },
    Field { name: "mdCodeBlock", set: |md, color| md.code_block = color, get: |md| md.code_block },
    Field { name: "mdCodeBlockBorder", set: |md, color| md.code_block_border = color, get: |md| md.code_block_border },
    Field { name: "mdQuote", set: |md, color| md.quote = color, get: |md| md.quote },
    Field { name: "mdQuoteBorder", set: |md, color| md.quote_border = color, get: |md| md.quote_border },
    Field { name: "mdHr", set: |md, color| md.hr = color, get: |md| md.hr },
    Field { name: "mdListBullet", set: |md, color| md.list_bullet = color, get: |md| md.list_bullet },
];

/// The roles `syntax…`, in the order of [`SyntaxColours`].
pub(crate) const SYNTAX: [Field<SyntaxColours>; 9] = [
    Field { name: "syntaxComment", set: |syntax, color| syntax.comment = color, get: |syntax| syntax.comment },
    Field { name: "syntaxKeyword", set: |syntax, color| syntax.keyword = color, get: |syntax| syntax.keyword },
    Field { name: "syntaxFunction", set: |syntax, color| syntax.function = color, get: |syntax| syntax.function },
    Field { name: "syntaxVariable", set: |syntax, color| syntax.variable = color, get: |syntax| syntax.variable },
    Field { name: "syntaxString", set: |syntax, color| syntax.string = color, get: |syntax| syntax.string },
    Field { name: "syntaxNumber", set: |syntax, color| syntax.number = color, get: |syntax| syntax.number },
    Field { name: "syntaxType", set: |syntax, color| syntax.type_name = color, get: |syntax| syntax.type_name },
    Field { name: "syntaxOperator", set: |syntax, color| syntax.operator = color, get: |syntax| syntax.operator },
    Field {
        name: "syntaxPunctuation",
        set: |syntax, color| syntax.punctuation = color,
        get: |syntax| syntax.punctuation,
    },
];

/// The eight hues, the order of [`super::Hue::ALL`].
const HUES: [&str; 8] = ["hueRed", "hueOrange", "hueYellow", "hueGreen", "hueCyan", "hueBlue", "huePurple", "huePink"];

/// The six card colours of a whiteboard.
const CARDS: [&str; 6] = ["canvas1", "canvas2", "canvas3", "canvas4", "canvas5", "canvas6"];

/// The colours of the graph.
const GRAPH: [Field<Theme>; 7] = [
    Field { name: "graphNode", set: |theme, color| theme.graph_node = color, get: |theme| theme.graph_node },
    Field { name: "graphTag", set: |theme, color| theme.graph_node_tag = color, get: |theme| theme.graph_node_tag },
    Field {
        name: "graphAttachment",
        set: |theme, color| theme.graph_node_attachment = color,
        get: |theme| theme.graph_node_attachment,
    },
    Field {
        name: "graphUnresolved",
        set: |theme, color| theme.graph_node_unresolved = color,
        get: |theme| theme.graph_node_unresolved,
    },
    Field {
        name: "graphFocused",
        set: |theme, color| theme.graph_node_focused = color,
        get: |theme| theme.graph_node_focused,
    },
    Field { name: "graphEdge", set: |theme, color| theme.graph_edge = color, get: |theme| theme.graph_edge },
    Field { name: "graphText", set: |theme, color| theme.graph_text = color, get: |theme| theme.graph_text },
];

/// The colours of the app that `parse` derives when the file leaves them out:
/// the surfaces, the controls, the borders, selection, and the rest of the
/// graph. A copy of a theme writes every one of them, so a copy looks like the
/// theme on screen in every field.
///
/// The `look` prefix keeps them apart from the roles of the agent theme schema
/// the built-in files also carry: `dark.json` says `"border": "blue"`, the
/// accent colour of a code editor, not the divider line of this app. Without
/// the prefix that key would recolour every divider in Olivine.
const LOOK: [Field<Theme>; 17] = [
    Field { name: "lookSurface", set: |theme, color| theme.surface = color, get: |theme| theme.surface },
    Field {
        name: "lookSurfaceHover",
        set: |theme, color| theme.surface_hover = color,
        get: |theme| theme.surface_hover,
    },
    Field { name: "lookTabStrip", set: |theme, color| theme.tab_strip = color, get: |theme| theme.tab_strip },
    Field { name: "lookControl", set: |theme, color| theme.control = color, get: |theme| theme.control },
    Field {
        name: "lookControlHover",
        set: |theme, color| theme.control_hover = color,
        get: |theme| theme.control_hover,
    },
    Field { name: "lookBadge", set: |theme, color| theme.badge = color, get: |theme| theme.badge },
    Field { name: "lookBorder", set: |theme, color| theme.border = color, get: |theme| theme.border },
    Field { name: "lookAccentText", set: |theme, color| theme.accent_text = color, get: |theme| theme.accent_text },
    Field { name: "lookAccentHover", set: |theme, color| theme.accent_hover = color, get: |theme| theme.accent_hover },
    Field { name: "lookOnAccent", set: |theme, color| theme.on_accent = color, get: |theme| theme.on_accent },
    Field { name: "lookSelection", set: |theme, color| theme.selection = color, get: |theme| theme.selection },
    Field { name: "lookHighlight", set: |theme, color| theme.highlight = color, get: |theme| theme.highlight },
    Field { name: "lookScrim", set: |theme, color| theme.scrim = color, get: |theme| theme.scrim },
    Field { name: "lookShadow", set: |theme, color| theme.shadow = color, get: |theme| theme.shadow },
    Field {
        name: "lookGraphEdgeHighlight",
        set: |theme, color| theme.graph_edge_highlight = color,
        get: |theme| theme.graph_edge_highlight,
    },
    Field { name: "lookCanvasDot", set: |theme, color| theme.canvas_dot = color, get: |theme| theme.canvas_dot },
    Field {
        name: "lookCanvasCardBorder",
        set: |theme, color| theme.canvas_card_border = color,
        get: |theme| theme.canvas_card_border,
    },
];

/// The roles a file names before the optional ones, and where each lives in a
/// theme. A missing `muted`, `dim`, `accent`, `error`, `warning` or `success` is
/// a fault; a missing `text` falls back to the text of the base theme.
const BASE: [Field<Theme>; 7] = [
    Field { name: "text", set: |theme, color| theme.text = color, get: |theme| theme.text },
    Field { name: "muted", set: |theme, color| theme.text_muted = color, get: |theme| theme.text_muted },
    Field { name: "dim", set: |theme, color| theme.text_faint = color, get: |theme| theme.text_faint },
    Field { name: "accent", set: |theme, color| theme.accent = color, get: |theme| theme.accent },
    Field { name: "error", set: |theme, color| theme.error = color, get: |theme| theme.error },
    Field { name: "warning", set: |theme, color| theme.warning = color, get: |theme| theme.warning },
    Field { name: "success", set: |theme, color| theme.success = color, get: |theme| theme.success },
];

/// The optional roles, in the order of [`OPTIONAL_ROLES`].
const OPTIONAL: [&str; 38] = [
    "hueRed",
    "hueOrange",
    "hueYellow",
    "hueGreen",
    "hueCyan",
    "hueBlue",
    "huePurple",
    "huePink",
    "canvas1",
    "canvas2",
    "canvas3",
    "canvas4",
    "canvas5",
    "canvas6",
    "graphNode",
    "graphTag",
    "graphAttachment",
    "graphUnresolved",
    "graphFocused",
    "graphEdge",
    "graphText",
    "lookSurface",
    "lookSurfaceHover",
    "lookTabStrip",
    "lookControl",
    "lookControlHover",
    "lookBadge",
    "lookBorder",
    "lookAccentText",
    "lookAccentHover",
    "lookOnAccent",
    "lookSelection",
    "lookHighlight",
    "lookScrim",
    "lookShadow",
    "lookGraphEdgeHighlight",
    "lookCanvasDot",
    "lookCanvasCardBorder",
];

/// The optional roles of a theme file: a file may leave them empty and the
/// theme derives them. In the order of [`OPTIONAL_ROLES`].
pub const OPTIONAL_ROLES: [&str; 38] = OPTIONAL;

impl Theme {
    /// The optional role of a name: a hue, a card colour or a colour of the graph.
    fn optional_role(role: &str) -> Option<Role> {
        if let Some(index) = HUES.iter().position(|name| *name == role) {
            return Some(Role::Hue(index));
        }
        if let Some(index) = CARDS.iter().position(|name| *name == role) {
            return Some(Role::Card(index));
        }
        if let Some(index) = LOOK.iter().position(|field| field.name == role) {
            return Some(Role::Look(index));
        }
        GRAPH.iter().position(|field| field.name == role).map(Role::Graph)
    }

    /// The colour of a role of a theme file, by name: `text`, `mdHeading`,
    /// `hueRed`, `canvas1`, `graphEdge`, or `None` for a name this theme does
    /// not know.
    pub fn role(&self, role: &str) -> Option<Hsla> {
        if let Some(field) = BASE.iter().find(|field| field.name == role) {
            return Some(field.get(self));
        }
        if let Some(index) = MARKDOWN.iter().position(|field| field.name == role) {
            return MARKDOWN.get(index).map(|field| field.get(&self.markdown));
        }
        if let Some(index) = SYNTAX.iter().position(|field| field.name == role) {
            return SYNTAX.get(index).map(|field| field.get(&self.syntax));
        }
        if let Some(index) = HUES.iter().position(|name| *name == role) {
            return self.palette.get(index).copied();
        }
        if let Some(index) = CARDS.iter().position(|name| *name == role) {
            return self.canvas_colors.get(index).copied();
        }
        if let Some(field) = LOOK.iter().find(|field| field.name == role) {
            return Some(field.get(self));
        }
        GRAPH.iter().find(|field| field.name == role).map(|field| field.get(self))
    }

    /// Every role a theme file may carry, with the colour this theme gives it:
    /// what a copy of this theme writes out, and what Settings shows.
    pub fn file_colors(&self) -> Vec<(&'static str, Hsla)> {
        BASE.iter()
            .map(|field| (field.name, field.get(self)))
            .chain(MARKDOWN.iter().map(|field| (field.name, field.get(&self.markdown))))
            .chain(SYNTAX.iter().map(|field| (field.name, field.get(&self.syntax))))
            .chain(OPTIONAL.iter().map(|role| (*role, self.role(role).unwrap_or(self.text))))
            .collect()
    }
}

/// The role of a name in the `colors` map: Markdown, code, or an optional role.
pub(crate) fn find(role: &str) -> Option<Role> {
    if let Some(index) = MARKDOWN.iter().position(|field| field.name == role) {
        return Some(Role::Markdown(index));
    }
    if let Some(index) = SYNTAX.iter().position(|field| field.name == role) {
        return Some(Role::Syntax(index));
    }
    Theme::optional_role(role)
}

/// The index of a Markdown role name, so a caller can ask whether a file set it.
pub(crate) fn markdown_index(role: &str) -> Option<usize> {
    MARKDOWN.iter().position(|field| field.name == role)
}

#[cfg(test)]
mod tests {
    use gpui::{Hsla, rgb};

    use super::*;
    use crate::theme::Hue;

    fn color(hex: u32) -> Hsla {
        rgb(hex).into()
    }

    #[test]
    fn every_optional_role_is_known_and_optional() {
        for role in OPTIONAL_ROLES {
            match find(role) {
                Some(Role::Hue(_) | Role::Card(_) | Role::Graph(_) | Role::Look(_)) => {}
                other => panic!("optional role {role} is {other:?}"),
            }
        }
        assert_eq!(OPTIONAL_ROLES.len(), HUES.len() + CARDS.len() + GRAPH.len() + LOOK.len());
        for role in ["mdHeading", "mdListBullet"] {
            assert!(matches!(find(role), Some(Role::Markdown(_))), "{role}");
        }
        for role in ["syntaxComment", "syntaxPunctuation"] {
            assert!(matches!(find(role), Some(Role::Syntax(_))), "{role}");
        }
        assert!(find("notARole").is_none());
        assert!(find("accent").is_none());
    }

    #[test]
    fn a_role_sets_its_field_and_remembers_the_file_had_a_say() {
        let mut theme = Theme::dark();
        let red = color(0xff0000);
        assert_eq!(theme.markdown_from_file, 0);
        find("mdHeading").expect("a role").set(&mut theme, red);
        assert_eq!(theme.markdown.heading, red);
        assert!(is_set(theme.markdown_from_file, 0));
        assert_eq!(theme.markdown_from_file, 1);
        find("syntaxString").expect("a role").set(&mut theme, red);
        assert_eq!(theme.syntax.string, red);
        assert!(is_set(theme.syntax_from_file, 4));
        find("hueRed").expect("a role").set(&mut theme, red);
        assert_eq!(theme.hue(Hue::Red), red);
        find("canvas6").expect("a role").set(&mut theme, red);
        assert_eq!(theme.canvas_color(6), Some(red));
        find("graphText").expect("a role").set(&mut theme, red);
        assert_eq!(theme.graph_text, red);
        find("lookBorder").expect("a role").set(&mut theme, red);
        assert_eq!(theme.border, red);
        find("lookSurface").expect("a role").set(&mut theme, red);
        assert_eq!(theme.surface, red);
        find("lookSelection").expect("a role").set(&mut theme, red);
        assert_eq!(theme.selection, red);
        assert_eq!(theme.role("mdHeading"), Some(red));
        assert_eq!(theme.role("graphText"), Some(red));
        assert_eq!(theme.role("hueRed"), Some(red));
        assert_eq!(theme.role("mdHr"), Some(theme.markdown.hr));
        assert_eq!(theme.role("accent"), Some(theme.accent));
        assert_eq!(theme.role("text"), Some(theme.text));
        assert!(theme.role("notARole").is_none());
    }

    #[test]
    fn a_theme_gives_every_role_a_file_may_carry() {
        let theme = Theme::dark();
        let colors = theme.file_colors();
        for role in ["text", "muted", "dim", "accent", "error", "warning", "success"] {
            assert!(colors.iter().any(|(name, _)| *name == role), "{role} is missing");
        }
        for role in OPTIONAL_ROLES {
            assert!(colors.iter().any(|(name, _)| *name == role), "{role} is missing");
        }
        assert_eq!(colors.len(), BASE.len() + MARKDOWN.len() + SYNTAX.len() + OPTIONAL.len());
        for (name, color) in colors {
            assert_eq!(theme.role(name), Some(color), "{name}");
        }
    }
}
