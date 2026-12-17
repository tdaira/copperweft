//! The app holds its project pen for the whole save. Stage on the same
//! filesystem and keep the old bytes until the last rename succeeds.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

use super::{ProjectError, SCHEMATIC, SYMBOLS};

const STAGE: &str = ".cwft-saving";
const BACKUP: &str = ".cwft-previous.json";

fn error(path: &Path, source: io::Error) -> ProjectError {
    ProjectError::Write {
        path: path.into(),
        source,
    }
}

const OWNER: &str = "cwft-owner-v1";
const LOCK: &str = ".cwft-saving.lock";
const INSTALLING: &str = "installing";

fn recovery(stage: &Path, why: impl std::fmt::Display) -> ProjectError {
    error(
        stage,
        io::Error::other(format!(
            "{why}. Staging files retained. See README, Save recovery, before retrying"
        )),
    )
}

// Move the directory out of the next save's way before recursive cleanup.
// Open files can prevent deletion even after the save has succeeded.
fn retire(stage: &Path) -> io::Result<()> {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let trash = stage.with_file_name(format!("{STAGE}.done-{}-{id}", std::process::id()));
    fs::rename(stage, &trash)?;
    let _ = fs::remove_dir_all(trash);
    Ok(())
}

fn begin(dir: &Path, stage: &Path) -> Result<fs::File, ProjectError> {
    let blocked = || {
        recovery(
            stage,
            "Another save is active or a previous save was interrupted",
        )
    };
    // Lock a file beside the staging directory, not inside it. Windows will
    // not rename a directory while a file in it is open, so a lock held
    // inside would stop the stage from being retired by its own holder.
    let path = dir.join(LOCK);
    if path.is_symlink() {
        return Err(blocked());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let lock = options.open(&path).map_err(|e| error(&path, e))?;
    lock.try_lock().map_err(|_| blocked())?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    let owner = stage.join(OWNER);
    if let Err(e) = builder.create(stage) {
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(error(stage, e));
        }
        // Older versions had no owner marker. Their install state is unknown.
        if stage.is_symlink() || owner.is_symlink() || !owner.is_file() {
            return Err(blocked());
        }
        // A writer from before the outer lock held the marker itself.
        // Close the probe before the rename.
        {
            let marker = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&owner)
                .map_err(|_| blocked())?;
            marker.try_lock().map_err(|_| blocked())?;
        }
        if stage.join(INSTALLING).try_exists().map_err(|_| blocked())? {
            return Err(blocked());
        }
        retire(stage).map_err(|e| recovery(stage, e))?;
        builder.create(stage).map_err(|e| error(stage, e))?;
    }
    fs::File::create_new(&owner).map_err(|e| error(&owner, e))?;
    Ok(lock)
}

pub(super) fn commit(dir: &Path, files: Vec<(String, String)>) -> Result<(), ProjectError> {
    fs::create_dir_all(dir).map_err(|e| error(dir, e))?;
    let stage = dir.join(STAGE);
    let lock = begin(dir, &stage)?;
    let mut changes = Vec::new();
    let mut created = Vec::new();
    let marker = stage.join(INSTALLING);
    let mut result = prepare(dir, &stage, files, &mut changes, &mut created).and_then(|()| {
        fs::File::create_new(&marker)
            .map(|_| ())
            .map_err(|e| error(&marker, e))
    });
    if result.is_ok() {
        for (i, change) in changes.iter().enumerate() {
            if let Err(reason) = change.install(dir, &stage) {
                rollback(dir, &stage, &changes[..i], &reason)?;
                result = Err(reason);
                break;
            }
        }
        // Even if renaming the directory fails, the next save can now
        // distinguish committed or fully rolled-back data from a crash.
        let _ = fs::remove_file(marker);
    }
    if result.is_err() {
        for path in created.iter().rev() {
            let _ = fs::remove_dir(path);
        }
    }
    let _ = retire(&stage);
    drop(lock);
    result
}

fn rollback(
    dir: &Path,
    stage: &Path,
    done: &[Change],
    reason: &ProjectError,
) -> Result<(), ProjectError> {
    let errors: Vec<_> = done
        .iter()
        .rev()
        .filter_map(|c| c.restore(dir, stage).err())
        .map(|e| e.to_string())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(recovery(
            stage,
            format!("{reason}; rollback failed: {}", errors.join("; ")),
        ))
    }
}

struct Change {
    name: String,
    existed: bool,
    remove: bool,
}

impl Change {
    fn install(&self, dir: &Path, stage: &Path) -> Result<(), ProjectError> {
        let dest = dir.join(&self.name);
        if self.remove {
            fs::remove_file(&dest)
        } else {
            fs::rename(stage.join("new").join(&self.name), &dest)
        }
        .map_err(|e| error(&dest, e))
    }

    fn restore(&self, dir: &Path, stage: &Path) -> Result<(), ProjectError> {
        let dest = dir.join(&self.name);
        if self.existed {
            fs::rename(stage.join("old").join(&self.name), &dest)
        } else {
            fs::remove_file(&dest)
        }
        .map_err(|e| error(&dest, e))
    }
}

fn prepare(
    dir: &Path,
    stage: &Path,
    files: Vec<(String, String)>,
    changes: &mut Vec<Change>,
    created: &mut Vec<PathBuf>,
) -> Result<(), ProjectError> {
    // Omitted optional files must disappear, or the reader will reject
    // their old contents as unrecorded.
    let missing = [SCHEMATIC, SYMBOLS]
        .into_iter()
        .filter(|key| !files.iter().any(|(name, _)| name == key))
        .map(|key| (key.to_owned(), None))
        .collect::<Vec<_>>();
    let mut previous = BTreeMap::new();
    for (name, next) in missing
        .into_iter()
        .chain(files.into_iter().map(|(k, v)| (k, Some(v))))
    {
        let dest = dir.join(&name);
        let check = |e| error(&dest, e);
        if !Path::new(&name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(check(io::Error::other("invalid project path")));
        }
        let parent = dest.parent().expect("relative file");
        for ancestor in parent.ancestors().take_while(|path| *path != dir) {
            if ancestor.is_symlink() {
                return Err(check(io::Error::other("symlink in project path")));
            }
        }

        let old = match fs::symlink_metadata(&dest) {
            Ok(meta) => {
                if !meta.is_file() {
                    return Err(check(io::Error::other("expected a regular file")));
                }
                Some(fs::read_to_string(&dest).map_err(check)?)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(check(e)),
        };
        if next == old {
            continue;
        }
        if old.is_some() && fs::metadata(&dest).map_err(check)?.permissions().readonly() {
            return Err(check(io::Error::other("cannot change a read-only file")));
        }
        let missing_dirs: Vec<_> = parent.ancestors().take_while(|p| !p.exists()).collect();
        for path in missing_dirs.into_iter().rev() {
            fs::create_dir(path).map_err(check)?;
            created.push(path.to_owned());
        }
        if previous.contains_key(&name) {
            return Err(check(io::Error::other("duplicate project path")));
        }
        for (folder, text) in [("old", &old), ("new", &next)] {
            if let Some(text) = text {
                let path = stage.join(folder).join(&name);
                fs::create_dir_all(path.parent().expect("relative file")).map_err(check)?;
                fs::File::create_new(&path)
                    .and_then(|mut f| f.write_all(text.as_bytes()))
                    .map_err(check)?;
                if old.is_some() {
                    fs::set_permissions(&path, fs::metadata(&dest).map_err(check)?.permissions())
                        .map_err(check)?;
                }
            }
        }
        changes.push(Change {
            name: name.clone(),
            existed: old.is_some(),
            remove: next.is_none(),
        });
        previous.insert(name, old);
    }
    // Keep one inverse delta. Unchanged files and external models stay out.
    if dir.join(super::PROJECT).is_file() && !changes.is_empty() {
        let path = stage.join("new").join(BACKUP);
        fs::create_dir_all(stage.join("new")).map_err(|e| error(&path, e))?;
        let mut options = fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let bytes = super::to_json(&previous)?;
        options
            .create_new(true)
            .write(true)
            .open(&path)
            .and_then(|mut f| f.write_all(bytes.as_bytes()))
            .map_err(|e| error(&path, e))?;
        // Must stay last: failure leaves the previous backup intact, and
        // success commits the save. Its existed flag is never used by restore.
        changes.push(Change {
            name: BACKUP.into(),
            existed: false,
            remove: false,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cwft-txn-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn abandoned_preparation_can_be_reused_but_an_active_writer_is_protected() {
        let dir = directory("prepare");
        let stage = dir.join(STAGE);
        let lock = begin(&dir, &stage).unwrap();
        fs::write(stage.join("temporary"), "unfinished").unwrap();
        assert!(begin(&dir, &stage).is_err());
        assert!(stage.join("temporary").exists());
        drop(lock);
        commit(&dir, vec![]).unwrap();
        assert!(!stage.exists());
    }

    #[test]
    fn the_stage_is_retired_while_its_lock_is_held_outside_it() {
        let dir = directory("outside-lock");
        let stage = dir.join(STAGE);
        let lock = begin(&dir, &stage).unwrap();
        // No handle inside the stage stays open, so it can be renamed on
        // every platform while the save still owns the lock.
        retire(&stage).unwrap();
        assert!(!stage.exists());
        drop(lock);
        commit(&dir, vec![("a.json".into(), "{}".into())]).unwrap();
        commit(&dir, vec![("a.json".into(), "[]".into())]).unwrap();
        assert!(!stage.exists());
        assert_eq!(fs::read_to_string(dir.join("a.json")).unwrap(), "[]");
    }

    #[test]
    fn a_writer_holding_the_old_inner_marker_still_blocks_the_save() {
        let dir = directory("inner-marker");
        let stage = dir.join(STAGE);
        fs::create_dir(&stage).unwrap();
        let marker = fs::File::create_new(stage.join(OWNER)).unwrap();
        marker.try_lock().unwrap();
        let err = commit(&dir, vec![]).unwrap_err();
        assert!(err.to_string().contains("Save recovery"), "{err}");
        assert!(stage.join(OWNER).exists());
        drop(marker);
        commit(&dir, vec![]).unwrap();
        assert!(!stage.exists());
    }

    #[test]
    fn interrupted_install_and_unknown_stage_request_manual_recovery() {
        let dir = directory("install");
        let stage = dir.join(STAGE);
        drop(begin(&dir, &stage).unwrap());
        fs::write(stage.join(INSTALLING), "").unwrap();
        for _ in 0..2 {
            let err = commit(&dir, vec![]).unwrap_err();
            assert!(err.to_string().contains("Save recovery"));
            assert!(stage.join(INSTALLING).exists());
            let _ = fs::remove_file(stage.join(OWNER));
        }
    }

    #[test]
    fn rollback_continues_after_a_restore_error_and_reports_both_failures() {
        let dir = directory("restore");
        let stage = dir.join(STAGE);
        fs::create_dir_all(stage.join("old")).unwrap();
        fs::write(stage.join("old/first"), "before").unwrap();
        fs::write(dir.join("first"), "after").unwrap();
        let done = ["first", "missing"].map(|name| Change {
            name: name.into(),
            existed: true,
            remove: false,
        });
        let reason = error(&dir.join("last"), io::Error::other("install error"));
        let msg = rollback(&dir, &stage, &done, &reason)
            .unwrap_err()
            .to_string();
        for part in [
            "install error",
            "missing",
            "rollback failed",
            "Save recovery",
        ] {
            assert!(msg.contains(part), "{msg}");
        }
        assert_eq!(fs::read_to_string(dir.join("first")).unwrap(), "before");
        assert!(stage.exists());
    }

    #[test]
    fn failed_install_removes_only_new_empty_directories() {
        let dir = directory("directories");
        fs::create_dir(dir.join("library")).unwrap();
        fs::write(dir.join(super::super::PROJECT), "{}").unwrap();
        fs::create_dir(dir.join(BACKUP)).unwrap();
        assert!(commit(&dir, vec![("library/new/a.json".into(), "{}".into())]).is_err());
        assert!(dir.join("library").is_dir());
        assert!(!dir.join("library/new").exists());
    }
}
