//! User-facing text: English source strings and their translations.
//!
//! # How it works
//!
//! English is the source language. Code writes the English sentence where it
//! is used, wrapped in [`tr!`]:
//!
//! ```
//! use copperweft_i18n::tr;
//!
//! let label = tr!("Save");
//! let status = tr!("Adopted {count} items", count = 3);
//! assert_eq!(status, "Adopted 3 items");
//! ```
//!
//! The English sentence is also the lookup key. A translation is a table of
//! `(English, translated)` pairs under `src/locales/<language>/`. A sentence
//! with no entry is shown in English, so a missing translation degrades the
//! text and never breaks the program.
//!
//! # Why the key is the sentence and not an identifier
//!
//! - The code stays readable: the reader sees what the user sees.
//! - Nothing can go stale silently. A reworded sentence is a new key; the
//!   tests in `tests/catalogue.rs` list every key the source uses that a
//!   catalogue lacks.
//!
//! # What is and is not translated
//!
//! Translated: anything built with [`tr!`] — labels, hints, status lines,
//! check findings, undo names.
//!
//! Not translated: `Display` of error types (`thiserror` messages), file
//! contents, the JSON the command-line tools print, and text meant for
//! developers (panics, assertions). Those stay in English so that scripts,
//! bug reports and saved files do not depend on who ran the program.
//!
//! # The current language
//!
//! One language per process ([`set_language`] / [`language`]). It starts as
//! English. The window sets it from the operating system at start-up; the
//! command-line tools leave it alone unless asked. Tests never set it, so
//! they see English and can run in parallel.
//!
//! Text is translated when it is built. A string that was built earlier and
//! stored (a check finding, a status line) keeps the language it was built in.

mod locales;

use std::collections::HashMap;
use std::fmt::{Display, Write as _};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// A language the program can show its text in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    /// English. The source language: always complete.
    En,
    /// Japanese.
    Ja,
    /// Chinese, simplified script.
    ZhHans,
    /// Korean.
    Ko,
    /// Spanish.
    Es,
    /// French.
    Fr,
    /// German.
    De,
    /// Portuguese (Brazil).
    PtBr,
}

impl Lang {
    /// Every language, in the order a language menu should list them.
    pub const ALL: [Lang; 8] = [
        Lang::En,
        Lang::Ja,
        Lang::ZhHans,
        Lang::Ko,
        Lang::Es,
        Lang::Fr,
        Lang::De,
        Lang::PtBr,
    ];

    /// The BCP 47 tag, e.g. `"zh-Hans"`.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ja => "ja",
            Lang::ZhHans => "zh-Hans",
            Lang::Ko => "ko",
            Lang::Es => "es",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::PtBr => "pt-BR",
        }
    }

    /// The language's name in that language, for a language menu.
    ///
    /// Not translated: a person looking for their language must be able to
    /// read its name whatever the current language is.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Ja => "日本語",
            Lang::ZhHans => "简体中文",
            Lang::Ko => "한국어",
            Lang::Es => "Español",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::PtBr => "Português (Brasil)",
        }
    }

    /// The writing system the language needs a font for.
    #[must_use]
    pub const fn script(self) -> Script {
        match self {
            Lang::Ja => Script::Japanese,
            Lang::ZhHans => Script::SimplifiedChinese,
            Lang::Ko => Script::Korean,
            Lang::En | Lang::Es | Lang::Fr | Lang::De | Lang::PtBr => Script::Latin,
        }
    }

    /// Reads a locale name as an operating system reports it.
    ///
    /// Accepts BCP 47 tags (`ja-JP`, `zh-Hans-CN`) and POSIX locale names
    /// (`ja_JP.UTF-8`, `pt_BR@euro`). Only the language part decides; region
    /// and script pick nothing, because there is one catalogue per language.
    /// Returns `None` for a language with no catalogue (and for `C`/`POSIX`).
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let language = tag
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match language.as_str() {
            "en" => Some(Lang::En),
            "ja" => Some(Lang::Ja),
            "zh" => Some(Lang::ZhHans),
            "ko" => Some(Lang::Ko),
            "es" => Some(Lang::Es),
            "fr" => Some(Lang::Fr),
            "de" => Some(Lang::De),
            "pt" => Some(Lang::PtBr),
            _ => None,
        }
    }

    /// The first language in `tags` that has a catalogue.
    ///
    /// Operating systems report an ordered list of preferred languages. A
    /// person whose first choice has no catalogue is better served by their
    /// second choice than by English.
    #[must_use]
    pub fn first_supported<'a>(tags: impl IntoIterator<Item = &'a str>) -> Option<Lang> {
        tags.into_iter().find_map(Lang::from_tag)
    }

    const fn index(self) -> u8 {
        self as u8
    }

    fn from_index(index: u8) -> Lang {
        Lang::ALL
            .get(usize::from(index))
            .copied()
            .unwrap_or(Lang::En)
    }

    /// The translation of `source`, or `None` if this language has no entry.
    ///
    /// English has no catalogue: the source is the text.
    #[must_use]
    pub fn translation(self, source: &str) -> Option<&'static str> {
        catalogue(self).get(source).copied()
    }

    /// Every `(English, translated)` pair of this language, fragment by
    /// fragment. For the tests that check the catalogues.
    pub fn entries(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        locales::fragments(self)
            .iter()
            .flat_map(|fragment| fragment.iter().copied())
    }
}

/// A writing system, as far as choosing a font is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    /// Covered by any ordinary user-interface font.
    Latin,
    Japanese,
    SimplifiedChinese,
    Korean,
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::En.index());

/// Sets the language for the whole process.
pub fn set_language(lang: Lang) {
    CURRENT.store(lang.index(), Ordering::Relaxed);
}

/// The language text is currently built in.
#[must_use]
pub fn language() -> Lang {
    Lang::from_index(CURRENT.load(Ordering::Relaxed))
}

fn catalogue(lang: Lang) -> &'static HashMap<&'static str, &'static str> {
    static CATALOGUES: [OnceLock<HashMap<&'static str, &'static str>>; 8] =
        [const { OnceLock::new() }; 8];
    CATALOGUES[usize::from(lang.index())].get_or_init(|| lang.entries().collect())
}

/// `source` in the current language, or `source` itself if there is no entry.
///
/// Use [`tr!`] for a literal. Call this directly only for a sentence that
/// comes out of a table; mark the table's literals with [`tr_key!`] so the
/// catalogue tests know about them.
#[must_use]
pub fn lookup(source: &str) -> &str {
    language().translation(source).unwrap_or(source)
}

/// One step of reading a template: the text before a placeholder, and the
/// placeholder's name (`None` at the end of the template).
struct Pieces<'a> {
    rest: &'a str,
}

enum Piece<'a> {
    Text(&'a str),
    Brace(char),
    Placeholder(&'a str),
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        if self.rest.is_empty() {
            return None;
        }
        let Some(at) = self.rest.find(['{', '}']) else {
            let text = self.rest;
            self.rest = "";
            return Some(Piece::Text(text));
        };
        if at > 0 {
            let text = &self.rest[..at];
            self.rest = &self.rest[at..];
            return Some(Piece::Text(text));
        }
        let brace = if self.rest.starts_with('{') { '{' } else { '}' };
        let after = &self.rest[1..];
        // A doubled brace is a literal brace.
        if after.starts_with(brace) {
            self.rest = &after[1..];
            return Some(Piece::Brace(brace));
        }
        let close = if brace == '{' { after.find('}') } else { None };
        match close {
            Some(close) => {
                self.rest = &after[close + 1..];
                Some(Piece::Placeholder(&after[..close]))
            }
            // A lone brace. Keep it rather than lose text.
            None => {
                self.rest = after;
                Some(Piece::Brace(brace))
            }
        }
    }
}

/// Fills the placeholders of `template`.
///
/// - `{name}` takes the argument with that name
/// - `{}` takes the next unnamed argument, `{0}` the unnamed argument at that
///   position (so a translation can reorder them)
/// - `{{` and `}}` are literal braces
///
/// There are no format specifications (`{:.2}`): format the value first and
/// pass the result. That keeps number formatting out of the translations.
///
/// A placeholder with no matching argument is left as written. That is a bug
/// in the caller or the translation, and debug builds stop on it.
#[must_use]
pub fn render(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next_unnamed = 0;
    for piece in (Pieces { rest: template }) {
        let name = match piece {
            Piece::Text(text) => {
                out.push_str(text);
                continue;
            }
            Piece::Brace(brace) => {
                out.push(brace);
                continue;
            }
            Piece::Placeholder(name) => name,
        };
        let value = if name.is_empty() {
            next_unnamed += 1;
            unnamed(args, next_unnamed - 1)
        } else if let Ok(index) = name.parse::<usize>() {
            unnamed(args, index)
        } else {
            args.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| *value)
        };
        match value {
            Some(value) => {
                // Writing to a String cannot fail.
                let _ = write!(out, "{value}");
            }
            None => {
                debug_assert!(false, "no argument for {{{name}}} in {template:?}");
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
        }
    }
    out
}

fn unnamed<'a>(args: &[(&str, &'a dyn Display)], index: usize) -> Option<&'a dyn Display> {
    args.iter()
        .filter(|(key, _)| key.is_empty())
        .nth(index)
        .map(|(_, value)| *value)
}

/// The names of the placeholders in `template`, sorted, with `{}` numbered in
/// order of appearance. Two templates that take the same arguments give the
/// same list, whatever order they use them in.
#[must_use]
pub fn placeholders(template: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut next_unnamed = 0;
    for piece in (Pieces { rest: template }) {
        let Piece::Placeholder(name) = piece else {
            continue;
        };
        if name.is_empty() {
            names.push(next_unnamed.to_string());
            next_unnamed += 1;
        } else {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Text in the current language.
///
/// With only a literal it gives a `&'static str`. With arguments it fills the
/// placeholders (see [`render`]) and gives a `String`.
///
/// ```
/// use copperweft_i18n::tr;
///
/// let width = 0.25_f64;
/// assert_eq!(tr!("Width {} mm", format!("{width:.2}")), "Width 0.25 mm");
/// assert_eq!(tr!("{done} of {total}", done = 2, total = 5), "2 of 5");
/// ```
///
/// The first argument must be a string literal: it is the key the
/// translations are filed under. Unlike `format!`, a placeholder never
/// captures a variable from the surrounding code; pass it as `name = value`.
#[macro_export]
macro_rules! tr {
    ($source:literal $(,)?) => {
        $crate::lookup($source)
    };
    ($source:literal, $($args:tt)+) => {
        $crate::render($crate::lookup($source), $crate::__tr_args!(@acc [] $($args)+))
    };
}

/// Marks a literal as translatable without translating it here.
///
/// For tables: a `const` cannot call [`tr!`], so the table holds the English
/// and the code that reads it calls [`lookup`]. Wrapping the literal in
/// `tr_key!` changes nothing at run time; it lets the catalogue tests find
/// the sentence.
///
/// ```
/// use copperweft_i18n::{lookup, tr_key};
///
/// const TOOLS: &[&str] = &[tr_key!("Select"), tr_key!("Route")];
/// assert_eq!(lookup(TOOLS[0]), "Select");
/// ```
#[macro_export]
macro_rules! tr_key {
    ($source:literal) => {
        $source
    };
}

/// Builds the argument list of [`tr!`]. Not for direct use.
#[doc(hidden)]
#[macro_export]
macro_rules! __tr_args {
    (@acc [$($acc:tt)*]) => {
        &[$($acc)*]
    };
    (@acc [$($acc:tt)*] $name:ident = $value:expr, $($rest:tt)*) => {
        $crate::__tr_args!(@acc [$($acc)* (stringify!($name), &$value as &dyn ::core::fmt::Display),] $($rest)*)
    };
    (@acc [$($acc:tt)*] $name:ident = $value:expr) => {
        $crate::__tr_args!(@acc [$($acc)* (stringify!($name), &$value as &dyn ::core::fmt::Display),])
    };
    (@acc [$($acc:tt)*] $value:expr, $($rest:tt)*) => {
        $crate::__tr_args!(@acc [$($acc)* ("", &$value as &dyn ::core::fmt::Display),] $($rest)*)
    };
    (@acc [$($acc:tt)*] $value:expr) => {
        $crate::__tr_args!(@acc [$($acc)* ("", &$value as &dyn ::core::fmt::Display),])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_literal_alone_is_looked_up() {
        assert_eq!(tr!("Save"), "Save");
    }

    #[test]
    fn named_and_unnamed_arguments_fill_their_placeholders() {
        assert_eq!(tr!("{} and {}", 1, "two"), "1 and two");
        assert_eq!(tr!("{b} then {a}", a = 1, b = 2), "2 then 1");
        assert_eq!(tr!("{name}: {}", 7, name = "n"), "n: 7");
        let count = 3;
        assert_eq!(tr!("{count} items", count = count), "3 items");
        assert_eq!(tr!("{count} items", count = count,), "3 items");
    }

    #[test]
    fn a_translation_can_reorder_unnamed_arguments() {
        assert_eq!(
            render("{1} before {0}", &[("", &"a"), ("", &"b")]),
            "b before a"
        );
    }

    #[test]
    fn doubled_braces_are_literal() {
        assert_eq!(render("{{x}} {}", &[("", &1)]), "{x} 1");
        assert_eq!(render("a } b", &[]), "a } b");
    }

    #[test]
    fn placeholders_ignore_order_and_repeats() {
        assert_eq!(placeholders("{b} {a} {a}"), placeholders("{a} {b}"));
        assert_eq!(placeholders("{} {}"), ["0", "1"]);
        assert_ne!(placeholders("{a}"), placeholders("{b}"));
        assert!(placeholders("{{a}}").is_empty());
    }

    #[test]
    fn locale_names_from_every_platform_are_read() {
        assert_eq!(Lang::from_tag("ja-JP"), Some(Lang::Ja));
        assert_eq!(Lang::from_tag("ja_JP.UTF-8"), Some(Lang::Ja));
        assert_eq!(Lang::from_tag("zh-Hans-CN"), Some(Lang::ZhHans));
        assert_eq!(Lang::from_tag("pt_BR@euro"), Some(Lang::PtBr));
        assert_eq!(Lang::from_tag("EN"), Some(Lang::En));
        assert_eq!(Lang::from_tag("C"), None);
        assert_eq!(Lang::from_tag(""), None);
        assert_eq!(Lang::from_tag("tlh"), None);
    }

    #[test]
    fn an_unsupported_first_choice_falls_to_the_next() {
        assert_eq!(
            Lang::first_supported(["tlh", "de-AT", "en"]),
            Some(Lang::De)
        );
        assert_eq!(Lang::first_supported(["tlh"]), None);
    }

    #[test]
    fn every_language_has_a_distinct_code_that_reads_back() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_tag(lang.code()), Some(lang));
            assert_eq!(Lang::from_index(lang.index()), lang);
        }
    }

    #[test]
    fn english_has_no_catalogue() {
        assert_eq!(Lang::En.entries().count(), 0);
        assert_eq!(Lang::En.translation("Save"), None);
    }
}
