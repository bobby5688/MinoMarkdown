//! One private recovery copy per document, outside the user's project. The location comes from
//! Tauri, while the document path has already been resolved by a grant or a native save dialog.
use std::{ffi::OsString, path::{Path, PathBuf}};

#[derive(Default)]
pub(crate) struct DocumentBackups {
    app_data: Option<PathBuf>,
}

impl DocumentBackups {
    pub(crate) fn new(app_data: PathBuf) -> Self { Self { app_data: Some(app_data) } }

    fn root(&self, create: bool) -> Result<PathBuf, String> {
        let data = self.app_data.as_deref().ok_or("BACKUP_FAILED")?;
        let data = if create { super::app_data::ensure_dir(data)? } else { data.to_path_buf() };
        Ok(data.join("backups"))
    }

    #[cfg(test)]
    pub(crate) fn path_for(&self, path: &Path) -> PathBuf {
        self.root(false).unwrap().join(backup_name(path))
    }
}

/// The original name makes a copy easy to find in Finder. Hash the full path, including the file
/// name, so two folders' README.md files (even with identical contents) have independent lifetimes.
fn backup_name(path: &Path) -> OsString {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let hash = super::sha256_hex(path.as_os_str().as_bytes());
    let name = path.file_name().unwrap_or_default().as_bytes();
    let mut bytes = super::atomic_write::short_stem(name, 255 - 1 - hash.len() - ".bak".len());
    bytes.extend_from_slice(format!("-{hash}.bak").as_bytes());
    OsString::from_vec(bytes)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use crate::fs::{create_file_at, entry_c_name, open_canonical_directory, open_directory_at, stat_at, still_at, still_entry};
    use std::{ffi::{CStr, CString}, fs::File, os::fd::AsRawFd, sync::atomic::{AtomicU64, Ordering}};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    impl DocumentBackups {
        fn open(&self, create: bool) -> Result<(PathBuf, File), String> {
            let root = self.root(create)?;
            let data = open_canonical_directory(root.parent().ok_or("INVALID_PATH")?, "IO_ERROR")?;
            if create {
                match crate::fs::make_directory_at(&data, c"backups", 0o700) {
                    Ok(()) => data.sync_all().map_err(|_| "IO_ERROR")?,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(_) => return Err("IO_ERROR".into()),
                }
            }
            let dir = open_directory_at(&data, c"backups").map_err(|_| "OUT_OF_SCOPE")?;
            still_at(&root, &dir, "OUT_OF_SCOPE")?;
            Ok((root, dir))
        }

        /// Copy and verify the original through its open descriptor. Neither a second file-sized
        /// allocation nor a hard link across volumes is needed. No document bytes go into app records.
        pub(crate) fn stage(&self, path: &Path, source: &mut File, expected: &str) -> Result<StagedBackup, String> {
            let (root, dir) = self.open(true).map_err(|_| "BACKUP_FAILED")?;
            let name = entry_c_name(&backup_name(path))?;
            let temp = CString::new(format!(".mino-{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))).unwrap();
            let file = create_file_at(&dir, &temp, libc::O_WRONLY, 0o600).map_err(|_| "BACKUP_FAILED")?;
            let mut copy = StagedBackup { root, dir, name, temp, file, clean: true };
            let revision = crate::fs::copy_and_hash(source, &mut copy.file).map_err(|_| "BACKUP_FAILED")?;
            if revision != expected { return Err("CONFLICT".into()); }
            copy.file.sync_all().map_err(|_| "BACKUP_FAILED")?;
            Ok(copy)
        }

        /// Called after a confirmed move while document saves are excluded. Never follow a link,
        /// overwrite a destination copy or turn an already completed move into an error.
        pub(crate) fn relocate(&self, old: &Path, new: &Path) {
            if old == new { return; }
            let Ok((_, dir)) = self.open(false) else { return };
            crate::fs::visit_files(new, |path| {
                let Some(before) = crate::documents::moved_path(path, new, old) else { return };
                let Ok(from) = entry_c_name(&backup_name(&before)) else { return };
                if !regular(&dir, &from) { return; }
                let Ok(to) = entry_c_name(&backup_name(path)) else { return };
                unsafe { libc::renameatx_np(dir.as_raw_fd(), from.as_ptr(), dir.as_raw_fd(), to.as_ptr(), libc::RENAME_EXCL); }
            });
        }

        /// Only forget recovery copies once the corresponding file or folder reached the Trash.
        pub(crate) fn trash(&self, path: &Path, change: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
            let Ok((_, dir)) = self.open(false) else { return change() };
            let mut copies = Vec::new();
            crate::fs::visit_files(path, |file| {
                if let Ok(name) = entry_c_name(&backup_name(file)) {
                    if regular(&dir, &name) { copies.push(name); }
                }
            });
            change()?;
            for name in copies {
                if regular(&dir, &name) { unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0); } }
            }
            Ok(())
        }
    }

    fn regular(dir: &File, entry: &CStr) -> bool {
        matches!(stat_at(dir, entry), Ok(Some(stat)) if stat.st_mode & libc::S_IFMT == libc::S_IFREG)
    }

    pub(crate) struct StagedBackup {
        root: PathBuf,
        dir: File,
        name: CString,
        temp: CString,
        file: File,
        clean: bool,
    }

    impl StagedBackup {
        /// Publish the verified copy before replacing the document. When a backup already exists,
        /// swap it into the temporary slot until the document rename succeeds, so we can roll back.
        pub(crate) fn publish(mut self, replace: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
            let fd = self.dir.as_raw_fd();
            let flags = match stat_at(&self.dir, &self.name).map_err(|_| "BACKUP_FAILED")? {
                None => libc::RENAME_EXCL,
                Some(stat) if stat.st_mode & libc::S_IFMT == libc::S_IFREG => libc::RENAME_SWAP,
                _ => return Err("BACKUP_FAILED".into()),
            };
            still_entry(&self.dir, &self.temp, &self.file, "BACKUP_FAILED")?;
            if unsafe { libc::renameatx_np(fd, self.temp.as_ptr(), fd, self.name.as_ptr(), flags) } < 0 {
                return Err("BACKUP_FAILED".into());
            }
            self.clean = flags == libc::RENAME_SWAP;
            let result = self.dir.sync_all().map_err(|_| "BACKUP_FAILED".to_string())
                .and_then(|_| still_at(&self.root, &self.dir, "BACKUP_FAILED"))
                .and_then(|_| still_entry(&self.dir, &self.name, &self.file, "BACKUP_FAILED"))
                .and_then(|_| replace());
            if result.is_err() {
                // On a failed rollback keep both copies, including the previous one in the temporary slot.
                self.clean = still_entry(&self.dir, &self.name, &self.file, "BACKUP_FAILED").is_ok()
                    && unsafe { libc::renameatx_np(fd, self.name.as_ptr(), fd, self.temp.as_ptr(), flags) } == 0;
            }
            result
        }
    }

    impl Drop for StagedBackup {
        fn drop(&mut self) {
            if self.clean { unsafe { libc::unlinkat(self.dir.as_raw_fd(), self.temp.as_ptr(), 0); } }
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl DocumentBackups {
    pub(crate) fn trash(&self, _path: &Path, change: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        change()
    }

    pub(crate) fn save(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        use std::{fs, io::Write, os::unix::fs::OpenOptionsExt};
        let root = super::app_data::ensure_dir(&self.root(true)?)?;
        let name = root.join(backup_name(path));
        if fs::symlink_metadata(&name).is_ok_and(|meta| !meta.is_file()) { return Err("BACKUP_FAILED".into()); }
        let temp = name.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp).map_err(|_| "BACKUP_FAILED")?;
        let result = file.write_all(bytes).and_then(|_| file.sync_all()).and_then(|_| fs::rename(&temp, name));
        if result.is_err() { let _ = fs::remove_file(temp); }
        result.map_err(|_| "BACKUP_FAILED".into())
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn replacing_the_backup_directory_during_a_save_cannot_redirect_the_copy() {
        let dir = crate::fs::test_dir("backup-parent");
        let path = dir.join("note.md");
        let data = dir.join("data");
        let root = data.join("backups");
        let moved = data.join("moved");
        let outside = dir.join("outside");
        let backups = DocumentBackups::new(data);
        fs::create_dir(&outside).unwrap();
        fs::write(&path, b"first").unwrap();
        crate::fs::atomic_write::commit(&path, b"second", Some(&crate::fs::sha256_hex(b"first")), &backups).unwrap();
        let copy = backups.stage(&path, &mut fs::File::open(&path).unwrap(), &crate::fs::sha256_hex(b"second")).unwrap();
        fs::rename(&root, &moved).unwrap();
        symlink(&outside, &root).unwrap();
        assert_eq!(copy.publish(|| panic!("must not replace the document")), Err("BACKUP_FAILED".into()));
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&moved).unwrap().count(), 1);
        assert_eq!(fs::read(moved.join(backup_name(&path))).unwrap(), b"first");
        assert_eq!(fs::read(&path).unwrap(), b"second");
        fs::remove_dir_all(dir).unwrap();
    }
}
