//! Copperweft's project format (DESIGN.md, "Project format").
//!
//! ```text
//! myboard.cwft/
//! ├── project.json          format version, origin, board outline, stackup, ID allocation counters, digest of each file
//! ├── netlist.json          logical connections (with roles)
//! ├── placement.json        component placement. Footprints are held **by reference**
//! ├── library.json          the footprints this board uses: their IDs, references and digests
//! ├── routing.locked.json   ★ tracks and vias a person drew or locked
//! ├── routing.auto.json     ★ autorouting output. May be discarded and regenerated
//! ├── zones.locked.json     ★ zones a person drew
//! ├── zones.auto.json       automatically generated zones
//! ├── keepouts.json         keepouts
//! ├── rules.json            design rules (default class dimensions, role policy, exceptions a person wrote)
//! ├── checks.json           check settings (the severity of each ERC check)
//! ├── symbols.json          the symbols used for checking (pin kinds; ERC reads them)
//! ├── schematic.json        where the symbols sit in the schematic (no wires; they are derived from the netlist)
//! └── library/              copies of the resolved footprints (library/<library>/<name>.json)
//! ```
//!
//! `routing.auto.json` and `zones.auto.json` may be deleted (that is how the machine's work is
//! discarded). `symbols.json` and `schematic.json` are written only when they have contents.
//! Every other file is required, and every file that is read must match its digest in `project.json`.
//!
//! # Three promises
//!
//! **1. Reading back gives the same thing.**
//! [`write`] followed by [`read`] returns something **equal** as a [`Board`].
//! IDs and allocation counters, provenance, connectivity ownership and even zone fills come back.
//!
//! The only normalisation is that a footprint with no origin is adopted into this project's
//! library ([`adopt`]). It is idempotent, so
//! from the second round trip on nothing changes.
//!
//! **2. Footprints are held by reference.**
//! Placement holds only a reference of the form `library:name`. The footprint itself is copied under `library/`.
//! Parts and footprints are managed by the part library, outside the board, so
//! **the board side holds only "which one is used", not "what shape it has"**.
//!
//! It is not a reference alone, because a reference points at something mutable outside. Saving only that would
//! change the meaning of past boards the moment the library changes. A copy and a digest are
//! kept together, so **loading always gives the same shape, and drift on the library side is noticed**.
//!
//! **3. The person's work and the machine's work are split by file.**
//! The physical split into `locked` and `auto` is the very implementation of "fix the tracks a person drew and GND,
//! and generate the rest automatically" (DESIGN.md, "Project format"). It becomes a side-effect-free,
//! idempotent operation: discard `auto` and regenerate it. The split is decided by
//! [`Provenance::is_regenerable`](copperweft_model::Provenance::is_regenerable).
//!
//! # Why everything is JSON
//!
//! **With one serializer, the round trip has to be guaranteed in one place only.** The crux of the format is that
//! this does not break, so a reliable round trip is chosen over being easy for a person to read.
//! It is text, so git diffs are readable.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use copperweft_circuit::ErcOptions;
use copperweft_geom::{Contour, Point, Polygon};
use copperweft_i18n::tr;
use copperweft_model::{
    Board, Component, ComponentId, Footprint, FootprintId, FootprintRef, Keepout, KeepoutId,
    Netlist, OriginMode, Schematic, Store, Track, TrackId, Via, ViaId, Zone, ZoneId,
};
use copperweft_rules::StoredRules;
use serde::{Deserialize, Serialize};

mod digest;

pub use digest::digest_of;

/// The format version. **A version that cannot be read is never read silently.**
pub const FORMAT_VERSION: u32 = 4;

/// The extension given to a project directory.
pub const EXTENSION: &str = "cwft";

/// The default library name for footprints whose reference could not be resolved.
///
/// A footprint authored from dimensions belongs to no
/// library. Dropping it would break the board, so it goes into a place that belongs to this project alone.
pub const LOCAL_LIBRARY: &str = "local";

// ── File contents ──────────────────────────────

/// `project.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ProjectFile {
    format_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outline: Vec<Contour>,
    /// The copper layers and the dielectrics between them.
    stackup: copperweft_model::Stackup,
    #[serde(default)]
    origin_mode: OriginMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auxiliary_origin: Option<Point>,
    /// The ID allocation counters. **If these are not saved, undo makes IDs collide.**
    counters: Counters,
    /// The digest of each file's contents. Checked on loading.
    digests: BTreeMap<String, String>,
}

/// The "next ID to allocate" of each store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
struct Counters {
    footprints: u64,
    components: u64,
    tracks: u64,
    vias: u64,
    zones: u64,
    keepouts: u64,
}

/// One item held with its ID explicit. **The ID is part of the design**, so it is saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry<T> {
    id: u64,
    #[serde(flatten)]
    value: T,
}

/// One item of `library.json`. **The list of the footprints this board uses.**
///
/// The ID is held here so that the numbers inside the board do not change over a round trip.
/// If a number changed, undo would point at something else.
/// This is also the only holder of the digest; the placement side has none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LibraryEntry {
    id: u64,
    #[serde(flatten)]
    reference: FootprintRef,
}

/// One item of `placement.json`. The footprint is a reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PlacedComponent {
    id: u64,
    /// The footprint used. The footprint itself is in `library/`, the details are in `library.json`.
    footprint: FootprintRef,
    #[serde(flatten)]
    component: ComponentBody,
}

/// What is left of a [`Component`] with the footprint reference taken out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ComponentBody {
    reference: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    value: String,
    at: Point,
    #[serde(default)]
    rotation: copperweft_units::Angle,
    #[serde(default)]
    side: copperweft_model::Side,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sourcing: Option<copperweft_model::Sourcing>,
    #[serde(default, skip_serializing_if = "is_false")]
    dnp: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    silk_offset: Option<copperweft_model::silk::SilkOffset>,
    #[serde(default)]
    provenance: copperweft_model::Provenance,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Tracks and vias are handled as one unit. Discarding only one of them cuts the connections that cross layers.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
struct RoutingFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tracks: Vec<Entry<Track>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    vias: Vec<Entry<Via>>,
}

/// One zone. **It holds even the fill.**
///
/// # Why a derived thing is saved
///
/// [`Zone::filled`] can be made from "outline + obstacles + rules", so
/// the model treats it as a cache and does not write it into its own JSON.
///
/// But **only a zone we filled ourselves can be regenerated**. For the zones of an imported board,
/// how the original tool filled them is unknown, so they would not come back in the same shape.
/// If the format says "reading gives exactly the same thing", it has to hold this.
///
/// A refill overwrites it. A stale fill from before a person moved the outline
/// does not linger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ZoneEntry {
    id: u64,
    #[serde(flatten)]
    zone: Zone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    filled: Option<Vec<Polygon>>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
struct ZonesFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    zones: Vec<ZoneEntry>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
struct KeepoutsFile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keepouts: Vec<Entry<Keepout>>,
}

// ── Errors ────────────────────────────────────

/// The errors of reading and writing a project.
#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the contents of {path} are malformed: {source}")]
    Malformed {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "the format version is {found}. This build reads 1 through {FORMAT_VERSION}. \
         Reading a file of another version would silently drop settings this build does not know"
    )]
    UnsupportedVersion { found: u32 },
    #[error(
        "{path} has no digest recorded in project.json. \
         It was not written by saving this project"
    )]
    Unrecorded { path: String },
    #[error(
        "{path} differs from when it was saved (recorded {recorded}, actual {actual}). \
         It was either edited by hand or corrupted"
    )]
    DigestMismatch {
        path: String,
        recorded: String,
        actual: String,
    },
    #[error("the footprint {wanted} used by component {reference} is not in library/")]
    MissingFootprint { reference: String, wanted: String },
}

/// A footprint reference had drifted from the footprint on the library side.
///
/// **Loading does not stop.** The copy is used to finish reading, and only the drift is reported.
/// Stopping would make past boards impossible to open the moment a library is updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftedFootprint {
    pub reference: FootprintRef,
    /// The digest recorded at save time.
    pub recorded: String,
    /// The digest recomputed from the copy.
    pub actual: String,
}

impl core::fmt::Display for DriftedFootprint {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&tr!(
            "The contents of {reference} differ from the record (recorded {recorded}, actual {actual})",
            reference = self.reference,
            recorded = self.recorded,
            actual = self.actual
        ))
    }
}

/// The result of loading.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub board: Board,
    /// The symbols used to check this board.
    ///
    /// # Why the project carries them
    ///
    /// The decisions of ERC depend on the pin kinds of the symbols. **Looking them up in the library
    /// of the machine at hand would make the result of the checks differ from machine to machine**.
    /// Following the same idea as the footprint copies, what was used is kept in the project.
    pub symbols: Vec<copperweft_model::Symbol>,
    /// Where the symbols sit in the schematic. Empty if there is no `schematic.json`
    /// (a board with no schematic drawn is a complete project).
    ///
    /// **It contains no wires.** The connections are derived from [`Board::netlist`] every time, so
    /// a saved drawing can never disagree with the circuit.
    pub schematic: Schematic,
    /// The design rules and the check settings.
    pub settings: Settings,
    /// The references that had drifted from the library side. **If not empty, show them to the person.**
    pub drifted: Vec<DriftedFootprint>,
}

/// The check settings (`checks.json`).
///
/// # Why a separate file from the design data
///
/// "Ignore this check" is **a person's decision**, a different thing from the shape of the board.
/// Mixed together, merely changing a setting would produce a diff in the design data.
///
/// # Why they are saved
///
/// If the decision to ignore were lost on restart, the person would dismiss the same warning every time and
/// would eventually stop looking at the checks altogether.
///
/// # Split into two files
///
/// The design rules are `rules.json`, the check settings are `checks.json`.
/// **A diff in the ERC settings just because a clearance was fixed would be poor design.**
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Settings {
    /// The design rules. It holds **the inputs, not the answers** (`StoredRules`).
    #[serde(default)]
    pub rules: StoredRules,
    /// The severity of each ERC check.
    #[serde(default)]
    pub erc: ErcOptions,
}

// ── Writing ─────────────────────────────────

/// Application history, outside the design digests.
pub const WORKFLOW_FILE: &str = "workflow.json";
/// Last writer and revision, outside the design digests.
pub const REVISION_FILE: &str = "revision.json";
const PROJECT: &str = "project.json";
const NETLIST: &str = "netlist.json";
const PLACEMENT: &str = "placement.json";
const ROUTING_LOCKED: &str = "routing.locked.json";
const ROUTING_AUTO: &str = "routing.auto.json";
const ZONES_LOCKED: &str = "zones.locked.json";
const ZONES_AUTO: &str = "zones.auto.json";
const KEEPOUTS: &str = "keepouts.json";
const CHECKS: &str = "checks.json";
const RULES: &str = "rules.json";
const SYMBOLS: &str = "symbols.json";
const SCHEMATIC: &str = "schematic.json";
const LIBRARY_MANIFEST: &str = "library.json";
const LIBRARY: &str = "library";

/// Where in `library/` a footprint goes.
fn library_path(reference: &FootprintRef) -> String {
    format!("{LIBRARY}/{}/{}.json", reference.library, reference.name)
}

/// The reference of this footprint. If it has none, it goes into the project's own library.
fn reference_for(footprint: &Footprint) -> FootprintRef {
    footprint
        .origin
        .clone()
        .unwrap_or_else(|| FootprintRef::new(LOCAL_LIBRARY, footprint.name.clone()))
}

/// Adopts footprints with no origin into the library that belongs to this project alone.
///
/// # Why this normalisation
///
/// A footprint authored from dimensions has `origin` `None` — "it came from nowhere".
/// But on saving, the footprint itself is put in `library/local/`, so **from that moment
/// it is a resident of this project's library**. Putting it back to `None` on reading
/// would leave a dangling state, "saved but with no origin", around for good.
///
/// So the meaning of writing was settled as "adopting". That is why
/// `read(write(board))` equals the `adopt`ed form.
/// **From the second time on nothing changes** ([`Self`] is idempotent), so repeated round trips
/// neither add nor remove anything.
pub fn adopt(board: &mut Board) {
    for (_, footprint) in board.footprints.iter_mut() {
        if footprint.origin.is_none() {
            footprint.origin = Some(FootprintRef::new(LOCAL_LIBRARY, footprint.name.clone()));
        }
    }
}

/// What [`write`] saves: the same parts [`read`] returns in [`Loaded`], borrowed.
#[derive(Debug, Clone, Copy)]
pub struct Project<'a> {
    pub board: &'a Board,
    /// The symbols used to check this board (see [`Loaded::symbols`]).
    pub symbols: &'a [copperweft_model::Symbol],
    /// Where the symbols sit in the schematic.
    pub schematic: &'a Schematic,
    pub settings: &'a Settings,
}

/// Writes a project out to a project directory.
///
/// The directory is created if it does not exist. Existing files of the same name are replaced.
/// **Unknown files are not deleted** — this is not a format that deletes a note a person left there.
///
/// # An empty schematic leaves no file
///
/// If the schematic is empty, `schematic.json` is not written, and **a previous one is deleted if present**.
/// Leaving it would bring the previous schematic back on reopening, after saving with every component removed.
/// This does not go against "unknown files are not deleted" — this is our own file.
pub fn write(dir: &Path, project: &Project<'_>) -> Result<(), ProjectError> {
    save(dir, project, None)
}

mod transaction;

/// Include the window's workflow and revision in the same save, outside
/// the board digests so existing readers can still open the project.
pub fn write_with_state(
    dir: &Path,
    project: &Project<'_>,
    workflow: &impl Serialize,
    revision: &impl Serialize,
) -> Result<(), ProjectError> {
    save(dir, project, Some((to_json(workflow)?, to_json(revision)?)))
}

fn save(
    dir: &Path,
    project: &Project<'_>,
    state: Option<(String, String)>,
) -> Result<(), ProjectError> {
    let Project {
        board,
        symbols,
        schematic,
        settings,
    } = *project;
    let mut files: Vec<(String, String)> = Vec::new();
    if !schematic.is_empty() {
        // **The order stays as it was passed in.** It carries the stacking order: later is nearer the front.
        files.push((SCHEMATIC.into(), to_json(schematic)?));
    }
    if !symbols.is_empty() {
        // Fix the order by name. **If the order changed from run to run, the diff would be unreadable.**
        let mut sorted: Vec<copperweft_model::Symbol> = symbols.to_vec();
        sorted.sort_by(|a, b| a.name.cmp(&b.name));
        files.push((SYMBOLS.into(), to_json(&sorted)?));
    }
    files.push((RULES.into(), to_json(&settings.rules)?));
    files.push((CHECKS.into(), to_json(&settings.erc)?));

    // The footprints themselves go in library/, and placement holds references only.
    let mut refs: BTreeMap<FootprintId, FootprintRef> = BTreeMap::new();
    let mut manifest: Vec<LibraryEntry> = Vec::new();
    let mut paths = std::collections::BTreeSet::new();
    for (id, footprint) in board.footprints.iter() {
        let mut stored = footprint.clone();
        let mut reference = reference_for(footprint);
        // Variants with different stencil layers can share a display name.
        // Give each ID a stable library path, even on case-insensitive volumes.
        let base = reference.name.clone();
        let mut suffix = 1;
        while !paths.insert(library_path(&reference).to_lowercase()) {
            suffix += 1;
            reference.name = format!("{base}-{suffix}");
        }
        // No reference is written inside the copy. The reference is held on the library.json side.
        stored.origin = None;
        let text = to_json(&stored)?;
        let reference = reference.with_digest(digest_of(&text));
        files.push((library_path(&reference), text));
        manifest.push(LibraryEntry {
            id: id.raw(),
            reference: reference.clone(),
        });
        refs.insert(*id, reference);
    }
    files.push((LIBRARY_MANIFEST.into(), to_json(&manifest)?));

    let placement: Vec<PlacedComponent> = board
        .components
        .iter()
        .map(|(id, component)| PlacedComponent {
            id: id.raw(),
            // Placement holds only "which one is used". The digest is held by library.json.
            footprint: refs.get(&component.footprint).map_or_else(
                // A reference with nothing behind it. The board is broken, but it is kept and shown rather than dropped on writing.
                || FootprintRef::new(LOCAL_LIBRARY, "(missing)"),
                |found| FootprintRef::new(found.library.clone(), found.name.clone()),
            ),
            component: ComponentBody {
                reference: component.reference.clone(),
                value: component.value.clone(),
                at: component.at,
                rotation: component.rotation,
                side: component.side,
                sourcing: component.sourcing.clone(),
                dnp: component.dnp,
                silk_offset: component.silk_offset,
                provenance: component.provenance.clone(),
            },
        })
        .collect();
    files.push((PLACEMENT.into(), to_json(&placement)?));
    files.push((NETLIST.into(), to_json(&board.netlist)?));

    // Split the person's work from the machine's work. The decision is left to Provenance.
    let (auto_tracks, locked_tracks): (Vec<_>, Vec<_>) = board
        .tracks
        .iter()
        .map(|(id, track)| (id.raw(), track.clone()))
        .partition(|(_, track)| track.provenance.is_regenerable());
    let (auto_vias, locked_vias): (Vec<_>, Vec<_>) = board
        .vias
        .iter()
        .map(|(id, via)| (id.raw(), via.clone()))
        .partition(|(_, via)| via.provenance.is_regenerable());
    files.push((
        ROUTING_LOCKED.into(),
        to_json(&routing(locked_tracks, locked_vias))?,
    ));
    files.push((
        ROUTING_AUTO.into(),
        to_json(&routing(auto_tracks, auto_vias))?,
    ));

    let (auto_zones, locked_zones): (Vec<_>, Vec<_>) = board
        .zones
        .iter()
        .map(|(id, zone)| (id.raw(), zone.clone()))
        .partition(|(_, zone)| zone.provenance.is_regenerable());
    files.push((ZONES_LOCKED.into(), to_json(&zones(locked_zones))?));
    files.push((ZONES_AUTO.into(), to_json(&zones(auto_zones))?));

    let keepouts = KeepoutsFile {
        keepouts: board
            .keepouts
            .iter()
            .map(|(id, keepout)| Entry {
                id: id.raw(),
                value: keepout.clone(),
            })
            .collect(),
    };
    files.push((KEEPOUTS.into(), to_json(&keepouts)?));

    // Older applications discard local copper offsets and pad rules, and
    // lose named classes on save. Keep ordinary projects v1-compatible.
    let needs_v2 = settings.rules.net_classes.is_some()
        || board.footprints.values().any(|f| {
            f.pads.iter().any(|p| {
                p.shape_offset.is_some() || p.clearance.is_some() || p.zone_connection.is_some()
            })
        });
    // Older readers would silently drop independent openings or stencil ratios.
    let needs_v4 = board
        .footprints
        .values()
        .any(|f| !f.openings.is_empty() || f.pads.iter().any(|p| p.paste_ratio_ppm.is_some()));
    let project = ProjectFile {
        format_version: if needs_v4 {
            FORMAT_VERSION
        } else if board
            .footprints
            .values()
            .any(|f| f.pads.iter().any(|p| p.slot.is_some()))
            || board.outline.len() > 1
            || board.zones.values().any(|z| !z.holes.is_empty())
            || board.keepouts.values().any(|k| k.rules.no_pad)
        {
            3
        } else if needs_v2 {
            2
        } else {
            1
        },
        outline: board.outline.clone(),
        stackup: board.stackup.clone(),
        origin_mode: board.origin_mode,
        auxiliary_origin: board.auxiliary_origin,
        counters: Counters {
            footprints: board.footprints.next_raw(),
            components: board.components.next_raw(),
            tracks: board.tracks.next_raw(),
            vias: board.vias.next_raw(),
            zones: board.zones.next_raw(),
            keepouts: board.keepouts.next_raw(),
        },
        digests: files
            .iter()
            .map(|(name, text)| (name.clone(), digest_of(text)))
            .collect(),
    };

    files.push((PROJECT.into(), to_json(&project)?));
    if let Some((workflow, revision)) = state {
        files.push((WORKFLOW_FILE.into(), workflow));
        files.push((REVISION_FILE.into(), revision));
    }
    transaction::commit(dir, files)
}

fn routing(tracks: Vec<(u64, Track)>, vias: Vec<(u64, Via)>) -> RoutingFile {
    RoutingFile {
        tracks: tracks
            .into_iter()
            .map(|(id, value)| Entry { id, value })
            .collect(),
        vias: vias
            .into_iter()
            .map(|(id, value)| Entry { id, value })
            .collect(),
    }
}

fn zones(zones: Vec<(u64, Zone)>) -> ZonesFile {
    ZonesFile {
        zones: zones
            .into_iter()
            .map(|(id, mut zone)| {
                // The fill does not appear in the Zone's own JSON, so it is put beside it.
                let filled = zone.filled.take();
                ZoneEntry { id, zone, filled }
            })
            .collect(),
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<String, ProjectError> {
    // End with a newline. **So that line-oriented tools (git, diff) can handle the last line.**
    serde_json::to_string_pretty(value)
        .map(|mut text| {
            text.push('\n');
            text
        })
        .map_err(|source| ProjectError::Malformed {
            path: PathBuf::from("(writing)"),
            source,
        })
}

// ── Reading ─────────────────────────────────

/// Reads a board from a project directory.
///
/// Every file that is read is checked against the digest `project.json` records for it:
/// a file that differs, or that has no record, is refused by name.
pub fn read(dir: &Path) -> Result<Loaded, ProjectError> {
    let project: ProjectFile = read_json(dir, PROJECT)?;
    if !(1..=FORMAT_VERSION).contains(&project.format_version) {
        return Err(ProjectError::UnsupportedVersion {
            found: project.format_version,
        });
    }

    let verify = |name: &str, text: &str| -> Result<(), ProjectError> {
        let Some(recorded) = project.digests.get(name) else {
            return Err(ProjectError::Unrecorded {
                path: name.to_owned(),
            });
        };
        let actual = digest_of(text);
        if &actual == recorded {
            return Ok(());
        }
        Err(ProjectError::DigestMismatch {
            path: name.to_owned(),
            recorded: recorded.clone(),
            actual,
        })
    };

    let placement_text = read_text(dir, PLACEMENT)?;
    verify(PLACEMENT, &placement_text)?;
    let placement: Vec<PlacedComponent> = from_json(dir, PLACEMENT, &placement_text)?;

    let netlist_text = read_text(dir, NETLIST)?;
    verify(NETLIST, &netlist_text)?;
    let netlist: Netlist = from_json(dir, NETLIST, &netlist_text)?;

    // The list of the footprints this board uses. This is what holds the IDs and the digests.
    let manifest_text = read_text(dir, LIBRARY_MANIFEST)?;
    verify(LIBRARY_MANIFEST, &manifest_text)?;
    let manifest: Vec<LibraryEntry> = from_json(dir, LIBRARY_MANIFEST, &manifest_text)?;

    let mut footprints: Vec<(FootprintId, Footprint)> = Vec::new();
    let mut by_ref: BTreeMap<FootprintRef, FootprintId> = BTreeMap::new();
    let mut drifted = Vec::new();

    for entry in &manifest {
        // The digest is not part of the identity. The same library:name is the same footprint.
        let key = FootprintRef {
            digest: None,
            ..entry.reference.clone()
        };
        let name = library_path(&entry.reference);
        let text = std::fs::read_to_string(dir.join(&name)).map_err(|_| {
            ProjectError::MissingFootprint {
                reference: placement
                    .iter()
                    .find(|placed| placed.footprint == key)
                    .map_or_else(|| "(unknown)".to_owned(), |p| p.component.reference.clone()),
                wanted: entry.reference.to_string(),
            }
        })?;
        verify(&name, &text)?;

        // Has the library side changed? **Report it without stopping.**
        if let Some(recorded) = &entry.reference.digest {
            let actual = digest_of(&text);
            if &actual != recorded {
                drifted.push(DriftedFootprint {
                    reference: entry.reference.clone(),
                    recorded: recorded.clone(),
                    actual,
                });
            }
        }

        let mut footprint: Footprint = from_json(dir, &name, &text)?;
        // It became a resident of this library at the moment it was saved (`adopt`).
        footprint.origin = Some(key.clone());
        let id = FootprintId::from_raw(entry.id);
        by_ref.insert(key, id);
        footprints.push((id, footprint));
    }

    let components: Vec<(ComponentId, Component)> = placement
        .iter()
        .map(|placed| {
            let key = FootprintRef {
                digest: None,
                ..placed.footprint.clone()
            };
            let footprint = by_ref
                .get(&key)
                .copied()
                .unwrap_or(FootprintId::from_raw(0));
            (
                ComponentId::from_raw(placed.id),
                Component {
                    reference: placed.component.reference.clone(),
                    value: placed.component.value.clone(),
                    footprint,
                    at: placed.component.at,
                    rotation: placed.component.rotation,
                    side: placed.component.side,
                    sourcing: placed.component.sourcing.clone(),
                    dnp: placed.component.dnp,
                    silk_offset: placed.component.silk_offset,
                    provenance: placed.component.provenance.clone(),
                },
            )
        })
        .collect();

    let mut tracks: Vec<(TrackId, Track)> = Vec::new();
    let mut vias: Vec<(ViaId, Via)> = Vec::new();
    for (name, required) in [(ROUTING_LOCKED, true), (ROUTING_AUTO, false)] {
        let Some(text) = read_file(dir, name, required)? else {
            continue;
        };
        verify(name, &text)?;
        let file: RoutingFile = from_json(dir, name, &text)?;
        tracks.extend(
            file.tracks
                .into_iter()
                .map(|e| (TrackId::from_raw(e.id), e.value)),
        );
        vias.extend(
            file.vias
                .into_iter()
                .map(|e| (ViaId::from_raw(e.id), e.value)),
        );
    }

    let mut zone_entries: Vec<(ZoneId, Zone)> = Vec::new();
    for (name, required) in [(ZONES_LOCKED, true), (ZONES_AUTO, false)] {
        let Some(text) = read_file(dir, name, required)? else {
            continue;
        };
        verify(name, &text)?;
        let file: ZonesFile = from_json(dir, name, &text)?;
        zone_entries.extend(file.zones.into_iter().map(|e| {
            let mut zone = e.zone;
            zone.filled = e.filled;
            (ZoneId::from_raw(e.id), zone)
        }));
    }

    let keepouts_text = read_text(dir, KEEPOUTS)?;
    verify(KEEPOUTS, &keepouts_text)?;
    let keepouts_file: KeepoutsFile = from_json(dir, KEEPOUTS, &keepouts_text)?;
    let keepouts: Vec<(KeepoutId, Keepout)> = keepouts_file
        .keepouts
        .into_iter()
        .map(|e| (KeepoutId::from_raw(e.id), e.value))
        .collect();

    let rules_text = read_text(dir, RULES)?;
    verify(RULES, &rules_text)?;
    let checks_text = read_text(dir, CHECKS)?;
    verify(CHECKS, &checks_text)?;
    let settings = Settings {
        rules: from_json(dir, RULES, &rules_text)?,
        erc: from_json(dir, CHECKS, &checks_text)?,
    };
    // Written only when there are symbols.
    let symbols = match read_text_if_present(dir, SYMBOLS)? {
        Some(text) => {
            verify(SYMBOLS, &text)?;
            from_json(dir, SYMBOLS, &text)?
        }
        None => Vec::new(),
    };
    // Written only when something is drawn: a board with no schematic is a complete project.
    let schematic = match read_text_if_present(dir, SCHEMATIC)? {
        Some(text) => {
            verify(SCHEMATIC, &text)?;
            from_json(dir, SCHEMATIC, &text)?
        }
        None => Schematic::default(),
    };

    let board = Board {
        outline: project.outline,
        footprints: Store::restore(footprints, project.counters.footprints),
        components: Store::restore(components, project.counters.components),
        tracks: Store::restore(tracks, project.counters.tracks),
        vias: Store::restore(vias, project.counters.vias),
        zones: Store::restore(zone_entries, project.counters.zones),
        keepouts: Store::restore(keepouts, project.counters.keepouts),
        netlist,
        stackup: project.stackup,
        origin_mode: project.origin_mode,
        auxiliary_origin: project.auxiliary_origin,
    };
    Ok(Loaded {
        board,
        symbols,
        schematic,
        settings,
        drifted,
    })
}

/// Whether this is a project directory.
pub fn is_project(dir: &Path) -> bool {
    dir.join(PROJECT).is_file()
}

fn read_text(dir: &Path, name: &str) -> Result<String, ProjectError> {
    let path = dir.join(name);
    std::fs::read_to_string(&path).map_err(|source| ProjectError::Read { path, source })
}

/// A file that must be there (`required`), or one whose absence means "nothing" (`None`).
fn read_file(dir: &Path, name: &str, required: bool) -> Result<Option<String>, ProjectError> {
    if required {
        read_text(dir, name).map(Some)
    } else {
        read_text_if_present(dir, name)
    }
}

/// `None` if absent, for the files that are optional by design.
fn read_text_if_present(dir: &Path, name: &str) -> Result<Option<String>, ProjectError> {
    let path = dir.join(name);
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ProjectError::Read { path, source }),
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(dir: &Path, name: &str) -> Result<T, ProjectError> {
    let text = read_text(dir, name)?;
    from_json(dir, name, &text)
}

fn from_json<T: for<'de> Deserialize<'de>>(
    dir: &Path,
    name: &str,
    text: &str,
) -> Result<T, ProjectError> {
    serde_json::from_str(text).map_err(|source| ProjectError::Malformed {
        path: dir.join(name),
        source,
    })
}

#[cfg(test)]
mod tests;
