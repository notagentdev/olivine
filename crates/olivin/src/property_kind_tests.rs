//! The conversions between property kinds, without a vault.

use olivin_markdown::PropertyValue;

use super::{ALL, Kind, convert, holds};

fn text(text: &str) -> PropertyValue {
    PropertyValue::Text(text.to_owned())
}

fn list(items: [&str; 1]) -> PropertyValue {
    PropertyValue::List(items.into_iter().map(str::to_owned).collect())
}

#[test]
fn a_kind_is_told_from_what_the_index_types() {
    assert_eq!(Kind::of(&text("a")), Some(Kind::Text));
    assert_eq!(Kind::of(&list(["a"])), Some(Kind::List));
    assert_eq!(Kind::of(&PropertyValue::Number(1.5)), Some(Kind::Number));
    assert_eq!(Kind::of(&PropertyValue::Checkbox(true)), Some(Kind::Checkbox));
    assert_eq!(Kind::of(&PropertyValue::Date("2024-01-01".into())), Some(Kind::Date));
    assert_eq!(Kind::of(&PropertyValue::DateTime("2024-01-01 10:00".into())), Some(Kind::DateTime));
    assert_eq!(Kind::of(&PropertyValue::Other("{a: 1}".into())), None);
}

#[test]
fn every_kind_has_its_own_label_and_its_own_id() {
    for (index, kind) in ALL.into_iter().enumerate() {
        assert!(!kind.label().is_empty());
        assert!(!kind.slug().is_empty());
        assert!(kind.slug().chars().all(|c| c.is_ascii_lowercase()), "{}", kind.slug());
        for other in ALL.into_iter().skip(index + 1) {
            assert_ne!(kind.label(), other.label());
            assert_ne!(kind.slug(), other.slug());
        }
    }
}

#[test]
fn a_kind_never_changes_into_itself() {
    for value in [
        text("a"),
        list(["a"]),
        PropertyValue::Number(1.5),
        PropertyValue::Checkbox(true),
        PropertyValue::Date("2024-01-01".into()),
        PropertyValue::DateTime("2024-01-01 10:00".into()),
    ] {
        let Some(kind) = Kind::of(&value) else { continue };
        assert_eq!(convert(&value, kind), None, "{value:?}");
    }
}

#[test]
fn text_becomes_a_number_only_when_it_is_one() {
    assert_eq!(convert(&text("3"), Kind::Number), Some(PropertyValue::Number(3.0)));
    assert_eq!(convert(&text(" -2.5 "), Kind::Number), Some(PropertyValue::Number(-2.5)));
    assert_eq!(convert(&text("high"), Kind::Number), None);
    assert_eq!(convert(&text(""), Kind::Number), None);
    assert_eq!(convert(&text("inf"), Kind::Number), None);
}

#[test]
fn one_scalar_becomes_a_list_of_one_and_several_do_not_become_anything() {
    assert_eq!(convert(&text("a"), Kind::List), Some(list(["a"])));
    assert_eq!(convert(&PropertyValue::Number(2.0), Kind::List), Some(list(["2"])));
    assert_eq!(convert(&PropertyValue::List(vec!["a".into(), "b".into()]), Kind::Text), None);
    assert_eq!(convert(&PropertyValue::List(Vec::new()), Kind::Text), None);
    assert_eq!(convert(&PropertyValue::List(Vec::new()), Kind::Number), None);
}

#[test]
fn a_value_the_index_does_not_type_never_changes() {
    let other = PropertyValue::Other("{a: 1}".into());
    for kind in ALL {
        assert_eq!(convert(&other, kind), None, "{}", kind.label());
    }
}

#[test]
fn what_a_conversion_gives_is_what_the_writer_reads_back() {
    let values = [
        text("a"),
        text("3"),
        text("true"),
        text("2024-01-01"),
        list(["a"]),
        PropertyValue::Number(1.5),
        PropertyValue::Checkbox(true),
    ];
    for value in values {
        for kind in ALL {
            let Some(converted) = convert(&value, kind) else { continue };
            assert!(holds(&converted), "{value:?} as {} gave {converted:?}", kind.label());
            assert_eq!(Kind::of(&converted), Some(kind), "{value:?} as {}", kind.label());
        }
    }
}
