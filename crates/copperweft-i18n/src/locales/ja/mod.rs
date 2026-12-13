//! Japanese.
//!
//! The reference catalogue: Japanese was the program's only language before
//! it had translations, so these are the original sentences, and every
//! sentence the source uses must have one (`tests/catalogue.rs`).

mod app_core;
mod app_panels;
mod app_tools;
mod circuit_render;
mod edit_drc;
mod io_kicad_place;
mod library_project;
mod model;
mod rules_zone;
mod view;

pub(super) const FRAGMENTS: &[super::Fragment] = &[
    app_core::ENTRIES,
    app_panels::ENTRIES,
    app_tools::ENTRIES,
    circuit_render::ENTRIES,
    edit_drc::ENTRIES,
    io_kicad_place::ENTRIES,
    library_project::ENTRIES,
    model::ENTRIES,
    rules_zone::ENTRIES,
    view::ENTRIES,
];
