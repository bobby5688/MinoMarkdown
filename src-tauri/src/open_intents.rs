use crate::documents::{DocumentStore, OpenDocument, open_granted_path, read_selected_image_bytes, validate_image, validate_selected_file};
use crate::workspace::{WorkspaceRoot, WorkspaceStore, register_workspace};
use serde::Serialize;
use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::{atomic::{AtomicU64, Ordering}, Mutex}, time::{Duration, Instant}};
use tauri::{State, WebviewWindow};

static NEXT_INTENT: AtomicU64 = AtomicU64::new(1);
/// How long a file opened from Finder or dropped waits to be taken by its window before it is forgotten: a window
/// that never asks (closed, or stuck) must not hold paths for the rest of the session.
const MAX_INTENT_AGE: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind { Document, Image, Folder }
struct Intent { path: PathBuf, kind: Kind, owner: String, at: Instant }
#[derive(Default)]
pub struct IntentStore { pending: Mutex<HashMap<String, Intent>>, queue: Mutex<HashMap<String, Vec<String>>>, recent_events: Mutex<HashMap<(String, PathBuf), Instant>> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentSummary { token: String, name: String, kind: &'static str }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageIntent { name: String, mime: &'static str, staged: String }

/// An image the editor can take in (`asset_mime`) is `Image`: dropped on a window it goes into the document in
/// front, or opens on its own when that document cannot hold it (`open_intent_document`). Every other supported
/// file, the other image formats among them, is a document.
fn kind_for(path: &Path) -> Option<Kind> {
    if mime_for(path).is_some() { Some(Kind::Image) } else { crate::file_kinds::DocumentKind::of(path).map(|_| Kind::Document) }
}
/// The same table as for images beside a document, asked by extension alone.
fn mime_for(path: &Path) -> Option<&'static str> { path.extension().and_then(|extension| extension.to_str()).and_then(crate::documents::asset_mime) }
/// The real path and what it is opened as.
fn inspect(path: &Path) -> Result<(PathBuf, Kind), String> {
    // Reject a symlink at the dropped root before resolving its canonical path.
    let metadata = fs::symlink_metadata(path).map_err(|_| "NOT_FOUND")?;
    if metadata.file_type().is_symlink() { return Err("OUT_OF_SCOPE".into()); }
    if metadata.is_dir() { return Ok((fs::canonicalize(path).map_err(|_| "NOT_FOUND")?, Kind::Folder)); }
    let validated = validate_selected_file(path)?;
    let kind = kind_for(&validated).ok_or("UNSUPPORTED_FILE_TYPE")?;
    Ok((validated, kind))
}
/// Holds a path for its window. A path gets here only from a native OS open or drop event, or the native path panel.
fn hold(store: &IntentStore, path: PathBuf, kind: Kind, owner: &str) -> Result<String, String> {
    let token = format!("intent-{}", NEXT_INTENT.fetch_add(1, Ordering::Relaxed));
    let mut pending = store.pending.lock().map_err(|_| "IO_ERROR")?;
    pending.retain(|_, intent| intent.at.elapsed() < MAX_INTENT_AGE);
    pending.insert(token.clone(), Intent { path, kind, owner: owner.into(), at: Instant::now() });
    Ok(token)
}
fn enqueue(store: &IntentStore, path: PathBuf, dropped: bool, owner: &str) -> bool {
    let Ok((path, kind)) = inspect(&path) else { return false };
    // An image opened from Finder is shown (T155); only a dropped one may go into a document.
    let kind = if kind == Kind::Image && !dropped { Kind::Document } else { kind };
    let Ok(mut recent) = store.recent_events.lock() else { return false };
    recent.retain(|_, at| at.elapsed() < Duration::from_secs(2));
    let event_key = (owner.to_owned(), path.clone());
    if recent.contains_key(&event_key) { return false }
    recent.insert(event_key, Instant::now());
    let Ok(token) = hold(store, path, kind, owner) else { return false };
    let Ok(pending) = store.pending.lock() else { return false };
    let Ok(mut queue) = store.queue.lock() else { return false };
    for tokens in queue.values_mut() { tokens.retain(|token| pending.contains_key(token)); }
    queue.retain(|_, tokens| !tokens.is_empty());
    queue.entry(owner.into()).or_default().push(token);
    true
}
pub fn enqueue_opened(store: &IntentStore, urls: &[tauri::Url], owner: &str) -> bool {
    let mut changed = false;
    for url in urls { if url.scheme() == "file" { if let Ok(path) = url.to_file_path() { changed |= enqueue(store, path, false, owner); } } }
    changed
}
pub fn enqueue_dropped(store: &IntentStore, paths: &[PathBuf], owner: &str) -> bool {
    let mut changed = false;
    for path in paths { changed |= enqueue(store, path.clone(), true, owner); }
    changed
}
/// Holds a path typed in the native panel (`open_path.rs`). It goes straight to the window that asked, so it waits in
/// no queue, and asking for the same path twice is no repeat of one event.
pub fn enqueue_typed(store: &IntentStore, path: &Path, owner: &str) -> Result<IntentSummary, String> {
    let (path, kind) = inspect(path)?;
    let kind = if kind == Kind::Image { Kind::Document } else { kind };
    Ok(summary(hold(store, path.clone(), kind, owner)?, &path, kind))
}
fn summary(token: String, path: &Path, kind: Kind) -> IntentSummary {
    IntentSummary { token, name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(), kind: match kind { Kind::Document => "document", Kind::Image => "image", Kind::Folder => "folder" } }
}
fn take_intent(store: &IntentStore, token: &str, owner: &str) -> Result<Intent, String> {
    let mut pending = store.pending.lock().map_err(|_| "IO_ERROR")?;
    if pending.get(token).is_none_or(|intent| intent.owner != owner) { return Err("OUT_OF_SCOPE".into()); }
    let intent = pending.remove(token).ok_or("OUT_OF_SCOPE")?;
    if intent.at.elapsed() >= MAX_INTENT_AGE { return Err("OUT_OF_SCOPE".into()); }
    Ok(intent)
}
#[tauri::command]
pub fn take_open_intents(window: WebviewWindow, store: State<'_, IntentStore>) -> Result<Vec<IntentSummary>, String> {
    crate::require_workspace_window(&window)?;
    let tokens = store.queue.lock().map_err(|_| "IO_ERROR")?.remove(window.label()).unwrap_or_default();
    let map = store.pending.lock().map_err(|_| "IO_ERROR")?;
    Ok(tokens.into_iter().filter_map(|token| map.get(&token).filter(|intent| intent.at.elapsed() < MAX_INTENT_AGE).map(|intent| summary(token.clone(), &intent.path, intent.kind))).collect())
}
#[tauri::command(async)]
pub fn open_intent_workspace(window: WebviewWindow, intents: State<'_, IntentStore>, workspaces: State<'_, WorkspaceStore>, token: String) -> Result<WorkspaceRoot, String> {
    crate::require_workspace_window(&window)?;
    let intent = take_intent(&intents, &token, window.label())?;
    if intent.kind != Kind::Folder { return Err("OUT_OF_SCOPE".into()); }
    let metadata = fs::symlink_metadata(&intent.path).map_err(|_| "NOT_FOUND")?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() { return Err("OUT_OF_SCOPE".into()); }
    register_workspace(&workspaces, intent.path, window.label())
}
#[tauri::command(async)]
pub fn open_intent_document(window: WebviewWindow, intents: State<'_, IntentStore>, documents: State<'_, DocumentStore>, token: String) -> Result<OpenDocument, String> {
    crate::require_workspace_window(&window)?;
    let intent = take_intent(&intents, &token, window.label())?;
    // A dropped image opens as a document when the page asks for that instead of inserting it.
    if intent.kind == Kind::Folder { return Err("OUT_OF_SCOPE".into()); }
    open_granted_path(&documents, &intent.path)
}
#[tauri::command(async)]
pub fn read_intent_image(window: WebviewWindow, intents: State<'_, IntentStore>, staging: State<'_, crate::staging::StagingStore>, token: String) -> Result<ImageIntent, String> {
    crate::require_workspace_window(&window)?;
    let intent = take_intent(&intents, &token, window.label())?;
    if intent.kind != Kind::Image { return Err("OUT_OF_SCOPE".into()); }
    let mime = mime_for(&intent.path).ok_or("INVALID_IMAGE")?;
    let bytes = read_selected_image_bytes(&intent.path)?;
    validate_image(&bytes, mime)?;
    Ok(ImageIntent { name: intent.path.file_name().unwrap_or_default().to_string_lossy().into_owned(), mime, staged: staging.put(bytes)? })
}
#[tauri::command]
pub fn discard_open_intent(window: WebviewWindow, intents: State<'_, IntentStore>, token: String) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    let _ = take_intent(&intents, &token, window.label())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_supported_files_enter_queue_and_repeats_are_deduplicated() {
        let root = crate::fs::test_dir("intents");
        let md = root.join("note.md"); let txt = root.join("bad.docx");
        fs::write(&md,b"hi").unwrap(); fs::write(&txt,b"hi").unwrap();
        // Text, source and PDF files are documents too (T81).
        for name in ["novel.txt", "config.yaml", "manual.pdf", "drawing.svg", "scan.bmp"] { assert!(kind_for(&root.join(name)) == Some(Kind::Document), "{name}"); }
        assert!(kind_for(&root.join("photo.PNG")) == Some(Kind::Image) && kind_for(&root.join("a.psd")).is_none());
        std::os::unix::fs::symlink(&md, root.join("link.md")).unwrap();
        let store = IntentStore::default();
        assert!(enqueue(&store,md.clone(),false,"main"));
        assert!(!enqueue(&store,md.clone(),false,"main"));
        assert!(!enqueue(&store,txt,false,"main"));
        assert!(!enqueue(&store,root.join("link.md"),false,"main"));
        assert_eq!(store.queue.lock().unwrap().get("main").unwrap().len(),1);
        let nested = root.join("notes"); fs::create_dir(&nested).unwrap();
        assert!(enqueue(&store,nested.clone(),true,"main"));
        assert!(!enqueue(&store,nested.clone(),true,"main"));
        std::os::unix::fs::symlink(&nested,root.join("linked-folder")).unwrap();
        assert!(!enqueue(&store,root.join("linked-folder"),true,"main"));
        assert_eq!(store.queue.lock().unwrap().get("main").unwrap().len(),2);
        // An image opened from Finder or by its path is a document to show; a dropped one may go into the document in front (T155).
        let (opened, dropped) = (root.join("opened.png"), root.join("dropped.png"));
        fs::write(&opened, b"x").unwrap(); fs::write(&dropped, b"x").unwrap();
        assert!(enqueue(&store, opened.clone(), false, "main") && enqueue(&store, dropped, true, "main"));
        let kinds: Vec<_> = store.queue.lock().unwrap().get("main").unwrap()[2..].iter().map(|token| summary(token.clone(), &opened, store.pending.lock().unwrap()[token].kind).kind).collect();
        assert_eq!(kinds, ["document", "image"]);
        assert_eq!(enqueue_typed(&store, &opened, "main").unwrap().kind, "document");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn queued_file_belongs_to_its_target_window() {
        let root = crate::fs::test_dir("intent-owner");
        let path = root.join("note.md"); fs::write(&path, b"hello").unwrap();
        let store = IntentStore::default();
        assert!(enqueue(&store, path.clone(), false, "workspace-1"));
        assert!(store.queue.lock().unwrap().get("main").is_none());
        let token = store.queue.lock().unwrap().get("workspace-1").unwrap()[0].clone();
        assert!(take_intent(&store, &token, "main").is_err());
        assert!(take_intent(&store, &token, "workspace-1").is_ok());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn an_intent_no_window_takes_expires() {
        let root = crate::fs::test_dir("intent-age");
        let (old, new) = (root.join("old.md"), root.join("new.md"));
        fs::write(&old, b"old").unwrap(); fs::write(&new, b"new").unwrap();
        let store = IntentStore::default();
        assert!(enqueue(&store, old, false, "workspace-1"));
        let stale = store.queue.lock().unwrap().get("workspace-1").unwrap()[0].clone();
        let Some(long_ago) = Instant::now().checked_sub(MAX_INTENT_AGE + Duration::from_secs(1)) else { return };
        store.pending.lock().unwrap().get_mut(&stale).unwrap().at = long_ago;
        // The next event clears it, from the pending map and from its window's queue.
        assert!(enqueue(&store, new, false, "main"));
        assert!(store.pending.lock().unwrap().get(&stale).is_none());
        assert!(store.queue.lock().unwrap().get("workspace-1").is_none());
        assert!(take_intent(&store, &stale, "workspace-1").is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
