//! The catalogues against the source that uses them.
//!
//! A translation table cannot be checked by the compiler: a key that no
//! longer matches any sentence in the code is just a string. These tests read
//! the workspace's source and hold the two together.
//!
//! - Every language must hold every sentence the code marks with `tr!` /
//!   `tr_key!`. A gap would not crash: the sentence would appear in English in
//!   the middle of a translated window, and nobody would be told.
//! - What a catalogue holds must be sound: it must translate a sentence that
//!   exists, and it must use the same placeholders.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use copperweft_i18n::{Lang, placeholders};

/// Every `.rs` file under the workspace's `crates/` directory, except this
/// crate: its documentation shows `tr!` in examples that are not program text.
fn source_files() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate sits in crates/")
        .to_owned();
    let mut pending = vec![crates];
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).expect("readable directory") {
            let path = entry.expect("readable entry").path();
            if path.is_dir() {
                let name = path.file_name().and_then(|name| name.to_str());
                if !matches!(name, Some("target" | "copperweft-i18n")) {
                    pending.push(path);
                }
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Reads one Rust string literal starting at `text[0] == '"'` (or `r`, for a
/// raw string) and returns its value. `None` if `text` does not start with a
/// string literal.
fn string_literal(text: &str) -> Option<String> {
    if let Some(raw) = text.strip_prefix('r') {
        let hashes = raw.chars().take_while(|c| *c == '#').count();
        let body = raw[hashes..].strip_prefix('"')?;
        let close = format!("\"{}", "#".repeat(hashes));
        return body.find(&close).map(|end| body[..end].to_owned());
    }
    let mut chars = text.strip_prefix('"')?.chars().peekable();
    let mut value = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(value),
            '\\' => match chars.next()? {
                'n' => value.push('\n'),
                't' => value.push('\t'),
                'r' => value.push('\r'),
                '0' => value.push('\0'),
                '\\' => value.push('\\'),
                '"' => value.push('"'),
                '\'' => value.push('\''),
                // A backslash at the end of a line: skip the line break and
                // the next line's leading white space.
                '\n' => {
                    while chars.peek().is_some_and(|c| c.is_whitespace()) {
                        chars.next();
                    }
                }
                'u' => {
                    let digits: String = chars
                        .by_ref()
                        .skip_while(|c| *c == '{')
                        .take_while(|c| *c != '}')
                        .collect();
                    value.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
                }
                _ => return None,
            },
            other => value.push(other),
        }
    }
    None
}

/// Every sentence the source marks as translatable, with one place it is used.
fn used_keys() -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    for path in source_files() {
        let text = std::fs::read_to_string(&path).expect("readable source");
        for marker in ["tr!(", "tr_key!("] {
            let mut from = 0;
            while let Some(found) = text[from..].find(marker) {
                let at = from + found;
                from = at + marker.len();
                // `tr!(` is also the tail of other names; require a boundary.
                let before = text[..at].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let argument = text[from..].trim_start();
                if let Some(key) = string_literal(argument) {
                    let line = text[..at].lines().count().max(1);
                    keys.entry(key)
                        .or_insert_with(|| format!("{}:{line}", path.display()));
                }
            }
        }
    }
    keys
}

#[test]
fn the_scanner_reads_rust_string_literals() {
    assert_eq!(string_literal(r#""plain" rest"#).as_deref(), Some("plain"));
    assert_eq!(
        string_literal(r#""a \"b\"\n""#).as_deref(),
        Some("a \"b\"\n")
    );
    assert_eq!(
        string_literal("\"one \\\n      two\"").as_deref(),
        Some("one two")
    );
    assert_eq!(
        string_literal("r#\"raw \"x\"\"#").as_deref(),
        Some("raw \"x\"")
    );
    assert_eq!(string_literal(r#""\u{3bc}m""#).as_deref(), Some("μm"));
    assert_eq!(string_literal("not a literal"), None);
}

#[test]
fn every_language_covers_every_sentence_the_source_uses() {
    let used = used_keys();
    let mut missing = Vec::new();
    for lang in Lang::ALL {
        if lang == Lang::En {
            continue;
        }
        for (key, place) in &used {
            if lang.translation(key).is_none() {
                missing.push(format!("[{}] {place}: {key:?}", lang.code()));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "{} sentences have no translation:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

#[test]
fn no_catalogue_translates_a_sentence_the_source_no_longer_uses() {
    let used = used_keys();
    let mut stale = Vec::new();
    for lang in Lang::ALL {
        for (key, _) in lang.entries() {
            if !used.contains_key(key) {
                stale.push(format!("{}: {key:?}", lang.code()));
            }
        }
    }
    assert!(
        stale.is_empty(),
        "{} entries translate nothing:\n{}",
        stale.len(),
        stale.join("\n")
    );
}

#[test]
fn a_translation_uses_the_placeholders_of_its_source() {
    let mut wrong = Vec::new();
    for lang in Lang::ALL {
        for (key, translated) in lang.entries() {
            if placeholders(key) != placeholders(translated) {
                wrong.push(format!("{}: {key:?} -> {translated:?}", lang.code()));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} translations take different arguments from their source:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_sentence_has_one_translation_per_language() {
    let mut clashes = Vec::new();
    for lang in Lang::ALL {
        let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
        for (key, translated) in lang.entries() {
            if let Some(earlier) = seen.insert(key, translated)
                && earlier != translated
            {
                clashes.push(format!(
                    "{}: {key:?} -> {earlier:?} and {translated:?}",
                    lang.code()
                ));
            }
        }
    }
    assert!(
        clashes.is_empty(),
        "{} sentences are translated two ways (reword one of the English \
         sentences so each has its own key):\n{}",
        clashes.len(),
        clashes.join("\n")
    );
}

#[test]
fn no_translation_is_empty() {
    let mut empty = BTreeSet::new();
    for lang in Lang::ALL {
        for (key, translated) in lang.entries() {
            if translated.trim().is_empty() && !key.trim().is_empty() {
                empty.insert(format!("{}: {key:?}", lang.code()));
            }
        }
    }
    assert!(empty.is_empty(), "empty translations: {empty:?}");
}

/// `copperweft_edit::Undo::original_label` takes the prefix off an undo's
/// label by rendering this sentence with an empty label, so the label must
/// come last in every language.
#[test]
fn the_undo_prefix_is_a_prefix_in_every_language() {
    let source = "Undo: {label}";
    for lang in Lang::ALL {
        let text = lang.translation(source).unwrap_or(source);
        assert!(text.ends_with("{label}"), "[{}] {text:?}", lang.code());
    }
}
