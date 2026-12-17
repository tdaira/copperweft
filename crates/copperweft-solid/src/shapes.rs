//! The 3D models the footprints refer to: where the files are, and the ones
//! read so far.
//!
//! A footprint holds a reference such as
//! `${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step`
//! ([`ModelRef`]). This is what turns the reference into triangles.
//!
//! # How a path is found
//!
//! 1. `${NAME}` (or `$(NAME)`) is replaced: by the environment variable of
//!    that name when there is one; for `KICADn_3DMODEL_DIR` of **any** `n`
//!    (and the old `KISYS3DMOD`) by where KiCad's models are on this
//!    machine; for `KIPRJMOD` by the project's own directory.
//! 2. A path that is not absolute is looked for in the directories given
//!    with [`Shapes::near`], in order.
//! 3. **The STEP file of that name is read, whatever the reference ends
//!    in.** KiCad's own libraries name the `.wrl` or the `.step` of a model
//!    depending on their age and ship the two side by side (since KiCad 9,
//!    the `.step` only); this program reads STEP.
//!
//! # When it is not found
//!
//! The part is drawn as a body guessed from its pads, as a footprint with no
//! model is, and the reference is listed in [`Shapes::problems`]. **A board
//! opened on a machine without the library still shows every part.**

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use copperweft_model::ModelRef;

use crate::mesh::{Model, V3};

/// Why a model a footprint refers to is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// There is no such file, or the path begins with a variable that is not
    /// set.
    NotFound,
    /// The file is there, but there is no STEP file of that name beside it.
    NotStep,
    /// The STEP file could not be read.
    Unreadable(String),
}

impl core::fmt::Display for Problem {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Problem::NotFound => f.write_str("the file was not found"),
            Problem::NotStep => f.write_str("there is no STEP file of that name"),
            Problem::Unreadable(why) => write!(f, "the file could not be read: {why}"),
        }
    }
}

/// How the parts of the last board built were drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tally {
    /// Parts drawn from the model their footprint refers to.
    pub from_files: usize,
    /// Parts drawn as a body guessed from the pads.
    pub guessed: usize,
}

/// Where the model files are, and the models read so far.
///
/// **A file is read once.** A board has the same capacitor a hundred times
/// over, and is built again after every edit.
#[derive(Debug, Default)]
pub struct Shapes {
    /// What `${KICADn_3DMODEL_DIR}` stands for.
    kicad: Option<PathBuf>,
    /// Where a relative path is looked for. The first is the project.
    near: Vec<PathBuf>,
    read: HashMap<PathBuf, Result<(Arc<Model>, bool), Problem>>,
    problems: BTreeMap<String, Problem>,
    pub(crate) tally: Tally,
}

/// Where KiCad keeps its models when it is installed the usual way.
const PLACES: &[&str] = &[
    "/Applications/KiCad/KiCad.app/Contents/SharedSupport/3dmodels",
    "/usr/share/kicad/3dmodels",
    "/usr/local/share/kicad/3dmodels",
    "C:/Program Files/KiCad/share/kicad/3dmodels",
];

/// `KICAD10_3DMODEL_DIR`, `KICAD6_3DMODEL_DIR`, … and the name used before
/// the versions had one each.
fn names_the_library(variable: &str) -> bool {
    variable == "KISYS3DMOD"
        || variable
            .strip_prefix("KICAD")
            .and_then(|rest| rest.strip_suffix("_3DMODEL_DIR"))
            .is_some_and(|version| version.chars().all(|letter| letter.is_ascii_digit()))
}

impl Shapes {
    /// Knows of no directory: only absolute paths are found.
    pub fn new() -> Self {
        Self::default()
    }

    /// Looks for KiCad's models on this machine: a `KICADn_3DMODEL_DIR` in
    /// the environment first (the newest version wins), then the places an
    /// installed KiCad puts them.
    pub fn installed() -> Self {
        let mut named: Vec<(u32, PathBuf)> = std::env::vars_os()
            .filter_map(|(name, value)| {
                let name = name.into_string().ok()?;
                if !names_the_library(&name) || value.is_empty() {
                    return None;
                }
                let version = name
                    .trim_start_matches("KICAD")
                    .trim_end_matches("_3DMODEL_DIR")
                    .parse()
                    .unwrap_or(0);
                Some((version, PathBuf::from(value)))
            })
            .filter(|(_, path)| path.is_dir())
            .collect();
        named.sort();
        let kicad = named
            .pop()
            .map(|(_, path)| path)
            .or_else(|| PLACES.iter().map(PathBuf::from).find(|path| path.is_dir()));
        Self {
            kicad,
            ..Self::default()
        }
    }

    /// Says where KiCad's models are.
    #[must_use]
    pub fn with_library(mut self, directory: impl Into<PathBuf>) -> Self {
        self.kicad = Some(directory.into());
        self
    }

    /// Where KiCad's models are, when that is known.
    pub fn library(&self) -> Option<&Path> {
        self.kicad.as_deref()
    }

    /// Sets the directories a relative path is looked for in. **The first is
    /// the project's**: it is what `${KIPRJMOD}` stands for.
    pub fn near(&mut self, directories: Vec<PathBuf>) {
        if self.near != directories {
            self.near = directories;
            // What was not found may be found from here.
            self.read.retain(|_, outcome| outcome.is_ok());
        }
    }

    /// The references that could not be shown since the last
    /// [`build`](crate::build), by the path the footprint wrote.
    pub fn problems(&self) -> &BTreeMap<String, Problem> {
        &self.problems
    }

    /// How the parts of the last board built were drawn.
    pub fn tally(&self) -> Tally {
        self.tally
    }

    pub(crate) fn begin(&mut self) {
        self.problems.clear();
        self.tally = Tally::default();
    }

    /// The path with its variables replaced. `None` when one of them stands
    /// for nothing.
    fn expanded(&self, written: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = written;
        while let Some(start) = rest.find('$') {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            let close = match after.chars().next() {
                Some('{') => '}',
                Some('(') => ')',
                _ => {
                    // A dollar that opens nothing is a dollar.
                    out.push('$');
                    rest = after;
                    continue;
                }
            };
            let end = after.find(close)?;
            let name = &after[1..end];
            let value = std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    if names_the_library(name) {
                        self.kicad.clone()
                    } else if name == "KIPRJMOD" {
                        self.near.first().cloned()
                    } else {
                        None
                    }
                })?;
            out.push_str(&value.to_string_lossy());
            rest = &after[end + 1..];
        }
        out.push_str(rest);
        Some(out)
    }

    /// The STEP file a reference stands for.
    pub fn locate(&self, written: &str) -> Result<PathBuf, Problem> {
        let expanded = self.expanded(written).ok_or(Problem::NotFound)?;
        // A library written on Windows separates with backslashes.
        let path = PathBuf::from(expanded.replace('\\', "/"));
        let candidates: Vec<PathBuf> = if path.is_absolute() {
            vec![path]
        } else {
            self.near.iter().map(|near| near.join(&path)).collect()
        };
        let mut there = false;
        for candidate in candidates {
            let is_step = candidate
                .extension()
                .and_then(|end| end.to_str())
                .is_some_and(|end| matches!(end.to_ascii_lowercase().as_str(), "step" | "stp"));
            if is_step && candidate.is_file() {
                return Ok(candidate);
            }
            for end in ["step", "stp", "STEP", "STP"] {
                let beside = candidate.with_extension(end);
                if beside.is_file() {
                    return Ok(beside);
                }
            }
            there |= candidate.is_file();
        }
        Err(if there {
            Problem::NotStep
        } else {
            Problem::NotFound
        })
    }

    /// The model a reference stands for, read from its file the first time
    /// it is asked for.
    pub fn model(&mut self, written: &str) -> Option<Arc<Model>> {
        self.model_with_status(written).map(|(model, _)| model)
    }

    pub(crate) fn model_with_status(&mut self, written: &str) -> Option<(Arc<Model>, bool)> {
        let outcome = match self.locate(written) {
            Ok(path) => self
                .read
                .entry(path)
                .or_insert_with_key(|path| {
                    let bytes =
                        std::fs::read(path).map_err(|why| Problem::Unreadable(why.to_string()))?;
                    crate::step::read_with_status(&String::from_utf8_lossy(&bytes))
                        .map(|(model, complete)| (Arc::new(model), complete))
                        .map_err(|why| Problem::Unreadable(why.to_string()))
                })
                .clone(),
            Err(problem) => Err(problem),
        };
        match outcome {
            Ok(model) => Some(model),
            Err(problem) => {
                self.problems.insert(written.to_owned(), problem);
                None
            }
        }
    }
}

/// A point of a model, where the reference puts it on the footprint:
/// stretched, turned about x, then y, then z, and moved — the order and the
/// directions of KiCad's 3D viewer, so that a footprint taken from a KiCad
/// library sits here as it does there.
///
/// **KiCad turns the other way from the usual convention**: a positive angle
/// is clockwise seen from the tip of the axis.
pub(crate) fn seated(reference: &ModelRef, point: V3) -> V3 {
    let [x, y, z] = [
        point[0] * reference.scale[0],
        point[1] * reference.scale[1],
        point[2] * reference.scale[2],
    ];
    let turn = |degrees: f64| {
        let angle = (-degrees).to_radians();
        (angle.sin(), angle.cos())
    };
    let (sin, cos) = turn(reference.rotate[0]);
    let (y, z) = (y * cos - z * sin, y * sin + z * cos);
    let (sin, cos) = turn(reference.rotate[1]);
    let (x, z) = (x * cos + z * sin, -x * sin + z * cos);
    let (sin, cos) = turn(reference.rotate[2]);
    let (x, y) = (x * cos - y * sin, x * sin + y * cos);
    [
        x + reference.offset[0],
        y + reference.offset[1],
        z + reference.offset[2],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of its own under the system's temporary one.
    fn scratch(name: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("copperweft-shapes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(directory.join("Capacitor_SMD.3dshapes")).expect("a directory");
        directory
    }

    fn a_box() -> String {
        crate::step::box_text([1.0, 0.5, 0.5], [0.6, 0.4, 0.2])
    }

    /// The reference KiCad's library writes is found whichever version of
    /// KiCad the variable is named after, and whether it names the `.wrl`
    /// or the `.step`.
    #[test]
    fn a_library_reference_is_found_for_any_version_and_either_format() {
        let library = scratch("library");
        std::fs::write(
            library.join("Capacitor_SMD.3dshapes/C_0402_1005Metric.step"),
            a_box(),
        )
        .expect("the file");
        let mut shapes = Shapes::new().with_library(&library);
        for written in [
            "${KICAD10_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.step",
            "${KICAD6_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.wrl",
            "${KISYS3DMOD}/Capacitor_SMD.3dshapes/C_0402_1005Metric.wrl",
            "$(KICAD8_3DMODEL_DIR)\\Capacitor_SMD.3dshapes\\C_0402_1005Metric.step",
        ] {
            let model = shapes.model(written).unwrap_or_else(|| panic!("{written}"));
            assert_eq!(model.triangles.len(), 12, "{written}");
        }
        assert!(shapes.problems().is_empty());
        let _ = std::fs::remove_dir_all(library);
    }

    /// A model kept with the project is found from the project's directory.
    #[test]
    fn a_relative_path_is_looked_for_near_the_project() {
        let project = scratch("project");
        std::fs::create_dir_all(project.join("models")).expect("a directory");
        std::fs::write(project.join("models/part.step"), a_box()).expect("the file");
        let mut shapes = Shapes::new();
        assert!(
            shapes.model("models/part.step").is_none(),
            "nowhere to look"
        );
        shapes.near(vec![project.clone()]);
        assert!(shapes.model("models/part.step").is_some());
        assert!(shapes.model("${KIPRJMOD}/models/part.step").is_some());
        let _ = std::fs::remove_dir_all(project);
    }

    /// What cannot be shown is said, with the reason.
    #[test]
    fn what_cannot_be_shown_is_listed_with_the_reason() {
        let library = scratch("problems");
        std::fs::write(library.join("only.wrl"), "#VRML V2.0 utf8\n").expect("the file");
        std::fs::write(library.join("broken.step"), "ISO-10303-21;\nDATA;\n#1 = (").expect("it");
        let mut shapes = Shapes::new().with_library(&library);
        shapes.begin();
        assert!(
            shapes
                .model("${KICAD10_3DMODEL_DIR}/missing.step")
                .is_none()
        );
        assert!(shapes.model("${KICAD10_3DMODEL_DIR}/only.wrl").is_none());
        assert!(shapes.model("${KICAD10_3DMODEL_DIR}/broken.step").is_none());
        assert!(shapes.model("${NO_SUCH_VARIABLE_HERE}/a.step").is_none());
        let problems = shapes.problems();
        assert_eq!(
            problems.get("${KICAD10_3DMODEL_DIR}/missing.step"),
            Some(&Problem::NotFound)
        );
        assert_eq!(
            problems.get("${KICAD10_3DMODEL_DIR}/only.wrl"),
            Some(&Problem::NotStep)
        );
        assert!(matches!(
            problems.get("${KICAD10_3DMODEL_DIR}/broken.step"),
            Some(Problem::Unreadable(_))
        ));
        assert_eq!(
            problems.get("${NO_SUCH_VARIABLE_HERE}/a.step"),
            Some(&Problem::NotFound)
        );
        let _ = std::fs::remove_dir_all(library);
    }

    /// If KiCad is installed on this machine, read the real thing: the 0402
    /// capacitor is 1.0 x 0.5 x 0.5 mm, centred on its footprint's origin and
    /// standing on the board, whatever version the reference names.
    #[test]
    fn the_installed_library_can_be_read() {
        let mut shapes = Shapes::installed();
        if shapes.library().is_none() {
            eprintln!("skipped because KiCad's 3D models are not installed");
            return;
        }
        let written = "${KICAD6_3DMODEL_DIR}/Capacitor_SMD.3dshapes/C_0402_1005Metric.wrl";
        let Some(model) = shapes.model(written) else {
            eprintln!("skipped: {:?}", shapes.problems());
            return;
        };
        let (min, max) = model.bounds().expect("not empty");
        let wanted = ([-0.5, -0.25, 0.0], [0.5, 0.25, 0.5]);
        for axis in 0..3 {
            assert!((min[axis] - wanted.0[axis]).abs() < 0.02, "{min:?}");
            assert!((max[axis] - wanted.1[axis]).abs() < 0.02, "{max:?}");
        }
        // Brown ceramic between two tinned ends
        assert!(
            model
                .triangles
                .iter()
                .any(|triangle| triangle.material.metal)
        );
        assert!(
            model
                .triangles
                .iter()
                .any(|triangle| !triangle.material.metal)
        );
    }

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|axis| (a[axis] - b[axis]).abs() < 1e-12)
    }

    /// KiCad's `(rotate (xyz 0 0 90))` turns a model a quarter clockwise
    /// seen from above, and `(xyz -90 0 0)` stands up a model that was drawn
    /// lying on its back.
    #[test]
    fn a_model_is_turned_the_way_kicad_turns_it() {
        let turned = |rotate: [f64; 3], point: V3| {
            seated(
                &ModelRef {
                    rotate,
                    ..ModelRef::new("a.step")
                },
                point,
            )
        };
        assert!(close(
            turned([0.0, 0.0, 90.0], [1.0, 0.0, 0.0]),
            [0.0, -1.0, 0.0]
        ));
        assert!(close(
            turned([-90.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            [0.0, 0.0, 1.0]
        ));
        assert!(close(
            turned([0.0, 90.0, 0.0], [0.0, 0.0, 1.0]),
            [-1.0, 0.0, 0.0]
        ));
    }

    /// Stretched first, turned next, moved last.
    #[test]
    fn a_model_is_stretched_then_turned_then_moved() {
        let reference = ModelRef {
            offset: [10.0, 20.0, 30.0],
            scale: [2.0, 1.0, 1.0],
            rotate: [0.0, 0.0, 90.0],
            ..ModelRef::new("a.step")
        };
        assert!(close(
            seated(&reference, [1.0, 0.0, 0.0]),
            [10.0, 18.0, 30.0]
        ));
    }
}
