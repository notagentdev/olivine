//! The CSS of a block of HTML: declarations, lengths and the colours of CSS Color 4.

use gpui::Rgba;

use super::*;

fn rgba(value: &str) -> Rgba {
    Rgba::from(colour(value).unwrap_or_else(|| panic!("{value} is a colour")))
}

fn is(value: &str, red: f32, green: f32, blue: f32, alpha: f32) {
    let found = rgba(value);
    let near = |one: f32, other: f32| (one - other).abs() < 0.04;
    assert!(
        near(found.r, red) && near(found.g, green) && near(found.b, blue) && near(found.a, alpha),
        "{value} is {found:?}, not {red} {green} {blue} {alpha}"
    );
}

#[test]
fn the_declarations_of_a_style_are_read_in_order() {
    assert_eq!(
        declarations("Color : Red; background:#fff !important;;broken; width:50%;"),
        vec![
            ("color".to_owned(), "Red".to_owned()),
            ("background".to_owned(), "#fff".to_owned()),
            ("width".to_owned(), "50%".to_owned()),
        ]
    );
    assert!(declarations("").is_empty());
}

#[test]
fn lengths_are_read_in_every_unit_the_list_names() {
    assert_eq!(length("12px"), Some(Length::Px(12.)));
    assert_eq!(length("12"), Some(Length::Px(12.)));
    assert_eq!(length("1.5em"), Some(Length::Em(1.5)));
    assert_eq!(length("2rem"), Some(Length::Rem(2.)));
    assert_eq!(length("50%"), Some(Length::Percent(50.)));
    assert_eq!(length("12pt"), Some(Length::Px(16.)));
    assert_eq!(length("auto"), Some(Length::Auto));
    assert_eq!(length("-4px"), Some(Length::Px(-4.)));
    assert_eq!(length("wide"), None);
    assert_eq!(length("10foo"), None);
    assert_eq!(Length::Em(2.).px(10., 16., 100.), Some(20.));
    assert_eq!(Length::Rem(2.).px(10., 16., 100.), Some(32.));
    assert_eq!(Length::Percent(25.).px(10., 16., 200.), Some(50.));
    assert_eq!(Length::Auto.px(10., 16., 200.), None);
}

#[test]
fn one_to_four_lengths_make_the_four_sides() {
    let px = Length::Px;
    assert_eq!(sides("1px"), Some([px(1.); 4]));
    assert_eq!(sides("1px 2px"), Some([px(1.), px(2.), px(1.), px(2.)]));
    assert_eq!(sides("1px 2px 3px"), Some([px(1.), px(2.), px(3.), px(2.)]));
    assert_eq!(sides("1px 2px 3px 4px"), Some([px(1.), px(2.), px(3.), px(4.)]));
    assert_eq!(sides("1px 2px 3px 4px 5px"), None);
}

#[test]
fn a_border_has_its_parts_in_any_order() {
    let (width, drawn, colour) = border("solid red 2px").expect("a border");
    assert_eq!(width, Some(Length::Px(2.)));
    assert_eq!(drawn, Some(true));
    assert!(colour.is_some());
    let (width, drawn, _) = border("thick none").expect("a border");
    assert_eq!((width, drawn), (Some(Length::Px(5.)), Some(false)));
    let (width, _, colour) = border("1px rgb(0 0 255 / 50%)").expect("a border");
    assert_eq!(width, Some(Length::Px(1.)));
    assert!(colour.is_some());
    assert!(border("1px nonsense").is_none());
}

#[test]
fn names_and_hex_forms_are_colours() {
    is("red", 1., 0., 0., 1.);
    is("RebeccaPurple", 0.4, 0.2, 0.6, 1.);
    is("transparent", 0., 0., 0., 0.);
    is("#0f0", 0., 1., 0., 1.);
    is("#00ff0080", 0., 1., 0., 0.5);
    is("#f008", 1., 0., 0., 0.53);
    is("#336699", 0.2, 0.4, 0.6, 1.);
    assert!(colour("#12").is_none());
    assert!(colour("notacolour").is_none());
    assert!(colour("currentcolor").is_none());
}

#[test]
fn the_functions_of_css_color_4_are_colours() {
    is("rgb(255, 0, 0)", 1., 0., 0., 1.);
    is("rgb(0 0 255 / 50%)", 0., 0., 1., 0.5);
    is("rgba(0, 255, 0, 0.25)", 0., 1., 0., 0.25);
    is("rgb(100% 0% 0%)", 1., 0., 0., 1.);
    is("hsl(120 100% 50%)", 0., 1., 0., 1.);
    is("hsla(240, 100%, 50%, 0.5)", 0., 0., 1., 0.5);
    is("hsl(0.5turn 100% 50%)", 0., 1., 1., 1.);
    is("hwb(0 0% 0%)", 1., 0., 0., 1.);
    is("hwb(120 0% 50%)", 0., 0.5, 0., 1.);
    is("lab(53.2408% 80.0925 67.2032)", 1., 0., 0., 1.);
    is("lch(54.29% 106.84 40.85)", 1., 0., 0., 1.);
    is("oklab(62.8% 0.2249 0.1258)", 1., 0., 0., 1.);
    is("oklch(62.8% 0.2577 29.23)", 1., 0., 0., 1.);
    is("color(srgb 1 0 0)", 1., 0., 0., 1.);
    is("color(srgb 0 0.5 1 / 0.5)", 0., 0.5, 1., 0.5);
    is("color(display-p3 1 1 1)", 1., 1., 1., 1.);
}

#[test]
fn a_function_with_words_in_it_is_one_word() {
    assert_eq!(split_outside_parens("1px solid rgb(1 2 3) red"), vec!["1px", "solid", "rgb(1 2 3)", "red"]);
}
