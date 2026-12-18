//! The message catalog: every language file against the list in `msg`, and how messages turn
//! into words.

use std::collections::{BTreeMap, BTreeSet};

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use fluent_syntax::parser;
use launcher_model::i18n::{Arg, Catalog, CatalogError, ENGLISH, LOCALES};
use launcher_model::msg;

/// Each message in a Fluent source, with the variables its value uses.
fn messages_in(source: &str) -> BTreeMap<String, BTreeSet<String>> {
    let resource = parser::parse(source).unwrap_or_else(|(_, errors)| panic!("{errors:?}"));
    let mut found = BTreeMap::new();
    for entry in resource.body {
        match entry {
            Entry::Message(m) => {
                let mut vars = BTreeSet::new();
                if let Some(value) = &m.value {
                    pattern_vars(value, &mut vars);
                }
                assert!(m.attributes.is_empty(), "{}: no attributes", m.id.name);
                let new = found.insert(m.id.name.to_owned(), vars).is_none();
                assert!(new, "{} is defined twice", m.id.name);
            }
            Entry::Term(t) => panic!("term -{} is not used by the launcher", t.id.name),
            Entry::Junk { content } => panic!("does not parse: {content}"),
            Entry::Comment(_) | Entry::GroupComment(_) | Entry::ResourceComment(_) => {}
        }
    }
    found
}

fn pattern_vars(pattern: &Pattern<&str>, vars: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            expression_vars(expression, vars);
        }
    }
}

fn expression_vars(expression: &Expression<&str>, vars: &mut BTreeSet<String>) {
    match expression {
        Expression::Inline(inline) => inline_vars(inline, vars),
        Expression::Select { selector, variants } => {
            inline_vars(selector, vars);
            for variant in variants {
                pattern_vars(&variant.value, vars);
            }
        }
    }
}

fn inline_vars(inline: &InlineExpression<&str>, vars: &mut BTreeSet<String>) {
    match inline {
        InlineExpression::VariableReference { id } => {
            vars.insert(id.name.to_owned());
        }
        InlineExpression::Placeable { expression } => expression_vars(expression, vars),
        InlineExpression::MessageReference { id, .. } => {
            panic!("{} is referenced; spell each message out", id.name)
        }
        _ => {}
    }
}

fn declared() -> BTreeMap<String, BTreeSet<String>> {
    let mut map = BTreeMap::new();
    for (id, args) in msg::ALL {
        let args: BTreeSet<String> = args.iter().map(|a| (*a).to_owned()).collect();
        assert!(
            map.insert((*id).to_owned(), args).is_none(),
            "{id} declared twice"
        );
    }
    map
}

#[test]
fn english_has_every_message_with_exactly_its_arguments() {
    let english = LOCALES.iter().find(|(tag, _)| *tag == ENGLISH).unwrap().1;
    assert_eq!(messages_in(english), declared());
}

#[test]
fn other_languages_have_only_known_messages_with_the_same_arguments() {
    let declared = declared();
    for (tag, source) in LOCALES {
        for (id, vars) in messages_in(source) {
            let want = declared
                .get(&id)
                .unwrap_or_else(|| panic!("{tag}: {id} is not a launcher message"));
            assert_eq!(&vars, want, "{tag}: {id}");
        }
    }
}

#[test]
fn ids_are_kebab_case_and_arguments_snake_case() {
    for (id, args) in msg::ALL {
        assert!(
            id.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !id.starts_with('-'),
            "{id}"
        );
        for arg in *args {
            assert!(
                arg.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{id}: {arg}"
            );
        }
    }
}

#[test]
fn every_message_formats_in_every_language() {
    for (tag, _) in LOCALES {
        let catalog = Catalog::new(tag).unwrap();
        for (id, args) in msg::ALL {
            let text = launcher_model::i18n::Text::for_test(id, args);
            let words = catalog
                .try_format(&text)
                .unwrap_or_else(|| panic!("{tag}: {id} does not format"));
            assert!(!words.trim().is_empty(), "{tag}: {id}");
            for arg in *args {
                assert!(
                    words.contains(&format!("<{arg}>")),
                    "{tag}: {id} drops ${arg}"
                );
            }
        }
    }
}

#[test]
fn arguments_are_filled_in_without_marks_around_them() {
    let words = Catalog::english().format(&msg::status_starting("Bugfield"));
    assert_eq!(words, "Opening OverField on Bugfield");
    assert!(!words.contains('\u{2068}') && !words.contains('\u{2069}'));
    assert_eq!(
        Catalog::english().format(&msg::version("1.0.0")),
        "Version 1.0.0"
    );
}

#[test]
fn numbers_and_text_are_both_arguments() {
    let text = msg::plain(42i64);
    assert_eq!(text.args(), &[("text", Arg::Number(42))]);
    assert_eq!(Catalog::english().format(&text), "42");
    assert_eq!(msg::plain("x").args(), &[("text", Arg::Text("x".into()))]);
    assert_eq!(msg::plain(7usize).args(), &[("text", Arg::Number(7))]);
}

#[test]
fn a_missing_argument_or_unknown_id_shows_rather_than_blanks() {
    let catalog = Catalog::english();
    let missing = launcher_model::i18n::Text::for_test("version", &[]);
    assert_eq!(catalog.try_format(&missing), None);
    assert_eq!(catalog.format(&missing), "version");
    let unknown = launcher_model::i18n::Text::for_test("no-such-message", &[]);
    assert_eq!(catalog.format(&unknown), "no-such-message");
}

#[test]
fn unknown_languages_are_refused() {
    assert!(matches!(
        Catalog::new("xx-unknown"),
        Err(CatalogError::UnknownLanguage(_))
    ));
    assert!(Catalog::new(ENGLISH).is_ok());
}
