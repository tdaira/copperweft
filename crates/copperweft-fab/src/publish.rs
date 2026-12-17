//! Re-export only over a verified previous set. The manifest is compared as
//! data, never interpreted as paths. Roll back a failed write from the same
//! filesystem, keeping unrelated files in the destination in place.
use crate::export::Package;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

const RECORD: &str = ".copperweft-fab";
const STAGE: &str = ".copperweft-export";

// Like project digests, FNV-1a detects accidental edits, not malicious tampering.
fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    })
}

fn record(entries: &BTreeMap<String, u64>) -> String {
    use std::fmt::Write;
    let mut text = String::from("Copperweft fabrication files v1\n");
    for (name, digest) in entries {
        writeln!(text, "{digest:016x} {name}").expect("writing a string");
    }
    text
}

// Only these output names can disappear when the stackup or assembly changes.
fn optional(name: &str) -> bool {
    let layer = |s: &str| s.parse::<u8>().is_ok_and(|n| n > 0 && n.to_string() == s);
    if let Some(stem) = name.strip_suffix(".gbr") {
        return ["copper_inner_l", "copper_bottom_l"]
            .iter()
            .any(|prefix| stem.strip_prefix(prefix).is_some_and(layer));
    }
    if let Some(stem) = name.strip_suffix(".xln") {
        return stem
            .strip_prefix("drill_npth_")
            .or_else(|| stem.strip_prefix("drill_"))
            .and_then(|s| s.split_once('_'))
            .is_some_and(|(a, b)| layer(a) && layer(b));
    }
    matches!(name, "PnP_bottom.txt" | "copperweft-via-process.txt")
}

fn previous(dir: &Path, files: &Package) -> io::Result<BTreeMap<String, u64>> {
    let mut old = BTreeMap::new();
    let mut manifest = None;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name != RECORD && !files.contains_key(&name) && !optional(&name) {
            continue;
        }
        if !entry.file_type()?.is_file() || entry.metadata()?.permissions().readonly() {
            return Err(io::Error::other(format!("cannot replace {name}")));
        }
        let data = fs::read(entry.path())?;
        if name == RECORD {
            manifest = Some(data);
        } else {
            old.insert(name, fingerprint(&data));
        }
    }
    if let Some(data) = manifest {
        let expected = record(&old);
        if data != expected.as_bytes() {
            let changed = old.keys().find(|name| {
                let entry = format!("{:016x} {name}", old[*name]);
                !data
                    .split(|b| *b == b'\n')
                    .any(|line| line == entry.as_bytes())
            });
            return Err(io::Error::other(format!(
                "previous export changed or incomplete ({})",
                changed.map_or(RECORD, String::as_str)
            )));
        }
        old.insert(RECORD.into(), fingerprint(&data));
    } else if let Some(name) = old.keys().next() {
        return Err(io::Error::other(format!(
            "no previous export record for {name}"
        )));
    }
    Ok(old)
}

pub(super) fn write(dir: &Path, files: Package) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stage = dir.join(STAGE);
    fs::create_dir(&stage).map_err(|e| {
        format!("Cannot start export in {}: {e}. Check for an active or interrupted export and choose a new folder.", dir.display())
    })?;
    let result = publish(dir, &stage, files);
    if result.is_ok() {
        let _ = fs::remove_dir_all(&stage);
    } else {
        // Only an empty directory is safe to discard after failure.
        let _ = fs::remove_dir(&stage);
    }
    result.map_err(|e| {
        format!(
            "Cannot export to {}: {e}. Choose a new folder.",
            dir.display()
        )
    })
}

fn publish(dir: &Path, stage: &Path, files: Package) -> io::Result<()> {
    let old = previous(dir, &files)?;
    let manifest = record(
        &files
            .iter()
            .map(|(n, t)| (n.clone(), fingerprint(t.as_bytes())))
            .collect(),
    );
    let mut moved = Vec::new();
    let mut created = Vec::new();
    let result = (|| {
        for (name, hash) in &old {
            let path = stage.join(name);
            fs::rename(dir.join(name), &path)?;
            moved.push(name);
            if !fs::symlink_metadata(&path)?.is_file() || fingerprint(&fs::read(path)?) != *hash {
                return Err(io::Error::other(format!("{name} changed during export")));
            }
        }
        // Never truncate an existing path, even on case-insensitive filesystems.
        for (name, text) in files.into_iter().chain([(RECORD.into(), manifest)]) {
            let path = dir.join(&name);
            let mut file = fs::File::create_new(&path)
                .map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))?;
            created.push(path);
            file.write_all(text.as_bytes())?;
        }
        Ok(())
    })();
    if let Err(reason) = result {
        let mut errors = Vec::new();
        for path in created {
            if let Err(e) = fs::remove_file(&path) {
                errors.push(format!("{}: {e}", path.display()));
            }
        }
        for name in moved {
            let dest = dir.join(name);
            if fs::symlink_metadata(&dest).is_ok() {
                errors.push(format!("{name} is occupied"));
            } else if let Err(e) = fs::rename(stage.join(name), dest) {
                errors.push(format!("{name}: {e}"));
            }
        }
        if !errors.is_empty() {
            return Err(io::Error::other(format!(
                "{reason}; recovery in {}: {}",
                stage.display(),
                errors.join(", ")
            )));
        }
        return Err(reason);
    }
    Ok(())
}
