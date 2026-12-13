//! Checks the repository's invariants by machine.
//!
//! # Why this is needed
//!
//! Copperweft **splits its licences into two layers** (DESIGN.md, "Licence layers").
//!
//! | Layer | Licence | Contents |
//! |----|-----------|------|
//! | Permissive layer | `MIT OR Apache-2.0` | Reusable core libraries |
//! | GPL layer | `GPL-3.0-or-later` | The application |
//!
//! **The permissive layer must not depend on the GPL layer.** A single link
//! makes the permissive layer's licence notice a lie, and drags in anyone who
//! took the code believing they could reuse it.
//!
//! Human attention cannot keep this rule. Adding the one line
//! `copperweft-app = { path = "../copperweft-app" }` to the `Cargo.toml` of
//! `copperweft-model` breaks it, and **the build and the tests still pass**.
//! So a machine checks it.
//!
//! ```console
//! $ cargo xtask licenses
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// One crate: only the parts the check needs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Crate {
    name: String,
    license: String,
    /// Dependencies on crates in the same repository (`path = "../…"`).
    deps: BTreeSet<String>,
    /// Development-only dependencies. They do not ship, so they are kept apart.
    dev_deps: BTreeSet<String>,
}

impl Crate {
    fn is_gpl(&self) -> bool {
        self.license.contains("GPL")
    }
}

const PERMISSIVE: &str = "MIT OR Apache-2.0";
const GPL: &str = "GPL-3.0-or-later";

/// Picks out of a `Cargo.toml` only the items the check needs.
///
/// **No full TOML parser.** Adding a dependency for this check would give the
/// "tool that verifies the direction of dependencies" a dependency of its own.
/// It only reads the plain `Cargo.toml` files we wrote ourselves, so this is enough.
fn parse(text: &str) -> Option<Crate> {
    let mut section = String::new();
    let mut name = None;
    let mut license = None;
    let mut deps = BTreeSet::new();
    let mut dev_deps = BTreeSet::new();

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']).to_owned();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());

        match section.as_str() {
            "package" => match key {
                "name" => name = Some(value.trim_matches('"').to_owned()),
                "license" => license = Some(value.trim_matches('"').to_owned()),
                _ => {}
            },
            // Crates in the repository are always referenced with `path = "../…"`.
            // Anything from crates.io has no path, so this tells them apart.
            "dependencies" | "build-dependencies" if value.contains("path = \"../") => {
                deps.insert(key.to_owned());
            }
            "dev-dependencies" if value.contains("path = \"../") => {
                dev_deps.insert(key.to_owned());
            }
            _ => {}
        }
    }

    Some(Crate {
        name: name?,
        license: license.unwrap_or_default(),
        deps,
        dev_deps,
    })
}

fn workspace_root() -> PathBuf {
    // xtask/ → the repository root
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask has a parent directory")
        .to_path_buf()
}

fn load_crates(root: &Path) -> Vec<Crate> {
    let Ok(entries) = std::fs::read_dir(root.join("crates")) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    dirs.sort(); // keep the report order stable
    dirs.iter()
        .filter_map(|dir| std::fs::read_to_string(dir.join("Cargo.toml")).ok())
        .filter_map(|text| parse(&text))
        .collect()
}

/// Collects every crate in the repository reachable from a crate (transitively).
fn reachable(from: &str, index: &BTreeMap<String, Crate>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![from.to_owned()];
    while let Some(name) = stack.pop() {
        let Some(found) = index.get(&name) else {
            continue;
        };
        for dep in &found.deps {
            if seen.insert(dep.clone()) {
                stack.push(dep.clone());
            }
        }
    }
    seen
}

/// Finds one path from `from` to `to`. **It shows the person where the link was made.**
fn trace(from: &str, to: &str, index: &BTreeMap<String, Crate>) -> Option<Vec<String>> {
    let mut stack = vec![vec![from.to_owned()]];
    let mut seen = BTreeSet::new();
    while let Some(path) = stack.pop() {
        let last = path.last().expect("a path is never empty");
        if last == to {
            return Some(path);
        }
        let Some(krate) = index.get(last) else {
            continue;
        };
        for dep in &krate.deps {
            if seen.insert(dep.clone()) {
                let mut next = path.clone();
                next.push(dep.clone());
                stack.push(next);
            }
        }
    }
    None
}

/// A problem the check found.
#[derive(Debug, PartialEq, Eq)]
enum Problem {
    MissingLicense { krate: String },
    UnknownLicense { krate: String, license: String },
    PermissiveDependsOnGpl { krate: String, path: Vec<String> },
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::MissingLicense { krate } => write!(f, "{krate}: no license is given"),
            Problem::UnknownLicense { krate, license } => write!(
                f,
                "{krate}: unknown license {license:?} (neither of the two layers)"
            ),
            Problem::PermissiveDependsOnGpl { krate, path } => write!(
                f,
                "{krate} (permissive layer) depends on the GPL layer: {}",
                path.join(" -> ")
            ),
        }
    }
}

fn check_licenses(crates: &[Crate]) -> Vec<Problem> {
    let index: BTreeMap<String, Crate> =
        crates.iter().map(|c| (c.name.clone(), c.clone())).collect();
    let mut problems = Vec::new();

    for krate in crates {
        if krate.license.is_empty() {
            problems.push(Problem::MissingLicense {
                krate: krate.name.clone(),
            });
            continue;
        }
        if krate.license != PERMISSIVE && krate.license != GPL {
            problems.push(Problem::UnknownLicense {
                krate: krate.name.clone(),
                license: krate.license.clone(),
            });
        }
        if krate.is_gpl() {
            continue; // the GPL layer may depend on anything
        }
        for dep in reachable(&krate.name, &index) {
            if index.get(&dep).is_some_and(Crate::is_gpl) {
                problems.push(Problem::PermissiveDependsOnGpl {
                    krate: krate.name.clone(),
                    path: trace(&krate.name, &dep, &index).unwrap_or_else(|| vec![dep.clone()]),
                });
            }
        }
    }
    problems
}

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_else(|| "licenses".into());
    if task != "licenses" {
        eprintln!("usage: cargo xtask licenses");
        return ExitCode::FAILURE;
    }

    let root = workspace_root();
    let crates = load_crates(&root);
    if crates.is_empty() {
        eprintln!("no crates found under crates/ ({})", root.display());
        return ExitCode::FAILURE;
    }

    let gpl: Vec<&Crate> = crates.iter().filter(|c| c.is_gpl()).collect();
    println!(
        "{} crates ({} permissive layer / {} GPL layer)",
        crates.len(),
        crates.len() - gpl.len(),
        gpl.len()
    );
    for krate in &gpl {
        println!("  GPL layer: {}", krate.name);
    }

    // A link through a development dependency does not ship, so it is reported without failing.
    for krate in &crates {
        if krate.is_gpl() {
            continue;
        }
        for dep in &krate.dev_deps {
            if crates.iter().any(|c| &c.name == dep && c.is_gpl()) {
                println!(
                    "  note: {} has {dep} (GPL layer) in its dev-dependencies",
                    krate.name
                );
            }
        }
    }

    let problems = check_licenses(&crates);
    if problems.is_empty() {
        println!("OK: the permissive layer does not depend on the GPL layer");
        return ExitCode::SUCCESS;
    }
    eprintln!("\n{} problems:", problems.len());
    for problem in &problems {
        eprintln!("  {problem}");
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn krate(name: &str, license: &str, deps: &[&str]) -> Crate {
        Crate {
            name: name.into(),
            license: license.into(),
            deps: deps.iter().map(|d| (*d).to_owned()).collect(),
            dev_deps: BTreeSet::new(),
        }
    }

    #[test]
    fn a_manifest_yields_name_license_and_local_dependencies() {
        let parsed = parse(
            r#"
[package]
name = "copperweft-drc"
description = "Design rule checking"
license = "MIT OR Apache-2.0"

[dependencies]
copperweft-rules = { path = "../copperweft-rules", version = "0.1.0" }
rstar = "0.13"

[dev-dependencies]
copperweft-app = { path = "../copperweft-app" }
"#,
        )
        .expect("the manifest parses");
        assert_eq!(parsed.name, "copperweft-drc");
        assert_eq!(parsed.license, PERMISSIVE);
        assert!(parsed.deps.contains("copperweft-rules"));
        assert!(
            !parsed.deps.contains("rstar"),
            "external crates are out of scope"
        );
        assert!(parsed.dev_deps.contains("copperweft-app"));
    }

    #[test]
    fn a_healthy_two_tier_workspace_passes() {
        let crates = vec![
            krate("copperweft-model", PERMISSIVE, &[]),
            krate("copperweft-drc", PERMISSIVE, &["copperweft-model"]),
            krate("copperweft-app", GPL, &["copperweft-drc"]),
        ];
        assert!(check_licenses(&crates).is_empty());
    }

    /// ★ Stop when this happens. One added line in a `Cargo.toml` is enough to cause it.
    #[test]
    fn a_permissive_crate_reaching_gpl_is_a_problem() {
        let crates = vec![
            krate("copperweft-model", PERMISSIVE, &["copperweft-app"]),
            krate("copperweft-app", GPL, &[]),
        ];
        let problems = check_licenses(&crates);
        assert_eq!(problems.len(), 1);
        assert!(matches!(
            &problems[0],
            Problem::PermissiveDependsOnGpl { krate, .. } if krate == "copperweft-model"
        ));
    }

    /// **Found even with one crate in between.** Looking only at direct dependencies lets it through.
    #[test]
    fn the_dependency_on_gpl_is_found_through_the_middle() {
        let crates = vec![
            krate("copperweft-model", PERMISSIVE, &["copperweft-geom"]),
            krate("copperweft-geom", PERMISSIVE, &["copperweft-app"]),
            krate("copperweft-app", GPL, &[]),
        ];
        let problems = check_licenses(&crates);
        assert_eq!(problems.len(), 2, "both model and geom are in violation");
        let Problem::PermissiveDependsOnGpl { path, .. } = &problems[0] else {
            panic!("{:?}", problems[0]);
        };
        assert_eq!(
            path,
            &["copperweft-model", "copperweft-geom", "copperweft-app"],
            "show where the link was made"
        );
    }

    #[test]
    fn the_gpl_layer_may_depend_on_anything() {
        let crates = vec![
            krate("copperweft-model", PERMISSIVE, &[]),
            krate("copperweft-app", GPL, &["copperweft-model"]),
        ];
        assert!(check_licenses(&crates).is_empty());
    }

    #[test]
    fn a_missing_or_unexpected_license_is_reported() {
        let crates = vec![
            krate("copperweft-x", "", &[]),
            krate("copperweft-y", "WTFPL", &[]),
        ];
        let problems = check_licenses(&crates);
        assert!(matches!(problems[0], Problem::MissingLicense { .. }));
        assert!(matches!(problems[1], Problem::UnknownLicense { .. }));
    }

    /// ★ Pins down that the real repository passes right now.
    #[test]
    fn this_repository_satisfies_the_two_tier_rule() {
        let crates = load_crates(&workspace_root());
        assert!(
            crates.len() >= 16,
            "the crates were not read: {}",
            crates.len()
        );
        assert!(check_licenses(&crates).is_empty());
        assert_eq!(
            crates.iter().filter(|c| c.is_gpl()).count(),
            1,
            "the GPL layer should be the window alone"
        );
    }
}
