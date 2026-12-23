//! The Windows calls behind what macOS does through AppKit, LaunchServices and the Keychain. Everything unsafe the
//! Windows build needs is here; the callers keep their own checks and error codes.
use std::{ffi::OsStr, io, os::windows::{ffi::OsStrExt, io::AsRawHandle}, path::{Path, PathBuf}, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::{ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION, ERROR_NOT_FOUND, ERROR_NOT_SUPPORTED, FILETIME, GlobalFree, LPARAM},
    Graphics::Gdi::{EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, LOGFONTW, TEXTMETRICW},
    Security::{Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC}, Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG}},
    Storage::FileSystem::{GetFileInformationByHandle, MoveFileExW, ReplaceFileW, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, REPLACEFILE_IGNORE_ACL_ERRORS, REPLACEFILE_IGNORE_MERGE_ERRORS},
    System::{Console::{AttachConsole, ATTACH_PARENT_PROCESS}, DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData}, Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE}, Ole::CF_UNICODETEXT},
    UI::{Shell::{AssocQueryStringW, SHFileOperationW, ShellExecuteW, ASSOCF_NONE, ASSOCSTR, ASSOCSTR_EXECUTABLE, ASSOCSTR_FRIENDLYAPPNAME, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW}, WindowsAndMessaging::SW_SHOWNORMAL},
};

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> { text.as_ref().encode_wide().chain(Some(0)).collect() }

fn checked(done: i32) -> io::Result<()> { if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) } }

/// A path as people and the shell write it. `fs::canonicalize` answers `\\?\C:\…`, which the app keeps for its own
/// file access (it has no length limit); Explorer, the Recycle Bin and other programs do not take that form.
pub fn plain_path(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else { return path.to_path_buf() };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") { return PathBuf::from(format!(r"\\{share}")); }
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

/// The volume and the file index: what `dev` and `ino` are on macOS. `None` where the file system has no index.
pub fn file_identity(file: &std::fs::File) -> Option<(u64, u64)> {
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    checked(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) }).ok()?;
    let index = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    (index != 0).then_some((u64::from(info.dwVolumeSerialNumber), index))
}

/// The same for a path, a folder too. Nothing is read, so no permission on the content is needed.
pub fn path_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path).ok().and_then(|file| file_identity(&file))
}

/// Renames a file or folder on its volume and never replaces what is there (`AlreadyExists`); another volume is
/// `CrossesDevices`. Changing only the case of a name works.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    checked(unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), MOVEFILE_WRITE_THROUGH) })
}

/// Puts `from` in the place of the file `to` in one step. The document keeps its permissions, attributes, creation
/// time and alternate streams, which a plain rename would drop.
pub fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    let (source, target) = (wide(from), wide(to));
    let replaced = checked(unsafe { ReplaceFileW(target.as_ptr(), source.as_ptr(), null(), REPLACEFILE_IGNORE_MERGE_ERRORS | REPLACEFILE_IGNORE_ACL_ERRORS, null(), null()) });
    let Err(error) = replaced else { return Ok(()) };
    // Some network drives have no such call. And should it fail halfway, with the old file already gone, the new
    // one must still get its name rather than be cleaned up as a temporary file.
    let unsupported = matches!(error.raw_os_error().map(|code| code as u32), Some(ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION | ERROR_CALL_NOT_IMPLEMENTED));
    let gone = std::fs::symlink_metadata(to).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    if !unsupported && !gone { return Err(error); }
    checked(unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) })
}

/// Moves a file or folder to the Recycle Bin. Where there is none (a network drive) Windows asks before it deletes
/// for good, and a refusal is an error here.
pub fn trash(path: &Path) -> bool {
    // The list of names ends with an empty one.
    let mut from = wide(plain_path(path));
    from.push(0);
    let mut operation: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    operation.wFunc = FO_DELETE;
    operation.pFrom = from.as_ptr();
    operation.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING) as u16;
    let failed = unsafe { SHFileOperationW(&mut operation) };
    failed == 0 && operation.fAnyOperationsAborted == 0 && std::fs::symlink_metadata(path).is_err()
}

/// Opens an address with the program Windows has for it. The caller has checked its scheme.
pub fn open_url(url: &str) -> bool {
    // The result is an error code up to 32 and a meaningless handle above.
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL) as usize > 32 }
}

/// Shows a file or folder selected in Explorer. A name cannot hold a quotation mark, so quoting the path is enough.
pub fn reveal(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    let mut argument = std::ffi::OsString::from("/select,\"");
    argument.push(plain_path(path));
    argument.push("\"");
    std::process::Command::new("explorer.exe").raw_arg(argument).spawn().map(|_| ())
}

/// Whether Shift and Alt are down, when Ctrl is and the keys may be a shortcut. The right Alt key is AltGr on many
/// keyboards, which Windows reports as Ctrl+Alt and which types a character.
pub fn menu_modifiers() -> Option<(bool, bool)> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RMENU, VK_RWIN, VK_SHIFT};
    let down = |key: u16| unsafe { GetKeyState(key as i32) } < 0;
    (down(VK_CONTROL) && !down(VK_RMENU) && !down(VK_LWIN) && !down(VK_RWIN)).then(|| (down(VK_SHIFT), down(VK_MENU)))
}

pub fn random(bytes: &mut [u8]) -> bool {
    unsafe { BCryptGenRandom(null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) == 0 }
}

/// Lets a command started from a terminal print there: a release build is a window program and has no console.
pub fn attach_console() { unsafe { AttachConsole(ATTACH_PARENT_PROCESS); } }

/// The program that opens files with this extension, as Windows describes it.
fn association(extension: &str, what: ASSOCSTR) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let found = unsafe { AssocQueryStringW(ASSOCF_NONE, what, wide(format!(".{extension}")).as_ptr(), wide("open").as_ptr(), buffer.as_mut_ptr(), &mut length) };
    (found == 0 && length > 1).then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
}
pub fn associated_program(extension: &str) -> Option<PathBuf> { association(extension, ASSOCSTR_EXECUTABLE).map(PathBuf::from) }
pub fn associated_name(extension: &str) -> Option<String> { association(extension, ASSOCSTR_FRIENDLYAPPNAME) }

/// The font families installed for this user, by the names Windows shows; the caller sorts and filters them.
pub fn font_families() -> Vec<String> {
    unsafe extern "system" fn found(font: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, names: LPARAM) -> i32 {
        let name = unsafe { &(*font).lfFaceName };
        let end = name.iter().position(|unit| *unit == 0).unwrap_or(name.len());
        let name = String::from_utf16_lossy(&name[..end]);
        // `@` marks the vertical variant of an East Asian font.
        if !name.starts_with('@') { unsafe { (*(names as *mut Vec<String>)).push(name); } }
        1
    }
    let mut names: Vec<String> = Vec::new();
    unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() { return names; }
        let mut any: LOGFONTW = std::mem::zeroed();
        any.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(screen, &any, Some(found), &mut names as *mut Vec<String> as LPARAM, 0);
        ReleaseDC(null_mut(), screen);
    }
    names
}

pub mod clipboard {
    use super::*;

    struct Open;
    impl Open {
        /// Another program may hold the clipboard for a moment.
        fn new() -> Option<Self> {
            for attempt in 0..10 {
                if attempt > 0 { std::thread::sleep(std::time::Duration::from_millis(20)); }
                if unsafe { OpenClipboard(null_mut()) } != 0 { return Some(Self); }
            }
            None
        }
    }
    impl Drop for Open { fn drop(&mut self) { unsafe { CloseClipboard(); } } }

    pub fn read(max_bytes: usize) -> Option<String> {
        let _open = Open::new()?;
        unsafe {
            let held = GetClipboardData(CF_UNICODETEXT as u32);
            if held.is_null() { return None; }
            let units = GlobalSize(held) / 2;
            let text = GlobalLock(held).cast::<u16>();
            if text.is_null() { return None; }
            let all = std::slice::from_raw_parts(text, units);
            let end = all.iter().position(|unit| *unit == 0).unwrap_or(units);
            let result = (end <= max_bytes).then(|| String::from_utf16_lossy(&all[..end]));
            GlobalUnlock(held);
            result.filter(|text| text.len() <= max_bytes)
        }
    }

    pub fn write(text: &str) -> bool {
        let text = wide(text);
        let Some(_open) = Open::new() else { return false };
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
            if memory.is_null() { return false; }
            let target = GlobalLock(memory).cast::<u16>();
            if target.is_null() { GlobalFree(memory); return false; }
            std::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
            GlobalUnlock(memory);
            // The clipboard owns the memory once it has taken it.
            if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT as u32, memory).is_null() { GlobalFree(memory); return false; }
        }
        true
    }
}

/// Generic credentials in Windows Credential Manager, encrypted for this user and kept on this computer.
pub mod credentials {
    use super::*;

    fn missing(error: &io::Error) -> bool { error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) }

    pub fn set(target: &str, account: &str, secret: &[u8]) -> io::Result<()> {
        let (mut target, mut account) = (wide(target), wide(account));
        let credential = CREDENTIALW {
            Flags: 0, Type: CRED_TYPE_GENERIC, TargetName: target.as_mut_ptr(), Comment: null_mut(), LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: secret.len() as u32, CredentialBlob: secret.as_ptr().cast_mut(), Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0, Attributes: null_mut(), TargetAlias: null_mut(), UserName: account.as_mut_ptr(),
        };
        checked(unsafe { CredWriteW(&credential, 0) })
    }

    pub fn get(target: &str) -> io::Result<Option<Vec<u8>>> {
        let mut found: *mut CREDENTIALW = null_mut();
        if let Err(error) = checked(unsafe { CredReadW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) }) {
            return if missing(&error) { Ok(None) } else { Err(error) };
        }
        unsafe {
            let (blob, size) = ((*found).CredentialBlob, (*found).CredentialBlobSize as usize);
            let secret = if blob.is_null() { Vec::new() } else { std::slice::from_raw_parts(blob, size).to_vec() };
            CredFree(found.cast());
            Ok(Some(secret))
        }
    }

    pub fn delete(target: &str) -> io::Result<()> {
        match checked(unsafe { CredDeleteW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0) }) {
            Err(error) if !missing(&error) => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_shown_the_way_windows_writes_them() {
        for (canonical, plain) in [(r"\\?\C:\笔记\a.md", r"C:\笔记\a.md"), (r"\\?\UNC\server\share\a.md", r"\\server\share\a.md"), (r"D:\a.md", r"D:\a.md"), (r"\\?\Volume{1}\a.md", r"\\?\Volume{1}\a.md")] {
            assert_eq!(plain_path(Path::new(canonical)), Path::new(plain));
        }
    }

    #[test]
    fn a_rename_never_replaces_and_a_replacement_keeps_the_streams_of_the_file() {
        let dir = crate::fs::test_dir("win32-rename");
        let (a, b) = (dir.join("a.md"), dir.join("b.md"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert_eq!(rename_new(&a, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        let stream = |path: &Path| PathBuf::from(format!("{}:note", plain_path(path).display()));
        std::fs::write(stream(&b), "kept").unwrap();
        replace_file(&a, &b).unwrap();
        assert_eq!((std::fs::read_to_string(&b).unwrap().as_str(), a.exists()), ("a", false));
        assert_eq!(std::fs::read_to_string(stream(&b)).unwrap(), "kept");
        rename_new(&b, &dir.join("B.md")).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().file_name(), "B.md");
        assert_eq!(path_identity(&dir.join("b.md")), path_identity(&dir.join("B.md")));
        assert!(path_identity(&dir).is_some() && path_identity(&dir) != path_identity(&dir.join("b.md")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Leaves two small items in the Recycle Bin, so it runs only when asked for.
    #[test]
    #[ignore]
    fn the_recycle_bin_takes_files_and_folders() {
        let dir = crate::fs::test_dir("win32-trash");
        std::fs::write(dir.join("回收 a.md"), "a").unwrap();
        std::fs::create_dir(dir.join("folder")).unwrap();
        std::fs::write(dir.join("folder/b.md"), "b").unwrap();
        assert!(trash(&dir.join("回收 a.md")) && trash(&dir.join("folder")));
        assert!(!trash(&dir.join("missing.md")));
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn a_credential_is_written_read_and_removed() {
        let target = format!("mino-test/{}", std::process::id());
        assert!(get_text(&target).is_none());
        credentials::set(&target, "test", "密钥".as_bytes()).unwrap();
        credentials::set(&target, "test", "密钥 2".as_bytes()).unwrap();
        assert_eq!(get_text(&target).as_deref(), Some("密钥 2"));
        credentials::delete(&target).unwrap();
        credentials::delete(&target).unwrap();
        assert!(get_text(&target).is_none());
    }
    fn get_text(target: &str) -> Option<String> { credentials::get(target).unwrap().map(|bytes| String::from_utf8(bytes).unwrap()) }

    #[test]
    fn this_computer_lists_its_fonts_and_gives_random_bytes() {
        let names = font_families();
        assert!(names.iter().any(|name| name == "Arial") && names.iter().all(|name| !name.starts_with('@')));
        let (mut a, mut b) = ([0u8; 16], [0u8; 16]);
        assert!(random(&mut a) && random(&mut b) && a != b);
    }
}
