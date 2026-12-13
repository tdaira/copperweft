//! The part library. It is kept on disk **in KiCad's own formats**, and it records where each part came from.
//!
//! # Why KiCad's formats
//!
//! With a format of our own, nobody could open a part in KiCad to check its shape, and
//! a library downloaded from a manufacturer or a part-library service could not be added as it is.
//! Symbols are `.kicad_sym`, footprints are `.kicad_mod`.
//! The layout on disk is one that KiCad can open as a library directly.
//!
//! ```text
//! <root>/parts.json                           the index (part number → symbol, footprint, origin)
//! <root>/symbols/<symbol name>.kicad_sym      one symbol per file
//! <root>/footprints.pretty/<footprint name>.kicad_mod
//! ```
//!
//! # Why the origin is recorded
//!
//! A part that cannot be downloaded is **authored by the AI from the datasheet**.
//! A person must be able to check afterwards whether the authored shape is right.
//! A part with no record of "where it came from ([`Origin`])" and "which place in the datasheet
//! backs it ([`Evidence`])" can be wrong without anyone noticing. [`Library::verify`]
//! reports the absence of that record as a mismatch in its own right.
//!
//! # Authoring writes dimensions only
//!
//! The AI is not asked to write S-expressions. [`FootprintSpec`] and [`SymbolSpec`] are
//! shaped so that the numbers of the datasheet can be written straight into JSON, and
//! [`build_footprint`] and [`build_symbol`] turn them into the model. That leaves no room
//! for a misspelt S-expression to garble the shape.

mod author;
pub mod generate;

use std::path::{Path, PathBuf};

use copperweft_i18n::tr;
use copperweft_io_kicad::{KicadError, Node, ReadFootprint};
use copperweft_model::{Footprint, Symbol};
use serde::{Deserialize, Serialize};

pub use author::{
    FootprintSheet, FootprintSpec, PadShapeSpec, PadSpec, PinSide, PinSpec, SymbolSpec,
    TwoTerminal, build_footprint, build_symbol, single_pin, two_terminal,
};

const INDEX_FILE: &str = "parts.json";
const SYMBOL_DIR: &str = "symbols";
const FOOTPRINT_DIR: &str = "footprints.pretty";
const SYMBOL_EXTENSION: &str = "kicad_sym";
const FOOTPRINT_EXTENSION: &str = "kicad_mod";

/// The version of the index format. **Raise it whenever the shape changes** — so that an old index is never silently misread.
const INDEX_VERSION: u32 = 1;

/// One kind of part: a part number, and the symbol, footprint and origin that stand for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// The manufacturer's part number. **This is the key.** Case is ignored.
    pub mpn: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub manufacturer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The category. Free text (`mcu`, `flash`, `capacitor` …). A handle for searching.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// The name of the symbol in `symbols/`.
    pub symbol: String,
    /// The name of the footprint in `footprints.pretty/`.
    pub footprint: String,
    /// The URL of the datasheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub datasheet: Option<String>,
    pub origin: Origin,
    /// Which places in the datasheet back this part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
}

/// Where the symbol and the footprint came from.
///
/// **They differ in how far they can be trusted.** A downloaded one is the shape the manufacturer drew;
/// an authored one is the result of somebody reading the datasheet. The latter is what a person reviews.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Origin {
    /// A KiCad file was downloaded and imported as it was.
    Imported {
        /// Where it was taken from. A URL or a file path.
        source: String,
    },
    /// It could not be downloaded, so it was authored from the datasheet.
    Authored {
        /// Who authored it. The name of an AI or of a person.
        by: String,
    },
}

/// One piece of evidence in the datasheet. Example: page 812, "Figure 250: QFN48 land pattern".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub note: String,
}

/// A part as a person or an AI writes it for `lib put-part`.
///
/// **The same fields as [`Part`], read strictly**: a field nobody knows is
/// refused by name. The ledger itself (`parts.json`) is read as [`Part`],
/// leniently, so that a library written by a newer program still opens; a
/// file written by hand is where a misspelt field would be dropped without a
/// word (`datashet`, and the part has no datasheet).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartSpec {
    pub mpn: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: String,
    pub symbol: String,
    pub footprint: String,
    #[serde(default)]
    pub datasheet: Option<String>,
    pub origin: OriginSpec,
    #[serde(default)]
    pub evidence: Vec<EvidenceSpec>,
}

/// [`Origin`], read strictly (see [`PartSpec`]).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OriginSpec {
    Imported { source: String },
    Authored { by: String },
}

/// [`Evidence`], read strictly (see [`PartSpec`]).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceSpec {
    #[serde(default)]
    pub page: Option<u32>,
    pub note: String,
}

impl From<PartSpec> for Part {
    fn from(spec: PartSpec) -> Self {
        Self {
            mpn: spec.mpn,
            manufacturer: spec.manufacturer,
            description: spec.description,
            category: spec.category,
            symbol: spec.symbol,
            footprint: spec.footprint,
            datasheet: spec.datasheet,
            origin: match spec.origin {
                OriginSpec::Imported { source } => Origin::Imported { source },
                OriginSpec::Authored { by } => Origin::Authored { by },
            },
            evidence: spec
                .evidence
                .into_iter()
                .map(|evidence| Evidence {
                    page: evidence.page,
                    note: evidence.note,
                })
                .collect(),
        }
    }
}

/// A failed library operation. **It always says which file and which part it is about.**
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot read the index {}: {why}", path.display())]
    Index { path: PathBuf, why: String },
    #[error("{}: {source}", path.display())]
    Kicad { path: PathBuf, source: KicadError },
    #[error("{} contains no symbols", path.display())]
    NoSymbols { path: PathBuf },
    #[error("{} has no symbol {name:?}", path.display())]
    NoSuchSymbol { path: PathBuf, name: String },
    #[error(
        "{}: {parent:?}, which symbol {name:?} extends, is neither in the same file nor in a file beside it",
        path.display()
    )]
    MissingParent {
        path: PathBuf,
        name: String,
        parent: String,
    },
    #[error("the name {name:?} points outside the library and cannot be used")]
    UnsafeName { name: String },
    #[error(
        "the file {} for the name {name:?} already holds a different one, {existing:?}",
        path.display()
    )]
    NameCollision {
        name: String,
        existing: String,
        path: PathBuf,
    },
    #[error("the library has no symbol {name:?}")]
    MissingSymbol { name: String },
    #[error("the library has no footprint {name:?}")]
    MissingFootprint { name: String },
    #[error("the library has no part {mpn:?}")]
    UnknownPart { mpn: String },
    #[error("a part with an empty part number cannot be registered")]
    EmptyMpn,
    #[error("the symbol {symbol:?} of part {mpn:?} is not in the library; add it first")]
    PartNeedsSymbol { mpn: String, symbol: String },
    #[error("the footprint {footprint:?} of part {mpn:?} is not in the library; add it first")]
    PartNeedsFootprint { mpn: String, footprint: String },
    #[error("cannot build the dimensions of footprint {name:?}: {why}")]
    Spec { name: String, why: String },
}

pub type Result<T> = core::result::Result<T, LibraryError>;

/// A discrepancy that [`Library::verify`] finds.
///
/// **Not an error.** The part can be registered, but a person should look at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// A named pad has no matching pin in the symbol.
    ///
    /// It becomes copper with no way to connect a net to it.
    PadWithoutPin { pad: String },
    /// A pin of the symbol has no matching pad in the footprint.
    ///
    /// A wire connected in the schematic arrives nowhere on the board.
    PinWithoutPad { pin: String, name: String },
    /// There is no datasheet URL. **The evidence cannot be traced.**
    MissingDatasheet,
    /// It was authored from the datasheet, but nothing says where in it.
    AuthoredWithoutEvidence { by: String },
    /// The footprint file has something the model cannot represent.
    ///
    /// The shape that was read may differ from the real thing.
    FootprintNotFullyRead { detail: String },
}

impl core::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Mismatch::PadWithoutPin { pad } => f.write_str(&tr!(
                "Pad {pad} has no matching pin in the symbol",
                pad = pad
            )),
            Mismatch::PinWithoutPad { pin, name } if name.is_empty() => f.write_str(&tr!(
                "Pin {pin} has no matching pad in the footprint",
                pin = pin
            )),
            Mismatch::PinWithoutPad { pin, name } => f.write_str(&tr!(
                "Pin {pin} ({name}) has no matching pad in the footprint",
                pin = pin,
                name = name
            )),
            Mismatch::MissingDatasheet => f.write_str(tr!("There is no datasheet URL")),
            Mismatch::AuthoredWithoutEvidence { by } => f.write_str(&tr!(
                "{by} authored this part from the datasheet, but no evidence (page or figure number) is recorded",
                by = by
            )),
            Mismatch::FootprintNotFullyRead { detail } => f.write_str(&tr!(
                "The footprint has something that could not be read completely: {detail}",
                detail = detail
            )),
        }
    }
}

/// The contents of `parts.json`.
#[derive(Debug, Serialize, Deserialize)]
struct Index {
    version: u32,
    parts: Vec<Part>,
}

/// A part library on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Library {
    root: PathBuf,
    /// In part-number order. **The order is fixed** — the index is diffed in git, and
    /// if it were in insertion order, the same contents would be a different file for each person.
    parts: Vec<Part>,
}

/// The key used to compare part numbers. Case is ignored.
fn key(mpn: &str) -> String {
    mpn.trim().to_lowercase()
}

/// Makes a file name (without extension) from a name.
///
/// # Why the name is not used as it is
///
/// Names come from outside (the contents of a downloaded file, a name the AI chose).
/// Joining a name like `../../etc/x` onto a path as it is **writes outside the library**.
/// Names that point outside are refused; in the others, characters that cannot be used in a file name are replaced with `_`.
fn file_stem(name: &str) -> Result<String> {
    let unsafe_name = || LibraryError::UnsafeName {
        name: name.to_owned(),
    };
    if name.trim().is_empty() || name.starts_with(['/', '\\']) || name.contains('\0') {
        return Err(unsafe_name());
    }
    if name
        .split(['/', '\\'])
        .any(|piece| piece == ".." || piece == ".")
    {
        return Err(unsafe_name());
    }
    let stem: String = name
        .chars()
        .map(|letter| match letter {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other if other.is_control() => '_',
            other => other,
        })
        .collect();
    Ok(stem)
}

fn read_text(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|source| LibraryError::Io {
        path: path.to_owned(),
        source,
    })
}

/// Writes everything first, then replaces the file.
///
/// **Even if the process dies partway, no half-written file is left behind.**
/// A broken index makes the whole library impossible to open.
fn write_text(path: &Path, text: &str) -> Result<()> {
    let io = |at: &Path| {
        let at = at.to_owned();
        move |source| LibraryError::Io { path: at, source }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io(parent))?;
    }
    let mut partial = path.as_os_str().to_owned();
    partial.push(".tmp");
    let partial = PathBuf::from(partial);
    std::fs::write(&partial, text).map_err(io(&partial))?;
    std::fs::rename(&partial, path).map_err(io(path))
}

/// The files in `dir` whose extension is `extension`, in name order.
fn files_in(dir: &Path, extension: &str) -> Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        // A directory that does not exist yet is simply empty.
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(LibraryError::Io {
                path: dir.to_owned(),
                source,
            });
        }
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|end| end.to_str()) == Some(extension))
        .collect();
    out.sort();
    Ok(out)
}

fn read_symbols_at(path: &Path) -> Result<Vec<Symbol>> {
    copperweft_io_kicad::read_symbol_library(&read_text(path)?).map_err(|source| {
        LibraryError::Kicad {
            path: path.to_owned(),
            source,
        }
    })
}

/// Reads a `.kicad_sym` as an S-expression tree.
fn read_symbol_tree(path: &Path) -> Result<Node> {
    let kicad = |source| LibraryError::Kicad {
        path: path.to_owned(),
        source,
    };
    let root = copperweft_io_kicad::parse(&read_text(path)?)
        .map_err(|why| kicad(KicadError::Malformed(why)))?;
    if root.is("kicad_symbol_lib") {
        Ok(root)
    } else {
        Err(kicad(KicadError::NotASymbolLibrary))
    }
}

fn symbol_name(symbol: &Node) -> Option<&str> {
    symbol.items().get(1).and_then(Node::word)
}

/// Makes a derived symbol (`extends`) stand alone by copying its parent's contents. A symbol that is not derived is returned as it is.
fn standing_alone(path: &Path, root: &Node, symbol: &Node, depth: u32) -> Result<Node> {
    let Some(parent_name) = symbol
        .get("extends")
        .and_then(|extends| extends.items().get(1))
        .and_then(Node::word)
    else {
        return Ok(symbol.clone());
    };
    let name = symbol_name(symbol).unwrap_or_default();
    let missing = || LibraryError::MissingParent {
        path: path.to_owned(),
        name: name.to_owned(),
        parent: parent_name.to_owned(),
    };
    // A parent that itself borrows from a parent should not occur in KiCad, but make sure this stops even if they form a loop
    if depth > 8 {
        return Err(missing());
    }
    let named = |tree: &Node| {
        tree.all("symbol")
            .find(|candidate| symbol_name(candidate) == Some(parent_name))
            .cloned()
    };
    let parent = match named(root) {
        Some(parent) => standing_alone(path, root, &parent, depth + 1)?,
        None => {
            // In a library with one symbol per file, the parent lives in a file beside this one
            let beside = file_stem(parent_name)
                .ok()
                .and_then(|stem| Some(path.parent()?.join(format!("{stem}.{SYMBOL_EXTENSION}"))))
                .filter(|beside| beside.is_file())
                .ok_or_else(missing)?;
            let tree = read_symbol_tree(&beside)?;
            let parent = named(&tree).ok_or_else(missing)?;
            standing_alone(&beside, &tree, &parent, depth + 1)?
        }
    };

    let property_name = |node: &Node| node.items().get(1).and_then(Node::word).map(str::to_owned);
    let own: Vec<&Node> = symbol.all("property").collect();
    let mut items = vec![Node::Atom("symbol".into()), Node::Text(name.to_owned())];
    let mut taken: Vec<String> = Vec::new();
    // Properties that only the child has go right after the parent's run of properties
    let mut after_properties = items.len();
    for item in parent.items().iter().skip(2) {
        if item.is("property") {
            let key = property_name(item);
            // For a property of the same name, the child's wins (value, footprint, datasheet)
            let chosen = own
                .iter()
                .find(|mine| property_name(mine) == key)
                .map_or(item, |mine| *mine);
            taken.extend(key);
            items.push(chosen.clone());
            after_properties = items.len();
        } else if item.is("symbol") {
            // The inner drawings (`Parent_1_1`) get the head of their name swapped for the child's name
            let mut inner = item.items().to_vec();
            if let Some(old) = inner.get(1).and_then(Node::word) {
                let renamed = old
                    .strip_prefix(parent_name)
                    .map_or_else(|| old.to_owned(), |rest| format!("{name}{rest}"));
                inner[1] = Node::Text(renamed);
            }
            items.push(Node::List(inner));
        } else {
            items.push(item.clone());
        }
    }
    let extra: Vec<Node> = own
        .into_iter()
        .filter(|mine| property_name(mine).is_none_or(|key| !taken.contains(&key)))
        .cloned()
        .collect();
    items.splice(after_properties..after_properties, extra);
    Ok(Node::List(items))
}

/// Reads a footprint file. The name is assigned by the rule in [`footprint_name`].
fn read_footprint_at(path: &Path) -> Result<ReadFootprint> {
    let mut read = copperweft_io_kicad::read_footprint(&read_text(path)?).map_err(|source| {
        LibraryError::Kicad {
            path: path.to_owned(),
            source,
        }
    })?;
    read.footprint.name = footprint_name(path, &read.footprint.name);
    Ok(read)
}

/// The name of a footprint. **If the file name and the name inside disagree, the file name wins.**
///
/// KiCad refers to a footprint in a `.pretty` by its file name and does not look at the name
/// written inside. A download can hold several variants of one footprint (density levels `X` / `X-M` / `X-L`)
/// **with the name inside left as `X` in all of them**. Trusting the inside would collapse them into one.
///
/// If the name inside, turned into a file name, matches the file name, then the name inside is kept
/// (a file written here: the name from before the unusable characters were replaced is still inside).
fn footprint_name(path: &Path, written: &str) -> String {
    match path.file_stem().and_then(|stem| stem.to_str()) {
        Some(stem) if file_stem(written).ok().as_deref() != Some(stem) => stem.to_owned(),
        _ => written.to_owned(),
    }
}

impl Library {
    /// Opens a library. **Creates nothing.** If the directory does not exist, the library is empty.
    ///
    /// If merely opening created a directory, a mistyped path would leave
    /// empty libraries scattered around.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        let path = root.join(INDEX_FILE);
        let mut parts = match std::fs::read_to_string(&path) {
            Ok(text) => {
                let index: Index =
                    serde_json::from_str(&text).map_err(|why| LibraryError::Index {
                        path: path.clone(),
                        why: why.to_string(),
                    })?;
                if index.version > INDEX_VERSION {
                    return Err(LibraryError::Index {
                        path,
                        why: format!(
                            "version {} is too new (this build reads up to {INDEX_VERSION})",
                            index.version
                        ),
                    });
                }
                index.parts
            }
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(source) => return Err(LibraryError::Io { path, source }),
        };
        // Even for an index a person edited by hand, put the order back to our rule.
        parts.sort_by_key(|part| (key(&part.mpn), part.mpn.clone()));
        Ok(Self { root, parts })
    }

    /// Creates the directories and opens the library. If it already exists, it is opened with its contents untouched.
    pub fn create(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        for dir in [
            root.clone(),
            root.join(SYMBOL_DIR),
            root.join(FOOTPRINT_DIR),
        ] {
            std::fs::create_dir_all(&dir)
                .map_err(|source| LibraryError::Io { path: dir, source })?;
        }
        let library = Self::open(root)?;
        if !library.root.join(INDEX_FILE).exists() {
            library.save()?;
        }
        Ok(library)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The registered parts, in part-number order.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Looks a part up by part number. Case is ignored.
    pub fn find(&self, mpn: &str) -> Option<&Part> {
        let wanted = key(mpn);
        self.parts.iter().find(|part| key(&part.mpn) == wanted)
    }

    /// The parts whose part number, description, category or manufacturer contains `needle`.
    pub fn search(&self, needle: &str) -> Vec<&Part> {
        let needle = needle.trim().to_lowercase();
        self.parts
            .iter()
            .filter(|part| {
                [
                    &part.mpn,
                    &part.description,
                    &part.category,
                    &part.manufacturer,
                ]
                .into_iter()
                .any(|field| field.to_lowercase().contains(&needle))
            })
            .collect()
    }

    fn symbol_path(&self, name: &str) -> Result<PathBuf> {
        Ok(self
            .root
            .join(SYMBOL_DIR)
            .join(format!("{}.{SYMBOL_EXTENSION}", file_stem(name)?)))
    }

    fn footprint_path(&self, name: &str) -> Result<PathBuf> {
        Ok(self
            .root
            .join(FOOTPRINT_DIR)
            .join(format!("{}.{FOOTPRINT_EXTENSION}", file_stem(name)?)))
    }

    /// Reads a symbol.
    pub fn symbol(&self, name: &str) -> Result<Symbol> {
        let missing = || LibraryError::MissingSymbol {
            name: name.to_owned(),
        };
        let path = self.symbol_path(name)?;
        if !path.is_file() {
            return Err(missing());
        }
        read_symbols_at(&path)?
            .into_iter()
            .find(|symbol| symbol.name == name)
            .ok_or_else(missing)
    }

    /// Reads a footprint.
    ///
    /// Whatever the model could not represent is dropped. To learn about it, use
    /// [`Self::footprint_reporting`] ([`Self::verify`] looks at that).
    pub fn footprint(&self, name: &str) -> Result<Footprint> {
        Ok(self.footprint_reporting(name)?.footprint)
    }

    /// Reads a footprint together with the list of what could not be represented.
    pub fn footprint_reporting(&self, name: &str) -> Result<ReadFootprint> {
        let missing = || LibraryError::MissingFootprint {
            name: name.to_owned(),
        };
        let path = self.footprint_path(name)?;
        if !path.is_file() {
            return Err(missing());
        }
        let read = read_footprint_at(&path)?;
        // Even when the file name matches, something with a different name is a different thing
        // (looking for `A/B` and landing on the file of `A_B`).
        if read.footprint.name == name {
            Ok(read)
        } else {
            Err(missing())
        }
    }

    /// The names of the symbols in the library. **The name inside, not the file name**
    /// (unusable characters are replaced in the file name, so it may not match the name).
    pub fn symbol_names(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for path in files_in(&self.root.join(SYMBOL_DIR), SYMBOL_EXTENSION)? {
            names.extend(
                read_symbols_at(&path)?
                    .into_iter()
                    .map(|symbol| symbol.name),
            );
        }
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// The names of the footprints in the library.
    pub fn footprint_names(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for path in files_in(&self.root.join(FOOTPRINT_DIR), FOOTPRINT_EXTENSION)? {
            names.push(read_footprint_at(&path)?.footprint.name);
        }
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// Checks that the file about to be written does not hold something with a different name.
    ///
    /// Because unusable characters are replaced, **different names can become the same file name**
    /// (`A/B` and `A_B`). Overwriting silently would make one of them disappear.
    fn refuse_collision(path: &Path, name: &str, existing: Vec<String>) -> Result<()> {
        if existing.is_empty() || existing.iter().any(|found| found == name) {
            return Ok(());
        }
        Err(LibraryError::NameCollision {
            name: name.to_owned(),
            existing: existing.join(", "),
            path: path.to_owned(),
        })
    }

    fn symbol_file_for(&self, name: &str) -> Result<PathBuf> {
        let path = self.symbol_path(name)?;
        if path.is_file() {
            let existing = read_symbols_at(&path)?
                .into_iter()
                .map(|symbol| symbol.name)
                .collect();
            Self::refuse_collision(&path, name, existing)?;
        }
        Ok(path)
    }

    fn footprint_file_for(&self, name: &str) -> Result<PathBuf> {
        let path = self.footprint_path(name)?;
        if path.is_file() {
            let existing = vec![read_footprint_at(&path)?.footprint.name];
            Self::refuse_collision(&path, name, existing)?;
        }
        Ok(path)
    }

    /// Writes a symbol. One with the same name is replaced.
    pub fn put_symbol(&self, symbol: &Symbol) -> Result<()> {
        let path = self.symbol_file_for(&symbol.name)?;
        write_text(
            &path,
            &copperweft_io_kicad::write_symbol_library(core::slice::from_ref(symbol)),
        )
    }

    /// Writes a footprint. One with the same name is replaced.
    pub fn put_footprint(&self, footprint: &Footprint) -> Result<()> {
        let path = self.footprint_file_for(&footprint.name)?;
        write_text(&path, &copperweft_io_kicad::write_footprint(footprint))
    }

    /// Imports the named symbols from a `.kicad_sym` (all of them if `only` is empty).
    /// Returns the imported names.
    ///
    /// KiCad's official libraries hold hundreds of symbols in one file. Only one of them
    /// is used, so the rest are not taken in.
    ///
    /// # Copied without going through the model
    ///
    /// A downloaded symbol should be kept **exactly as the manufacturer drew it**. Rewriting it
    /// through the model would drop what the model does not hold (arcs, text positions, pin decorations),
    /// and KiCad would then show a different drawing from the original. The symbols are split one by one while still an S-expression tree.
    ///
    /// # A derived symbol is made to stand alone by copying its parent's drawing
    ///
    /// KiCad has symbols that say `(extends "Parent")` and borrow their drawing and pins from the parent
    /// (another part number in the same package). This library keeps one symbol per file, so
    /// a symbol left borrowing would have no pins at all. The parent's contents are copied, and only the name and
    /// the properties are the child's. The parent is looked for in the same file or in **a file beside it**
    /// (`<parent>.kicad_sym`; recent official libraries keep one symbol per file).
    pub fn import_symbols(&self, path: impl AsRef<Path>, only: &[String]) -> Result<Vec<String>> {
        let path = path.as_ref();
        let root = read_symbol_tree(path)?;
        if let Some(absent) = only.iter().find(|wanted| {
            !root
                .all("symbol")
                .any(|symbol| symbol_name(symbol) == Some(wanted.as_str()))
        }) {
            return Err(LibraryError::NoSuchSymbol {
                path: path.to_owned(),
                name: absent.clone(),
            });
        }
        // The version and the generator are carried over as they are. **The version is the version of the grammar**,
        // so rewriting it would make KiCad read the contents with a different grammar.
        let header: Vec<Node> = root
            .items()
            .iter()
            .filter(|item| !item.is("symbol"))
            .cloned()
            .collect();

        let mut names = Vec::new();
        for symbol in root.all("symbol") {
            let Some(name) = symbol_name(symbol) else {
                continue;
            };
            if !only.is_empty() && !only.iter().any(|wanted| wanted == name) {
                continue;
            }
            let target = self.symbol_file_for(name)?;
            let mut items = header.clone();
            items.push(standing_alone(path, &root, symbol, 0)?);
            write_text(&target, &format!("{}\n", Node::List(items)))?;
            names.push(name.to_owned());
        }
        if names.is_empty() {
            return Err(LibraryError::NoSymbols {
                path: path.to_owned(),
            });
        }
        Ok(names)
    }

    /// Imports a `.kicad_mod`. Returns the imported name.
    ///
    /// The contents are copied without changing a single byte (for the same reason as [`Self::import_symbols`]).
    /// The name is taken from the **file name**, as KiCad does (it may differ from the name written inside).
    pub fn import_footprint(&self, path: impl AsRef<Path>) -> Result<String> {
        let path = path.as_ref();
        // Do not add what cannot be read. Finding out after adding it is too late.
        let name = read_footprint_at(path)?.footprint.name;
        write_text(&self.footprint_file_for(&name)?, &read_text(path)?)?;
        Ok(name)
    }

    /// Registers a part. One with the same part number is replaced.
    ///
    /// **The symbol and the footprint must already be in the library.**
    /// If a part could be registered pointing at something missing, it would only turn out to be broken when it is used.
    pub fn put_part(&mut self, part: Part) -> Result<()> {
        if key(&part.mpn).is_empty() {
            return Err(LibraryError::EmptyMpn);
        }
        match self.symbol(&part.symbol) {
            Ok(_) => {}
            Err(LibraryError::MissingSymbol { .. }) => {
                return Err(LibraryError::PartNeedsSymbol {
                    mpn: part.mpn,
                    symbol: part.symbol,
                });
            }
            Err(other) => return Err(other),
        }
        match self.footprint(&part.footprint) {
            Ok(_) => {}
            Err(LibraryError::MissingFootprint { .. }) => {
                return Err(LibraryError::PartNeedsFootprint {
                    mpn: part.mpn,
                    footprint: part.footprint,
                });
            }
            Err(other) => return Err(other),
        }

        let before = self.parts.clone();
        let wanted = key(&part.mpn);
        self.parts.retain(|existing| key(&existing.mpn) != wanted);
        self.parts.push(part);
        self.parts
            .sort_by_key(|part| (key(&part.mpn), part.mpn.clone()));
        self.save_or_restore(before)
    }

    /// Writes the index. If it cannot be written, the in-memory list is put back as well.
    ///
    /// **Memory and disk must not disagree.** Carrying on while they disagree would let
    /// a change that was supposed to have failed slip in the next time a write succeeds.
    fn save_or_restore(&mut self, before: Vec<Part>) -> Result<()> {
        let saved = self.save();
        if saved.is_err() {
            self.parts = before;
        }
        saved
    }

    fn save(&self) -> Result<()> {
        let path = self.root.join(INDEX_FILE);
        let index = Index {
            version: INDEX_VERSION,
            parts: self.parts.clone(),
        };
        let mut text = serde_json::to_string_pretty(&index).map_err(|why| LibraryError::Index {
            path: path.clone(),
            why: why.to_string(),
        })?;
        text.push('\n');
        write_text(&path, &text)
    }

    /// Checks that a part's symbol and footprint fit each other, and that the evidence is still there.
    ///
    /// # What is checked
    ///
    /// - **The correspondence of pads and pins**, in both directions. The only thing that connects is "pad name = pin number",
    ///   so anything present on one side only does not connect.
    ///   - Several pads with the same name are fine (a split thermal pad, for example;
    ///     one pin connects to all of them).
    ///   - Unnamed pads and unplated holes are mechanical. They need no pin.
    /// - Whether there is a datasheet URL.
    /// - Whether a part authored from the datasheet has its evidence written down.
    /// - Whether anything in the footprint file could not be read completely.
    pub fn verify(&self, mpn: &str) -> Result<Vec<Mismatch>> {
        let part = self.find(mpn).ok_or_else(|| LibraryError::UnknownPart {
            mpn: mpn.to_owned(),
        })?;
        let symbol = self.symbol(&part.symbol)?;
        let read = self.footprint_reporting(&part.footprint)?;
        let footprint = &read.footprint;

        let mut out = Vec::new();
        let mut reported: Vec<&str> = Vec::new();
        for pad in &footprint.pads {
            let name = pad.name.as_str();
            if name.is_empty() || !pad.kind.is_connectable() || reported.contains(&name) {
                continue;
            }
            if symbol.pin(name).is_none() {
                reported.push(name);
                out.push(Mismatch::PadWithoutPin {
                    pad: name.to_owned(),
                });
            }
        }
        for pin in &symbol.pins {
            let has_pad = footprint
                .pads
                .iter()
                .any(|pad| pad.name == pin.number && pad.kind.is_connectable());
            if !has_pad {
                out.push(Mismatch::PinWithoutPad {
                    pin: pin.number.clone(),
                    name: pin.name.clone(),
                });
            }
        }
        if part
            .datasheet
            .as_deref()
            .is_none_or(|url| url.trim().is_empty())
        {
            out.push(Mismatch::MissingDatasheet);
        }
        if let Origin::Authored { by } = &part.origin
            && part
                .evidence
                .iter()
                .all(|item| item.page.is_none() && item.note.trim().is_empty())
        {
            out.push(Mismatch::AuthoredWithoutEvidence { by: by.clone() });
        }
        out.extend(
            read.unsupported
                .iter()
                .map(|item| Mismatch::FootprintNotFullyRead {
                    detail: item.to_string(),
                }),
        );
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
