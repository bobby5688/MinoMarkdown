use super::document_backups::DocumentBackups;
use std::{fs::{self, File}, io::Write, path::Path, sync::atomic::{AtomicU64, Ordering}};
#[cfg(any(test, not(target_os = "macos")))]
use std::path::PathBuf;

#[cfg(target_os = "macos")]
fn copy_metadata(source: &File, destination: &File) -> Result<(), String> {
    use std::{ffi::c_void, os::{fd::AsRawFd, raw::c_int}};
    unsafe extern "C" {
        fn fcopyfile(from: c_int, to: c_int, state: *mut c_void, flags: u32) -> c_int;
    }
    const COPYFILE_ACL: u32 = 1 << 0;
    const COPYFILE_XATTR: u32 = 1 << 2;
    let copied = unsafe { fcopyfile(source.as_raw_fd(), destination.as_raw_fd(), std::ptr::null_mut(), COPYFILE_ACL | COPYFILE_XATTR) };
    if copied == 0 { Ok(()) } else { Err("METADATA_COPY_FAILED".into()) }
}

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Write,
    Flush,
    Replace,
    #[cfg(all(test, target_os = "macos"))]
    SwapParent,
    #[cfg(test)]
    ExternalEdit,
}

fn revision(bytes: &[u8]) -> String {
    super::sha256_hex(bytes)
}

/// The most a file name part may take in a backup name: `.mino-backup-` + part + `-` + 16 hex digits + `.bak`
/// stays within the 255 bytes APFS allows for one name.
const BACKUP_STEM_MAX: usize = 255 - ".mino-backup-".len() - 1 - 16 - ".bak".len();
/// The same for a staging name: `.mino-` + part + `-<pid>-<counter>.tmp`, with room for the widest numbers.
const TEMP_STEM_MAX: usize = 255 - ".mino-".len() - 1 - 10 - 1 - 20 - ".tmp".len();

/// `name` itself when it fits in `max` bytes; otherwise its start, cut at a character, and `~` with 16 hex digits
/// of its hash, so two long names that begin alike still get different parts.
pub(super) fn short_stem(name: &[u8], max: usize) -> Vec<u8> {
    if name.len() <= max { return name.to_vec(); }
    let text = String::from_utf8_lossy(name);
    let mut cut = max.saturating_sub(17).min(text.len());
    while !text.is_char_boundary(cut) { cut -= 1; }
    [&text.as_bytes()[..cut], b"~", &super::sha256_hex(name).as_bytes()[..16]].concat()
}

/// App records keep their existing names so older versions can still be pruned in the data folder.
fn backup_prefix(file_name: &[u8]) -> Vec<u8> {
    [b".mino-backup-".as_slice(), &short_stem(file_name, BACKUP_STEM_MAX), b"-"].concat()
}

/// The backup of `file_name` holding the version whose revision starts with `revision_prefix` (16 hex digits).
fn backup_name(file_name: &[u8], revision_prefix: &[u8]) -> Vec<u8> {
    [backup_prefix(file_name).as_slice(), revision_prefix, b".bak"].concat()
}

/// Documents use the app's dedicated backup store. Only the app's own records keep a sibling link.
#[derive(Clone, Copy)]
enum Target<'a> { Document(&'a DocumentBackups), Record }

pub(crate) fn commit(path: &Path, bytes: &[u8], expected: Option<&str>, backups: &DocumentBackups) -> Result<String, String> {
    commit_with_fault(path, bytes, expected, Fault::None, Target::Document(backups))
}

/// Writes one of the app's own records (settings, recent files, the assistant's configuration) over whatever
/// is there now. `limit` is the most the existing file may hold.
/// A record that grew past `limit` (an older version, a hand edit) is still a regular file of the app's, and is
/// replaced: refusing it would leave the record unwritable for good. A link or a folder in its place is refused.
pub fn replace_record(path: &Path, bytes: &[u8], limit: u64) -> Result<(), String> {
    let expected = match super::bounded_file::read_canonical_parent(path, limit) {
        Ok(old) => Some(super::sha256_hex(&old)),
        Err(code) if code == "NOT_FOUND" => None,
        Err(code) if code == "FILE_TOO_LARGE" => Some(super::bounded_file::revision_canonical_parent(path)?),
        Err(code) => return Err(code),
    };
    commit_canonical_parent(path, bytes, expected.as_deref()).map(|_| ())
}

pub fn commit_canonical_parent(path: &Path, bytes: &[u8], expected: Option<&str>) -> Result<String, String> {
    commit_with_fault(path, bytes, expected, Fault::None, Target::Record)
}

fn commit_with_fault(path: &Path, bytes: &[u8], expected: Option<&str>, fault: Fault, target: Target) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    return macos::commit(path, bytes, expected, fault, target);
    #[cfg(not(target_os = "macos"))]
    portable::commit(path, bytes, expected, fault, target)
}

/// The same steps where a folder cannot be held open (Windows): every step names the file by its path, which a grant
/// has already resolved, and the file is compared again right before it is replaced.
#[cfg(not(target_os = "macos"))]
mod portable {
    use super::*;

    fn open_existing(path: &Path) -> Result<File, String> {
        let meta = fs::symlink_metadata(path).map_err(|error| crate::fs::missing_or_refused(&error))?;
        if !meta.is_file() { return Err("OUT_OF_SCOPE".into()); }
        File::open(path).map_err(|_| "OUT_OF_SCOPE".into())
    }

    fn read_existing(path: &Path) -> Result<(Option<(u64, u64)>, String), String> {
        let mut file = open_existing(path)?;
        let revision = crate::fs::sha256_of_reader(&mut file).map_err(|_| "IO_ERROR")?;
        Ok((crate::fs::identity(&file), revision))
    }

    struct Temporary(PathBuf);
    impl Drop for Temporary {
        fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
    }

    fn file_name(bytes: Vec<u8>) -> String { String::from_utf8_lossy(&bytes).into_owned() }

    /// As `prune_record_backups` below: only the version just replaced stays beside an app record.
    fn prune_record_backups(parent: &Path, name: &[u8], previous: &Path) {
        let prefix = file_name(backup_prefix(name));
        for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
            let entry_name = entry.file_name().to_string_lossy().into_owned();
            let Some(hash) = entry_name.strip_prefix(&prefix).and_then(|rest| rest.strip_suffix(".bak")) else { continue };
            if hash.len() != 16 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) || entry.path() == previous { continue; }
            if entry.file_type().is_ok_and(|kind| kind.is_file()) { let _ = fs::remove_file(entry.path()); }
        }
    }

    fn link_record_backup(path: &Path, backup: &Path, expected: &str) -> Result<(), String> {
        let Err(error) = fs::hard_link(path, backup) else { return Ok(()) };
        if error.kind() != std::io::ErrorKind::AlreadyExists { return Err("IO_ERROR".into()); }
        if read_existing(backup).map_err(|_| "IO_ERROR")?.1 == expected { Ok(()) } else { Err("CONFLICT".into()) }
    }

    pub(super) fn commit(path: &Path, bytes: &[u8], expected: Option<&str>, fault: Fault, target: Target) -> Result<String, String> {
        let parent = path.parent().ok_or("INVALID_PATH")?;
        let name = path.file_name().ok_or("INVALID_PATH")?.as_encoded_bytes();
        let mut recovery = None;
        let mut original = None;
        if let Some(expected) = expected {
            let mut source = open_existing(path)?;
            let meta = source.metadata().map_err(|_| "IO_ERROR")?;
            if meta.permissions().readonly() { return Err("PERMISSION_DENIED".into()); }
            match target {
                Target::Document(backups) => recovery = Some(backups.stage(path, &mut source, expected)?),
                Target::Record => if crate::fs::sha256_of_reader(&mut source).map_err(|_| "IO_ERROR")? != expected { return Err("CONFLICT".into()); },
            }
            original = crate::fs::identity(&source);
        }
        let temp_name = [b".mino-".as_slice(), &short_stem(name, TEMP_STEM_MAX), format!("-{}-{}.tmp", std::process::id(), NEXT_TEMP.fetch_add(1, Ordering::Relaxed)).as_bytes()].concat();
        let temp_path = parent.join(file_name(temp_name));
        let mut staging = fs::OpenOptions::new().create_new(true).write(true).open(&temp_path).map_err(|_| "IO_ERROR")?;
        let _cleanup = Temporary(temp_path.clone());
        if fault == Fault::Write { return Err("IO_ERROR".into()); }
        staging.write_all(bytes).map_err(|_| "IO_ERROR")?;
        if fault == Fault::Flush { return Err("IO_ERROR".into()); }
        staging.sync_all().map_err(|_| "IO_ERROR")?;
        drop(staging);
        #[cfg(test)]
        if fault == Fault::ExternalEdit { fs::write(path, b"external").unwrap(); }
        let mut previous = None;
        if let Some(expected) = expected {
            let mut replace = || {
                let (now, current) = read_existing(path).map_err(|_| "CONFLICT")?;
                if current != expected || now != original { return Err("CONFLICT".to_string()); }
                if fault == Fault::Replace { return Err("IO_ERROR".into()); }
                if matches!(target, Target::Record) {
                    let backup = parent.join(file_name(backup_name(name, &expected.as_bytes()[..16])));
                    link_record_backup(path, &backup, expected)?;
                    previous = Some(backup);
                }
                crate::fs::replace_file(&temp_path, path).map_err(|_| "IO_ERROR".into())
            };
            if let Some(copy) = recovery { copy.publish(replace)?; } else { replace()?; }
        } else {
            if fault == Fault::Replace { return Err("IO_ERROR".into()); }
            crate::fs::rename_new(&temp_path, path).map_err(|error| if error.kind() == std::io::ErrorKind::AlreadyExists { "TARGET_EXISTS" } else { "IO_ERROR" })?;
        }
        crate::fs::sync_directory(parent).map_err(|_| "COMMIT_UNCERTAIN")?;
        if let Some(previous) = &previous { prune_record_backups(parent, name, previous); }
        Ok(revision(bytes))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::{ffi::{CString, OsStr}, os::{fd::AsRawFd, unix::{ffi::OsStrExt, fs::MetadataExt}}};

    fn name(value: &OsStr) -> Result<CString, String> {
        CString::new(value.as_bytes()).map_err(|_| "INVALID_PATH".into())
    }

    fn open_at(directory: &File, entry: &CString) -> Result<File, String> {
        let file = crate::fs::open_file_at(directory, entry, libc::O_NONBLOCK).map_err(|error| crate::fs::missing_or_refused(&error))?;
        if !file.metadata().map_err(|_| "IO_ERROR")?.is_file() { return Err("OUT_OF_SCOPE".into()); }
        Ok(file)
    }

    /// Opens an entry and hashes it in pieces: only its revision is compared, so a large file is never held whole.
    fn read_at(directory: &File, entry: &CString) -> Result<(File, fs::Metadata, String), String> {
        let mut file = open_at(directory, entry)?;
        let metadata = file.metadata().map_err(|_| "IO_ERROR")?;
        let revision = crate::fs::sha256_of_reader(&mut file).map_err(|_| "IO_ERROR")?;
        Ok((file, metadata, revision))
    }

    struct TemporaryAt<'a> { directory: &'a File, entry: CString, active: bool }
    impl Drop for TemporaryAt<'_> {
        fn drop(&mut self) {
            if self.active { unsafe { libc::unlinkat(self.directory.as_raw_fd(), self.entry.as_ptr(), 0); } }
        }
    }

    /// Only app records use sibling backups. Keep the just-replaced version and remove exact
    /// matches for older ones through the open directory, never following a link (T101).
    fn prune_record_backups(directory: &File, file_name: &OsStr, previous: &CString) {
        let prefix = backup_prefix(file_name.as_bytes());
        for entry in crate::fs::directory_entries(directory).unwrap_or_default() {
            let Some(hash) = entry.as_bytes().strip_prefix(prefix.as_slice()).and_then(|rest| rest.strip_suffix(b".bak")) else { continue };
            if hash.len() != 16 || !hash.iter().all(u8::is_ascii_hexdigit) { continue; }
            let Ok(name) = name(&entry) else { continue };
            if &name == previous { continue; }
            let Ok(Some(stat)) = crate::fs::stat_at(directory, &name) else { continue };
            if stat.st_mode & libc::S_IFMT == libc::S_IFREG {
                unsafe { libc::unlinkat(directory.as_raw_fd(), name.as_ptr(), 0); }
            }
        }
    }

    fn link_record_backup(directory: &File, entry: &CString, file_name: &OsStr, expected: &str) -> Result<CString, String> {
        let backup = name(OsStr::from_bytes(&backup_name(file_name.as_bytes(), &expected.as_bytes()[..16])))?;
        let fd = directory.as_raw_fd();
        if unsafe { libc::linkat(fd, entry.as_ptr(), fd, backup.as_ptr(), 0) } < 0 {
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::AlreadyExists { return Err("IO_ERROR".into()); }
            let (_, _, existing) = read_at(directory, &backup).map_err(|_| "IO_ERROR")?;
            if existing != expected { return Err("CONFLICT".into()); }
        }
        Ok(backup)
    }

    pub(super) fn commit(path: &Path, bytes: &[u8], expected: Option<&str>, fault: Fault, target: Target) -> Result<String, String> {
        let parent = path.parent().ok_or("INVALID_PATH")?;
        let directory = crate::fs::open_canonical_directory(parent, "IO_ERROR")?;
        let file_name = path.file_name().ok_or("INVALID_PATH")?;
        let entry = name(file_name)?;
        let mut recovery = None;
        let original = if let Some(expected) = expected {
            let mut source = open_at(&directory, &entry)?;
            let metadata = source.metadata().map_err(|_| "IO_ERROR")?;
            if metadata.permissions().readonly() { return Err("PERMISSION_DENIED".into()); }
            match target {
                Target::Document(backups) => recovery = Some(backups.stage(path, &mut source, expected)?),
                Target::Record => {
                    if crate::fs::sha256_of_reader(&mut source).map_err(|_| "IO_ERROR")? != expected { return Err("CONFLICT".into()); }
                }
            }
            Some((source, metadata))
        } else {
            None
        };
        let temp_name = [b".mino-".as_slice(), &short_stem(file_name.as_bytes(), TEMP_STEM_MAX), format!("-{}-{}.tmp", std::process::id(), NEXT_TEMP.fetch_add(1, Ordering::Relaxed)).as_bytes()].concat();
        let temp = name(OsStr::from_bytes(&temp_name))?;
        let mut staging = crate::fs::create_file_at(&directory, &temp, libc::O_RDWR, 0o600).map_err(|_| "IO_ERROR")?;
        let mut cleanup = TemporaryAt { directory: &directory, entry: temp, active: true };
        if let Some((source, metadata)) = &original {
            staging.set_permissions(metadata.permissions()).map_err(|_| "PERMISSION_DENIED")?;
            copy_metadata(source, &staging)?;
        }
        if fault == Fault::Write { return Err("IO_ERROR".into()); }
        staging.write_all(bytes).map_err(|_| "IO_ERROR")?;
        if fault == Fault::Flush { return Err("IO_ERROR".into()); }
        staging.sync_all().map_err(|_| "IO_ERROR")?;
        drop(staging);
        #[cfg(test)]
        if fault == Fault::SwapParent {
            use std::os::unix::fs::symlink;
            let moved = parent.with_extension("moved");
            let outside = parent.with_extension("outside");
            fs::rename(parent, &moved).map_err(|_| "IO_ERROR")?;
            symlink(&outside, parent).map_err(|_| "IO_ERROR")?;
        }
        #[cfg(test)]
        if fault == Fault::ExternalEdit { fs::write(path, b"external").unwrap(); }
        let mut previous = None;
        if let Some(expected) = expected {
            let mut replace = || {
                // The backup can be on a slower volume. Check the document again immediately before the rename.
                let (_, current_meta, current) = read_at(&directory, &entry).map_err(|_| "CONFLICT")?;
                if current != expected { return Err("CONFLICT".into()); }
                if let Some((_, original_meta)) = &original {
                    if current_meta.dev() != original_meta.dev() || current_meta.ino() != original_meta.ino() { return Err("CONFLICT".into()); }
                }
                if fault == Fault::Replace { return Err("IO_ERROR".into()); }
                if matches!(target, Target::Record) {
                    previous = Some(link_record_backup(&directory, &entry, file_name, expected)?);
                }
                if unsafe { libc::renameat(directory.as_raw_fd(), cleanup.entry.as_ptr(), directory.as_raw_fd(), entry.as_ptr()) } < 0 {
                    return Err("IO_ERROR".into());
                }
                Ok(())
            };
            if let Some(copy) = recovery { copy.publish(replace)?; } else { replace()?; }
            cleanup.active = false;
        } else {
            if fault == Fault::Replace { return Err("IO_ERROR".into()); }
            let linked = unsafe { libc::linkat(directory.as_raw_fd(), cleanup.entry.as_ptr(), directory.as_raw_fd(), entry.as_ptr(), 0) };
            if linked < 0 {
                return Err(if std::io::Error::last_os_error().kind() == std::io::ErrorKind::AlreadyExists { "TARGET_EXISTS" } else { "IO_ERROR" }.into());
            }
            unsafe { libc::unlinkat(directory.as_raw_fd(), cleanup.entry.as_ptr(), 0); }
            cleanup.active = false;
        }
        directory.sync_all().map_err(|_| "COMMIT_UNCERTAIN")?;
        crate::fs::still_at(parent, &directory, "COMMIT_UNCERTAIN")?;
        // The write is complete and durable. Tidying up comes last and cannot fail the save.
        if let Some(previous) = &previous {
            prune_record_backups(&directory, file_name, previous);
        }
        Ok(revision(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (PathBuf, PathBuf, DocumentBackups) {
        let dir = crate::fs::test_dir("atomic-test");
        let docs = dir.join("project");
        fs::create_dir(&docs).unwrap();
        let backups = DocumentBackups::new(dir.join("mino-data"));
        (dir, docs.join("记录.md"), backups)
    }

    #[test]
    fn failures_before_commit_preserve_original_bytes() {
        for fault in [Fault::Write, Fault::Flush, Fault::Replace] {
            let (dir, path, backups) = sample();
            fs::write(&path, b"original").unwrap();
            assert!(commit_with_fault(&path, b"replacement", Some(&revision(b"original")), fault, Target::Document(&backups)).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "failed write must clean staging files");
            assert!(!backups.path_for(&path).exists());
            assert_eq!(fs::read_dir(dir.join("mino-data/backups")).unwrap().count(), 0);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn failed_replace_or_external_edit_restores_the_existing_recovery_copy() {
        for fault in [Fault::Write, Fault::Flush, Fault::Replace, Fault::ExternalEdit] {
            let (dir, path, backups) = sample();
            fs::write(&path, b"prior").unwrap();
            commit(&path, b"original", Some(&revision(b"prior")), &backups).unwrap();
            let result = commit_with_fault(&path, b"replacement", Some(&revision(b"original")), fault, Target::Document(&backups));
            let external = fault == Fault::ExternalEdit;
            assert_eq!(result, Err(if external { "CONFLICT" } else { "IO_ERROR" }.into()));
            assert_eq!(fs::read(&path).unwrap(), if external { b"external" } else { b"original" });
            assert_eq!(fs::read(backups.path_for(&path)).unwrap(), b"prior");
            assert_eq!(fs::read_dir(dir.join("mino-data/backups")).unwrap().count(), 1);
            assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn failed_first_save_leaves_no_target_or_staging_file() {
        for fault in [Fault::Write, Fault::Flush, Fault::Replace] {
            let (dir, path, backups) = sample();
            assert_eq!(commit_with_fault(&path, b"new", None, fault, Target::Document(&backups)), Err("IO_ERROR".into()));
            assert!(!path.exists());
            assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 0);
            assert!(!dir.join("mino-data").exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn missing_parent_and_read_only_target_do_not_modify_original() {
        let (dir, path, backups) = sample();
        assert_eq!(commit(&dir.join("missing/note.md"), b"new", None, &backups), Err("IO_ERROR".into()));
        fs::write(&path, b"original").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        assert_eq!(commit(&path, b"new", Some(&revision(b"original")), &backups), Err("PERMISSION_DENIED".into()));
        assert_eq!(fs::read(&path).unwrap(), b"original");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_targets_are_exclusive_and_changed_targets_conflict() {
        let (dir, path, backups) = sample();
        fs::write(&path, b"other file").unwrap();
        assert_eq!(commit(&path, b"new", None, &backups), Err("TARGET_EXISTS".into()));
        assert_eq!(commit(&path, b"new", Some(&revision(b"prior")), &backups), Err("CONFLICT".into()));
        assert_eq!(fs::read(&path).unwrap(), b"other file");
        assert!(!backups.path_for(&path).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn symlink_target_does_not_modify_outside_file() {
        let (dir, path, backups) = sample();
        let outside = dir.join("outside.md");
        fs::write(&outside, b"outside").unwrap();
        crate::fs::test_link(&outside, &path).unwrap();
        assert_eq!(commit(&path, b"new", Some(&revision(b"outside")), &backups), Err("OUT_OF_SCOPE".into()));
        assert_eq!(fs::read(&outside).unwrap(), b"outside");
        assert!(!backups.path_for(&path).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn parent_replaced_after_staging_keeps_commit_in_open_directory() {
        let (dir, path, backups) = sample();
        let outside = dir.join("outside");
        let moved = dir.join("project.moved");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("记录.md"), b"outside").unwrap();
        fs::write(&path, b"original").unwrap();
        assert_eq!(commit_with_fault(&path, b"new", Some(&revision(b"original")), Fault::SwapParent, Target::Document(&backups)), Err("COMMIT_UNCERTAIN".into()));
        assert_eq!(fs::read(outside.join("记录.md")).unwrap(), b"outside");
        assert_eq!(fs::read(moved.join("记录.md")).unwrap(), b"new");
        assert_eq!(fs::read(backups.path_for(&path)).unwrap(), b"original");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn successful_replace_keeps_a_private_byte_exact_recovery_copy() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let (dir, path, backups) = sample();
        let old = [b"\xff\xfeA\0\r\0\n\0".as_slice(), &vec![0x61; 300_000]].concat();
        fs::write(&path, &old).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        let original = crate::fs::path_identity(&path);
        assert_eq!(commit(&path, b"new", Some(&revision(&old)), &backups).unwrap(), revision(b"new"));
        assert_eq!(fs::read(&path).unwrap(), b"new");
        #[cfg(unix)]
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
        let copy = backups.path_for(&path);
        assert_eq!(copy.parent().unwrap(), dir.join("mino-data/backups"));
        assert!(copy.file_name().unwrap().to_str().unwrap().starts_with("记录.md-"));
        assert_eq!(fs::read(&copy).unwrap(), old);
        assert_ne!(crate::fs::path_identity(&copy), original, "no shared inode");
        // On Windows the copy is private through the user's app data folder it is in.
        #[cfg(unix)]
        assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
        #[cfg(unix)]
        assert_eq!(fs::metadata(copy.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn same_named_documents_keep_separate_last_versions_and_leave_legacy_files_alone() {
        let (dir, path, backups) = sample();
        let other = dir.join("other/记录.md");
        fs::create_dir(other.parent().unwrap()).unwrap();
        let legacy = path.with_file_name(format!(".mino-backup-记录.md-{}.bak", &revision(b"old")[..16]));
        fs::write(&legacy, b"old").unwrap();
        for document in [&path, &other] { commit(document, b"v0", None, &backups).unwrap(); }
        assert!(!dir.join("mino-data").exists(), "new files have nothing to back up");
        commit(&other, b"other", Some(&revision(b"v0")), &backups).unwrap();
        assert_ne!(backups.path_for(&path), backups.path_for(&other));
        let versions: [&[u8]; 7] = [b"v0", b"v1", b"v2", b"v3", b"v4", b"v5", b"v6"];
        for pair in versions.windows(2) {
            assert_eq!(commit(&path, pair[1], Some(&revision(pair[0])), &backups).unwrap(), revision(pair[1]));
            assert_eq!(fs::read(&path).unwrap(), pair[1]);
            assert_eq!(fs::read(backups.path_for(&path)).unwrap(), pair[0]);
            assert_eq!(fs::read(backups.path_for(&other)).unwrap(), b"v0");
            assert_eq!(fs::read_dir(dir.join("mino-data/backups")).unwrap().count(), 2);
        }
        assert_eq!(fs::read(&legacy).unwrap(), b"old");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 2, "only the original and legacy file");
        assert_eq!(fs::read_dir(other.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_or_wrong_file_type_in_the_backup_store_aborts_without_overwriting() {
        use std::os::unix::fs::symlink;
        let (dir, path, backups) = sample();
        let data = dir.join("mino-data");
        let root = data.join("backups");
        let outside = dir.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(&path, b"old").unwrap();
        let save = || {
            assert_eq!(commit(&path, b"new", Some(&revision(b"old")), &backups), Err("BACKUP_FAILED".into()));
            assert_eq!(fs::read(&path).unwrap(), b"old");
            assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        };
        symlink(&outside, &data).unwrap();
        save();
        fs::remove_file(&data).unwrap();
        fs::create_dir(&data).unwrap();
        symlink(&outside, &root).unwrap();
        save();
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        fs::remove_file(&root).unwrap();
        fs::create_dir(&root).unwrap();
        let name = backups.path_for(&path);
        let decoy = outside.join("original");
        fs::write(&decoy, b"keep").unwrap();
        symlink(&decoy, &name).unwrap();
        save();
        assert_eq!(fs::read(&decoy).unwrap(), b"keep");
        assert!(name.is_symlink());
        fs::remove_file(&name).unwrap();
        fs::create_dir(&name).unwrap();
        save();
        assert!(name.is_dir());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    fn backups(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).filter(|name| name.starts_with(".mino-backup-")).collect();
        names.sort();
        names
    }

    /// Saves `versions` one after another, checking after each that the version it replaced can still be recovered.
    #[cfg(target_os = "macos")]
    fn save_record_in_turn(dir: &Path, path: &Path, versions: &[&[u8]]) {
        fs::write(path, versions[0]).unwrap();
        for pair in versions.windows(2) {
            let expected = revision(pair[0]);
            assert_eq!(commit_canonical_parent(path, pair[1], Some(&expected)).unwrap(), revision(pair[1]));
            assert_eq!(fs::read(path).unwrap(), pair[1]);
            assert_eq!(fs::read(dir.join(format!(".mino-backup-记录.md-{}.bak", &expected[..16]))).unwrap(), pair[0]);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_record_the_app_keeps_for_itself_keeps_one_earlier_version() {
        let dir = crate::fs::test_dir("record-backup");
        // Records are written through their canonical folder, as the app data folder is.
        let dir = fs::canonicalize(dir).unwrap();
        let path = dir.join("记录.md");
        // Backups left by earlier versions of the app, which never removed any, go at the first write.
        for stale in 0..40u8 { fs::write(dir.join(format!(".mino-backup-记录.md-{:016x}.bak", u64::from(stale) + 1)), [stale]).unwrap(); }
        save_record_in_turn(&dir, &path, &[b"one", b"two", b"three", b"two", b"three"]);
        assert_eq!(backups(&dir), vec![format!(".mino-backup-记录.md-{}.bak", &revision(b"two")[..16])]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pruning_touches_only_this_files_own_backups_and_never_fails_the_save() {
        let dir = crate::fs::test_dir("record-prune");
        let path = dir.join("记录.md");
        let outside = dir.join("outside.txt");
        fs::write(&outside, b"not a backup").unwrap();
        // Another file's backup whose name begins the same way; names that are not `<16 hex digits>.bak`;
        // and a folder and a link that are named exactly like a backup but are not files.
        let decoys = [".mino-backup-记录.md-extra-0123456789abcdef.bak", ".mino-backup-记录.md-0123.bak", ".mino-backup-记录.md-0123456789abcdeg.bak", ".mino-backup-记录.md-0123456789abcdef.bak.txt", ".mino-backup-记录.mdx-0123456789abcdef.bak"];
        for decoy in decoys { fs::write(dir.join(decoy), b"keep").unwrap(); }
        let folder = dir.join(".mino-backup-记录.md-aaaaaaaaaaaaaaaa.bak");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("inside"), b"keep").unwrap();
        let link = dir.join(".mino-backup-记录.md-bbbbbbbbbbbbbbbb.bak");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        save_record_in_turn(&dir, &path, &[b"v0", b"v1", b"v2", b"v3", b"v4", b"v5", b"v6"]);
        for decoy in decoys { assert_eq!(fs::read(dir.join(decoy)).unwrap(), b"keep", "{decoy}"); }
        assert_eq!(fs::read(folder.join("inside")).unwrap(), b"keep");
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&outside).unwrap(), b"not a backup");
        // Its own backups were still pruned to the latest.
        assert!(backups(&dir).contains(&format!(".mino-backup-记录.md-{}.bak", &revision(b"v5")[..16])));
        assert_eq!(backups(&dir).len(), 1 + decoys.len() + 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_with_a_name_near_the_limit_saves_and_keeps_one_backup() {
        let (dir, short, backups) = sample();
        let long = format!("{}.md", "长".repeat(81));
        assert!(long.len() > BACKUP_STEM_MAX && long.len() <= 255);
        let path = short.with_file_name(&long);
        fs::write(&path, b"v0").unwrap();
        for pair in [[&b"v0"[..], b"v1"], [b"v1", b"v2"], [b"v2", b"v3"]] {
            assert_eq!(commit(&path, pair[1], Some(&revision(pair[0])), &backups).unwrap(), revision(pair[1]));
        }
        assert_eq!(fs::read(&path).unwrap(), b"v3");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let backup = backups.path_for(&path);
        let name = backup.file_name().unwrap().to_str().unwrap();
        assert!(name.len() <= 255 && name.ends_with(".bak"));
        assert_eq!(fs::read(&backup).unwrap(), b"v2");
        assert_eq!(fs::read_dir(backup.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_record_larger_than_its_limit_is_still_replaced_but_a_link_is_not() {
        let dir = crate::fs::test_dir("record-backup");
        let dir = fs::canonicalize(dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, vec![b'x'; 300]).unwrap();
        replace_record(&path, b"{}", 64).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{}");
        replace_record(&dir.join("new.json"), b"{}", 64).unwrap();
        let outside = dir.join("outside.json");
        fs::write(&outside, vec![b'x'; 300]).unwrap();
        let link = dir.join("linked.json");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(replace_record(&link, b"{}", 64).is_err());
        assert_eq!(fs::read(&outside).unwrap().len(), 300);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn backups_follow_a_renamed_or_moved_file_and_go_with_a_trashed_one() {
        let (dir, path, backups) = sample();
        let project = path.parent().unwrap();
        let moved = dir.join("other");
        let renamed = moved.join("新.md");
        fs::write(&path, b"v0").unwrap();
        commit(&path, b"v1", Some(&revision(b"v0")), &backups).unwrap();
        let other = dir.join("记录.md");
        fs::write(&other, b"no").unwrap();
        commit(&other, b"change", Some(&revision(b"no")), &backups).unwrap();
        std::os::unix::fs::symlink(&other, project.join("link.md")).unwrap();
        fs::rename(project, &moved).unwrap();
        backups.relocate(project, &moved);
        let intermediate = moved.join("记录.md");
        assert!(!backups.path_for(&path).exists());
        assert_eq!(fs::read(backups.path_for(&intermediate)).unwrap(), b"v0");
        fs::rename(&intermediate, &renamed).unwrap();
        backups.relocate(&intermediate, &renamed);
        assert!(!backups.path_for(&intermediate).exists());
        let copy = backups.path_for(&renamed);
        assert_eq!(fs::read(&copy).unwrap(), b"v0");
        assert!(backups.trash(&renamed, || Err("TRASH_FAILED".into())).is_err());
        assert!(copy.exists(), "a failed move to Trash keeps the recovery copy");
        backups.trash(&moved, || fs::rename(&moved, dir.join("trash")).map_err(|_| "TRASH_FAILED".into())).unwrap();
        assert!(!copy.exists());
        assert_eq!(fs::read(backups.path_for(&other)).unwrap(), b"no");
        fs::remove_dir_all(dir).unwrap();
    }

    /// T91 timing, compared before and after a change: `cargo test --release --lib -- --ignored --nocapture timing_sha256`.
    #[test]
    #[ignore]
    fn timing_sha256_64_mib() {
        let bytes: Vec<u8> = (0..64 * 1024 * 1024u32).map(|index| (index.wrapping_mul(2654435761) >> 24) as u8).collect();
        let mut runs: Vec<u128> = (0..5).map(|_| { let started = std::time::Instant::now(); std::hint::black_box(revision(&bytes)); started.elapsed().as_millis() }).collect();
        runs.sort();
        println!("timing_sha256_64_mib median_ms={} digest={}", runs[2], &revision(&bytes)[..16]);
    }
}
