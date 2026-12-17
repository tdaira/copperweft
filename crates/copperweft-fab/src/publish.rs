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

const HEADER: &str = "Copperweft fabrication files v1";
pub(crate) const PREVIEW: &str = "PREVIEW-DO-NOT-MANUFACTURE.txt";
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
    let mut text = format!("{HEADER}\n");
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
    matches!(
        name,
        PREVIEW
            | "JLCPCB-legend.txt"
            | "JLCPCB-BOM.csv"
            | "JLCPCB-CPL.csv"
            | "PnP_bottom.txt"
            | "copperweft-via-process.txt"
    )
}

// Validate the complete record before using it to select directory entries.
// Only names from read_dir ever become filesystem paths.
fn recorded(data: &[u8], files: &Package) -> io::Result<BTreeMap<String, u64>> {
    let invalid = || io::Error::other(format!("invalid {RECORD}"));
    let text = std::str::from_utf8(data).map_err(|_| invalid())?;
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err(invalid());
    }
    let mut entries = BTreeMap::new();
    for line in lines {
        let (hash, name) = line.split_once(' ').ok_or_else(invalid)?;
        let digest = u64::from_str_radix(hash, 16).map_err(|_| invalid())?;
        if (!files.contains_key(name) && !optional(name))
            || entries.insert(name.to_owned(), digest).is_some()
        {
            return Err(invalid());
        }
    }
    if entries.is_empty() || record(&entries) != text {
        return Err(invalid());
    }
    Ok(entries)
}

fn contents(entry: &fs::DirEntry) -> io::Result<Vec<u8>> {
    if !entry.file_type()?.is_file() || entry.metadata()?.permissions().readonly() {
        return Err(io::Error::other(format!(
            "cannot replace {}",
            entry.path().display()
        )));
    }
    fs::read(entry.path())
}

fn previous(dir: &Path, files: &Package) -> io::Result<BTreeMap<String, u64>> {
    let mut old = BTreeMap::new();
    let mut candidates = Vec::new();
    let mut expected = None;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name == RECORD {
            let data = contents(&entry)?;
            let entries = recorded(&data, files)?;
            if entries.contains_key(PREVIEW) != files.contains_key(PREVIEW) {
                return Err(io::Error::other(
                    "keep production and preview in separate folders",
                ));
            }
            expected = Some(entries);
            old.insert(name, fingerprint(&data));
        } else if files.contains_key(&name) || optional(&name) {
            candidates.push((name, entry));
        }
    }
    for (name, entry) in candidates {
        let Some(remaining) = expected.as_mut() else {
            return Err(io::Error::other(format!(
                "no previous export record for {name}"
            )));
        };
        let Some(hash) = remaining.remove(&name) else {
            if files.contains_key(&name) {
                return Err(io::Error::other(format!(
                    "cannot overwrite untracked file {name}"
                )));
            }
            continue;
        };
        if fingerprint(&contents(&entry)?) != hash {
            return Err(io::Error::other(format!(
                "previous export changed ({name})"
            )));
        }
        old.insert(name, hash);
    }
    if let Some(remaining) = expected
        // A valid record alone remains after moving all outputs elsewhere.
        && old.len()>1
        && !remaining.is_empty()
    {
        return Err(io::Error::other(format!(
            "missing previous output: {}",
            remaining.into_keys().collect::<Vec<_>>().join(", ")
        )));
    }
    Ok(old)
}

// Free the fixed staging name before cleanup: an indexer can keep a file
// open and prevent recursive deletion without invalidating this export.
fn retire(stage: &Path) -> io::Result<std::path::PathBuf> {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let done = stage.with_file_name(format!("{STAGE}.done-{}-{id}", std::process::id()));
    fs::rename(stage, &done)?;
    Ok(done)
}

pub(super) fn write(dir: &Path, files: Package) -> Result<Option<String>, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stage = dir.join(STAGE);
    fs::create_dir(&stage).map_err(|e| {
        format!("Cannot start export in {}: {e}. Check for an active or interrupted export and choose a new folder.", dir.display())
    })?;
    if let Err(e) = publish(dir, &stage, files) {
        // Only an empty directory is safe to discard after failure.
        let _ = fs::remove_dir(&stage);
        return Err(format!(
            "Cannot export to {}: {e}. Choose a new folder.",
            dir.display()
        ));
    }
    Ok(cleanup(&stage))
}

// Publication already succeeded. Preserve that result even if Windows
// prevents both moving the staging directory and deleting it.
fn cleanup(stage: &Path) -> Option<String> {
    let dir = retire(stage).unwrap_or_else(|_| stage.to_owned());
    fs::remove_dir_all(&dir).err().map(|e| {
        format!(
            "Cleanup of {} failed: {e}. Close open files and remove this staging folder.",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_cleanup_files_do_not_block_another_export() {
        let dir = std::env::temp_dir().join(format!("cwft-cleanup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let stage = dir.join(STAGE);
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("old"), "still open").unwrap();
        let done = retire(&stage).unwrap();
        // Leave the retired directory in place as if deletion failed.
        let files = Package::from([("BOM.csv".into(), "new".into())]);
        write(&dir, files.clone()).unwrap();
        write(&dir, files).unwrap();
        assert_eq!(fs::read(done.join("old")).unwrap(), b"still open");
        assert!(!stage.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
