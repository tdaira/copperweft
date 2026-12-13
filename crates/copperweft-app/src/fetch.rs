//! `fetch`: brings a file from the web into the project's folder, and unpacks
//! it if it is a `.zip`.
//!
//! # Why a command of its own
//!
//! An AI started from the window may run this program and nothing else: no
//! `curl`, no `unzip`. That is deliberate — a shell is a way to do anything —
//! but it left no way to the things manufacturers publish as archives: a
//! reference layout, a set of footprints, an evaluation board's files. This
//! command is that way, and only that: one file, over https, into a folder
//! under the one it is run in.
//!
//! # What it will not do
//!
//! - **Leave https.** Not at the first address and not after a redirect.
//! - **Write outside the folder it is run in** (for the AI, the project's).
//!   The folder asked for must lie under it, and a name inside an archive
//!   that climbs out (`../`), or names a drive, is not unpacked.
//! - **Unpack without end.** An archive that declares more than
//!   [`MOST_UNPACKED`] bytes or [`MOST_ENTRIES`] files is refused whole.
//! - **Run anything.** What is unpacked is written as plain files.

use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

/// The largest file brought in, in bytes (as `curl` takes it).
const MAX_BYTES: &str = "104857600";
/// The longest a download may take, in seconds.
const MAX_SECONDS: &str = "180";
/// Files in one archive.
const MOST_ENTRIES: usize = 5000;
/// Bytes one archive may unpack to.
const MOST_UNPACKED: u64 = 400 * 1024 * 1024;
/// Files named in the reply. The rest are counted.
const MOST_LISTED: usize = 300;

/// Downloads `url` into `folder` and unpacks it there if it is a `.zip`.
/// `folder` must lie under `under` (the folder the command is run in).
pub(crate) fn fetch(url: &str, folder: &str, under: &Path) -> Result<Value, String> {
    let url = url.trim();
    if !url.starts_with("https://") {
        return Err(format!(
            "{url} is not an https address (only https is downloaded)"
        ));
    }
    let into = destination(folder, under)?;
    let name = crate::kicad_part::file_name_of(url).unwrap_or_else(|| "download".to_owned());
    let file = into.join(&name);
    crate::kicad_part::download(url, &file, MAX_BYTES, MAX_SECONDS)?;
    let bytes = std::fs::read(&file).map_err(|why| format!("{}: {why}", file.display()))?;
    let shown = |path: &Path| {
        path.strip_prefix(under)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    let mut reply = json!({ "file": shown(&file), "bytes": bytes.len() });
    // An archive by what it is, not by what it is called
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        let stem = Path::new(&name).file_stem().map_or_else(
            || "unpacked".into(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        // Beside the archive, in a folder of its name. An archive called
        // just `x` would be unpacked onto itself
        let folder = if stem == name {
            into.join(format!("{stem}-unpacked"))
        } else {
            into.join(stem)
        };
        let unpacked = unzip(&bytes, &folder)?;
        if let Some(map) = reply.as_object_mut() {
            map.insert("unpacked_into".into(), json!(shown(&folder)));
            map.insert("files_total".into(), json!(unpacked.files.len()));
            map.insert(
                "files".into(),
                unpacked
                    .files
                    .iter()
                    .take(MOST_LISTED)
                    .map(|(path, size)| json!({ "path": path, "bytes": size }))
                    .collect(),
            );
            if !unpacked.skipped.is_empty() {
                map.insert(
                    "not_unpacked".into(),
                    unpacked
                        .skipped
                        .iter()
                        .map(|(name, why)| json!({ "name": name, "why": why }))
                        .collect(),
                );
            }
        }
    }
    Ok(reply)
}

/// Where the download goes: the folder asked for, which must lie under the
/// one the command is run in.
fn destination(folder: &str, under: &Path) -> Result<PathBuf, String> {
    let asked = Path::new(folder.trim());
    if asked.as_os_str().is_empty() {
        return Err("the folder to download into is empty".to_owned());
    }
    if asked
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(format!("{folder} climbs out with `..`"));
    }
    let full = if asked.is_absolute() {
        asked.to_path_buf()
    } else {
        under.join(asked)
    };
    // The same folder can be written two ways (a link on the way to it)
    let real = under.canonicalize().unwrap_or_else(|_| under.to_path_buf());
    // **Where the path leads is asked, not how it is written**, on both
    // sides. A link inside the folder that points out of it
    // (`ai-work/out -> /somewhere`) reads as "under the folder" and is not;
    // an absolute path through a link on the way to the folder (`/var/…` for
    // `/private/var/…`) reads as outside it and is not. The part of the path
    // that exists is followed to where it really is; the rest is yet to be
    // made, and has no `..` in it (refused above)
    let mut exists = full.as_path();
    while !exists.exists() {
        match exists.parent() {
            Some(parent) => exists = parent,
            None => break,
        }
    }
    let lands = match (exists.canonicalize(), full.strip_prefix(exists)) {
        (Ok(lands), Ok(rest)) => lands.join(rest),
        _ => full.clone(),
    };
    if lands.starts_with(&real) {
        Ok(full)
    } else if full.starts_with(under) || full.starts_with(&real) {
        Err(format!(
            "{folder} leads out of {} through a link (downloads stay in the folder the command is run in)",
            under.display()
        ))
    } else {
        Err(format!(
            "{folder} is not under {} (downloads stay in the folder the command is run in)",
            under.display()
        ))
    }
}

/// What came out of an archive.
#[derive(Debug, Default)]
pub(crate) struct Unpacked {
    /// The path inside the archive's folder, and the size.
    pub(crate) files: Vec<(String, u64)>,
    /// What was left in the archive, and why.
    pub(crate) skipped: Vec<(String, String)>,
}

fn le16(bytes: &[u8], at: usize) -> Option<usize> {
    let pair = bytes.get(at..at + 2)?;
    Some(usize::from(u16::from_le_bytes([pair[0], pair[1]])))
}

fn le32(bytes: &[u8], at: usize) -> Option<u64> {
    let four = bytes.get(at..at + 4)?;
    Some(u64::from(u32::from_le_bytes([
        four[0], four[1], four[2], four[3],
    ])))
}

/// A name inside an archive as a path under the folder it is unpacked into.
/// `None` for a name that would leave it.
fn safe_path(name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            _ if part.contains([':', '\0']) => return None,
            _ => path.push(part),
        }
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

/// Unpacks a `.zip` held in memory into `into`.
///
/// Read from the directory at the end of the archive, the way every unpacker
/// does. Entries stored as they are and deflated ones are unpacked (that is
/// every archive in practice); an encrypted entry, or one packed another way,
/// is left and reported.
pub(crate) fn unzip(bytes: &[u8], into: &Path) -> Result<Unpacked, String> {
    let broken = |what: &str| format!("the archive is broken ({what})");
    // The record that ends the archive: 22 bytes, then a comment of at most 65535
    let earliest = bytes.len().saturating_sub(22 + 65_535);
    let end = (earliest..=bytes.len().saturating_sub(22))
        .rev()
        .find(|at| bytes.get(*at..at + 4) == Some(b"PK\x05\x06".as_slice()))
        .ok_or_else(|| broken("no directory at its end"))?;
    let entries = le16(bytes, end + 10).ok_or_else(|| broken("cut short"))?;
    let directory = le32(bytes, end + 16).ok_or_else(|| broken("cut short"))?;
    if entries == 0xFFFF || directory == 0xFFFF_FFFF {
        return Err("the archive is in the 64-bit zip format, which is not unpacked".to_owned());
    }
    if entries > MOST_ENTRIES {
        return Err(format!(
            "the archive holds {entries} files (at most {MOST_ENTRIES} are unpacked)"
        ));
    }

    // First the whole directory: nothing is written if the archive asks for too much
    struct Entry {
        name: String,
        flags: usize,
        method: usize,
        crc: u64,
        packed: u64,
        size: u64,
        header: u64,
    }
    let mut listed = Vec::with_capacity(entries);
    let mut at = usize::try_from(directory).map_err(|_| broken("directory out of range"))?;
    let mut total = 0u64;
    for _ in 0..entries {
        if bytes.get(at..at + 4) != Some(b"PK\x01\x02".as_slice()) {
            return Err(broken("a directory entry is missing"));
        }
        let field16 = |offset: usize| le16(bytes, at + offset).ok_or_else(|| broken("cut short"));
        let field32 = |offset: usize| le32(bytes, at + offset).ok_or_else(|| broken("cut short"));
        let (name_len, extra_len, comment_len) = (field16(28)?, field16(30)?, field16(32)?);
        let name = bytes
            .get(at + 46..at + 46 + name_len)
            .ok_or_else(|| broken("cut short"))?;
        let entry = Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            flags: field16(8)?,
            method: field16(10)?,
            crc: field32(16)?,
            packed: field32(20)?,
            size: field32(24)?,
            header: field32(42)?,
        };
        total += entry.size;
        listed.push(entry);
        at += 46 + name_len + extra_len + comment_len;
    }
    if total > MOST_UNPACKED {
        return Err(format!(
            "the archive unpacks to {total} bytes (at most {MOST_UNPACKED} are unpacked)"
        ));
    }

    let mut out = Unpacked::default();
    for entry in listed {
        let mut skip = |why: &str| out.skipped.push((entry.name.clone(), why.to_owned()));
        let Some(path) = safe_path(&entry.name) else {
            skip("its name leaves the folder");
            continue;
        };
        let target = into.join(&path);
        if entry.name.ends_with(['/', '\\']) {
            std::fs::create_dir_all(&target)
                .map_err(|why| format!("{}: {why}", target.display()))?;
            continue;
        }
        if entry.flags & 1 != 0 {
            skip("it is encrypted");
            continue;
        }
        // The file's own header, then its name and extra field, then the data
        let header = usize::try_from(entry.header).map_err(|_| broken("entry out of range"))?;
        if bytes.get(header..header + 4) != Some(b"PK\x03\x04".as_slice()) {
            return Err(broken("a file's header is missing"));
        }
        let start = header
            + 30
            + le16(bytes, header + 26).ok_or_else(|| broken("cut short"))?
            + le16(bytes, header + 28).ok_or_else(|| broken("cut short"))?;
        let packed = usize::try_from(entry.packed).map_err(|_| broken("entry out of range"))?;
        let data = bytes
            .get(start..start + packed)
            .ok_or_else(|| broken("a file is cut short"))?;
        let contents = match entry.method {
            0 => data.to_vec(),
            8 => {
                // Never more than the directory declared, whatever the stream says
                let mut contents = Vec::new();
                flate2::read::DeflateDecoder::new(data)
                    .take(entry.size + 1)
                    .read_to_end(&mut contents)
                    .map_err(|why| broken(&format!("{}: {why}", entry.name)))?;
                contents
            }
            _ => {
                skip("it is packed in a way that is not unpacked here");
                continue;
            }
        };
        let mut crc = flate2::Crc::new();
        crc.update(&contents);
        if contents.len() as u64 != entry.size || u64::from(crc.sum()) != entry.crc {
            return Err(broken(&format!(
                "{} does not unpack to what the directory says",
                entry.name
            )));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|why| format!("{}: {why}", parent.display()))?;
        }
        std::fs::write(&target, &contents).map_err(|why| format!("{}: {why}", target.display()))?;
        out.files
            .push((path.to_string_lossy().replace('\\', "/"), entry.size));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// A `.zip` made by hand: each entry stored as it is, or deflated.
    fn archive(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, contents, deflate) in entries {
            let mut crc = flate2::Crc::new();
            crc.update(contents);
            let packed = if *deflate {
                let mut encoder =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                encoder.write_all(contents).expect("deflate");
                encoder.finish().expect("deflate")
            } else {
                contents.to_vec()
            };
            let method: u16 = if *deflate { 8 } else { 0 };
            let offset = u32::try_from(out.len()).expect("small");
            let sizes = |into: &mut Vec<u8>| {
                into.extend_from_slice(&crc.sum().to_le_bytes());
                into.extend_from_slice(&u32::try_from(packed.len()).expect("small").to_le_bytes());
                into.extend_from_slice(
                    &u32::try_from(contents.len()).expect("small").to_le_bytes(),
                );
                into.extend_from_slice(&u16::try_from(name.len()).expect("small").to_le_bytes());
            };
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&[20, 0, 0, 0]);
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 4]);
            sizes(&mut out);
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);

            directory.extend_from_slice(b"PK\x01\x02");
            directory.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            directory.extend_from_slice(&method.to_le_bytes());
            directory.extend_from_slice(&[0; 4]);
            sizes(&mut directory);
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let count = u16::try_from(entries.len()).expect("small").to_le_bytes();
        let start = u32::try_from(out.len()).expect("small");
        let size = u32::try_from(directory.len()).expect("small");
        out.extend_from_slice(&directory);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&count);
        out.extend_from_slice(&count);
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&start.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "copperweft-fetch-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    /// ★ Stored and deflated files come out as they went in, in their folders.
    /// A link inside the folder that points out of it is not "under the folder".
    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_folder_is_refused() {
        let base = std::env::temp_dir().join(format!("cw-fetch-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (under, elsewhere) = (base.join("work"), base.join("elsewhere"));
        std::fs::create_dir_all(&under).expect("the folder");
        std::fs::create_dir_all(&elsewhere).expect("the other folder");
        std::os::unix::fs::symlink(&elsewhere, under.join("out")).expect("a link");
        std::fs::create_dir_all(under.join("in")).expect("a real folder");
        let why = destination("out/ref", &under).expect_err("refused");
        assert!(why.contains("through a link"), "{why}");
        assert!(destination("out", &under).is_err());
        // What does not leave is as before: made or not yet made
        assert!(destination("in/ref", &under).is_ok());
        assert!(destination("new/deeper", &under).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// ★ The folder the command is run in may be reached through a link (a
    /// temporary folder often is). An absolute path to a folder in it is
    /// accepted whichever of the two ways either side is written, and a path
    /// that is not in it is still refused.
    #[cfg(unix)]
    #[test]
    fn a_folder_reached_through_a_link_is_still_the_same_folder() {
        let base = std::env::temp_dir().join(format!("cw-fetch-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let work = base.join("work");
        std::fs::create_dir_all(work.join("ai-work")).expect("the folder");
        std::fs::create_dir_all(base.join("elsewhere")).expect("the other folder");
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&work, &alias).expect("a link");
        let real = work.canonicalize().expect("the real folder");
        let text = |path: PathBuf| path.display().to_string();
        // Run in the real folder, asked for through the link — and the reverse
        for (asked, under) in [(&alias, &real), (&real, &alias)] {
            for folder in ["ai-work", "ai-work/new", "not-yet/deeper"] {
                assert!(
                    destination(&text(asked.join(folder)), under).is_ok(),
                    "{folder} asked as {} under {}",
                    asked.display(),
                    under.display()
                );
            }
        }
        // The link does not open the way to its neighbours
        assert!(destination(&text(base.join("elsewhere")), &alias).is_err());
        assert!(destination(&text(base.join("elsewhere/x")), &real).is_err());
        assert!(destination(&text(base.clone()), &alias).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_archive_is_unpacked_into_its_folder() {
        let folder = scratch("unpack");
        let long = "copper ".repeat(4000);
        let bytes = archive(&[
            ("layout/", b"", false),
            ("layout/readme.txt", b"reference layout 0.8", false),
            ("layout/gerber/top.gbr", long.as_bytes(), true),
        ]);
        // The long one really was packed
        assert!(bytes.len() < long.len() / 4);
        let unpacked = unzip(&bytes, &folder).expect("unpacked");
        assert_eq!(
            unpacked.files,
            [
                ("layout/readme.txt".to_owned(), 20),
                ("layout/gerber/top.gbr".to_owned(), long.len() as u64),
            ]
        );
        assert!(unpacked.skipped.is_empty());
        assert_eq!(
            std::fs::read_to_string(folder.join("layout/gerber/top.gbr")).expect("the file"),
            long
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("layout/readme.txt")).expect("the file"),
            "reference layout 0.8"
        );
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A name that climbs out of the folder, or names a drive, is not
    /// written anywhere; the rest of the archive is.
    #[test]
    fn a_name_that_leaves_the_folder_is_not_unpacked() {
        let outer = scratch("escape");
        let folder = outer.join("inside");
        let bytes = archive(&[
            ("../outside.txt", b"x", false),
            ("a/../../outside.txt", b"x", false),
            ("C:\\outside.txt", b"x", false),
            ("/rooted.txt", b"kept", false),
            ("ok.txt", b"kept", false),
        ]);
        let unpacked = unzip(&bytes, &folder).expect("unpacked");
        let skipped: Vec<&str> = unpacked
            .skipped
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(
            skipped,
            ["../outside.txt", "a/../../outside.txt", "C:\\outside.txt"]
        );
        assert!(!outer.join("outside.txt").exists());
        // A rooted name is taken as one inside the folder
        assert!(folder.join("rooted.txt").is_file());
        assert!(folder.join("ok.txt").is_file());
        let _ = std::fs::remove_dir_all(outer);
    }

    /// An archive that is not one, was cut short, or does not unpack to what
    /// it declares is refused with the reason.
    #[test]
    fn a_broken_archive_is_refused() {
        let folder = scratch("broken");
        assert!(unzip(b"not an archive at all", &folder).is_err());
        let good = archive(&[("a.txt", b"hello hello hello hello", true)]);
        assert!(unzip(&good[..good.len() - 30], &folder).is_err());
        // One byte of the packed data changed: the check on the contents fails
        let mut bad = good.clone();
        bad[30 + 5 + 2] ^= 0x55;
        assert!(unzip(&bad, &folder).is_err(), "a damaged file was accepted");
        let _ = std::fs::remove_dir_all(folder);
    }

    /// An archive that declares more than will be unpacked writes nothing.
    #[test]
    fn an_archive_that_asks_for_too_much_is_refused_whole() {
        let folder = scratch("bomb");
        let mut bytes = archive(&[("small.txt", b"x", false), ("huge.bin", b"y", false)]);
        // Say in the directory that the second file is 4 GB less one byte
        let entry = bytes
            .windows(4)
            .rposition(|four| four == b"PK\x01\x02")
            .expect("the directory entry");
        bytes[entry + 24..entry + 28].copy_from_slice(&0xFFFF_FFFE_u32.to_le_bytes());
        let why = unzip(&bytes, &folder).expect_err("refused");
        assert!(why.contains("at most"), "{why}");
        assert!(!folder.join("small.txt").exists(), "something was written");
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Downloads stay under the folder the command is run in, and only https
    /// is asked for.
    #[test]
    fn the_folder_must_lie_under_the_one_the_command_is_run_in() {
        let under = Path::new("/work/boards");
        assert_eq!(
            destination("ai-work/nordic", under).expect("inside"),
            Path::new("/work/boards/ai-work/nordic")
        );
        assert_eq!(
            destination("/work/boards/ai-work", under).expect("inside"),
            Path::new("/work/boards/ai-work")
        );
        for outside in [
            "../elsewhere",
            "ai-work/../../x",
            "/etc",
            "/work/boards-other",
            "",
        ] {
            assert!(
                destination(outside, under).is_err(),
                "{outside} was accepted"
            );
        }
        let why = fetch("http://example.com/a.zip", "ai-work", under).expect_err("refused");
        assert!(why.contains("https"), "{why}");
        let why = fetch("file:///etc/passwd", "ai-work", under).expect_err("refused");
        assert!(why.contains("https"), "{why}");
    }
}
