//! The skill of the vault hands the agent the guide to widgets as the app writes it.

/// `skills/olivine/widgets.md` is a copy of the guide in `olivin-widgets`, word for word.
#[test]
fn the_skill_ships_the_guide_to_widgets_as_it_is() {
    let skill = include_str!("../../../skills/olivine/widgets.md");
    let guide = include_str!("../../../crates/olivin-widgets/src/guide.md");
    assert_eq!(skill, guide, "skills/olivine/widgets.md is not a copy of crates/olivin-widgets/src/guide.md");
}
