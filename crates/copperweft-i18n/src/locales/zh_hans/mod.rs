//! Simplified Chinese (zh-Hans, mainland usage).
//!
//! This translation was made by machine from the English and Japanese
//! catalogues and has not been reviewed by a native speaker.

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
