//! Which file to start for the AI, and how it is told to run this program.
//!
//! **A window started from an icon does not have the `PATH` of a terminal**, and on Windows
//! Claude Code's own installer leaves its folder out of `PATH` altogether. So the places the
//! installers use are looked in as well.
//!
//! Windows needs two more things. A command line holds 32,767 characters there, and the
//! assistant runs its commands in PowerShell or in Git Bash, which read a path with backslashes
//! in different ways: see [`written`] and [`allow`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The file to start for `name` (`claude`, `codex`). Just the name when it is found nowhere: the
/// error of starting it then says so.
pub(crate) fn find(name: &str) -> PathBuf {
    let var = |key: &str| std::env::var_os(key).filter(|value| !value.is_empty());
    let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut folders: Vec<PathBuf> = var("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    folders.extend(home.map(|home| home.join(".local").join("bin")));
    // On Windows: Codex's installer, and npm
    folders.extend(
        var("LOCALAPPDATA").map(|data| PathBuf::from(data).join("Programs/OpenAI/Codex/bin")),
    );
    folders.extend(var("APPDATA").map(|data| PathBuf::from(data).join("npm")));
    find_in(name, &folders, cfg!(windows)).unwrap_or_else(|| PathBuf::from(name))
}

fn find_in(name: &str, folders: &[PathBuf], windows: bool) -> Option<PathBuf> {
    folders.iter().find_map(|folder| {
        if !windows {
            return Some(folder.join(name)).filter(|file| can_run(file));
        }
        let program = folder.join(format!("{name}.exe"));
        if program.is_file() {
            return Some(program);
        }
        // npm puts a batch file there. **The program behind it is started, not the batch file**:
        // stopping the AI would stop only the batch file and leave the program at work
        let batch = folder.join(format!("{name}.cmd"));
        batch
            .is_file()
            .then(|| behind_npm(name, folder).unwrap_or(batch))
    })
}

/// A file that can be started. One that cannot does not hide the next one, as in a shell.
fn can_run(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(file)
            .is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

/// The program that the batch file `name` of npm in `folder` ends up starting.
fn behind_npm(name: &str, folder: &Path) -> Option<PathBuf> {
    let package = match name {
        "claude" => "@anthropic-ai",
        "codex" => "@openai",
        _ => return None,
    };
    // Which folder inside the package depends on its version and on the processor
    fn look(folder: &Path, file: &str, deeper: u8) -> Option<PathBuf> {
        let here = folder.join(file);
        if here.is_file() {
            return Some(here);
        }
        let deeper = deeper.checked_sub(1)?;
        let mut inside: Vec<PathBuf> = std::fs::read_dir(folder)
            .ok()?
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect();
        inside.sort();
        inside.iter().find_map(|inner| look(inner, file, deeper))
    }
    let package = folder.join("node_modules").join(package);
    look(&package, &format!("{name}.exe"), 9)
}

/// How `path` is written in what the assistant is told, so that it can go into a command as it is.
///
/// On Windows with slashes, which PowerShell, Git Bash and this program all read alike (Git Bash
/// takes a backslash for an escape), and in quotes when there is a space in it.
pub(crate) fn written(path: &Path) -> String {
    let text = path.display().to_string();
    if cfg!(windows) {
        written_on_windows(&text)
    } else {
        text
    }
}

fn written_on_windows(path: &str) -> String {
    // The long form of a path: `\\?\C:\…`, and `\\?\UNC\server\share\…` for `\\server\share\…`
    let path = match path.strip_prefix(r"\\?\") {
        Some(long) => match long.get(..4) {
            Some(unc) if unc.eq_ignore_ascii_case(r"UNC\") => format!(r"\\{}", &long[4..]),
            _ => long.to_owned(),
        },
        None => path.to_owned(),
    }
    .replace('\\', "/");
    if path.contains(char::is_whitespace) {
        format!("\"{path}\"")
    } else {
        path
    }
}

/// How the assistant runs this program (`tool`): by its path, or on Windows by its name alone,
/// with [`path_with`] making it known. Whether a permission rule fits a path there depends on
/// how each shell has it quoted.
pub(crate) fn called(tool: &Path) -> String {
    match tool.file_stem() {
        Some(name) if cfg!(windows) => name.to_string_lossy().into_owned(),
        _ => tool.display().to_string(),
    }
}

/// The permission rules that let Claude Code run this program and no other.
///
/// **On Windows it uses PowerShell, also where Git Bash is installed**, and a rule for `Bash`
/// does not cover that.
pub(crate) fn allow(tool: &Path) -> Vec<String> {
    let called = called(tool);
    if cfg!(windows) {
        ["PowerShell", "Bash"]
            .map(|shell| format!("{shell}({called} *)"))
            .to_vec()
    } else {
        vec![format!("Bash({called}:*)")]
    }
}

/// `PATH` for the assistant, with this program's own folder first. Only needed on Windows.
pub(crate) fn path_with(tool: &Path) -> Option<OsString> {
    if !cfg!(windows) {
        return None;
    }
    let now = std::env::var_os("PATH").unwrap_or_default();
    let folder = tool.parent()?.to_path_buf();
    std::env::join_paths(std::iter::once(folder).chain(std::env::split_paths(&now))).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of empty files, removed when dropped.
    struct Files(PathBuf);

    impl Files {
        fn new(name: &str, files: &[&str]) -> Self {
            let root = std::env::temp_dir().join(format!("cw-find-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for file in files {
                let file = root.join(file);
                std::fs::create_dir_all(file.parent().expect("a folder")).expect("make it");
                std::fs::write(&file, "").expect("write it");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))
                        .expect("make it a program");
                }
            }
            Self(root)
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_first_folder_that_has_the_program_wins() {
        let files = Files::new("first", &["b/claude", "c/claude", "b/claude.exe"]);
        let folders = ["a", "b", "c"].map(|folder| files.0.join(folder));
        assert_eq!(
            find_in("claude", &folders, false),
            Some(files.0.join("b/claude"))
        );
        assert_eq!(
            find_in("claude", &folders, true),
            Some(files.0.join("b").join("claude.exe"))
        );
        assert_eq!(find_in("codex", &folders, false), None);
        assert_eq!(find_in("codex", &folders, true), None);
    }

    /// As in a shell: a file nobody may run is passed over.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_run_does_not_hide_the_program() {
        use std::os::unix::fs::PermissionsExt;
        let files = Files::new("mode", &["one/claude", "two/claude"]);
        let folders = ["one", "two"].map(|folder| files.0.join(folder));
        std::fs::set_permissions(
            folders[0].join("claude"),
            std::fs::Permissions::from_mode(0o644),
        )
        .expect("change it");
        assert_eq!(
            find_in("claude", &folders, false),
            Some(folders[1].join("claude"))
        );
    }

    /// Stopping a batch file leaves what it started at work, so the program itself is started.
    #[test]
    fn the_program_behind_an_npm_batch_file_is_started() {
        let inside = "node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x/bin";
        let files = Files::new(
            "npm",
            &["codex.cmd", "claude.cmd", &format!("{inside}/codex.exe")],
        );
        let folders = [files.0.clone()];
        assert_eq!(
            find_in("codex", &folders, true),
            Some(files.0.join(inside).join("codex.exe"))
        );
        // Not where it is expected: the batch file is better than nothing
        assert_eq!(
            find_in("claude", &folders, true),
            Some(files.0.join("claude.cmd"))
        );
    }

    #[test]
    fn a_windows_path_is_written_so_that_both_shells_read_it() {
        assert_eq!(
            written_on_windows(r"C:\boards\ble.cwft"),
            "C:/boards/ble.cwft"
        );
        assert_eq!(
            written_on_windows(r"\\?\C:\Users\A B\ble.cwft"),
            "\"C:/Users/A B/ble.cwft\""
        );
        // A shared folder, in its short and its long form
        for path in [
            r"\\server\share\board.cwft",
            r"\\?\UNC\server\share\board.cwft",
            r"\\?\unc\server\share\board.cwft",
        ] {
            assert_eq!(written_on_windows(path), "//server/share/board.cwft");
        }
    }
}
