use serde::Serialize;
use sha2::{Digest, Sha256};
use image::{ImageFormat, ImageReader};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU64, Ordering}, Mutex},
};
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
use crate::fs::{atomic_write, document_backups::DocumentBackups};
use crate::fs::asset_directory::{AssetDirectory, PutResult};
use crate::markdown_images;
use crate::staging::{HeldAsset, StagedAsset, StagingStore};
use crate::file_kinds::{self, DocumentKind};
use crate::text_encoding::{self, TextEncoding};

const MAX_DOCUMENT: u64 = file_kinds::MAX_TEXT_BYTES;
/// The most one `read_document_range` call returns.
const MAX_RANGE: u64 = 8 * 1024 * 1024;
const MAX_IMAGE: usize = file_kinds::MAX_IMAGE_BYTES as usize;
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static SAVE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp { modified: Option<std::time::SystemTime>, len: u64, inode: u64 }

impl FileStamp {
    fn of(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(meta);
        // Windows keeps no file number in the metadata; the time of creation tells a replaced file from a changed one.
        #[cfg(windows)]
        let inode = std::os::windows::fs::MetadataExt::creation_time(meta);
        Self { modified: meta.modified().ok(), len: meta.len(), inode }
    }
}

#[derive(Clone)]
struct Grant {
    path: PathBuf,
    revision: String,
    /// Unguessable capability for `mino-asset:` URLs; document text can't derive it from a token.
    asset_key: String,
    /// Stat taken before the bytes behind `revision` were read; an unchanged stamp skips re-hashing.
    stamp: Option<FileStamp>,
    /// The last content found on disk that differs from `revision`, with its stat. While a tab holds unsaved
    /// edits it keeps asking, and the changed file is not read and hashed again until it changes once more (T100).
    observed: Option<(FileStamp, String)>,
    kind: DocumentKind,
    /// How the text was stored, so a save writes it back the same way (T82).
    encoding: TextEncoding,
    /// The window whose tab shows this file. A file is open in one place only, across all windows; tokens a
    /// window holds for other reasons (a candidate being opened, a name left by Save As) have none.
    holder: Option<String>,
}

fn random_key() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    #[cfg(windows)]
    if !crate::win32::random(&mut bytes) { return Err("IO_ERROR".into()); }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes)).map_err(|_| "IO_ERROR")?;
    }
    Ok(crate::fs::hex(&bytes))
}

fn stamp_of(path: &Path) -> Option<FileStamp> { fs::symlink_metadata(path).ok().map(|meta| FileStamp::of(&meta)) }

#[cfg_attr(test, derive(Default))]
pub struct DocumentStore {
    grants: Mutex<HashMap<String, Grant>>,
    pub(crate) backups: DocumentBackups,
}

impl DocumentStore {
    pub(crate) fn new(app_data: PathBuf) -> Self {
        Self { grants: Mutex::default(), backups: DocumentBackups::new(app_data) }
    }

    fn grant(&self, token: &str) -> Result<Grant, String> {
        self.grants.lock().map_err(|_| "IO_ERROR")?.get(token).cloned().ok_or("OUT_OF_SCOPE".into())
    }

    /// The files shown in a window now (a grant with a holder), each once, sorted by path.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn open_paths(&self) -> Vec<PathBuf> {
        let Ok(grants) = self.grants.lock() else { return Vec::new() };
        let mut paths: Vec<PathBuf> = grants.values().filter(|grant| grant.holder.is_some()).map(|grant| grant.path.clone()).collect();
        paths.sort();
        paths.dedup();
        paths
    }

    pub(crate) fn release(&self, token: &str) -> Result<(), String> {
        self.grants.lock().map_err(|_| "IO_ERROR")?.remove(token);
        Ok(())
    }
}

/// Whether two granted paths are one file: the same path, or the same inode reached by another spelling
/// (APFS ignores case, so `Notes.md` and `notes.md` can be one file).
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || crate::fs::path_identity(a).is_some_and(|a| crate::fs::path_identity(b) == Some(a))
}

/// Where a file that was just opened (`token`) is already shown, if anywhere.
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "where", rename_all = "camelCase")]
pub enum Claim {
    /// Nowhere else: this window's tab now holds it.
    Claimed,
    /// In a tab of this window, under `token`.
    Here { token: String },
    /// In another window, which has been brought to the front.
    Elsewhere,
}

/// Decides who shows the file behind `token`. A file is open in one tab of one window only: opening it again shows
/// that tab, in whichever window it is, instead of a second copy whose edits would race the first.
fn claim(store: &DocumentStore, token: &str, label: &str, alive: impl Fn(&str) -> bool) -> Result<(Claim, Option<(String, String)>), String> {
    let mut grants = store.grants.lock().map_err(|_| "IO_ERROR")?;
    let target = grants.get(token).ok_or("OUT_OF_SCOPE")?.path.clone();
    let shown = grants.iter()
        .filter(|(other, grant)| other.as_str() != token && grant.holder.as_deref().is_some_and(|holder| holder == label || alive(holder)))
        .find(|(_, grant)| same_file(&grant.path, &target))
        .map(|(other, grant)| (other.clone(), grant.holder.clone().unwrap_or_default()));
    match shown {
        Some((other, holder)) if holder == label => Ok((Claim::Here { token: other }, None)),
        Some((other, holder)) => Ok((Claim::Elsewhere, Some((holder, other)))),
        None => {
            grants.get_mut(token).ok_or("OUT_OF_SCOPE")?.holder = Some(label.to_owned());
            Ok((Claim::Claimed, None))
        }
    }
}

#[tauri::command(async)]
pub fn claim_document(app: AppHandle, window: WebviewWindow, store: State<'_, DocumentStore>, token: String) -> Result<Claim, String> {
    use tauri::{Emitter, Manager};
    crate::require_workspace_window(&window)?;
    let (claim, reveal) = claim(&store, &token, window.label(), |label| app.get_webview_window(label).is_some())?;
    if let Some((label, shown)) = reveal {
        if let Some(other) = app.get_webview_window(&label) {
            let _ = other.unminimize();
            let _ = other.show();
            let _ = other.set_focus();
        }
        let _ = app.emit_to(label.as_str(), "reveal-document", shown);
    }
    Ok(claim)
}

/// Gives the tab of `token` to window `label`, for a tab moved to a new window.
pub(crate) fn hand_over(store: &DocumentStore, token: &str, label: &str) -> Result<(), String> {
    if let Some(grant) = store.grants.lock().map_err(|_| "IO_ERROR")?.get_mut(token) { grant.holder = Some(label.to_owned()); }
    Ok(())
}

/// Ends every grant a window's tabs held, when the window is gone.
pub(crate) fn release_window(store: &DocumentStore, label: &str) {
    if let Ok(mut grants) = store.grants.lock() { grants.retain(|_, grant| grant.holder.as_deref() != Some(label)); }
}

/// Refuses to write over a file a tab shows, in this window or another: the tab would then hold a file changed under
/// it, and the file would be open in two places.
fn not_shown(store: &DocumentStore, path: &Path) -> Result<(), String> {
    let grants = store.grants.lock().map_err(|_| "IO_ERROR")?;
    if grants.values().any(|grant| grant.holder.is_some() && same_file(&grant.path, path)) { return Err("FILE_OPEN_ELSEWHERE".into()); }
    Ok(())
}

/// Refuses to touch `path` while a file at or inside it is open in another window: removing it would end that
/// window's grant and leave its unsaved edits with nowhere to go.
pub(crate) fn not_open_elsewhere(store: &DocumentStore, path: &Path, label: &str) -> Result<(), String> {
    let grants = store.grants.lock().map_err(|_| "IO_ERROR")?;
    if grants.values().any(|grant| grant.path.starts_with(path) && grant.holder.as_deref().is_some_and(|holder| holder != label)) { return Err("OPEN_ELSEWHERE".into()); }
    Ok(())
}

pub(crate) fn draft_target(store: &DocumentStore, token: &str) -> Result<String, String> {
    Ok(store.grant(token)?.path.to_string_lossy().into_owned())
}

/// The file behind a token and what it was opened as, for records kept per file.
pub(crate) fn document_identity(store: &DocumentStore, token: &str) -> Result<(PathBuf, DocumentKind), String> {
    let grant = store.grant(token)?;
    Ok((grant.path, grant.kind))
}

pub(crate) fn reading_document(store: &DocumentStore, token: &str, label: &str) -> Result<(PathBuf, String), String> {
    let grant = store.grant(token)?;
    if grant.kind != DocumentKind::Markdown || grant.holder.as_deref() != Some(label) {
        return Err("OUT_OF_SCOPE".into());
    }
    Ok((grant.path, grant.revision))
}

/// Where `path` is after `old` was renamed to `new`: itself, or a file inside a renamed folder. `None` when it is elsewhere.
pub(crate) fn moved_path(path: &Path, old: &Path, new: &Path) -> Option<PathBuf> {
    path.strip_prefix(old).ok().map(|rest| if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) })
}

/// Held for reading while an open document is saved and for writing while files are renamed, moved or removed, so
/// a save never writes to a path that is changing under it.
pub(crate) static PATHS: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// Renames or moves `old` with `change`, which returns where it went, and points the grant of the file, or of every
/// file inside a folder, to the new place (T105, T109). The grants stay locked from before the change on disk until
/// they are updated, so a disk check or a read of an open document never sees the file missing in between.
pub(crate) fn relocating(store: &DocumentStore, old: &Path, change: impl FnOnce() -> Result<PathBuf, String>) -> Result<PathBuf, String> {
    let _paths = PATHS.write().map_err(|_| "IO_ERROR")?;
    let mut grants = store.grants.lock().map_err(|_| "IO_ERROR")?;
    let new = change()?;
    for grant in grants.values_mut() { if let Some(moved) = moved_path(&grant.path, old, &new) { grant.path = moved; } }
    drop(grants);
    store.backups.relocate(old, &new);
    Ok(new)
}

/// The file a document token was granted, checked to still be that regular file and not a link (T105).
pub(crate) fn granted_file(store: &DocumentStore, token: &str) -> Result<PathBuf, String> {
    let path = store.grant(token)?.path;
    if validate_selected_file(&path)? != path { return Err("OUT_OF_SCOPE".into()); }
    Ok(path)
}

/// Removes `path` with `change` (to the Trash) and ends the grants at or inside it, while no save runs (T109).
pub(crate) fn removing(store: &DocumentStore, path: &Path, label: &str, change: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let _paths = PATHS.write().map_err(|_| "IO_ERROR")?;
    not_open_elsewhere(store, path, label)?;
    store.backups.trash(path, change)?;
    forget_grants(store, path)
}

/// Removes `path` with `change` for a phone (T148), open in a window or not, while no save runs. The grants stay:
/// each window closes its tab when told (`remote-trashed`), which ends the tab's grant, or keeps it when it holds
/// unsaved edits, which the Trash would not have.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn removing_for_phone(store: &DocumentStore, path: &Path, change: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let _paths = PATHS.write().map_err(|_| "IO_ERROR")?;
    store.backups.trash(path, change)
}

/// Ends the grants of `path` and, when it is a folder, of every file inside it.
pub(crate) fn forget_grants(store: &DocumentStore, path: &Path) -> Result<(), String> {
    store.grants.lock().map_err(|_| "IO_ERROR")?.retain(|_, grant| !grant.path.starts_with(path));
    Ok(())
}

/// The document tokens granted for `path` or for a file inside it: the tabs a folder's removal affects.
pub(crate) fn grants_within(store: &DocumentStore, path: &Path) -> Result<Vec<String>, String> {
    Ok(store.grants.lock().map_err(|_| "IO_ERROR")?.iter().filter(|(_, grant)| grant.path.starts_with(path)).map(|(token, _)| token.clone()).collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenDocument {
    pub(crate) token: String,
    pub(crate) name: String,
    pub(crate) markdown: String,
    pub(crate) revision: String,
    asset_key: String,
    /// `markdown`, `text`, `code` or `pdf`. A PDF has no text here; its bytes are read in ranges.
    pub(crate) kind: &'static str,
    encoding: String,
    size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    token: String,
    name: String,
    revision: String,
    /// The text as written, when saving changed it: pasted images now point at their files. Otherwise it is
    /// the text the window sent, and sending megabytes of it back with every save would be wasted (T100).
    #[serde(skip_serializing_if = "Option::is_none")]
    markdown: Option<String>,
    asset_paths: HashMap<String, String>,
    asset_relocations: HashMap<String, String>,
    asset_key: String,
    kind: &'static str,
    encoding: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskStatus {
    kind: &'static str,
    revision: Option<String>,
}

fn digest(bytes: &[u8]) -> String {
    crate::fs::sha256_hex(bytes)
}

fn filename(path: &Path) -> String {
    path.file_name().map(|v| v.to_string_lossy().into_owned()).unwrap_or_else(|| "未命名.md".into())
}

fn markdown_path(path: &Path) -> bool {
    path.extension().and_then(|v| v.to_str()).is_some_and(|v| v.eq_ignore_ascii_case("md") || v.eq_ignore_ascii_case("markdown"))
}

pub(crate) fn validate_selected_file(path: &Path) -> Result<PathBuf, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "NOT_FOUND")?;
    if !meta.is_file() || meta.file_type().is_symlink() { return Err("OUT_OF_SCOPE".into()); }
    let parent = fs::canonicalize(path.parent().ok_or("INVALID_PATH")?).map_err(|_| "NOT_FOUND")?;
    let selected = parent.join(path.file_name().ok_or("INVALID_PATH")?);
    let meta = fs::symlink_metadata(&selected).map_err(|_| "NOT_FOUND")?;
    if !meta.is_file() || meta.file_type().is_symlink() { return Err("OUT_OF_SCOPE".into()); }
    Ok(selected)
}

pub(crate) fn read_selected_image_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let path = validate_selected_file(path)?;
    #[cfg(target_os = "macos")]
    {
        let directory = open_parent_directory(path.parent().ok_or("INVALID_PATH")?)?;
        let image = open_child(&directory, path.file_name().ok_or("INVALID_PATH")?, 0)?;
        read_open_image(image)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let meta = fs::symlink_metadata(&path).map_err(|_| "NOT_FOUND")?;
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_IMAGE as u64 { return Err("IMAGE_TOO_LARGE".into()); }
        fs::read(path).map_err(|_| "IO_ERROR".into())
    }
}

#[cfg(target_os = "macos")]
fn open_parent_directory(parent: &Path) -> Result<fs::File, String> {
    crate::fs::open_canonical_directory(parent, "NOT_FOUND")
}

#[cfg(target_os = "macos")]
fn open_child(directory: &fs::File, name: &std::ffi::OsStr, flags: libc::c_int) -> Result<fs::File, String> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let name = CString::new(name.as_bytes()).map_err(|_| "OUT_OF_SCOPE")?;
    crate::fs::open_file_at(directory, &name, flags).map_err(|error| crate::fs::missing_or_refused(&error))
}

/// Opens a granted file for reading without following a link at its last component. `O_NONBLOCK` keeps a FIFO
/// put in the file's place from blocking the open; it changes nothing for a regular file, and callers check the
/// handle is one.
fn open_no_follow(path: &Path) -> Result<fs::File, String> {
    let parent = path.parent().ok_or("INVALID_PATH")?;
    #[cfg(target_os = "macos")]
    {
        let directory = open_parent_directory(parent)?;
        open_child(&directory, path.file_name().ok_or("INVALID_PATH")?, libc::O_NONBLOCK)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if fs::canonicalize(parent).map_err(|_| "NOT_FOUND")? != parent { return Err("OUT_OF_SCOPE".into()); }
        let meta = fs::symlink_metadata(path).map_err(|_| "NOT_FOUND")?;
        if meta.file_type().is_symlink() { return Err("OUT_OF_SCOPE".into()); }
        fs::File::open(path).map_err(|_| "IO_ERROR".into())
    }
}

/// Writes a file at a path the user just chose in a save panel. The panel has already asked whether to replace a
/// file of that name, so a regular file there is replaced, atomically and keeping its backup, as a save would; a
/// link or a folder in its place is refused. A file that changes between the check and the write is a `CONFLICT`.
pub(crate) fn commit_chosen(path: &Path, bytes: &[u8], backups: &DocumentBackups) -> Result<String, String> {
    // Markdown exports and notes also share the document's one recovery slot with ordinary saves.
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let _write_guard = SAVE_LOCK.lock().map_err(|_| "IO_ERROR")?;
    commit_chosen_locked(path, bytes, backups)
}

fn commit_chosen_locked(path: &Path, bytes: &[u8], backups: &DocumentBackups) -> Result<String, String> {
    let existing = match open_no_follow(path) {
        Ok(file) => {
            if !file.metadata().map_err(|_| "IO_ERROR")?.is_file() { return Err("TARGET_EXISTS".into()); }
            Some(digest_stream(file, u64::MAX)?.0)
        }
        Err(code) if code == "NOT_FOUND" => None,
        Err(_) => return Err("TARGET_EXISTS".into()),
    };
    atomic_write::commit(path, bytes, existing.as_deref(), backups)
}

/// SHA-256 of a file read in pieces, with its length and its first bytes. A file longer than `limit` is refused.
fn digest_stream(mut file: impl std::io::Read, limit: u64) -> Result<(String, u64, Vec<u8>), String> {
    let mut hasher = Sha256::new();
    let mut head = Vec::new();
    let mut total = 0u64;
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|_| "IO_ERROR")?;
        if count == 0 { break; }
        total += count as u64;
        if total > limit { return Err("DOCUMENT_TOO_LARGE".into()); }
        if head.len() < 1024 { head.extend_from_slice(&buffer[..count.min(1024 - head.len())]); }
        hasher.update(&buffer[..count]);
    }
    Ok((crate::fs::hex(&hasher.finalize()), total, head))
}

struct Loaded { text: String, revision: String, stamp: Option<FileStamp>, kind: DocumentKind, encoding: TextEncoding, size: u64 }

fn read_markdown(path: &Path) -> Result<(String, String), String> {
    read_document(path).map(|loaded| (loaded.text, loaded.revision))
}

/// Reads a supported file as what its extension says it is, and checks that the content agrees (T81).
fn read_document(path: &Path) -> Result<Loaded, String> {
    
    let kind = DocumentKind::of(path).ok_or("UNSUPPORTED_FILE_TYPE")?;
    let limit = kind.max_bytes();
    let file = open_no_follow(path)?;
    let meta = file.metadata().map_err(|_| "NOT_FOUND")?;
    if !meta.is_file() || meta.len() > limit { return Err("DOCUMENT_TOO_LARGE".into()); }
    let stamp = Some(FileStamp::of(&meta));
    if kind == DocumentKind::Pdf {
        let (revision, size, head) = digest_stream(file, limit)?;
        if !file_kinds::looks_like_pdf(&head) { return Err("UNSUPPORTED_FORMAT".into()); }
        return Ok(Loaded { text: String::new(), revision, stamp, kind, encoding: TextEncoding::UTF8, size });
    }
    // An image has no text either (T155); the webview loads it through `mino-asset:` (`read_document_image`).
    if kind == DocumentKind::Image {
        let (revision, size, head) = digest_stream(file, limit)?;
        if file_kinds::image_mime(&head).is_none() { return Err("UNSUPPORTED_FORMAT".into()); }
        return Ok(Loaded { text: String::new(), revision, stamp, kind, encoding: TextEncoding::UTF8, size });
    }
    let bytes = crate::fs::bounded_file::read_at_most(file, limit, "DOCUMENT_TOO_LARGE")?;
    let revision = digest(&bytes);
    let size = bytes.len() as u64;
    let decoded = text_encoding::decode(&bytes)?;
    Ok(Loaded { text: decoded.text, revision, stamp, kind, encoding: decoded.encoding, size })
}

/// The revision of the file as it is on disk now, without decoding it.
fn disk_revision(path: &Path, kind: DocumentKind) -> Result<String, String> {
    let file = open_no_follow(path)?;
    let meta = file.metadata().map_err(|_| "NOT_FOUND")?;
    if !meta.is_file() { return Err("OUT_OF_SCOPE".into()); }
    Ok(digest_stream(file, kind.max_bytes())?.0)
}

fn opened(token: String, path: &Path, loaded: Loaded, asset_key: String) -> OpenDocument {
    OpenDocument { token, name: filename(path), markdown: loaded.text, revision: loaded.revision, asset_key, kind: loaded.kind.as_str(), encoding: loaded.encoding.label(), size: loaded.size }
}

pub(crate) fn open_granted_path(store: &DocumentStore, path: &Path) -> Result<OpenDocument, String> {
    // A rename or move waits until the grant is in the store, so it is carried along rather than left behind.
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let loaded = read_document(path)?;
    let token = format!("doc-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let asset_key = random_key()?;
    store.grants.lock().map_err(|_| "IO_ERROR")?.insert(token.clone(), Grant { holder: None, observed: None, path: path.to_path_buf(), revision: loaded.revision.clone(), stamp: loaded.stamp, asset_key: asset_key.clone(), kind: loaded.kind, encoding: loaded.encoding });
    Ok(opened(token, path, loaded, asset_key))
}

/// One piece of a granted PDF (T86). The grant, the file's identity and the range are checked on every call,
/// so the webview never holds a path and never reads a file that replaced the one the user opened.
fn read_range(grant: &Grant, offset: u64, length: u64) -> Result<Vec<u8>, String> {
    if grant.kind != DocumentKind::Pdf { return Err("OUT_OF_SCOPE".into()); }
    if length == 0 || length > MAX_RANGE { return Err("INVALID_RANGE".into()); }
    use std::io::{Read, Seek};
    let mut file = open_no_follow(&grant.path)?;
    let meta = file.metadata().map_err(|_| "NOT_FOUND")?;
    if !meta.is_file() { return Err("OUT_OF_SCOPE".into()); }
    if grant.stamp.is_some_and(|stamp| stamp != FileStamp::of(&meta)) { return Err("CHANGED".into()); }
    if offset >= meta.len() { return Err("INVALID_RANGE".into()); }
    let mut bytes = vec![0u8; length.min(meta.len() - offset) as usize];
    file.seek(std::io::SeekFrom::Start(offset)).and_then(|_| file.read_exact(&mut bytes)).map_err(|_| "IO_ERROR")?;
    Ok(bytes)
}

#[tauri::command(async)]
pub fn read_document_range(window: WebviewWindow, store: State<'_, DocumentStore>, token: String, offset: u64, length: u64) -> Result<tauri::ipc::Response, String> {
    crate::require_workspace_window(&window)?;
    read_range(&store.grant(&token)?, offset, length).map(tauri::ipc::Response::new)
}

/// File types offered when saving: a text or source file keeps its extension or becomes Markdown.
fn save_dialog(app: &AppHandle, kind: DocumentKind, original: Option<&Path>, markdown_extensions: &[&str]) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    let dialog = app.dialog().file();
    match (kind, original.and_then(file_kinds::extension)) {
        (DocumentKind::Text, Some(extension)) => dialog.add_filter("Text", &[extension.as_str()]).add_filter("Markdown", &["md"]),
        (DocumentKind::Code, Some(extension)) => dialog.add_filter("Source", &[extension.as_str()]).add_filter("Markdown", &["md"]),
        _ => dialog.add_filter("Markdown", markdown_extensions),
    }
}

/// What a file saved from a document of `source` kind may be: the same kind, or Markdown.
fn target_kind(path: &Path, source: DocumentKind) -> Result<DocumentKind, String> {
    let kind = DocumentKind::of(path).filter(|kind| kind.is_text()).ok_or("UNSUPPORTED_FILE_TYPE")?;
    if kind == source || kind == DocumentKind::Markdown { Ok(kind) } else { Err("UNSUPPORTED_FILE_TYPE".into()) }
}

/// A file name the frontend may suggest for a first save: one supported text file name, no path.
/// A single file name the app may suggest or accept for a new file: at most 120 characters, not hidden, and
/// without a separator, a colon or a control character.
fn plain_file_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 120 && !name.starts_with('.') && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}

fn text_file_name(name: &str) -> bool {
    plain_file_name(name) && file_kinds::is_text_path(Path::new(name))
}

#[tauri::command]
/// Asks what to do with unsaved changes. With `save_failed`, saving the file in place has just failed while the
/// window closes (the file was deleted, changed on disk, or cannot take the text in its encoding): "save" then
/// means Save As, and discarding closes the window with the edits kept in the recovery draft.
pub async fn choose_unsaved_action(app: AppHandle, window: WebviewWindow, save_failed: Option<bool>) -> Result<&'static str, String> {
    crate::require_workspace_window(&window)?;
    let english = crate::native_menu::english();
    let failed = save_failed == Some(true);
    let (message, title, save, discard) = match (failed, english) {
        (false, true) => ("This document has unsaved changes.", "Close or Switch Document", "Save", "Discard Changes"),
        (false, false) => ("当前文档有未保存修改。", "关闭或切换文档", "保存", "放弃修改"),
        (true, true) => ("This document could not be saved to its file. Its changes stay in a recovery draft if you close without saving.", "Could Not Save", "Save As…", "Close Without Saving"),
        (true, false) => ("当前文档没能保存到原文件。不保存就关闭时，修改会留在恢复草稿中。", "保存失败", "另存为…", "不保存，关闭"),
    };
    let cancel = if english { "Cancel" } else { "取消" };
    let result = app.dialog().message(message)
        .title(title)
        .buttons(MessageDialogButtons::YesNoCancelCustom(save.into(), discard.into(), cancel.into()))
        .blocking_show_with_result();
    Ok(match result {
        MessageDialogResult::Yes => "save",
        MessageDialogResult::No => "discard",
        MessageDialogResult::Custom(ref label) if label == save => "save",
        MessageDialogResult::Custom(ref label) if label == discard => "discard",
        _ => "cancel",
    })
}

/// The page's yes-or-no questions. `window.confirm` can't ask them: the dialog plugin replaces it with a function
/// that returns a promise, which an `if` always takes for a yes.
#[tauri::command]
pub async fn ask_first(app: AppHandle, window: WebviewWindow, question: String) -> Result<bool, String> {
    crate::require_workspace_window(&window)?;
    let (ok, cancel) = if crate::native_menu::english() { ("OK", "Cancel") } else { ("好", "取消") };
    Ok(app.dialog().message(question).title("Mino")
        .buttons(MessageDialogButtons::OkCancelCustom(ok.into(), cancel.into()))
        .blocking_show())
}

#[tauri::command]
pub async fn open_document(app: AppHandle, window: WebviewWindow, store: State<'_, DocumentStore>) -> Result<Option<OpenDocument>, String> {
    crate::require_workspace_window(&window)?;
    // Every supported kind first, so the panel shows them all at once; the narrower filters follow.
    let all: Vec<&str> = [file_kinds::MARKDOWN_EXTENSIONS, file_kinds::TEXT_EXTENSIONS, file_kinds::CODE_EXTENSIONS, file_kinds::PDF_EXTENSIONS, file_kinds::IMAGE_EXTENSIONS].concat();
    let english = crate::native_menu::english();
    let selected = app.dialog().file()
        .add_filter(if english { "All Supported Documents" } else { "所有支持的文档" }, &all)
        .add_filter("Markdown", file_kinds::MARKDOWN_EXTENSIONS)
        .add_filter(if english { "Plain Text" } else { "纯文本" }, file_kinds::TEXT_EXTENSIONS)
        .add_filter("PDF", file_kinds::PDF_EXTENSIONS)
        .add_filter(if english { "Images" } else { "图片" }, file_kinds::IMAGE_EXTENSIONS)
        .blocking_pick_file();
    let Some(selected) = selected else { return Ok(None); };
    let path = validate_selected_file(&selected.into_path().map_err(|_| "INVALID_PATH")?)?;
    Ok(Some(open_granted_path(&store, &path)?))
}

// Async: it waits for the store, which a rename or move holds through its directory syncs (F_FULLFSYNC on macOS).
#[tauri::command(async)]
pub fn release_document(window: WebviewWindow, store: State<'_, DocumentStore>, token: String) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    store.release(&token)
}

#[tauri::command(async)]
pub fn check_document_revision(window: WebviewWindow, store: State<'_, DocumentStore>, token: String) -> Result<DiskStatus, String> {
    crate::require_workspace_window(&window)?;
    let grant = store.grant(&token)?;
    let (status, stamp) = disk_status(&grant)?;
    // A touched-but-identical file must not be re-hashed on every poll.
    if status.kind == "same" && stamp != grant.stamp {
        if let Some(current) = store.grants.lock().map_err(|_| "IO_ERROR")?.get_mut(&token) {
            if current.revision == grant.revision { current.stamp = stamp; }
        }
    }
    // Nor a changed one. This only answers the next poll; a save still reads and compares the file itself.
    let seen = match (status.kind, &status.revision, stamp) { ("changed", Some(revision), Some(stamp)) => Some((stamp, revision.clone())), _ => None };
    if seen != grant.observed {
        if let Some(current) = store.grants.lock().map_err(|_| "IO_ERROR")?.get_mut(&token) {
            if current.revision == grant.revision { current.observed = seen; }
        }
    }
    Ok(status)
}

fn disk_status(grant: &Grant) -> Result<(DiskStatus, Option<FileStamp>), String> {
    if fs::canonicalize(grant.path.parent().ok_or("INVALID_PATH")?).map_err(|_| "OUT_OF_SCOPE")? != grant.path.parent().ok_or("INVALID_PATH")? { return Err("OUT_OF_SCOPE".into()); }
    // The file is opened once, without following a link, and everything below is asked of that handle, so what
    // is hashed is what was checked.
    let file = match open_no_follow(&grant.path) {
        Ok(file) => file,
        Err(code) if code == "NOT_FOUND" => return Ok((DiskStatus { kind: "deleted", revision: None }, None)),
        // A link or anything else that is not a plain file now stands at the path.
        Err(code) if code == "OUT_OF_SCOPE" => return Ok((DiskStatus { kind: "changed", revision: None }, stamp_of(&grant.path))),
        Err(code) => return Err(code),
    };
    let meta = file.metadata().map_err(|_| "IO_ERROR")?;
    let stamp = Some(FileStamp::of(&meta));
    if !meta.is_file() || meta.len() > grant.kind.max_bytes() { return Ok((DiskStatus { kind: "changed", revision: None }, stamp)); }
    if grant.stamp.is_some() && stamp == grant.stamp { return Ok((DiskStatus { kind: "same", revision: Some(grant.revision.clone()) }, stamp)); }
    if let Some((seen, revision)) = &grant.observed {
        if stamp.as_ref() == Some(seen) { return Ok((DiskStatus { kind: "changed", revision: Some(revision.clone()) }, stamp)); }
    }
    let revision = match digest_stream(file, grant.kind.max_bytes()) {
        Ok((revision, _, _)) => revision,
        Err(code) if code == "DOCUMENT_TOO_LARGE" => return Ok((DiskStatus { kind: "changed", revision: None }, stamp)),
        Err(code) => return Err(code),
    };
    Ok((DiskStatus { kind: if revision == grant.revision { "same" } else { "changed" }, revision: Some(revision) }, stamp))
}

#[tauri::command(async)]
pub fn read_disk_version(window: WebviewWindow, store: State<'_, DocumentStore>, token: String) -> Result<String, String> {
    crate::require_workspace_window(&window)?;
    let grant = store.grant(&token)?;
    if !grant.kind.is_text() { return Err("READ_ONLY".into()); }
    read_markdown(&grant.path).map(|(markdown, _)| markdown)
}

#[tauri::command(async)]
pub fn reload_document(window: WebviewWindow, store: State<'_, DocumentStore>, token: String) -> Result<OpenDocument, String> {
    crate::require_workspace_window(&window)?;
    // Held from reading the path to writing the grant back, so a rename or move in between cannot be undone by
    // writing the old path over the new one.
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let grant = store.grant(&token)?;
    let loaded = read_document(&grant.path)?;
    let mut grants = store.grants.lock().map_err(|_| "IO_ERROR")?;
    let current = grants.get_mut(&token).ok_or("OUT_OF_SCOPE")?;
    if current.path != grant.path { return Err("STALE_OPERATION".into()); }
    *current = Grant { holder: current.holder.take(), observed: None, path: grant.path.clone(), revision: loaded.revision.clone(), stamp: loaded.stamp, asset_key: grant.asset_key.clone(), kind: loaded.kind, encoding: loaded.encoding };
    drop(grants);
    Ok(opened(token, &grant.path, loaded, grant.asset_key))
}

/// Writes `bytes` into `directory` as `image-<hash>.<extension>`, or `image-<hash>-<n>.<extension>` when that name
/// already holds other bytes, and returns the name used.
/// Writes an image as `image-<hash>[-n].<ext>` and returns that name; an existing file with the same bytes is reused.
/// `hash` is the SHA-256 of `bytes`, which the callers need for their own records too.
pub(crate) fn put_unique(directory: &AssetDirectory, bytes: &[u8], hash: &str, extension: &str) -> Result<String, String> {
    for attempt in 0..100 {
        let filename = if attempt == 0 { format!("image-{}.{}", &hash[..24], extension) } else { format!("image-{}-{}.{}", &hash[..24], attempt, extension) };
        if directory.put(std::ffi::OsStr::new(&filename), bytes)? != PutResult::ExistingDifferent { return Ok(filename); }
    }
    Err("ASSET_WRITE_FAILED".into())
}

/// Copies the `assets/` images a document shows into the folder its copy goes to. A copy in the same folder shares
/// them and needs nothing; a reference that is already broken (no `assets/` folder, no such image) stays as it is,
/// so it never stops the text itself from being saved elsewhere.
fn copy_assets_for_copy(source: &Path, target: &Path, markdown: &str) -> Result<(String, HashMap<String, String>), String> {
    let source_parent = source.parent().ok_or("INVALID_PATH")?;
    let target_parent = target.parent().ok_or("INVALID_PATH")?;
    if source_parent == target_parent { return Ok((markdown.into(), HashMap::new())); }
    let references = markdown_images::referenced_assets(markdown);
    if references.is_empty() { return Ok((markdown.into(), HashMap::new())); }
    let source_assets = match AssetDirectory::open(source_parent, false) {
        Err(code) if code == "ASSET_NOT_FOUND" => return Ok((markdown.into(), HashMap::new())),
        other => other?,
    };
    let mut images = Vec::new();
    for relative in references {
        let path = markdown_images::local_asset_path(&relative).ok_or("OUT_OF_SCOPE")?;
        let name = path.file_name().ok_or("OUT_OF_SCOPE")?.to_os_string();
        if let Some(bytes) = source_assets.read(&name)? { images.push((relative, name, bytes)); }
    }
    source_assets.verify_location()?;
    if images.is_empty() { return Ok((markdown.into(), HashMap::new())); }
    let target_assets = AssetDirectory::open(target_parent, true)?;
    let mut replacements = HashMap::new();
    for (relative, name, bytes) in images {
        if target_assets.put(&name, &bytes)? == PutResult::ExistingDifferent {
            let extension = Path::new(&name).extension().and_then(|v| v.to_str()).unwrap_or("bin");
            replacements.insert(relative, format!("assets/{}", put_unique(&target_assets, &bytes, &digest(&bytes), extension)?));
        }
    }
    target_assets.verify_location()?;
    Ok((markdown_images::rewrite_image_urls(markdown, &replacements)?, replacements))
}

/// The images a Markdown file took along when it was moved to another folder (T109).
pub(crate) struct CarriedAssets { source: AssetDirectory, target: AssetDirectory, source_parent: PathBuf, names: Vec<OsString>, created: Vec<OsString> }

/// How many entries of the old folder's tree are looked at to see whether anything still uses a moved file's images.
const REFERENCE_SCAN_LIMIT: usize = 5_000;
/// How many bytes of documents that walk reads at most.
const REFERENCE_SCAN_BYTES: u64 = 256 * 1024 * 1024;

/// Copies the `assets/` images a Markdown file references into `assets/` of the folder it is moving to, so they
/// still show after the move. The document is not rewritten: a name the target already holds with other bytes
/// stops the move (`ASSET_CONFLICT`) before anything is written. A reference that was already broken is skipped.
pub(crate) fn carry_assets(document: &Path, target_parent: &Path) -> Result<Option<CarriedAssets>, String> {
    if DocumentKind::of(document) != Some(DocumentKind::Markdown) { return Ok(None); }
    let references = markdown_images::referenced_assets(&read_document(document)?.text);
    if references.is_empty() { return Ok(None); }
    let source_parent = document.parent().ok_or("INVALID_PATH")?;
    let source = match AssetDirectory::open(source_parent, false) { Err(code) if code == "ASSET_NOT_FOUND" => return Ok(None), other => other? };
    let mut images = Vec::new();
    for relative in references {
        let path = markdown_images::local_asset_path(&relative).ok_or("OUT_OF_SCOPE")?;
        let name = path.file_name().ok_or("OUT_OF_SCOPE")?.to_os_string();
        if let Some(bytes) = source.read(&name)? { images.push((name, bytes)); }
    }
    if images.is_empty() { return Ok(None); }
    match AssetDirectory::open(target_parent, false) {
        Ok(existing) => for (name, bytes) in &images {
            if existing.read(name)?.is_some_and(|other| &other != bytes) { return Err("ASSET_CONFLICT".into()); }
        },
        Err(code) if code == "ASSET_NOT_FOUND" => {}
        Err(code) => return Err(code),
    }
    let target = AssetDirectory::open(target_parent, true)?;
    let mut carried = CarriedAssets { source, target, source_parent: source_parent.to_path_buf(), names: Vec::new(), created: Vec::new() };
    for (name, bytes) in images {
        let put = carried.target.put(&name, &bytes);
        match put {
            Ok(PutResult::Created) => carried.created.push(name.clone()),
            Ok(PutResult::ExistingSame) => {}
            Ok(PutResult::ExistingDifferent) | Err(_) => { carried.undo(); return Err(put.err().unwrap_or_else(|| "ASSET_CONFLICT".into())); }
        }
        carried.names.push(name);
    }
    if let Err(code) = carried.source.verify_location().and_then(|_| carried.target.verify_location()) { carried.undo(); return Err(code); }
    Ok(Some(carried))
}

impl CarriedAssets {
    /// The move did not happen: the copies made for it are removed again.
    pub(crate) fn undo(&self) { for name in &self.created { let _ = self.target.remove(name); } }

    /// The move to `moved_to` happened: each image goes from the old folder to the Trash, so the images moved
    /// rather than doubled and can still be put back, but only when nothing could still show it. When in doubt an
    /// image stays:
    /// - another document open in any window lives in the old folder or below it (its unsaved text may use it);
    /// - any other document there or below it mentions the image's name, in any form (see `images_in_use`), or
    ///   that tree could not be read in full;
    /// - the image in the old folder no longer has the bytes that were copied.
    ///
    /// An `assets/` folder left empty (Finder's `.DS_Store` aside) goes to the Trash too; anything else in it keeps
    /// it. Called with no lock held: it reads files and asks the Trash.
    pub(crate) fn release(&self, store: &DocumentStore, moved_to: &Path) {
        if open_within(store, &self.source_parent, moved_to).unwrap_or(true) { return; }
        let Some(used) = images_in_use(&self.source_parent, moved_to, &self.names) else { return };
        if self.source.verify_location().is_err() { return; }
        for name in &self.names {
            if used.contains(name) { continue; }
            let (Ok(Some(old)), Ok(Some(copied))) = (self.source.read(name), self.target.read(name)) else { continue };
            if old != copied { continue; }
            if let Ok(path) = self.source.path_of(name) { let _ = crate::workspace::move_to_trash(&path); }
        }
        let folder = self.source_parent.join("assets");
        let Ok(entries) = fs::read_dir(&folder) else { return };
        let mut entries = entries.map(|entry| entry.map(|entry| entry.file_name()));
        if entries.all(|name| name.is_ok_and(|name| name == ".DS_Store")) && self.source.verify_location().is_ok() {
            let _ = crate::workspace::move_to_trash(&folder);
        }
    }
}

/// Whether a document other than the one now at `except` is open, in any window, at or below `folder`.
fn open_within(store: &DocumentStore, folder: &Path, except: &Path) -> Result<bool, String> {
    Ok(store.grants.lock().map_err(|_| "IO_ERROR")?.values().any(|grant| grant.path.starts_with(folder) && grant.path != except))
}

/// Which of `names` (images in `folder/assets/`) a document at or below `folder`, other than `skip`, may still use,
/// or `None` when that cannot be known: a limit was reached or a document could not be read.
///
/// A document counts as using an image when the image's file name appears anywhere in its text, compared without
/// regard to case (APFS ignores it) and also after percent-decoding. That covers every way of pointing at the
/// file: Markdown images and links, reference definitions, raw HTML `<img src>` and `srcset`, `./assets/x.png` and
/// `../assets/x.png` from a subfolder, and URL-encoded names. It can only err towards keeping an image. Links are
/// not followed and hidden folders are not entered.
fn images_in_use(folder: &Path, skip: &Path, names: &[OsString]) -> Option<HashSet<OsString>> {
    let wanted: Vec<(&OsString, String)> = names.iter().map(|name| (name, name.to_string_lossy().to_lowercase())).collect();
    let mut used = HashSet::new();
    let mut pending = vec![folder.to_path_buf()];
    let (mut seen, mut read) = (0usize, 0u64);
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).ok()? {
            seen += 1;
            if seen > REFERENCE_SCAN_LIMIT { return None; }
            let path = entry.ok()?.path();
            let meta = fs::symlink_metadata(&path).ok()?;
            if meta.file_type().is_symlink() { continue; }
            if meta.is_dir() {
                if !path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.')) { pending.push(path); }
                continue;
            }
            if !meta.is_file() || path == skip || !may_show_images(&path) { continue; }
            read += meta.len();
            if read > REFERENCE_SCAN_BYTES { return None; }
            let text = read_document(&path).ok()?.text.to_lowercase();
            let decoded = percent_encoding::percent_decode_str(&text).decode_utf8_lossy().into_owned();
            for (name, lower) in &wanted {
                if text.contains(lower.as_str()) || decoded.contains(lower.as_str()) { used.insert((*name).clone()); }
            }
        }
    }
    Some(used)
}

/// Documents that can show an image from `assets/`: Markdown, and HTML pages kept beside it.
fn may_show_images(path: &Path) -> bool {
    DocumentKind::of(path) == Some(DocumentKind::Markdown)
        || path.extension().and_then(|v| v.to_str()).is_some_and(|v| v.eq_ignore_ascii_case("html") || v.eq_ignore_ascii_case("htm"))
}

/// A copy keeps the document's encoding unless it changes kind (a text file saved as Markdown is UTF-8).
fn copy_encoding(grant: &Grant, kind: DocumentKind, force_utf8: Option<bool>) -> TextEncoding {
    if force_utf8 == Some(true) || kind != grant.kind { TextEncoding::UTF8 } else { grant.encoding }
}

/// A copy of a document as it was written beside the file chosen in the save panel.
struct WrittenCopy { path: PathBuf, kind: DocumentKind, encoding: TextEncoding, revision: String, persisted: String, asset_paths: HashMap<String, String>, asset_relocations: HashMap<String, String> }

/// Asks where a copy of the granted document goes and writes it there with its images: what "Save As" and
/// "keep my version as a copy" share. `None` when the panel was cancelled. Writes are serialized with saves.
fn choose_and_write_copy(app: &AppHandle, store: &DocumentStore, grant: &Grant, extensions: &[&str], markdown: String, assets: Vec<HeldAsset>, force_utf8: Option<bool>) -> Result<Option<WrittenCopy>, String> {
    let Some(selected) = save_dialog(app, grant.kind, Some(&grant.path), extensions).blocking_save_file() else { return Ok(None); };
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let selected = selected.into_path().map_err(|_| "INVALID_PATH")?;
    let kind = target_kind(&selected, grant.kind)?;
    let parent = fs::canonicalize(selected.parent().ok_or("INVALID_PATH")?).map_err(|_| "INVALID_PATH")?;
    let path = parent.join(selected.file_name().ok_or("INVALID_PATH")?);
    // Saving a copy over the document itself would be a save, not a copy.
    if same_file(&path, &grant.path) { return Err("TARGET_EXISTS".into()); }
    not_shown(store, &path)?;
    let encoding = copy_encoding(grant, kind, force_utf8);
    // Checked before any attachment is copied, so a refused save leaves nothing behind.
    text_encoding::encode(&markdown, encoding)?;
    let _write_guard = SAVE_LOCK.lock().map_err(|_| "IO_ERROR")?;
    let (copied_markdown, asset_relocations) = if grant.kind == DocumentKind::Markdown { copy_assets_for_copy(&grant.path, &path, &markdown)? } else { (markdown, HashMap::new()) };
    let (persisted, asset_paths) = save_assets(kind, &parent, &copied_markdown, assets)?;
    let revision = commit_chosen_locked(&path, &text_encoding::encode(&persisted, encoding)?, &store.backups)?;
    Ok(Some(WrittenCopy { path, kind, encoding, revision, persisted, asset_paths, asset_relocations }))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_conflict_copy(app: AppHandle, window: WebviewWindow, store: State<'_, DocumentStore>, staging: State<'_, StagingStore>, token: String, markdown: String, assets: Vec<StagedAsset>, force_utf8: Option<bool>) -> Result<Option<String>, String> {
    crate::require_workspace_window(&window)?;
    let assets = staging.take_all(assets)?;
    if markdown.len() as u64 > MAX_DOCUMENT { return Err("DOCUMENT_TOO_LARGE".into()); }
    let grant = store.grant(&token)?;
    if !grant.kind.is_text() { return Err("READ_ONLY".into()); }
    let Some(copy) = choose_and_write_copy(&app, &store, &grant, &["md"], markdown, assets, force_utf8)? else { return Ok(None); };
    Ok(Some(filename(&copy.path)))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_as_document(app: AppHandle, window: WebviewWindow, store: State<'_, DocumentStore>, staging: State<'_, StagingStore>, token: String, markdown: String, assets: Vec<StagedAsset>, force_utf8: Option<bool>) -> Result<Option<SaveResult>, String> {
    crate::require_workspace_window(&window)?;
    let assets = staging.take_all(assets)?;
    if markdown.len() as u64 > MAX_DOCUMENT { return Err("DOCUMENT_TOO_LARGE".into()); }
    let grant = store.grant(&token)?;
    if !grant.kind.is_text() { return Err("READ_ONLY".into()); }
    let Some(WrittenCopy { path, kind, encoding, revision, persisted, asset_paths, asset_relocations }) = choose_and_write_copy(&app, &store, &grant, &["md", "markdown"], markdown, assets, force_utf8)? else { return Ok(None); };
    let new_token = format!("doc-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let asset_key = random_key()?;
    let mut grants = store.grants.lock().map_err(|_| "IO_ERROR")?;
    // The tab now shows the copy; the old name stays granted until the tab lets it go, but no longer as shown.
    let holder = grants.get_mut(&token).and_then(|old| old.holder.take()).or_else(|| Some(window.label().to_owned()));
    grants.insert(new_token.clone(), Grant { holder, observed: None, stamp: None, path: path.clone(), revision: revision.clone(), asset_key: asset_key.clone(), kind, encoding });
    Ok(Some(SaveResult { token: new_token, name: filename(&path), revision, markdown: Some(persisted), asset_paths, asset_relocations, asset_key, kind: kind.as_str(), encoding: encoding.label() }))
}

fn image_extension(bytes: &[u8], mime: &str) -> Option<&'static str> {
    if file_kinds::image_mime(bytes) != Some(mime) { return None; }
    match mime { "image/png" => Some("png"), "image/jpeg" => Some("jpg"), "image/gif" => Some("gif"), "image/webp" => Some("webp"), _ => None }
}

#[cfg(test)]
thread_local! { pub(crate) static IMAGES_VALIDATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

pub(crate) fn validate_image(bytes: &[u8], mime: &str) -> Result<&'static str, String> {
    #[cfg(test)]
    IMAGES_VALIDATED.with(|count| count.set(count.get() + 1));
    let extension = image_extension(bytes, mime).ok_or("INVALID_IMAGE")?;
    let format = match extension { "png" => ImageFormat::Png, "jpg" => ImageFormat::Jpeg, "gif" => ImageFormat::Gif, "webp" => ImageFormat::WebP, _ => return Err("INVALID_IMAGE".into()) };
    let dimensions = ImageReader::with_format(std::io::Cursor::new(bytes), format).into_dimensions().map_err(|_| "INVALID_IMAGE")?;
    if dimensions.0 == 0 || dimensions.1 == 0 || u64::from(dimensions.0) * u64::from(dimensions.1) > 40_000_000 { return Err("IMAGE_TOO_LARGE".into()); }
    ImageReader::with_format(std::io::Cursor::new(bytes), format).decode().map_err(|_| "INVALID_IMAGE")?;
    Ok(extension)
}

fn save_assets(kind: DocumentKind, parent: &Path, markdown: &str, assets: Vec<HeldAsset>) -> Result<(String, HashMap<String, String>), String> {
    let mut paths = HashMap::new();
    // Only Markdown has images; a text or source file is written exactly as given.
    if kind != DocumentKind::Markdown { return if assets.is_empty() { Ok((markdown.to_owned(), paths)) } else { Err("INVALID_ASSET".into()) }; }
    if assets.is_empty() { return Ok((markdown.to_owned(), paths)); }
    let mut prepared = Vec::new();
    for asset in assets {
        if !asset.url.starts_with("blob:") { return Err("INVALID_ASSET".into()); }
        if asset.bytes.is_empty() || asset.bytes.len() > MAX_IMAGE { return Err("IMAGE_TOO_LARGE".into()); }
        let ext = validate_image(&asset.bytes, &asset.mime)?;
        paths.insert(asset.url.clone(), format!("assets/image-{}.{}", &digest(&asset.bytes)[..24], ext));
        prepared.push((asset, ext));
    }
    // Checked before anything is written: a text the references cannot be rewritten in leaves no image behind.
    markdown_images::rewrite_image_urls(markdown, &paths)?;
    let directory = AssetDirectory::open(parent, true)?;
    // A name that already holds other bytes (a file the user put there) gets a numbered neighbour instead.
    for (asset, ext) in prepared {
        paths.insert(asset.url.clone(), format!("assets/{}", put_unique(&directory, &asset.bytes, &digest(&asset.bytes), ext)?));
    }
    directory.verify_location()?;
    Ok((markdown_images::rewrite_image_urls(markdown, &paths)?, paths))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_document(
    app: AppHandle,
    window: WebviewWindow,
    store: State<'_, DocumentStore>,
    staging: State<'_, StagingStore>,
    token: Option<String>,
    expected_revision: Option<String>,
    markdown: String,
    assets: Vec<StagedAsset>,
    force_utf8: Option<bool>,
    suggested_name: Option<String>,
) -> Result<Option<SaveResult>, String> {
    crate::require_workspace_window(&window)?;
    let assets = staging.take_all(assets)?;
    if markdown.len() as u64 > MAX_DOCUMENT { return Err("DOCUMENT_TOO_LARGE".into()); }
    // A rename, move or removal in the sidebar waits for this save, and this save waits for it, so the file is
    // never written back to the place it just left (T109). Don't lock while a save panel is on screen.
    let _paths;
    let (path, grant) = if let Some(id) = &token {
        _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
        let grant = store.grant(id)?;
        if !grant.kind.is_text() { return Err("READ_ONLY".into()); }
        (grant.path.clone(), Some(grant))
    } else {
        // A recovered draft of a text file suggests its own name, so it is not saved as Markdown by accident.
        let suggested = suggested_name.filter(|name| text_file_name(name));
        let suggested_kind = suggested.as_deref().and_then(|name| DocumentKind::of(Path::new(name))).unwrap_or(DocumentKind::Markdown);
        let mut dialog = save_dialog(&app, suggested_kind, suggested.as_deref().map(Path::new), &["md"]);
        if let Some(name) = &suggested { dialog = dialog.set_file_name(name); }
        let Some(selected) = dialog.blocking_save_file() else { return Ok(None); };
        let selected = selected.into_path().map_err(|_| "INVALID_PATH")?;
        _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
        not_shown(&store, &selected)?;
        (selected, None)
    };
    let kind = DocumentKind::of(&path).filter(|kind| kind.is_text()).ok_or("UNSUPPORTED_FILE_TYPE")?;
    let encoding = match &grant { Some(grant) if force_utf8 != Some(true) => grant.encoding, _ => TextEncoding::UTF8 };
    // Checked before any attachment is written, so a refused save leaves nothing behind. These are also the
    // bytes to write unless saving the attachments changes the text.
    let encoded = text_encoding::encode(&markdown, encoding)?;
    let parent = fs::canonicalize(path.parent().ok_or("INVALID_PATH")?).map_err(|_| "INVALID_PATH")?;
    if let Some(grant) = &grant { if parent != grant.path.parent().ok_or("INVALID_PATH")? { return Err("OUT_OF_SCOPE".into()); } }
    let path = parent.join(path.file_name().ok_or("INVALID_PATH")?);
    let _write_guard = SAVE_LOCK.lock().map_err(|_| "IO_ERROR")?;
    if let Some(grant) = &grant {
        if expected_revision.as_deref() != Some(grant.revision.as_str()) { return Err("STALE_OPERATION".into()); }
        if disk_revision(&path, kind)? != grant.revision { return Err("CONFLICT".into()); }
    }
    let (persisted, asset_paths) = save_assets(kind, &parent, &markdown, assets)?;
    let rewritten = persisted != markdown;
    let bytes = if rewritten { text_encoding::encode(&persisted, encoding)? } else { encoded };
    let revision = match &grant {
        Some(grant) => atomic_write::commit(&path, &bytes, Some(grant.revision.as_str()), &store.backups)?,
        // A first save goes where the panel said; it has asked about replacing a file there.
        None => commit_chosen_locked(&path, &bytes, &store.backups)?,
    };
    let asset_key = match &grant { Some(grant) => grant.asset_key.clone(), None => random_key()? };
    // No stat is recorded for what was written: one taken by path now could already be another program's file, and
    // would then make the disk check answer "same" from the stat alone. The next check hashes once and records it.
    let stamp = None;
    let mut grants = store.grants.lock().map_err(|_| "IO_ERROR")?;
    let token = match token {
        // Updated in place: a tab closed during the save has let the grant go, and it is not brought back.
        Some(token) => {
            if let Some(current) = grants.get_mut(&token) { current.stamp = stamp; current.revision = revision.clone(); current.observed = None; current.kind = kind; current.encoding = encoding; }
            token
        }
        None => {
            let token = format!("doc-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
            grants.insert(token.clone(), Grant { holder: Some(window.label().to_owned()), observed: None, stamp, path: path.clone(), revision: revision.clone(), asset_key: asset_key.clone(), kind, encoding });
            token
        }
    };
    drop(grants);
    Ok(Some(SaveResult { token, name: filename(&path), revision, markdown: rewritten.then_some(persisted), asset_paths, asset_relocations: HashMap::new(), asset_key, kind: kind.as_str(), encoding: encoding.label() }))
}

pub(crate) fn asset_mime(relative: &str) -> Option<&'static str> {
    match relative.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"), "jpg" | "jpeg" => Some("image/jpeg"), "gif" => Some("image/gif"), "webp" => Some("image/webp"), _ => None,
    }
}

/// What the editor may display through `mino-asset:`: the raster images of `asset_mime`, and SVG, which a page only
/// ever shows as an `<img>` (no script runs and nothing loads there). SVG is not saved, exported or drafted as an image.
pub(crate) fn display_mime(relative: &str) -> Option<&'static str> {
    asset_mime(relative).or_else(|| relative.rsplit('.').next().filter(|ext| ext.eq_ignore_ascii_case("svg")).map(|_| "image/svg+xml"))
}

/// Reads an image a granted document refers to, keeping the checks of `read_scoped_asset`; `roots` are the open folders.
pub(crate) fn read_granted_asset(store: &DocumentStore, token: &str, relative: &str, roots: &[PathBuf]) -> Result<Vec<u8>, String> {
    read_scoped_asset(&store.grant(token)?, relative, roots)
}

/// The most folders an image path may name, written relative to the document or from `/`.
const MAX_ASSET_PARTS: usize = 32;

/// The first segment of an asset URL is the grant's key, then `~N` for a path that starts N folders up, or `~`
/// alone for an absolute one: `..` itself can't travel in a URL, which folds it away before the request is made.
fn parse_asset_path(path: &str) -> Option<(String, String)> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let first = parts.next()?;
    let (key, lead) = match first.split_once('~') {
        None => (first, String::new()),
        Some((key, "")) => (key, "/".to_owned()),
        Some((key, ups)) => {
            let count: usize = ups.parse().ok().filter(|count: &usize| (1..=MAX_ASSET_PARTS).contains(count) && count.to_string() == ups)?;
            (key, "../".repeat(count))
        }
    };
    if key.len() != 32 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) { return None; }
    let relative = parts.map(|part| percent_encoding::percent_decode_str(part).decode_utf8().ok().map(|text| text.into_owned())).collect::<Option<Vec<_>>>()?;
    if relative.is_empty() { return None; }
    Some((key.to_owned(), lead + &relative.join("/")))
}

/// An image opened as a document (T155), as it is on disk now, with the type its content has. The key alone names
/// it: the webview never holds its path, and the grant is looked up again on every request.
fn read_document_image(store: &DocumentStore, key: &str) -> Result<(Vec<u8>, &'static str), String> {
    let grant = store.grants.lock().map_err(|_| "IO_ERROR")?.values().find(|grant| grant.asset_key == key && grant.kind == DocumentKind::Image).cloned().ok_or("OUT_OF_SCOPE")?;
    let file = open_no_follow(&grant.path)?;
    if !file.metadata().map_err(|_| "NOT_FOUND")?.is_file() { return Err("OUT_OF_SCOPE".into()); }
    let bytes = crate::fs::bounded_file::read_open(file, file_kinds::MAX_IMAGE_BYTES, "IMAGE_TOO_LARGE")?;
    let mime = file_kinds::image_mime(&bytes).ok_or("UNSUPPORTED_FORMAT")?;
    Ok((bytes, mime))
}

fn read_keyed_asset(store: &DocumentStore, path: &str, roots: &[PathBuf]) -> Result<(Vec<u8>, &'static str), String> {
    // `/<key>` with nothing after it is the image document itself; `/<key>/…` is an image beside a document.
    if let Some(key) = path.strip_prefix('/').filter(|key| !key.is_empty() && !key.contains(['/', '~'])) { return read_document_image(store, key); }
    let (key, relative) = parse_asset_path(path).ok_or("OUT_OF_SCOPE")?;
    let mime = display_mime(&relative).ok_or("OUT_OF_SCOPE")?;
    let grant = store.grants.lock().map_err(|_| "IO_ERROR")?.values().find(|grant| grant.asset_key == key).cloned().ok_or("OUT_OF_SCOPE")?;
    Ok((read_scoped_asset(&grant, &relative, roots)?, mime))
}

/// Serves `mino-asset:` image URLs. Only raster images inside a live grant's scope are returned.
pub fn asset_response(app: &AppHandle, label: &str, path: &str) -> tauri::http::Response<Vec<u8>> {
    use tauri::{http::Response, Manager};
    let found = if crate::is_workspace_window(label) {
        read_keyed_asset(&app.state::<DocumentStore>(), path, &app.state::<crate::workspace::WorkspaceStore>().roots()).ok()
    } else { None };
    // Nothing served here may run script or load anything, even if it were opened as a page rather than an image.
    let builder = Response::builder().header("Cache-Control", "no-store").header("X-Content-Type-Options", "nosniff")
        .header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; sandbox");
    match found {
        Some((bytes, mime)) => builder.status(200).header("Content-Type", mime).body(bytes),
        None => builder.status(404).body(Vec::new()),
    }.unwrap_or_else(|_| Response::new(Vec::new()))
}

/// Reads an image the document names: a path below its folder, or one that starts with `../` or `/`. The latter
/// two are read only inside an open folder (`roots`) that holds the document as well, so a document can reach the
/// `images/` of its project but nothing outside what the user opened. The path is resolved by name, never through
/// a link: every folder on the way is opened without following one.
fn read_scoped_asset(grant: &Grant, relative: &str, roots: &[PathBuf]) -> Result<Vec<u8>, String> {
    let parent = grant.path.parent().ok_or("INVALID_PATH")?;
    let (mut target, mut rest) = match relative.strip_prefix('/') { Some(rest) => (PathBuf::from("/"), rest), None => (parent.to_path_buf(), relative) };
    while let Some(next) = rest.strip_prefix("../") {
        if !target.pop() { return Err("OUT_OF_SCOPE".into()); }
        rest = next;
    }
    let parts: Vec<_> = rest.split('/').collect();
    if parts.len() > MAX_ASSET_PARTS || parts.iter().any(|part| {
        part.is_empty() || *part == "." || *part == ".." || part.contains(['\\', '\0', ':'])
    }) { return Err("OUT_OF_SCOPE".into()); }
    target.extend(&parts);
    let base = if target.starts_with(parent) { parent } else {
        roots.iter().find(|root| parent.starts_with(root) && target.starts_with(root)).ok_or("OUT_OF_SCOPE")?
    };
    let inside: Vec<&str> = target.strip_prefix(base).map_err(|_| "OUT_OF_SCOPE")?.iter().map(|part| part.to_str()).collect::<Option<_>>().ok_or("OUT_OF_SCOPE")?;
    if inside.is_empty() { return Err("OUT_OF_SCOPE".into()); }
    #[cfg(target_os = "macos")]
    return read_asset_from_directory(base, &inside);
    #[cfg(not(target_os = "macos"))]
    {
    if fs::canonicalize(base).map_err(|_| "NOT_FOUND")? != base { return Err("OUT_OF_SCOPE".into()); }
    let mut target = base.to_path_buf();
    for part in &inside {
        target.push(part);
        if fs::symlink_metadata(&target).map_err(|_| "NOT_FOUND")?.file_type().is_symlink() { return Err("OUT_OF_SCOPE".into()); }
    }
    read_open_image(fs::File::open(&target).map_err(|_| "OUT_OF_SCOPE")?)
    }
}

/// The bytes of an image that is already open, refused when it is not a regular file or is over the image limit.
fn read_open_image(image: fs::File) -> Result<Vec<u8>, String> {
    
    let meta = image.metadata().map_err(|_| "NOT_FOUND")?;
    if !meta.is_file() || meta.len() > MAX_IMAGE as u64 { return Err("IMAGE_TOO_LARGE".into()); }
    crate::fs::bounded_file::read_at_most(image, MAX_IMAGE as u64, "IMAGE_TOO_LARGE")
}

#[cfg(target_os = "macos")]
fn read_asset_from_directory(parent: &Path, parts: &[&str]) -> Result<Vec<u8>, String> {
    let mut directory = open_parent_directory(parent)?;
    for part in &parts[..parts.len() - 1] {
        directory = open_child(&directory, std::ffi::OsStr::new(part), libc::O_DIRECTORY)?;
    }
    let image = open_child(&directory, std::ffi::OsStr::new(parts[parts.len() - 1]), 0)?;
    read_open_image(image)
}

#[tauri::command]
pub async fn export_html(app: AppHandle, window: WebviewWindow, html: String) -> Result<Option<String>, String> {
    crate::require_workspace_window(&window)?;
    crate::pdf_export::check_page(&html)?;
    let selected = app.dialog().file().add_filter("HTML", &["html"]).blocking_save_file();
    let Some(selected) = selected else { return Ok(None); };
    let path = selected.into_path().map_err(|_| "INVALID_PATH")?;
    if !path.extension().and_then(|v| v.to_str()).is_some_and(|v| v.eq_ignore_ascii_case("html")) {
        return Err("UNSUPPORTED_FILE_TYPE".into());
    }
    let parent = fs::canonicalize(path.parent().ok_or("INVALID_PATH")?).map_err(|_| "INVALID_PATH")?;
    // The save panel has asked about replacing a file there; `write_chosen_file` never writes through a link.
    let path = parent.join(path.file_name().ok_or("INVALID_PATH")?);
    crate::fs::write_chosen_file(&path, html.into_bytes(), crate::fs::CHOSEN_FILE_TIMEOUT)?;
    Ok(Some(filename(&path)))
}

fn commit_note(store: &DocumentStore, path: &Path, bytes: &[u8]) -> Result<(), String> {
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let _write = SAVE_LOCK.lock().map_err(|_| "IO_ERROR")?;
    not_shown(store, path)?;
    commit_chosen_locked(path, bytes, &store.backups).map(|_| ())
}

/// A name the frontend may suggest for a note: one Markdown file name, no path.
fn note_name(name: &str) -> bool {
    plain_file_name(name) && name.to_ascii_lowercase().ends_with(".md")
}

/// Saves a note (an AI answer) through a save dialog that starts in the folder of the document it is about,
/// with a suggested name (T80). The user confirms or changes the place, so the path is still one a system
/// dialog granted; a file there is replaced only after the panel asked about it.
#[tauri::command]
pub async fn save_note_beside(app: AppHandle, window: WebviewWindow, store: State<'_, DocumentStore>, token: Option<String>, name: String, markdown: String) -> Result<Option<String>, String> {
    crate::require_workspace_window(&window)?;
    if markdown.len() as u64 > MAX_DOCUMENT { return Err("DOCUMENT_TOO_LARGE".into()); }
    if !note_name(&name) { return Err("INVALID_NAME".into()); }
    let mut dialog = app.dialog().file().add_filter("Markdown", &["md"]).set_file_name(&name);
    if let Some(parent) = token.and_then(|token| store.grant(&token).ok()).and_then(|grant| grant.path.parent().map(Path::to_path_buf)) { dialog = dialog.set_directory(parent); }
    let Some(selected) = dialog.blocking_save_file() else { return Ok(None); };
    let path = selected.into_path().map_err(|_| "INVALID_PATH")?;
    if !markdown_path(&path) { return Err("UNSUPPORTED_FILE_TYPE".into()); }
    let parent = fs::canonicalize(path.parent().ok_or("INVALID_PATH")?).map_err(|_| "INVALID_PATH")?;
    let path = parent.join(path.file_name().ok_or("INVALID_PATH")?);
    commit_note(&store, &path, markdown.as_bytes())?;
    Ok(Some(filename(&path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names_are_single_markdown_file_names() {
        for good in ["读书笔记-AI总结.md", "README-AI总结.MD", "a b.md"] { assert!(note_name(good), "{good}"); }
        for bad in ["", ".hidden.md", "a/b.md", "..\\b.md", "a:b.md", "note.txt", "a\nb.md"] { assert!(!note_name(bad), "{bad:?}"); }
        assert!(!note_name(&format!("{}.md", "长".repeat(120))));
    }

    #[test]
    fn same_file_matches_one_file_under_another_spelling_only() {
        let dir = sample_dir();
        let notes = dir.join("Notes.md");
        let other = dir.join("other.md");
        fs::write(&notes, "a").unwrap();
        fs::write(&other, "a").unwrap();
        assert!(same_file(&notes, &notes));
        assert!(!same_file(&notes, &other));
        assert!(!same_file(&notes, &dir.join("missing.md")));
        // A case-insensitive volume (the APFS default) reaches the same file by another case.
        let lower = dir.join("notes.md");
        if lower.exists() { assert!(same_file(&notes, &lower)); }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_is_shown_in_one_window_only() {
        let dir = sample_dir();
        let path = dir.join("note.md");
        fs::write(&path, "a").unwrap();
        let store = DocumentStore::default();
        let alive = |label: &str| label == "main" || label == "workspace-2";
        let first = open_granted_path(&store, &path).unwrap().token;
        assert_eq!(claim(&store, &first, "main", alive).unwrap().0, Claim::Claimed);
        // Opened again in the same window: that tab comes to the front.
        let again = open_granted_path(&store, &path).unwrap().token;
        assert_eq!(claim(&store, &again, "main", alive).unwrap().0, Claim::Here { token: first.clone() });
        // Opened in another window: the first window is told which tab to show.
        let elsewhere = open_granted_path(&store, &path).unwrap().token;
        assert_eq!(claim(&store, &elsewhere, "workspace-2", alive).unwrap(), (Claim::Elsewhere, Some(("main".into(), first.clone()))));
        // A window that is gone no longer holds anything.
        release_window(&store, "main");
        assert_eq!(store.grant(&first).err().as_deref(), Some("OUT_OF_SCOPE"));
        assert_eq!(claim(&store, &elsewhere, "workspace-2", alive).unwrap().0, Claim::Claimed);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_save_never_writes_over_a_file_a_tab_shows() {
        let dir = sample_dir();
        let (shown, free) = (dir.join("shown.md"), dir.join("free.md"));
        fs::write(&shown, "a").unwrap();
        let store = DocumentStore::default();
        let token = open_granted_path(&store, &shown).unwrap().token;
        // A candidate no tab holds yet does not count; once a tab shows it, it does.
        assert!(not_shown(&store, &shown).is_ok());
        hand_over(&store, &token, "workspace-2").unwrap();
        assert_eq!(not_shown(&store, &shown).err().as_deref(), Some("FILE_OPEN_ELSEWHERE"));
        let alias = dir.join("alias.md");
        fs::hard_link(&shown, &alias).unwrap();
        for path in [&alias, &shown] {
            assert_eq!(commit_note(&store, path, b"notes").unwrap_err(), "FILE_OPEN_ELSEWHERE");
        }
        assert_eq!(fs::read(&shown).unwrap(), b"a");
        assert!(not_shown(&store, &free).is_ok(), "a file that does not exist yet is free");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_open_in_another_window_is_not_removed() {
        let dir = sample_dir();
        let path = dir.join("note.md");
        fs::write(&path, "a").unwrap();
        let store = DocumentStore::default();
        let token = open_granted_path(&store, &path).unwrap().token;
        hand_over(&store, &token, "workspace-2").unwrap();
        let mut ran = false;
        assert_eq!(removing(&store, &dir, "main", || { ran = true; Ok(()) }).err().as_deref(), Some("OPEN_ELSEWHERE"));
        assert!(!ran && store.grant(&token).is_ok());
        removing(&store, &dir, "workspace-2", || Ok(())).unwrap();
        assert!(store.grant(&token).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn desktop_and_phone_trash_only_discard_the_corresponding_app_backup_after_success() {
        let dir = sample_dir();
        let store = DocumentStore::new(dir.join("app-data"));
        let first = dir.join("one.md");
        let second = dir.join("two.txt");
        let legacy = dir.join(".mino-backup-one.md-0123456789abcdef.bak");
        fs::write(&legacy, b"keep").unwrap();
        for path in [&first, &second] {
            fs::write(path, b"before").unwrap();
            commit_chosen(path, b"after", &store.backups).unwrap();
        }
        let move_out = |path: &Path| fs::rename(path, path.with_extension("trashed")).map_err(|_| "TRASH_FAILED".into());
        removing(&store, &first, "main", || move_out(&first)).unwrap();
        assert!(!store.backups.path_for(&first).exists());
        assert!(removing_for_phone(&store, &second, || Err("TRASH_FAILED".into())).is_err());
        assert_eq!(fs::read(store.backups.path_for(&second)).unwrap(), b"before");
        removing_for_phone(&store, &second, || move_out(&second)).unwrap();
        assert!(!store.backups.path_for(&second).exists());
        assert_eq!(fs::read(&legacy).unwrap(), b"keep");
        fs::remove_dir_all(dir).unwrap();
    }

    fn sample_dir() -> PathBuf {
        let dir = crate::fs::test_dir("doc-test");
        fs::canonicalize(dir).unwrap()
    }

    #[test]
    fn image_is_written_as_separate_asset_and_reference_is_replaced() {
        let dir = sample_dir();
        let png = include_bytes!("../../tests/fixtures/assets/synthetic-2x2.png").to_vec();
        let (markdown, paths) = save_assets(DocumentKind::Markdown, &dir, "before ![shot](blob:temporary) after", vec![HeldAsset {
            url: "blob:temporary".into(), mime: "image/png".into(), bytes: png.clone(),
        }]).unwrap();
        assert!(!markdown.contains("blob:"));
        let relative = paths.get("blob:temporary").unwrap();
        assert_eq!(fs::read(dir.join(relative)).unwrap(), png);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_image_never_produces_a_reference() {
        let dir = sample_dir();
        let result = save_assets(DocumentKind::Markdown, &dir, "![shot](blob:temporary)", vec![HeldAsset {
            url: "blob:temporary".into(), mime: "image/png".into(), bytes: b"not a PNG".to_vec(),
        }]);
        assert!(result.is_err());
        assert!(!dir.join("assets").exists() || fs::read_dir(dir.join("assets")).unwrap().next().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_forged_document_token_and_non_main_window_are_rejected() {
        let store = DocumentStore::default();
        assert!(matches!(store.grant("forged"), Err(code) if code == "OUT_OF_SCOPE"));
        assert!(crate::require_workspace_label("main").is_ok());
        assert!(matches!(crate::require_workspace_label("print"), Err(code) if code == "OUT_OF_SCOPE"));
    }

    #[test]
    fn asset_urls_need_a_live_key_and_stay_inside_the_grant() {
        let dir = sample_dir();
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/图 1.png"), b"pixels").unwrap();
        fs::write(dir.join("assets/page.html"), b"<script>").unwrap();
        fs::write(dir.join("outside.png"), b"outside").unwrap();
        let store = DocumentStore::default();
        let key = random_key().unwrap();
        store.grants.lock().unwrap().insert("doc-1".into(), Grant { holder: None, observed: None, path: dir.join("note.md"), revision: String::new(), stamp: None, asset_key: key.clone(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 });
        let (bytes, mime) = read_keyed_asset(&store, &format!("/{key}/assets/%E5%9B%BE%201.png"), &[]).unwrap();
        assert_eq!((bytes.as_slice(), mime), (b"pixels".as_slice(), "image/png"));
        assert!(read_keyed_asset(&store, &format!("/{key}/assets/page.html"), &[]).is_err());
        assert!(read_keyed_asset(&store, &format!("/{key}/assets/../outside.png"), &[]).is_err());
        assert!(read_keyed_asset(&store, &format!("/{key}/assets%2F..%2Foutside.png"), &[]).is_err());
        assert!(read_keyed_asset(&store, &format!("/{}/assets/%E5%9B%BE%201.png", "0".repeat(32)), &[]).is_err());
        assert!(read_keyed_asset(&store, "/doc-1/assets/%E5%9B%BE%201.png", &[]).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_image_opens_as_a_document_and_is_served_by_its_key_alone() {
        let dir = sample_dir();
        let png = [&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..], b"pixels"].concat();
        fs::write(dir.join("photo.png"), &png).unwrap();
        // The content decides: a JPEG behind `.png` is an image, text behind `.jpg` is not.
        fs::write(dir.join("really-jpeg.png"), [0xff, 0xd8, 0xff, 0xe0, 1, 2]).unwrap();
        fs::write(dir.join("fake.jpg"), b"not an image at all").unwrap();
        fs::write(dir.join("drawing.svg"), b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        let store = DocumentStore::default();
        let opened = open_granted_path(&store, &dir.join("photo.png")).unwrap();
        assert_eq!((opened.kind, opened.markdown.as_str(), opened.size, opened.revision.as_str()), ("image", "", png.len() as u64, digest(&png).as_str()));
        assert_eq!(read_keyed_asset(&store, &format!("/{}", opened.asset_key), &[]).unwrap(), (png.clone(), "image/png"));
        assert_eq!(read_keyed_asset(&store, &format!("/{}", open_granted_path(&store, &dir.join("really-jpeg.png")).unwrap().asset_key), &[]).unwrap().1, "image/jpeg");
        assert_eq!(read_keyed_asset(&store, &format!("/{}", open_granted_path(&store, &dir.join("drawing.svg")).unwrap().asset_key), &[]).unwrap().1, "image/svg+xml");
        assert_eq!(open_granted_path(&store, &dir.join("fake.jpg")).err().as_deref(), Some("UNSUPPORTED_FORMAT"));
        // Only an image grant is served this way, an unknown key is refused, and an image is read-only and has no ranges.
        fs::write(dir.join("note.md"), b"text").unwrap();
        let note = open_granted_path(&store, &dir.join("note.md")).unwrap();
        assert!(read_keyed_asset(&store, &format!("/{}", note.asset_key), &[]).is_err());
        assert!(read_keyed_asset(&store, &format!("/{}", "0".repeat(32)), &[]).is_err());
        assert!(read_keyed_asset(&store, "/", &[]).is_err());
        assert_eq!(read_range(&store.grant(&opened.token).unwrap(), 0, 4).err().as_deref(), Some("OUT_OF_SCOPE"));
        // What is on disk now is what is shown; a file that stopped being an image is not.
        fs::write(dir.join("photo.png"), b"GIF89a-new").unwrap();
        assert_eq!(read_keyed_asset(&store, &format!("/{}", opened.asset_key), &[]).unwrap(), (b"GIF89a-new".to_vec(), "image/gif"));
        fs::write(dir.join("photo.png"), b"<html>").unwrap();
        assert!(read_keyed_asset(&store, &format!("/{}", opened.asset_key), &[]).is_err());
        store.grants.lock().unwrap().remove(&opened.token);
        assert!(read_keyed_asset(&store, &format!("/{}", opened.asset_key), &[]).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn svg_beside_a_document_is_displayed_but_never_saved_or_exported() {
        let dir = sample_dir();
        fs::create_dir(dir.join("images")).unwrap();
        fs::write(dir.join("images/modules.svg"), b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        let store = DocumentStore::default();
        let key = random_key().unwrap();
        store.grants.lock().unwrap().insert("doc-1".into(), Grant { holder: None, observed: None, path: dir.join("note.md"), revision: String::new(), stamp: None, asset_key: key.clone(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 });
        let (_, mime) = read_keyed_asset(&store, &format!("/{key}/images/modules.svg"), &[]).unwrap();
        assert_eq!(mime, "image/svg+xml");
        assert_eq!(asset_mime("images/modules.svg"), None);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn unchanged_stat_skips_hashing_and_any_stat_change_rehashes() {
        let dir = sample_dir();
        let path = dir.join("entry.md");
        fs::write(&path, b"first").unwrap();
        // The revision deliberately does not match the bytes: "same" proves the file was not read.
        let grant = Grant { holder: None, observed: None, path: path.clone(), revision: "recorded".into(), stamp: stamp_of(&path), asset_key: String::new(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 };
        let (status, _) = disk_status(&grant).unwrap();
        assert_eq!((status.kind, status.revision.as_deref()), ("same", Some("recorded")));
        fs::write(&path, b"second, longer").unwrap();
        assert_eq!(disk_status(&grant).unwrap().0.kind, "changed");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_save_that_left_the_text_as_sent_does_not_send_it_back() {
        let result = |markdown: Option<String>| serde_json::to_value(SaveResult { token: "doc-1".into(), name: "a.md".into(), revision: "r".into(), markdown, asset_paths: HashMap::new(), asset_relocations: HashMap::new(), asset_key: "k".into(), kind: "markdown", encoding: "UTF-8".into() }).unwrap();
        assert!(result(None).get("markdown").is_none());
        assert_eq!(result(Some("![x](assets/image-1.png)".into()))["markdown"], "![x](assets/image-1.png)");
        // Saving without new images leaves the text as it was given; with one, the reference is rewritten.
        let dir = sample_dir();
        let (kept, paths) = save_assets(DocumentKind::Markdown, &dir, "plain text", vec![]).unwrap();
        assert_eq!((kept.as_str(), paths.len()), ("plain text", 0));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_changed_file_is_not_read_again_until_it_changes_again() {
        let dir = sample_dir();
        let path = dir.join("entry.md");
        fs::write(&path, b"changed on disk").unwrap();
        // The remembered revision deliberately does not match the bytes: getting it back proves the file was not read.
        let mut grant = Grant { holder: None, observed: Some((stamp_of(&path).unwrap(), "seen before".into())), path: path.clone(), revision: digest(b"what the tab opened"), stamp: None, asset_key: String::new(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 };
        let (status, _) = disk_status(&grant).unwrap();
        assert_eq!((status.kind, status.revision.as_deref()), ("changed", Some("seen before")));
        // Another change is read: the stat no longer matches what was remembered.
        fs::write(&path, b"changed once more, and longer").unwrap();
        let (status, stamp) = disk_status(&grant).unwrap();
        assert_eq!((status.kind, status.revision), ("changed", Some(digest(b"changed once more, and longer"))));
        // Changed back to what the tab holds: the same, whatever was remembered.
        fs::write(&path, b"what the tab opened").unwrap();
        grant.observed = Some((stamp.unwrap(), digest(b"changed once more, and longer")));
        assert_eq!(disk_status(&grant).unwrap().0.kind, "same");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn external_change_and_delete_are_detected_from_content() {
        let dir = sample_dir();
        let path = dir.join("entry.md");
        fs::write(&path, b"first").unwrap();
        let grant = Grant { holder: None, observed: None, path: path.clone(), revision: digest(b"first"), stamp: None, asset_key: String::new(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 };
        assert_eq!(disk_status(&grant).unwrap().0.kind, "same");
        fs::write(&path, b"second").unwrap();
        assert_eq!(disk_status(&grant).unwrap().0.kind, "changed");
        fs::remove_file(&path).unwrap();
        assert_eq!(disk_status(&grant).unwrap().0.kind, "deleted");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_assets_are_copied_before_new_markdown_is_committed() {
        let dir = sample_dir();
        let source_dir = dir.join("source");
        let target_dir = dir.join("target");
        fs::create_dir_all(source_dir.join("assets")).unwrap();
        fs::create_dir(&target_dir).unwrap();
        let png = include_bytes!("../../tests/fixtures/assets/synthetic-2x2.png");
        fs::write(source_dir.join("assets/image.png"), png).unwrap();
        let source = source_dir.join("note.md");
        fs::write(&source, b"![shot](assets/image.png)").unwrap();
        let target = target_dir.join("copy.md");
        copy_assets_for_copy(&source, &target, "![shot](assets/image.png)").unwrap();
        assert_eq!(fs::read(target_dir.join("assets/image.png")).unwrap(), png);
        atomic_write::commit(&target, b"![shot](assets/image.png)", None, &DocumentBackups::default()).unwrap();
        assert_eq!(fs::read(&source).unwrap(), b"![shot](assets/image.png)");
        assert_eq!(fs::read(&target).unwrap(), b"![shot](assets/image.png)");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_renames_colliding_asset_without_changing_code_text() {
        let dir = sample_dir();
        let source_dir = dir.join("source"); let target_dir = dir.join("target");
        fs::create_dir_all(source_dir.join("assets")).unwrap();
        fs::create_dir_all(target_dir.join("assets")).unwrap();
        let source = source_dir.join("note.md"); let target = target_dir.join("copy.md");
        let png = include_bytes!("../../tests/fixtures/assets/synthetic-2x2.png");
        fs::write(source_dir.join("assets/image.png"), png).unwrap();
        fs::write(target_dir.join("assets/image.png"), b"other bytes").unwrap();
        let (result, _) = copy_assets_for_copy(&source, &target, "`assets/image.png` ![x](assets/image.png)").unwrap();
        assert!(result.starts_with("`assets/image.png` ![x](assets/image-"));
        assert_eq!(fs::read(target_dir.join("assets/image.png")).unwrap(), b"other bytes");
        let new_path = markdown_images::referenced_assets(&result).pop().unwrap();
        assert_eq!(fs::read(target_dir.join(new_path)).unwrap(), png);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_copies_encoded_reference_image_and_rewrites_its_definition_on_collision() {
        let dir = sample_dir();
        let source_dir = dir.join("source"); let target_dir = dir.join("target");
        fs::create_dir_all(source_dir.join("assets")).unwrap();
        fs::create_dir_all(target_dir.join("assets")).unwrap();
        let original_name = "中文 图片#%(a).png";
        let png = include_bytes!("../../tests/fixtures/assets/synthetic-2x2.png");
        fs::write(source_dir.join("assets").join(original_name), png).unwrap();
        fs::write(target_dir.join("assets").join(original_name), b"different image").unwrap();
        let markdown = "[link][ref] ![图][pic]\n\n[ref]: https://example.org/path\n[pic]: ./assets/中文%20图片%23%25%28a%29.png \"标题\"";
        let (copied, moved) = copy_assets_for_copy(&source_dir.join("note.md"), &target_dir.join("copy.md"), markdown).unwrap();
        assert!(copied.contains("[ref]: https://example.org/path"));
        assert!(copied.contains("[pic]: assets/image-"));
        let destination = moved.get("./assets/中文%20图片%23%25%28a%29.png").unwrap();
        assert_eq!(fs::read(target_dir.join(destination)).unwrap(), png);
        assert_eq!(fs::read(target_dir.join("assets").join(original_name)).unwrap(), b"different image");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn symlinked_document_or_parent_is_out_of_scope() {
        let dir = sample_dir();
        let real = dir.join("real"); fs::create_dir(&real).unwrap();
        fs::write(real.join("note.md"), b"safe").unwrap();
        crate::fs::test_link(real.join("note.md"), dir.join("link.md")).unwrap();
        assert_eq!(validate_selected_file(&real.join("note.md")).unwrap(), fs::canonicalize(real.join("note.md")).unwrap());
        assert_eq!(validate_selected_file(&dir.join("link.md")).err().as_deref(), Some("OUT_OF_SCOPE"));
        assert_eq!(read_markdown(&dir.join("link.md")).err().as_deref(), Some("OUT_OF_SCOPE"));
        crate::fs::test_link(&real, dir.join("parent-link")).unwrap();
        assert_eq!(validate_selected_file(&dir.join("parent-link/note.md")).unwrap(), fs::canonicalize(real.join("note.md")).unwrap());
        assert_eq!(read_markdown(&dir.join("parent-link/note.md")).err().as_deref(), Some("OUT_OF_SCOPE"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn each_kind_opens_as_what_its_extension_says_and_binary_content_is_refused() {
        let dir = sample_dir();
        let store = DocumentStore::default();
        let (gbk, _, _) = encoding_rs::GB18030.encode("第一章 起点\r\n\r\n这是一个用来检查编码识别的段落，里面有中文、English words 和数字 12345。\r\n");
        fs::write(dir.join("novel.txt"), &gbk).unwrap();
        fs::write(dir.join("config.json"), "{\"name\": \"mino\"}\n").unwrap();
        fs::write(dir.join("manual.pdf"), b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\n%%EOF\n").unwrap();
        let text = open_granted_path(&store, &dir.join("novel.txt")).unwrap();
        assert_eq!((text.kind, text.encoding.as_str(), text.size), ("text", "GB18030", gbk.len() as u64));
        assert!(text.markdown.starts_with("第一章 起点\r\n"));
        assert_eq!(text.revision, digest(&gbk));
        let code = open_granted_path(&store, &dir.join("config.json")).unwrap();
        assert_eq!((code.kind, code.encoding.as_str()), ("code", "UTF-8"));
        let pdf = open_granted_path(&store, &dir.join("manual.pdf")).unwrap();
        assert_eq!((pdf.kind, pdf.markdown.as_str(), pdf.size), ("pdf", "", 35));
        assert_eq!(pdf.revision, digest(b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\n%%EOF\n"));
        assert_eq!(document_identity(&store, &pdf.token).unwrap().1, DocumentKind::Pdf);
        // The extension is supported but the content is something else.
        fs::write(dir.join("archive.txt"), b"PK\x03\x04\x00\x00\x00\x08\x00binary").unwrap();
        fs::write(dir.join("fake.pdf"), b"this is not a pdf at all").unwrap();
        fs::write(dir.join("video.ts"), [0x47, 0x40, 0x00, 0x10, 0x00, 0x00, 0xb0, 0x0d, 0x00, 0x01]).unwrap();
        for name in ["archive.txt", "fake.pdf", "video.ts"] { assert_eq!(open_granted_path(&store, &dir.join(name)).err().as_deref(), Some("UNSUPPORTED_FORMAT"), "{name}"); }
        fs::write(dir.join("letter.docx"), b"hello").unwrap();
        assert_eq!(open_granted_path(&store, &dir.join("letter.docx")).err().as_deref(), Some("UNSUPPORTED_FILE_TYPE"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_kinds_do_not_follow_links_either() {
        let dir = sample_dir();
        let real = dir.join("real"); fs::create_dir(&real).unwrap();
        fs::write(real.join("a.txt"), b"text").unwrap();
        fs::write(real.join("a.pdf"), b"%PDF-1.4\n").unwrap();
        crate::fs::test_link(real.join("a.txt"), dir.join("link.txt")).unwrap();
        crate::fs::test_link(real.join("a.pdf"), dir.join("link.pdf")).unwrap();
        crate::fs::test_link(&real, dir.join("parent-link")).unwrap();
        for name in ["link.txt", "link.pdf", "parent-link/a.txt", "parent-link/a.pdf"] { assert_eq!(read_document(&dir.join(name)).err().as_deref(), Some("OUT_OF_SCOPE"), "{name}"); }
        assert_eq!(validate_selected_file(&dir.join("link.pdf")).err().as_deref(), Some("OUT_OF_SCOPE"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pdf_is_read_in_checked_ranges() {
        let dir = sample_dir();
        let path = dir.join("manual.pdf");
        let content: Vec<u8> = b"%PDF-1.4\n".iter().copied().chain((0..5000u32).map(|index| (index % 251) as u8)).collect();
        fs::write(&path, &content).unwrap();
        let store = DocumentStore::default();
        let token = open_granted_path(&store, &path).unwrap().token;
        let grant = store.grant(&token).unwrap();
        assert_eq!(read_range(&grant, 0, 9).unwrap(), b"%PDF-1.4\n");
        assert_eq!(read_range(&grant, 100, 50).unwrap(), &content[100..150]);
        // A range past the end is cut at the end; one that starts there is refused.
        assert_eq!(read_range(&grant, 5000, 1000).unwrap(), &content[5000..]);
        assert_eq!(read_range(&grant, content.len() as u64, 1).err().as_deref(), Some("INVALID_RANGE"));
        assert_eq!(read_range(&grant, 0, 0).err().as_deref(), Some("INVALID_RANGE"));
        assert_eq!(read_range(&grant, 0, MAX_RANGE + 1).err().as_deref(), Some("INVALID_RANGE"));
        // Only a PDF grant can be read this way.
        fs::write(dir.join("note.md"), b"secret").unwrap();
        let note = open_granted_path(&store, &dir.join("note.md")).unwrap().token;
        assert_eq!(read_range(&store.grant(&note).unwrap(), 0, 6).err().as_deref(), Some("OUT_OF_SCOPE"));
        assert_eq!(store.grant("doc-unknown").err().as_deref(), Some("OUT_OF_SCOPE"));
        // The file was replaced after it was opened: nothing of the new file is returned.
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"%PDF-1.4\nanother file entirely").unwrap();
        assert_eq!(read_range(&grant, 0, 9).err().as_deref(), Some("CHANGED"));
        let (status, _) = disk_status(&grant).unwrap();
        assert_eq!(status.kind, "changed");
        {
            fs::remove_file(&path).unwrap();
            crate::fs::test_link(dir.join("note.md"), &path).unwrap();
            assert_eq!(read_range(&grant, 0, 6).err().as_deref(), Some("OUT_OF_SCOPE"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pdf_over_its_own_limit_is_refused_while_text_keeps_the_smaller_one() {
        let dir = sample_dir();
        let pdf = dir.join("big.pdf");
        fs::File::create(&pdf).unwrap().set_len(file_kinds::MAX_PDF_BYTES + 1).unwrap();
        assert_eq!(read_document(&pdf).err().as_deref(), Some("DOCUMENT_TOO_LARGE"));
        let text = dir.join("big.txt");
        fs::File::create(&text).unwrap().set_len(MAX_DOCUMENT + 1).unwrap();
        assert_eq!(read_document(&text).err().as_deref(), Some("DOCUMENT_TOO_LARGE"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saved_copies_keep_the_kind_or_become_markdown() {
        assert_eq!(target_kind(Path::new("/a/b.txt"), DocumentKind::Text), Ok(DocumentKind::Text));
        assert_eq!(target_kind(Path::new("/a/b.md"), DocumentKind::Text), Ok(DocumentKind::Markdown));
        assert_eq!(target_kind(Path::new("/a/b.yaml"), DocumentKind::Code), Ok(DocumentKind::Code));
        assert_eq!(target_kind(Path::new("/a/b.markdown"), DocumentKind::Markdown), Ok(DocumentKind::Markdown));
        for (name, source) in [("/a/b.txt", DocumentKind::Markdown), ("/a/b.json", DocumentKind::Text), ("/a/b.pdf", DocumentKind::Text), ("/a/b.pdf", DocumentKind::Pdf), ("/a/b.docx", DocumentKind::Text), ("/a/b", DocumentKind::Markdown)] {
            assert_eq!(target_kind(Path::new(name), source).err().as_deref(), Some("UNSUPPORTED_FILE_TYPE"), "{name}");
        }
        let big5 = TextEncoding { encoding: encoding_rs::BIG5, bom: false, exact: true };
        let grant = Grant { holder: None, observed: None, path: "/a/b.txt".into(), revision: String::new(), stamp: None, asset_key: String::new(), kind: DocumentKind::Text, encoding: big5 };
        assert_eq!(copy_encoding(&grant, DocumentKind::Text, None), big5);
        assert_eq!(copy_encoding(&grant, DocumentKind::Text, Some(false)), big5);
        assert_eq!(copy_encoding(&grant, DocumentKind::Text, Some(true)), TextEncoding::UTF8);
        assert_eq!(copy_encoding(&grant, DocumentKind::Markdown, None), TextEncoding::UTF8);
        for good in ["小说.txt", "config.YAML", "notes.md", "a b.log"] { assert!(text_file_name(good), "{good}"); }
        for bad in ["", "book.pdf", ".hidden.txt", "a/b.txt", "..\\b.txt", "a:b.txt", "note", "letter.docx", "a\nb.txt"] { assert!(!text_file_name(bad), "{bad:?}"); }
    }

    #[test]
    fn text_files_are_never_given_image_attachments() {
        let dir = sample_dir();
        let upload = || vec![HeldAsset { url: "blob:temporary".into(), bytes: vec![1, 2, 3], mime: "image/png".into() }];
        assert_eq!(save_assets(DocumentKind::Text, &dir, "![shot](blob:temporary)", upload()).err().as_deref(), Some("INVALID_ASSET"));
        let (text, paths) = save_assets(DocumentKind::Code, &dir, "![shot](assets/x.png) stays as typed", Vec::new()).unwrap();
        assert_eq!(text, "![shot](assets/x.png) stays as typed");
        assert!(paths.is_empty() && !dir.join("assets").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_disk_revision_is_taken_from_bytes_whatever_they_decode_to() {
        let dir = sample_dir();
        let path = dir.join("note.txt");
        fs::write(&path, [0xff, 0xfe, 0x41]).unwrap();
        // Unreadable as text, yet still comparable: a save sees a conflict rather than an encoding error.
        assert_eq!(read_document(&path).err().as_deref(), Some("INVALID_ENCODING"));
        assert_eq!(disk_revision(&path, DocumentKind::Text).unwrap(), digest(&[0xff, 0xfe, 0x41]));
        fs::remove_file(&path).unwrap();
        assert_eq!(disk_revision(&path, DocumentKind::Text).err().as_deref(), Some("NOT_FOUND"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn markdown_reader_rejects_oversized_and_invalid_utf8_files() {
        let dir = sample_dir();
        let path = dir.join("note.md");
        fs::write(&path, vec![b'a'; 11 * 1024 * 1024]).unwrap();
        assert_eq!(read_markdown(&path).unwrap().0.len(), 11 * 1024 * 1024);
        let large = fs::File::create(&path).unwrap();
        large.set_len(MAX_DOCUMENT + 1).unwrap();
        assert_eq!(read_markdown(&path).err().as_deref(), Some("DOCUMENT_TOO_LARGE"));
        fs::write(&path, [0xff, 0xfe, 0x41]).unwrap();
        assert_eq!(read_markdown(&path).err().as_deref(), Some("INVALID_ENCODING"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn selected_image_reader_uses_current_regular_file_without_following_links() {
        let dir = sample_dir();
        let image = dir.join("picture.png");
        let png = include_bytes!("../../tests/fixtures/assets/synthetic-2x2.png");
        fs::write(&image, png).unwrap();
        assert_eq!(read_selected_image_bytes(&image).unwrap(), png);
        fs::remove_file(&image).unwrap();
        crate::fs::test_link(dir.join("outside.png"), &image).unwrap();
        assert_eq!(read_selected_image_bytes(&image).err().as_deref(), Some("OUT_OF_SCOPE"));
        crate::fs::test_unlink(&image);
        let large = fs::File::create(&image).unwrap();
        large.set_len(MAX_IMAGE as u64 + 1).unwrap();
        assert_eq!(read_selected_image_bytes(&image).err().as_deref(), Some("IMAGE_TOO_LARGE"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn images_up_the_tree_or_absolute_are_read_only_inside_an_open_folder() {
        let dir = sample_dir();
        fs::create_dir_all(dir.join("posts/2024-08")).unwrap();
        fs::create_dir(dir.join("images")).unwrap();
        fs::write(dir.join("images/a.png"), b"shared").unwrap();
        fs::write(dir.join("posts/2024-08/b.png"), b"beside").unwrap();
        let grant = Grant { holder: None, observed: None, path: dir.join("posts/2024-08/note.md"), revision: String::new(), stamp: None, asset_key: String::new(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 };
        // A path from `/` names nothing on Windows, whose paths start with a drive.
        #[cfg(unix)]
        let absolute = format!("{}/images/a.png", dir.display());
        assert_eq!(read_scoped_asset(&grant, "../../images/a.png", &[]).err().as_deref(), Some("OUT_OF_SCOPE"));
        #[cfg(unix)]
        assert_eq!(read_scoped_asset(&grant, &absolute, &[]).err().as_deref(), Some("OUT_OF_SCOPE"));
        let roots = [dir.clone()];
        assert_eq!(read_scoped_asset(&grant, "../../images/a.png", &roots).unwrap(), b"shared");
        #[cfg(unix)]
        assert_eq!(read_scoped_asset(&grant, &absolute, &roots).unwrap(), b"shared");
        #[cfg(unix)]
        assert_eq!(read_scoped_asset(&grant, &format!("{}/posts/2024-08/b.png", dir.display()), &[]).unwrap(), b"beside");
        assert_eq!(read_scoped_asset(&grant, "../../../outside.png", &roots).err().as_deref(), Some("OUT_OF_SCOPE"));
        assert_eq!(read_scoped_asset(&grant, "../../images/../images/a.png", &roots).err().as_deref(), Some("OUT_OF_SCOPE"));
        // An open folder that does not hold the document lends it nothing.
        assert_eq!(read_scoped_asset(&grant, "../../images/a.png", &[dir.join("images")]).err().as_deref(), Some("OUT_OF_SCOPE"));
        crate::fs::test_link(dir.join("images"), dir.join("posts/linked")).unwrap();
        assert_eq!(read_scoped_asset(&grant, "../linked/a.png", &roots).err().as_deref(), Some("OUT_OF_SCOPE"));
        let store = DocumentStore::default();
        let key = random_key().unwrap();
        store.grants.lock().unwrap().insert("doc-1".into(), Grant { asset_key: key.clone(), ..grant });
        assert_eq!(read_keyed_asset(&store, &format!("/{key}~2/images/a.png"), &roots).unwrap().0, b"shared");
        #[cfg(unix)]
        let encoded = absolute.split('/').skip(1).map(|part| percent_encoding::utf8_percent_encode(part, percent_encoding::NON_ALPHANUMERIC).to_string()).collect::<Vec<_>>().join("/");
        #[cfg(unix)]
        assert_eq!(read_keyed_asset(&store, &format!("/{key}~/{encoded}"), &roots).unwrap().0, b"shared");
        for bad in ["~0", "~02", "~x", "~-1"] { assert!(read_keyed_asset(&store, &format!("/{key}{bad}/images/a.png"), &roots).is_err(), "{bad}"); }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn asset_reader_rejects_traversal_and_symlink_but_reads_local_image() {
        let dir = sample_dir();
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/good.png"), b"safe bytes").unwrap();
        fs::write(dir.join("outside.png"), b"outside").unwrap();
        crate::fs::test_link(dir.join("outside.png"), dir.join("assets/link.png")).unwrap();
        let grant = Grant { holder: None, observed: None, path: dir.join("note.md"), revision: String::new(), stamp: None, asset_key: String::new(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 };
        assert_eq!(read_scoped_asset(&grant, "assets/good.png", &[]).unwrap(),b"safe bytes");
        assert_eq!(read_scoped_asset(&grant, "assets/../outside.png", &[]).err().as_deref(),Some("OUT_OF_SCOPE"));
        assert_eq!(read_scoped_asset(&grant, "assets/nested/good.png", &[]).err().as_deref(),Some("NOT_FOUND"));
        fs::create_dir(dir.join("配图")).unwrap();
        fs::write(dir.join("配图/市场.png"), b"local image").unwrap();
        assert_eq!(read_scoped_asset(&grant, "配图/市场.png", &[]).unwrap(),b"local image");
        assert_eq!(read_scoped_asset(&grant, "./配图/市场.png", &[]).err().as_deref(),Some("OUT_OF_SCOPE"));
        assert_eq!(read_scoped_asset(&grant, "配图//市场.png", &[]).err().as_deref(),Some("OUT_OF_SCOPE"));
        crate::fs::test_link(dir.join("assets"), dir.join("linked-images")).unwrap();
        assert_eq!(read_scoped_asset(&grant, "linked-images/good.png", &[]).err().as_deref(),Some("OUT_OF_SCOPE"));
        assert_eq!(read_scoped_asset(&grant, "assets/link.png", &[]).err().as_deref(),Some("OUT_OF_SCOPE"));
        let large = fs::File::create(dir.join("assets/large.png")).unwrap();
        large.set_len(MAX_IMAGE as u64 + 1).unwrap();
        assert_eq!(read_scoped_asset(&grant, "assets/large.png", &[]).err().as_deref(),Some("IMAGE_TOO_LARGE"));
        drop(large);
        fs::rename(dir.join("assets"), dir.join("real-assets")).unwrap();
        crate::fs::test_link(dir.join("real-assets"), dir.join("assets")).unwrap();
        assert_eq!(read_scoped_asset(&grant, "assets/good.png", &[]).err().as_deref(),Some("OUT_OF_SCOPE"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn released_document_grant_cannot_read_old_path() {
        let dir = sample_dir();
        let path = dir.join("note.md");
        fs::write(&path, b"# note\n").unwrap();
        let store = DocumentStore::default();
        let opened = open_granted_path(&store, &path).unwrap();
        assert_eq!(draft_target(&store, &opened.token).unwrap(), path.to_string_lossy());
        store.release(&opened.token).unwrap();
        assert_eq!(draft_target(&store, &opened.token), Err("OUT_OF_SCOPE".into()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_image_name_holding_other_bytes_gets_a_numbered_neighbour() {
        let dir = sample_dir();
        let png = include_bytes!("../../tests/fixtures/assets/synthetic-2x2.png").to_vec();
        let taken = format!("image-{}.png", &digest(&png)[..24]);
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join("assets").join(&taken), b"truncated or the user's own").unwrap();
        let (markdown, paths) = save_assets(DocumentKind::Markdown, &dir, "![shot](blob:one)", vec![HeldAsset { url: "blob:one".into(), mime: "image/png".into(), bytes: png.clone() }]).unwrap();
        let relative = paths.get("blob:one").unwrap();
        assert_eq!(relative, &format!("assets/image-{}-1.png", &digest(&png)[..24]));
        assert_eq!(markdown, format!("![shot]({relative})"));
        assert_eq!(fs::read(dir.join(relative)).unwrap(), png);
        assert_eq!(fs::read(dir.join("assets").join(&taken)).unwrap(), b"truncated or the user's own");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_copy_saves_the_text_even_when_its_images_are_missing() {
        let dir = sample_dir();
        let (source_dir, target_dir) = (dir.join("source"), dir.join("target"));
        fs::create_dir(&source_dir).unwrap(); fs::create_dir(&target_dir).unwrap();
        let source = source_dir.join("note.md");
        let markdown = "![gone](assets/gone.png) ![here](assets/here.png)";
        // No `assets/` folder at all: elsewhere and in the same folder.
        assert_eq!(copy_assets_for_copy(&source, &target_dir.join("copy.md"), markdown).unwrap().0, markdown);
        assert_eq!(copy_assets_for_copy(&source, &source_dir.join("copy.md"), markdown).unwrap().0, markdown);
        assert!(!target_dir.join("assets").exists());
        // One image missing, one there: the one there is copied, the broken reference stays as it was.
        fs::create_dir(source_dir.join("assets")).unwrap();
        fs::write(source_dir.join("assets/here.png"), b"here").unwrap();
        let (copied, moved) = copy_assets_for_copy(&source, &target_dir.join("copy.md"), markdown).unwrap();
        assert_eq!((copied.as_str(), moved.len()), (markdown, 0));
        assert_eq!(fs::read(target_dir.join("assets/here.png")).unwrap(), b"here");
        assert!(!target_dir.join("assets/gone.png").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_link_or_fifo_in_place_of_a_document_is_changed_and_never_blocks() {
        let dir = sample_dir();
        let path = dir.join("entry.md");
        fs::write(&path, b"first").unwrap();
        let grant = Grant { holder: None, observed: None, path: path.clone(), revision: digest(b"first"), stamp: None, asset_key: String::new(), kind: DocumentKind::Markdown, encoding: TextEncoding::UTF8 };
        let outside = dir.join("outside.md");
        fs::write(&outside, b"first").unwrap();
        fs::remove_file(&path).unwrap();
        crate::fs::test_link(&outside, &path).unwrap();
        assert_eq!(disk_status(&grant).unwrap().0.kind, "changed", "a link is not read through, even to identical bytes");
        crate::fs::test_unlink(&path);
        #[cfg(unix)]
        {
            let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
            assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
            // Opening a FIFO for reading would wait for a writer; this returns at once.
            let (status, _) = disk_status(&grant).unwrap();
            assert_eq!((status.kind, status.revision), ("changed", None));
            assert!(read_document(&path).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_the_save_panel_confirmed_is_replaced_but_never_through_a_link() {
        let dir = sample_dir();
        let path = dir.join("chosen.md");
        let backups = DocumentBackups::new(dir.join("app-data"));
        assert_eq!(commit_chosen(&path, b"first", &backups).unwrap(), digest(b"first"));
        assert!(!dir.join("app-data").exists());
        assert_eq!(commit_chosen(&path, b"second", &backups).unwrap(), digest(b"second"));
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read(backups.path_for(&path)).unwrap(), b"first");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let outside = dir.join("outside.md");
        fs::write(&outside, b"keep").unwrap();
        let link = dir.join("link.md");
        crate::fs::test_link(&outside, &link).unwrap();
        assert_eq!(commit_chosen(&link, b"x", &backups), Err("TARGET_EXISTS".into()));
        fs::create_dir(dir.join("folder.md")).unwrap();
        assert_eq!(commit_chosen(&dir.join("folder.md"), b"x", &backups), Err("TARGET_EXISTS".into()));
        assert_eq!(fs::read(&outside).unwrap(), b"keep");
        fs::remove_dir_all(dir).unwrap();
    }
}
