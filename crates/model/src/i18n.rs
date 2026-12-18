//! Text for the screens, ready for translation: the model hands out [`Text`] (a message id and
//! its arguments), never finished sentences, and a [`Catalog`] turns it into words in the
//! player's language.
//!
//! The words live in Fluent files, `locales/<language>/launcher.ftl`, one per language. Each
//! message is declared once in [`crate::msg`], with its arguments, so a translation can reorder
//! or reword a sentence freely but cannot lose or invent an argument. A message missing from a
//! language falls back to English.

use std::borrow::Cow;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// The language every message exists in.
pub const ENGLISH: &str = "en";

/// The Fluent source of each language the launcher ships, by language tag.
pub const LOCALES: &[(&str, &str)] = &[(ENGLISH, include_str!("../locales/en/launcher.ftl"))];

/// A value a message is filled with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    Text(String),
    Number(i64),
}

impl From<String> for Arg {
    fn from(value: String) -> Self {
        Arg::Text(value)
    }
}

impl From<&str> for Arg {
    fn from(value: &str) -> Self {
        Arg::Text(value.to_owned())
    }
}

impl From<&String> for Arg {
    fn from(value: &String) -> Self {
        Arg::Text(value.clone())
    }
}

impl From<i64> for Arg {
    fn from(value: i64) -> Self {
        Arg::Number(value)
    }
}

impl From<u16> for Arg {
    fn from(value: u16) -> Self {
        Arg::Number(value.into())
    }
}

impl From<usize> for Arg {
    fn from(value: usize) -> Self {
        Arg::Number(i64::try_from(value).unwrap_or(i64::MAX))
    }
}

/// A message to show: its id in the catalog, and the values for its arguments. Build one with
/// the functions in [`crate::msg`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    id: &'static str,
    args: Vec<(&'static str, Arg)>,
}

impl Text {
    pub(crate) fn new(id: &'static str) -> Self {
        Text {
            id,
            args: Vec::new(),
        }
    }

    pub(crate) fn arg(mut self, name: &'static str, value: impl Into<Arg>) -> Self {
        self.args.push((name, value.into()));
        self
    }

    /// Message `id` with each argument named in `args` set to `<name>`, so a test can see where
    /// each one lands.
    #[cfg(feature = "testing")]
    pub fn for_test(id: &'static str, args: &[&'static str]) -> Self {
        args.iter().fold(Text::new(id), |text, name| {
            text.arg(name, format!("<{name}>"))
        })
    }

    pub fn id(&self) -> &'static str {
        self.id
    }

    pub fn args(&self) -> &[(&'static str, Arg)] {
        &self.args
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("unknown language {0:?}")]
    UnknownLanguage(String),
    #[error("{language}: {detail}")]
    Source { language: String, detail: String },
}

/// The messages of one language, with English behind it for anything it lacks.
pub struct Catalog {
    bundles: Vec<FluentBundle<FluentResource>>,
}

impl Catalog {
    /// English alone.
    pub fn english() -> Self {
        Catalog::new(ENGLISH).expect("the English messages always read")
    }

    /// `language` (one of [`LOCALES`]), falling back to English.
    pub fn new(language: &str) -> Result<Self, CatalogError> {
        let mut bundles = vec![bundle(language)?];
        if language != ENGLISH {
            bundles.push(bundle(ENGLISH)?);
        }
        Ok(Catalog { bundles })
    }

    /// The words for `text`. An unknown id shows as itself, so a gap is visible, not blank.
    pub fn format(&self, text: &Text) -> String {
        self.try_format(text).unwrap_or_else(|| text.id.to_owned())
    }

    /// The words for `text`, or `None` when no language has it or it does not format cleanly
    /// (an argument missing or unknown).
    pub fn try_format(&self, text: &Text) -> Option<String> {
        let mut args = FluentArgs::new();
        for (name, value) in &text.args {
            let value = match value {
                Arg::Text(s) => FluentValue::from(s.as_str()),
                Arg::Number(n) => FluentValue::from(*n),
            };
            args.set(*name, value);
        }
        self.bundles.iter().find_map(|bundle| {
            let pattern = bundle.get_message(text.id)?.value()?;
            let mut errors = Vec::new();
            let words = bundle.format_pattern(pattern, Some(&args), &mut errors);
            errors.is_empty().then(|| Cow::into_owned(words))
        })
    }
}

fn bundle(language: &str) -> Result<FluentBundle<FluentResource>, CatalogError> {
    let source = LOCALES
        .iter()
        .find(|(tag, _)| *tag == language)
        .map(|(_, source)| *source)
        .ok_or_else(|| CatalogError::UnknownLanguage(language.to_owned()))?;
    let wrong = |detail: String| CatalogError::Source {
        language: language.to_owned(),
        detail,
    };
    let tag: LanguageIdentifier = language.parse().map_err(|e| wrong(format!("{e}")))?;
    let resource = FluentResource::try_new(source.to_owned())
        .map_err(|(_, errors)| wrong(format!("{errors:?}")))?;
    let mut bundle = FluentBundle::new_concurrent(vec![tag]);
    // GPUI draws the isolation marks Fluent puts around arguments as boxes; the launcher's
    // languages are all left-to-right for now.
    // TODO: Goes once a right-to-left language is added and its arguments need isolating.
    bundle.set_use_isolating(false);
    bundle
        .add_resource(resource)
        .map_err(|errors| wrong(format!("{errors:?}")))?;
    Ok(bundle)
}
