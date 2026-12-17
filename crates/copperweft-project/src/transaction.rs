//! The app holds its project pen for the whole save. Stage on the same
//! filesystem and keep the old bytes until the last rename succeeds.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Component, Path},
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

pub(super) fn commit(dir: &Path, files: Vec<(String, String)>) -> Result<(), ProjectError> {
    fs::create_dir_all(dir).map_err(|e| error(dir, e))?;
    let stage = dir.join(STAGE);
    // An interrupted save must never be overwritten by another attempt.
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&stage).map_err(|e| error(&stage, e))?;
    let mut changes = Vec::new();
    let result = prepare(dir, &stage, files, &mut changes);
    if result.is_ok() {
        for (i, change) in changes.iter().enumerate() {
            if let Err(reason) = change.install(dir, &stage) {
                for done in changes[..i].iter().rev() {
                    // If recovery itself fails, preserve the staging directory.
                    done.restore(dir, &stage)?;
                }
                let _ = fs::remove_dir_all(&stage);
                return Err(reason);
            }
        }
    }
    let _ = fs::remove_dir_all(stage);
    result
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
        fs::create_dir_all(parent).map_err(check)?;
        let old = match fs::symlink_metadata(&dest) {
            Ok(meta) => {
                if !meta.is_file() || meta.permissions().readonly() {
                    return Err(check(io::Error::other("expected a writable regular file")));
                }
                Some(fs::read_to_string(&dest).map_err(check)?)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(check(e)),
        };
        if next == old {
            continue;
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
        changes.push(Change {
            name: BACKUP.into(),
            existed: false,
            remove: false,
        });
    }
    Ok(())
}
