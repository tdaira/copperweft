//! The translations, one directory per language.
//!
//! Each directory holds fragments: one file per part of the program whose
//! sentences it translates, so that a change to one part touches one small
//! file per language. Every language uses the same fragment names.

mod de;
mod es;
mod fr;
mod ja;
mod ko;
mod pt_br;
mod zh_hans;

use crate::Lang;

/// One fragment: `(English, translated)` pairs.
pub(crate) type Fragment = &'static [(&'static str, &'static str)];

pub(crate) fn fragments(lang: Lang) -> &'static [Fragment] {
    match lang {
        Lang::En => &[],
        Lang::Ja => ja::FRAGMENTS,
        Lang::ZhHans => zh_hans::FRAGMENTS,
        Lang::Ko => ko::FRAGMENTS,
        Lang::Es => es::FRAGMENTS,
        Lang::Fr => fr::FRAGMENTS,
        Lang::De => de::FRAGMENTS,
        Lang::PtBr => pt_br::FRAGMENTS,
    }
}
