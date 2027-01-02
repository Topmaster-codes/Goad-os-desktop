// SPDX-License-Identifier: GPL-3.0-or-later
//! One open file, read and written so that nothing about it changes that the
//! user did not type: line endings, byte order mark, links and permissions.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// the editor lays out the whole text, which stays quick up to about here
pub const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// a single line costs far more memory than the same text on many
pub const MAX_LINE: usize = 500_000;

const BOM: &str = "\u{feff}";

// what the file looked like on disk when it was last read or written
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
struct Stamp {
    modified: SystemTime,
    length: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some(Stamp {
        modified: meta.modified().ok()?,
        length: meta.len(),
    })
}

#[derive(Default)]
pub struct Document {
    pub path: Option<PathBuf>,
    /// with plain "\n" line ends, whatever the file uses
    pub text: String,
    saved: String,
    pub crlf: bool,
    pub bom: bool,
    stamp: Option<Stamp>,
}

impl Document {
    /// Reads a file. One that does not exist yet opens as an empty document
    /// that will be saved there.
    pub fn open(path: &Path) -> Result<Self, String> {
        let shown = path.display();
        let failed = |error: io::Error| format!("Cannot open {shown}: {error}");
        let meta = match fs::metadata(path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path: Some(path.to_owned()),
                    ..Self::default()
                });
            }
            Err(error) => return Err(failed(error)),
        };
        // a pipe or a device could be endless
        if !meta.is_file() {
            return Err(format!("{shown} is not a file"));
        }
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(failed)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(failed)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(format!(
                "{shown} is larger than {} MB, which is more than Notepad can edit",
                MAX_BYTES / (1024 * 1024)
            ));
        }
        // saving a file that is not text would damage it, so it is not opened
        let not_text = || format!("{shown} is not a UTF-8 text file");
        if bytes.contains(&0) {
            return Err(not_text());
        }
        let mut text = String::from_utf8(bytes).map_err(|_| not_text())?;

        if text.split('\n').any(|line| line.len() > MAX_LINE) {
            return Err(format!(
                "{shown} has a line longer than {} KB, which is more than Notepad can edit",
                MAX_LINE / 1000
            ));
        }

        let bom = text.starts_with(BOM);
        if bom {
            text.drain(..BOM.len());
        }
        // only a file that is CRLF throughout is converted, so a mixed one is left alone
        let ends = text.matches('\n').count();
        let crlf = ends > 0 && text.matches("\r\n").count() == ends && !text.contains("\r\r\n");
        if crlf {
            text = text.replace("\r\n", "\n");
        }
        Ok(Self {
            path: Some(path.to_owned()),
            saved: text.clone(),
            text,
            crlf,
            bom,
            stamp: stamp(path),
        })
    }

    pub fn name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(|| "Untitled".into(), |name| name.to_string_lossy().into())
    }

    pub fn modified(&self) -> bool {
        self.text != self.saved
    }

    /// an untitled document that nothing has been typed into
    pub fn untouched(&self) -> bool {
        self.path.is_none() && self.text.is_empty()
    }

    /// whether something else has written the file since it was last read or saved
    pub fn changed_on_disk(&self) -> bool {
        let Some(path) = &self.path else { return false };
        // one that has been removed can simply be written again
        stamp(path).is_some_and(|now| Some(now) != self.stamp)
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        if self.bom {
            out.push_str(BOM);
        }
        if self.crlf {
            // pasted text may bring its own "\r\n"
            out.push_str(&self.text.replace("\r\n", "\n").replace('\n', "\r\n"));
        } else {
            out.push_str(&self.text);
        }
        out.into_bytes()
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let ours = self.path.as_deref() == Some(path) && !self.changed_on_disk();
        if let Err(error) = write(path, &self.bytes()) {
            // the failed attempt may have touched the file: that was not another program
            if ours {
                self.stamp = stamp(path);
            }
            return Err(format!("Cannot save {}: {error}", path.display()));
        }
        self.path = Some(path.to_owned());
        self.saved.clone_from(&self.text);
        self.stamp = stamp(path);
        Ok(())
    }
}

// Writing in place empties the file first, so if that fails part way (a full
// disk) the old contents are put back.
fn write_in_place(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let old = fs::read(path).ok();
    let result = overwrite(path, bytes);
    if result.is_err()
        && let Some(old) = old
    {
        let _ = overwrite(path, &old);
    }
    result
}

fn overwrite(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

// Writes a new file beside the old one and renames it over, so that a crash or
// a full disk leaves the old text whole. Where renaming would change what the
// file is (other hard links, another owner), it is written in place instead.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // through a link, it is the file pointed at that changes
    let target = match fs::canonicalize(path) {
        Ok(target) => target,
        Err(_) if path.is_symlink() => return write_in_place(path, bytes),
        Err(_) => path.to_owned(),
    };
    let old = fs::metadata(&target).ok();
    if let Some(old) = &old {
        if !old.is_file() {
            return Err(io::Error::other("it is not a file"));
        }
        // renaming over a read-only file would get round its permissions
        OpenOptions::new().write(true).open(&target)?;
        if old.nlink() > 1 {
            return write_in_place(&target, bytes);
        }
    }
    let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
        return write_in_place(&target, bytes);
    };
    let folder = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    let temporary = folder.join(format!(
        ".{}.{}.goad-tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
    {
        Ok(file) => file,
        // a folder that takes no new files, or a name with no room to grow
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::InvalidFilename
            ) =>
        {
            return write_in_place(&target, bytes);
        }
        Err(error) => return Err(error),
    };

    let result = (|| {
        if let Some(old) = &old {
            let new = file.metadata()?;
            if (new.uid(), new.gid()) != (old.uid(), old.gid()) {
                return Ok(false);
            }
            file.set_permissions(old.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, &target)?;
        Ok(true)
    })();
    match result {
        Ok(true) => Ok(()),
        Ok(false) => {
            fs::remove_file(&temporary)?;
            write_in_place(&target, bytes)
        }
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    // a folder of its own for each test, removed afterwards
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("goad-notepad-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str, contents: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, contents).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn edit_and_save(path: &Path, add: &str) -> Vec<u8> {
        let mut document = Document::open(path).unwrap();
        document.text.push_str(add);
        document.save(path).unwrap();
        fs::read(path).unwrap()
    }

    #[test]
    fn line_ends_and_byte_order_mark_are_kept() {
        let folder = Folder::new("ends");
        let windows = folder.file("windows.txt", "\u{feff}one\r\ntwo\r\n".as_bytes());
        let document = Document::open(&windows).unwrap();
        assert_eq!(document.text, "one\ntwo\n");
        assert!(document.crlf && document.bom && !document.modified());
        assert_eq!(
            edit_and_save(&windows, "three\n"),
            "\u{feff}one\r\ntwo\r\nthree\r\n".as_bytes()
        );
        assert_eq!(
            edit_and_save(&windows, "pasted\r\n"),
            "\u{feff}one\r\ntwo\r\nthree\r\npasted\r\n".as_bytes()
        );

        let doubled = folder.file("doubled.txt", b"one\r\r\ntwo\r\r\n");
        assert_eq!(edit_and_save(&doubled, ""), b"one\r\r\ntwo\r\r\n");

        let mixed = folder.file("mixed.txt", b"one\r\ntwo\n");
        assert_eq!(edit_and_save(&mixed, ""), b"one\r\ntwo\n");

        let no_newline = folder.file("short.txt", b"one");
        assert_eq!(edit_and_save(&no_newline, ""), b"one");
    }

    #[test]
    fn what_is_not_text_is_refused() {
        let folder = Folder::new("binary");
        assert!(Document::open(&folder.file("zero", b"a\0b")).is_err());
        assert!(Document::open(&folder.file("latin1", b"caf\xe9")).is_err());
        assert!(Document::open(&folder.0).is_err());
        assert!(Document::open(Path::new("/dev/zero")).is_err());
        let big = vec![b'a'; MAX_BYTES as usize + 1];
        assert!(Document::open(&folder.file("big", &big)).is_err());
        let long = vec![b'a'; MAX_LINE + 1];
        assert!(Document::open(&folder.file("long", &long)).is_err());
    }

    #[test]
    fn a_missing_file_opens_empty_and_is_created_on_save() {
        let folder = Folder::new("new");
        let path = folder.0.join("later.txt");
        let mut document = Document::open(&path).unwrap();
        assert!(!document.modified() && !document.changed_on_disk());
        document.text = "hello\n".into();
        assert!(document.modified());
        document.save(&path).unwrap();
        assert!(!document.modified());
        assert_eq!(fs::read(&path).unwrap(), b"hello\n");
        // nothing of the temporary file is left
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    }

    #[test]
    fn links_and_permissions_survive_saving() {
        let folder = Folder::new("links");
        let real = folder.file("real.sh", b"a");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o750)).unwrap();
        let link = folder.0.join("link.sh");
        symlink(&real, &link).unwrap();
        assert_eq!(edit_and_save(&link, "b"), b"ab");
        assert!(link.is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"ab");
        assert_eq!(fs::metadata(&real).unwrap().mode() & 0o777, 0o750);

        let other = folder.0.join("other.sh");
        fs::hard_link(&real, &other).unwrap();
        edit_and_save(&real, "c");
        assert_eq!(fs::read(&other).unwrap(), b"abc");

        let dangling = folder.0.join("dangling");
        symlink(folder.0.join("target"), &dangling).unwrap();
        let mut document = Document::open(&dangling).unwrap();
        document.text = "d".into();
        document.save(&dangling).unwrap();
        assert!(dangling.is_symlink());
        assert_eq!(fs::read(folder.0.join("target")).unwrap(), b"d");
    }

    #[test]
    fn another_programs_write_is_noticed() {
        let folder = Folder::new("conflict");
        let path = folder.file("a.txt", b"one");
        let mut document = Document::open(&path).unwrap();
        assert!(!document.changed_on_disk());
        fs::write(&path, b"changed elsewhere").unwrap();
        assert!(document.changed_on_disk());
        document.save(&path).unwrap();
        assert!(!document.changed_on_disk());
        fs::remove_file(&path).unwrap();
        assert!(!document.changed_on_disk());
    }
}
