//! Each file contains one process. Projects never supply a file path.
use super::{Density, FabProfile, Stackup};
use copperweft_i18n::tr;
use copperweft_units::Nm;
use eframe::egui;
use std::{fs, io::Write, path::PathBuf};

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    stack: Stackup,
    fab: FabProfile,
}

fn valid_name(name: &str) -> bool {
    // Reject device stems even with an extension, so names are portable.
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        && !port.is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
        && !name.is_empty()
        && name.len() <= 160
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " _-().".contains(c))
}

impl Preset {
    fn checked(mut self) -> Result<Self, String> {
        let invalid = || tr!("Invalid manufacturing preset").to_owned();
        let s = &self.stack;
        let n = u8::try_from(s.copper.len()).map_err(|_| invalid())?;
        let good = |v: Nm| v > Nm::ZERO && v <= Nm::new(100_000_000);
        if !(1..=Stackup::MAX_LAYERS).contains(&n)
            || s.dielectrics.len() != usize::from(n.saturating_sub(1).max(1))
            || s.copper.iter().any(|c| !good(c.thickness))
            || s.dielectrics
                .iter()
                .any(|d| !good(d.thickness) || !(1.0..=100.0).contains(&d.epsilon_r))
            || self.fab.jlc_density.is_some_and(|d| !d.supports(s))
            || crate::Rules::fab_limits(&mut self.fab)
                .into_iter()
                .any(|v| *v < Nm::ZERO || *v > Nm::new(100_000_000))
            || self.fab.microvia_drill.is_some_and(|v| !good(v))
            || self
                .fab
                .auto_via_spans
                .iter()
                .any(|&[a, b]| a == 0 || a >= b || b > n || (a == 1 && b == n))
        {
            return Err(invalid());
        }
        super::reset_for_stack(&mut self.fab, s);
        Ok(self)
    }
}
pub(crate) struct Library {
    root: Option<PathBuf>,
    name: String,
    names: Vec<String>,
}
impl Library {
    pub(super) fn local() -> Self {
        Self::new(if cfg!(test) {
            None
        } else {
            std::env::home_dir().map(|p| p.join(".copperweft/manufacturing"))
        })
    }
    pub(crate) fn new(root: Option<PathBuf>) -> Self {
        let mut names = Vec::new();
        if let Some(dir) = &root
            && let Ok(list) = fs::read_dir(dir)
        {
            for item in list.flatten() {
                let path = item.path();
                if item.file_type().is_ok_and(|t| t.is_file())
                    && path.extension().is_some_and(|ext| ext == "json")
                    && let Some(name) = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| valid_name(s))
                {
                    names.push(name.to_owned());
                }
            }
        }
        names.sort();
        Self {
            root,
            name: String::new(),
            names,
        }
    }
    fn file(&self, name: &str) -> Result<PathBuf, String> {
        self.root
            .as_ref()
            .filter(|_| valid_name(name))
            .map(|dir| dir.join(format!("{name}.json")))
            .ok_or_else(|| tr!("Use a new name without path separators.").into())
    }
    fn save(&mut self, preset: Preset) -> Result<(), String> {
        let name = self.name.trim();
        let path = self.file(name)?;
        let bytes = serde_json::to_vec_pretty(&preset.checked()?).map_err(|e| e.to_string())?;
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut file = fs::File::create_new(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                tr!("Use a new name without path separators.").into()
            } else {
                e.to_string()
            }
        })?;
        if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            let _ = fs::remove_file(path);
            return Err(e.to_string());
        }
        self.names.push(name.to_owned());
        self.names.sort();
        self.name.clear();
        Ok(())
    }
    fn load(&self, name: &str) -> Result<Preset, String> {
        let bytes = fs::read(self.file(name)?).map_err(|e| e.to_string())?;
        let mut preset = serde_json::from_slice::<Preset>(&bytes)
            .map_err(|e| e.to_string())?
            .checked()?;
        if preset.fab.jlc_density.is_none() {
            preset.fab.name = name.to_owned();
        }
        Ok(preset)
    }
}
impl Density {
    pub(super) fn presets(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("Save stack, limits and router spans locally. Approvals and automation choices stay with each project."));
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.library.name)
                    .hint_text(tr!("Preset name"))
                    .desired_width(230.),
            );
            if ui.button(tr!("Save preset")).clicked() {
                self.error = self
                    .library
                    .save(Preset {
                        stack: self.stack.clone(),
                        fab: self.fab.clone(),
                    })
                    .err()
                    .unwrap_or_default();
            }
        });
        ui.separator();
        for name in &self.library.names {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!("Load into dialog")).clicked() {
                    match self.library.load(name) {
                        Ok(p) => {
                            self.stack = p.stack;
                            self.fab = p.fab;
                            self.error.clear();
                            self.tab = 0;
                        }
                        Err(e) => self.error = e,
                    }
                }
                ui.label(name);
            });
        }
    }
}

#[test]
fn single_layer_stack_keeps_its_substrate() {
    let mut preset = Preset {
        stack: Stackup::standard(1),
        fab: FabProfile::default(),
    }
    .checked()
    .unwrap();
    preset.stack.dielectrics.clear();
    assert!(preset.checked().is_err());
}
#[test]
fn portable_names() {
    for name in [
        "con", "pRn", "NUL.test", "aux .fab", "LPT1", "COM9.x", "com²", "../bad",
    ] {
        assert!(!valid_name(name));
    }
    assert!(valid_name("片面 1L"));
    assert!(valid_name("COM10"));
}
