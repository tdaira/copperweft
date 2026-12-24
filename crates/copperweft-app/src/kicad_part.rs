//! Importing KiCad parts (`.kicad_sym` and `.kicad_mod`) into the library.
//!
//! # Why it is needed
//!
//! The most reliable shape for a part is the one the manufacturer or the official
//! KiCad libraries distribute, **used as it is** (building it from the datasheet
//! lets in the misreadings of whoever builds it). What is distributed is mostly in
//! KiCad's format. Importing is done inside the window — enter the location and
//! press — in place of downloading the files by hand, typing `lib import-…` twice
//! in a terminal, writing `part.json` and running `lib put-part`.
//!
//! # The location is a file or an https URL
//!
//! A URL is downloaded with `curl` (no new dependency; it ships with macOS, Linux
//! and Windows 10 or later). **https only, limits on size and time, and only two
//! file extensions can be downloaded** — the AI runs this tool too, so it must not
//! be an opening that can fetch anything. A GitHub / GitLab "view this file" page
//! URL is rewritten to the URL of the contents themselves (people copy it from the
//! browser's address bar).

use std::path::{Path, PathBuf};
use std::process::Command;

use copperweft_i18n::tr;
use copperweft_library::{Origin, Part};
use eframe::egui;

use crate::{App, theme};

/// Where the official KiCad footprints are kept. Used to build the location from
/// a symbol's `Footprint` property (`library:name`).
const OFFICIAL_FOOTPRINTS: &str =
    "https://gitlab.com/kicad/libraries/kicad-footprints/-/raw/master";

const SYMBOL_EXTENSION: &str = "kicad_sym";
const FOOTPRINT_EXTENSION: &str = "kicad_mod";

/// The size limit for a downloaded file (bytes). The largest official symbol library is a few MB.
const MAX_BYTES: &str = "33554432";
/// The longest a download may take (seconds). The window is frozen for that long.
const MAX_SECONDS: &str = "45";

/// One symbol in a file (what is shown before importing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offered {
    pub(crate) name: String,
    /// The footprint the symbol points to (`Package_DFN_QFN:QFN-48…`).
    pub(crate) footprint: Option<String>,
    pub(crate) datasheet: Option<String>,
}

/// The contents of the "Import a KiCad part" section.
#[derive(Debug, Default)]
pub(crate) struct KicadImport {
    /// The symbol's location (file or URL).
    pub(crate) symbol_source: String,
    /// The file that was read (which location it was read from, and where it is locally).
    pub(crate) read: Option<(String, PathBuf)>,
    pub(crate) offered: Vec<Offered>,
    pub(crate) filter: String,
    pub(crate) pick: Option<String>,
    /// The footprint's location (file or URL).
    pub(crate) footprint_source: String,
    pub(crate) mpn: String,
    /// The result of the import (mismatches and the like).
    pub(crate) report: Vec<String>,
}

fn is_url(source: &str) -> bool {
    source.contains("://")
}

/// Rewrites a "view this file" page URL to the URL of the contents themselves.
pub(crate) fn raw_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://github.com/") {
        let mut pieces = rest.splitn(4, '/');
        if let (Some(owner), Some(repository), Some("blob"), Some(tail)) =
            (pieces.next(), pieces.next(), pieces.next(), pieces.next())
        {
            return format!("https://raw.githubusercontent.com/{owner}/{repository}/{tail}");
        }
    }
    if url.starts_with("https://gitlab.com/") && url.contains("/-/blob/") {
        return url.replacen("/-/blob/", "/-/raw/", 1);
    }
    url.to_owned()
}

/// The last file name in a URL. **A footprint's name is taken from its file name**, so none is made up.
pub(crate) fn file_name_of(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let last = path.rsplit('/').next()?;
    // Decode %XX
    let bytes = last.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .and_then(|pair| core::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        if let Some(byte) = hex {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let name = String::from_utf8(decoded).ok()?;
    let safe = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.starts_with('-');
    safe.then_some(name)
}

fn has_extension(name: &str, extension: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|have| have.eq_ignore_ascii_case(extension))
}

/// Turns only the characters that cannot be written in a URL into %XX (for one file name).
fn encoded(name: &str) -> String {
    let mut out = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~+,()".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn fetch_dir(url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    // Kept apart per location, so that files with the same name from different places do not mix
    url.rsplit_once('/')
        .map_or(url, |(dir, _)| dir)
        .hash(&mut hasher);
    std::env::temp_dir()
        .join("copperweft-fetch")
        .join(format!("{:016x}", hasher.finish()))
}

/// Downloads `url` to `target` with the system's `curl`. `max_bytes` and
/// `max_seconds` are as `curl` takes them.
pub(crate) fn download(
    url: &str,
    target: &Path,
    max_bytes: &str,
    max_seconds: &str,
) -> Result<(), String> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|why| format!("{}: {why}", dir.display()))?;
    }
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            // Even if redirected, it never leaves https
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            max_seconds,
            "--max-filesize",
            max_bytes,
            "--output",
        ])
        .arg(target)
        .arg("--")
        .arg(url)
        .output()
        .map_err(|why| {
            tr!(
                "Could not start curl ({why}). Download the file by hand and enter its location",
                why = why
            )
        })?;
    if output.status.success() {
        return Ok(());
    }
    let _ = std::fs::remove_file(target);
    let said = String::from_utf8_lossy(&output.stderr);
    Err(tr!(
        "Could not download {url}: {said}",
        url = url,
        said = said.trim()
    ))
}

/// Turns a location (a file or an https URL) into a local file.
pub(crate) fn local_copy(source: &str, extension: &str) -> Result<PathBuf, String> {
    let source = source.trim();
    if source.is_empty() {
        return Err(tr!("The location is empty").into());
    }
    if !is_url(source) {
        // Many people write `~/Downloads/…`
        let path = match (source.strip_prefix("~/"), std::env::var_os("HOME")) {
            (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
            _ => PathBuf::from(source),
        };
        if !path.is_file() {
            return Err(tr!("{path} does not exist", path = path.display()));
        }
        if !has_extension(source, extension) {
            return Err(tr!(
                "{source} is not a .{extension} file",
                source = source,
                extension = extension
            ));
        }
        return Ok(path);
    }
    if !source.starts_with("https://") {
        return Err(tr!(
            "{source}: only https:// URLs can be downloaded",
            source = source
        ));
    }
    let url = raw_url(source);
    let name = file_name_of(&url)
        .filter(|name| has_extension(name, extension))
        .ok_or_else(|| {
            tr!(
                "{source} does not point to a .{extension} file",
                source = source,
                extension = extension
            )
        })?;
    let target = fetch_dir(&url).join(name);
    download(&url, &target, MAX_BYTES, MAX_SECONDS)?;
    Ok(target)
}

/// Brings the symbol file to the local machine. **If a derived symbol's parent is in
/// another file, that is downloaded beside it too** (the recent official KiCad
/// libraries have one symbol per file).
pub(crate) fn local_symbols(source: &str) -> Result<PathBuf, String> {
    let path = local_copy(source, SYMBOL_EXTENSION)?;
    if !is_url(source.trim()) {
        return Ok(path);
    }
    let url = raw_url(source.trim());
    let Some((base, _)) = url
        .split(['?', '#'])
        .next()
        .and_then(|u| u.rsplit_once('/'))
    else {
        return Ok(path);
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(path);
    };
    let Ok(root) = copperweft_io_kicad::parse(&text) else {
        return Ok(path);
    };
    let name_of = |symbol: &copperweft_io_kicad::Node| {
        symbol
            .items()
            .get(1)
            .and_then(copperweft_io_kicad::Node::word)
            .map(str::to_owned)
    };
    let here: Vec<String> = root.all("symbol").filter_map(name_of).collect();
    for symbol in root.all("symbol") {
        let Some(parent) = symbol.get("extends").and_then(name_of) else {
            continue;
        };
        if here.contains(&parent) {
            continue;
        }
        let beside = path.with_file_name(format!("{parent}.{SYMBOL_EXTENSION}"));
        // If the download fails, the import will say "the parent is missing"
        let _ = download(
            &format!("{base}/{}.{SYMBOL_EXTENSION}", encoded(&parent)),
            &beside,
            MAX_BYTES,
            MAX_SECONDS,
        );
    }
    Ok(path)
}

/// Brings the footprint file to the local machine.
pub(crate) fn local_footprint(source: &str) -> Result<PathBuf, String> {
    local_copy(source, FOOTPRINT_EXTENSION)
}

/// The official KiCad location that a symbol's `Footprint` property (`library:name`) points to.
pub(crate) fn official_footprint_url(property: &str) -> Option<String> {
    let (library, name) = property.split_once(':')?;
    (!library.is_empty() && !name.is_empty()).then(|| {
        format!(
            "{OFFICIAL_FOOTPRINTS}/{}.pretty/{}.{FOOTPRINT_EXTENSION}",
            encoded(library),
            encoded(name)
        )
    })
}

impl App {
    /// Reads the symbol file and lists the symbols in it.
    pub(crate) fn kicad_read_symbols(&mut self) {
        let source = self.sheet.kicad.symbol_source.trim().to_owned();
        let path = match local_symbols(&source) {
            Ok(path) => path,
            Err(why) => {
                self.status = tr!("Symbol: {why}", why = why);
                return;
            }
        };
        let symbols = match copperweft_io_kicad::read_symbol_file(&path) {
            Ok(symbols) => symbols,
            Err(why) => {
                self.status = format!("{source}: {why}");
                return;
            }
        };
        let kicad = &mut self.sheet.kicad;
        kicad.offered = symbols
            .into_iter()
            .map(|symbol| Offered {
                name: symbol.name,
                footprint: symbol.footprint.filter(|text| !text.trim().is_empty()),
                datasheet: symbol.datasheet.filter(|text| text.starts_with("http")),
            })
            .collect();
        kicad.read = Some((source, path));
        kicad.pick = None;
        kicad.filter.clear();
        kicad.report.clear();
        let count = kicad.offered.len();
        // If there is only one, that is the one
        if count == 1 {
            let only = kicad.offered[0].name.clone();
            self.kicad_pick(&only);
        }
        self.status = match self.sheet.kicad.pick.clone() {
            Some(only) => tr!(
                "Read symbol {name}. Enter the footprint's location and the part number",
                name = only
            ),
            None => tr!(
                "There are {count} symbols. Choose the one to use",
                count = count
            ),
        };
    }

    /// Chooses a symbol from the list. If the part number is empty, the symbol's name is put in.
    pub(crate) fn kicad_pick(&mut self, name: &str) {
        let kicad = &mut self.sheet.kicad;
        if kicad.mpn.trim().is_empty() || kicad.pick.as_deref() == Some(kicad.mpn.as_str()) {
            kicad.mpn = name.to_owned();
        }
        kicad.pick = Some(name.to_owned());
    }

    /// Puts the chosen symbol and footprint into the library as one part.
    /// Returns the part number that was put in.
    pub(crate) fn kicad_import(&mut self) -> Option<String> {
        if self.locked() {
            self.status = tr!("Cannot edit while the AI is working").into();
            return None;
        }
        let (mpn, footprint_source) = (
            self.sheet.kicad.mpn.trim().to_owned(),
            self.sheet.kicad.footprint_source.trim().to_owned(),
        );
        let (Some(pick), Some((symbol_source, symbol_file))) =
            (self.sheet.kicad.pick.clone(), self.sheet.kicad.read.clone())
        else {
            self.status = tr!("First read the symbol file and choose the symbol to use").into();
            return None;
        };
        if mpn.is_empty() {
            self.status = tr!("Enter a part number (the library finds parts by it)").into();
            return None;
        }
        let done = (|| -> Result<Vec<String>, String> {
            let mut library = self.open_library()?;
            let footprint_file = local_footprint(&footprint_source)
                .map_err(|why| tr!("Footprint: {why}", why = why))?;
            library
                .import_symbols(&symbol_file, std::slice::from_ref(&pick))
                .map_err(|why| why.to_string())?;
            let footprint = library
                .import_footprint(&footprint_file)
                .map_err(|why| why.to_string())?;
            // Taken from the symbol after importing (a derived symbol inherits its parent's datasheet)
            let datasheet = library
                .symbol(&pick)
                .map_err(|why| why.to_string())?
                .datasheet
                .filter(|text| text.starts_with("http"));
            library
                .put_part(Part {
                    mpn: mpn.clone(),
                    manufacturer: String::new(),
                    description: String::new(),
                    category: String::new(),
                    symbol: pick.clone(),
                    footprint,
                    datasheet,
                    origin: Origin::Imported {
                        source: format!("{symbol_source} + {footprint_source}"),
                    },
                    evidence: Vec::new(),
                })
                .map_err(|why| why.to_string())?;
            Ok(library
                .verify(&mpn)
                .map_err(|why| why.to_string())?
                .iter()
                .map(ToString::to_string)
                .collect())
        })();
        match done {
            Ok(mismatches) => {
                self.reload_shelf();
                // Narrow the list to that part, **so that it is visibly selected** (placed at the
                // end of the part-number order, it would be selected outside the scrolled area
                // and nobody could tell)
                self.sheet.shelf_filter.clone_from(&mpn);
                self.sheet.shelf_pick = Some(mpn.clone());
                self.status = if mismatches.is_empty() {
                    tr!(
                        "Imported {mpn} into the library. Place it with \"Add to the schematic\"",
                        mpn = mpn
                    )
                } else {
                    tr!(
                        "Imported {mpn}, but there are {count} things to check (at the bottom of the Components tab)",
                        mpn = mpn,
                        count = mismatches.len()
                    )
                };
                self.sheet.kicad.report = mismatches;
                Some(mpn)
            }
            Err(why) => {
                self.status = tr!("Could not import: {why}", why = why);
                self.sheet.kicad.report = vec![why];
                None
            }
        }
    }

    /// Native file drops may have no cursor position, or the one from before the drag.
    /// KiCad and reference formats are disjoint, even for a mixed drop.
    pub(crate) fn take_dropped_files(&mut self, ctx: &egui::Context) {
        let (parts, references): (Vec<_>, Vec<_>) = ctx.input_mut(|input| {
            std::mem::take(&mut input.raw.dropped_files)
                .into_iter()
                .filter_map(|file| file.path)
                .partition(|path| {
                    let name = path.to_string_lossy();
                    has_extension(&name, SYMBOL_EXTENSION)
                        || has_extension(&name, FOOTPRINT_EXTENSION)
                })
        });
        if !self.locked() && !parts.is_empty() {
            self.offer_files(&parts);
        }
        if !references.is_empty() {
            self.ai.attach(&references);
        }
    }

    /// Puts the dropped files into the fields (the body of [`Self::take_dropped_files`]).
    pub(crate) fn offer_files(&mut self, files: &[PathBuf]) {
        let mut took = false;
        for file in files {
            let text = file.display().to_string();
            if has_extension(&text, SYMBOL_EXTENSION) {
                self.sheet.kicad.symbol_source = text;
                self.kicad_read_symbols();
                took = true;
            } else if has_extension(&text, FOOTPRINT_EXTENSION) {
                self.sheet.kicad.footprint_source = text;
                took = true;
            }
        }
        if took {
            // The fields are in the schematic's "Components" tab
            self.go_to_page(crate::design::Page::Schematic);
            self.tab = crate::inspector::Tab::Parts;
        }
    }

    /// The lower half of the schematic's "Components" tab: importing a KiCad part.
    pub(crate) fn kicad_section(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, tr!("Import a KiCad part"), |ui| self.kicad_steps(ui));
    }

    /// The three steps of an import: symbol → footprint → part number.
    fn kicad_steps(&mut self, ui: &mut egui::Ui) {
        theme::hint(
            ui,
            tr!(
                "Enter the file location or https URL of the symbol (.kicad_sym) and the \
                 footprint (.kicad_mod). Files can also be dropped onto the window."
            ),
        );
        theme::step(ui, 1, tr!("Symbol"));
        let (typed, pressed) = crate::inspector::field_and_button(
            ui,
            &mut self.sheet.kicad.symbol_source,
            tr!("Symbol: ….kicad_sym"),
            tr!("Read"),
        );
        let enter = typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if pressed
            .on_hover_text(tr!(
                "Read the file and list the symbols in it (a URL is downloaded)"
            ))
            .clicked()
            || enter
        {
            self.kicad_read_symbols();
        }
        if self.sheet.kicad.offered.len() > 8 {
            ui.add(
                egui::TextEdit::singleline(&mut self.sheet.kicad.filter)
                    .hint_text(tr!("Filter by symbol name"))
                    .desired_width(f32::INFINITY),
            );
        }
        let needle = self.sheet.kicad.filter.to_lowercase();
        let shown: Vec<Offered> = self
            .sheet
            .kicad
            .offered
            .iter()
            .filter(|offered| needle.is_empty() || offered.name.to_lowercase().contains(&needle))
            .cloned()
            .collect();
        if !shown.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("kicad_symbols")
                .max_height(150.0)
                .show_rows(ui, 24.0, shown.len(), |ui, range| {
                    for offered in &shown[range] {
                        let chosen = self.sheet.kicad.pick.as_deref() == Some(&offered.name);
                        let detail = offered.footprint.as_deref().unwrap_or("");
                        if crate::inspector::row(ui, chosen, &offered.name, detail).clicked() {
                            self.kicad_pick(&offered.name.clone());
                        }
                    }
                });
        }
        theme::step(ui, 2, tr!("Footprint"));
        ui.add(
            egui::TextEdit::singleline(&mut self.sheet.kicad.footprint_source)
                .hint_text(tr!("Footprint: ….kicad_mod"))
                .desired_width(f32::INFINITY),
        );
        // If the symbol names a footprint, the official KiCad location can be filled in
        let named = self.sheet.kicad.pick.as_ref().and_then(|pick| {
            self.sheet
                .kicad
                .offered
                .iter()
                .find(|offered| offered.name == *pick)
                .and_then(|offered| offered.footprint.clone())
        });
        if let Some(named) = named
            && let Some(url) = official_footprint_url(&named)
            && ui
                .button(tr!("Use the official KiCad one the symbol points to"))
                .on_hover_text(format!("{named}\n{url}"))
                .clicked()
        {
            self.sheet.kicad.footprint_source = url;
        }
        theme::step(ui, 3, tr!("Part number"));
        ui.add(
            egui::TextEdit::singleline(&mut self.sheet.kicad.mpn)
                .hint_text(tr!("e.g. NRF52832-QFAA-R"))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);
        let ready = self.sheet.kicad.pick.is_some()
            && !self.sheet.kicad.footprint_source.trim().is_empty()
            && !self.sheet.kicad.mpn.trim().is_empty();
        if ui
            .add_enabled(ready, theme::primary(tr!("Import into the library")))
            .on_disabled_hover_text(tr!(
                "Choose a symbol, and enter the footprint's location and the part number"
            ))
            .on_hover_text(tr!(
                "Goes into library/ beside the project. Once in, it can be added to the schematic from the list above"
            ))
            .clicked()
        {
            self.kicad_import();
        }
        for line in &self.sheet.kicad.report {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("• {line}"))
                        .size(12.0)
                        .color(theme::WARN),
                )
                .wrap(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_urls_become_raw_urls() {
        assert_eq!(
            raw_url("https://github.com/o/r/blob/main/lib/A.kicad_sym"),
            "https://raw.githubusercontent.com/o/r/main/lib/A.kicad_sym"
        );
        assert_eq!(
            raw_url("https://gitlab.com/g/r/-/blob/master/A.pretty/B.kicad_mod"),
            "https://gitlab.com/g/r/-/raw/master/A.pretty/B.kicad_mod"
        );
        let plain = "https://example.com/files/B.kicad_mod";
        assert_eq!(raw_url(plain), plain);
    }

    #[test]
    fn the_file_name_comes_from_the_url() {
        assert_eq!(
            file_name_of("https://example.com/a/QFN-48%201EP.kicad_mod?ref=x#top").as_deref(),
            Some("QFN-48 1EP.kicad_mod")
        );
        // Names that point outside the storage directory, or that look like a curl argument, are refused
        for bad in [
            "https://example.com/a/",
            "https://example.com/a/..",
            "https://example.com/a/%2e%2e",
            "https://example.com/a/x%2Fy.kicad_mod",
            "https://example.com/a/-o.kicad_mod",
        ] {
            assert_eq!(file_name_of(bad), None, "{bad}");
        }
    }

    /// The opening for downloads is narrow: https only, and only KiCad's two extensions.
    #[test]
    fn only_https_kicad_files_are_fetched() {
        for (source, extension, needle) in [
            ("http://example.com/A.kicad_sym", "kicad_sym", "https://"),
            ("file:///etc/passwd", "kicad_sym", "https://"),
            ("https://example.com/setup.sh", "kicad_sym", ".kicad_sym"),
            ("https://example.com/A.kicad_sym", "kicad_mod", ".kicad_mod"),
            ("", "kicad_mod", "empty"),
            ("/nonexistent/A.kicad_mod", "kicad_mod", "does not exist"),
        ] {
            let why = local_copy(source, extension).expect_err(source);
            assert!(why.contains(needle), "{source}: {why}");
        }
    }

    #[test]
    fn the_official_footprint_location_is_built_from_the_symbols_property() {
        assert_eq!(
            official_footprint_url("Package_DFN_QFN:QFN-48-1EP_6x6mm_P0.4mm_EP4.6x4.6mm")
                .as_deref(),
            Some(
                "https://gitlab.com/kicad/libraries/kicad-footprints/-/raw/master/\
                 Package_DFN_QFN.pretty/QFN-48-1EP_6x6mm_P0.4mm_EP4.6x4.6mm.kicad_mod"
            )
        );
        assert_eq!(official_footprint_url("NoLibrary"), None);
    }
}
