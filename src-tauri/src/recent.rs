use crate::{documents::{DocumentStore, OpenDocument, draft_target, open_granted_path, validate_selected_file}, fs::app_data::{load_record, record_path, save_record}, workspace::{WorkspaceStore, WorkspaceRoot, workspace_path, register_workspace}};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::{Path, PathBuf}, sync::Mutex, time::{SystemTime, UNIX_EPOCH}};
use tauri::{AppHandle, Manager, State, WebviewWindow};

static RECENT_LOCK: Mutex<()> = Mutex::new(());
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecentEntry { path: String, kind: String, last_opened: u64 }
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecentFile { schema_version: u32, entries: Vec<RecentEntry> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentSummary { id: String, name: String, kind: String, available: bool, last_opened: u64 }

/// The most each record may hold on disk.
const RECENT_LIMIT: u64 = 64 * 1024;
const SESSION_LIMIT: u64 = 256 * 1024;
fn storage(app: &AppHandle) -> Result<PathBuf, String> { record_path(app, "recent.json") }
#[cfg(target_os = "macos")]
fn note_system_recent(app: &AppHandle, path: PathBuf) {
    let _ = app.run_on_main_thread(move || {
        let Some(mtm) = objc2::MainThreadMarker::new() else { return; };
        let controller = objc2_app_kit::NSDocumentController::sharedDocumentController(mtm);
        let name = objc2_foundation::NSString::from_str(&path.to_string_lossy());
        let url = objc2_foundation::NSURL::fileURLWithPath(&name);
        controller.noteNewRecentDocumentURL(&url);
    });
}
pub struct RecentMenu(pub tauri::menu::Submenu<tauri::Wry>);

/// Rebuilds File > Open Recent. Item ids carry the recent id, never a path.
pub fn refresh_menu(app: &AppHandle) {
    let Ok(file) = storage(app) else { return };
    let items = summaries(load(&file));
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        use tauri::menu::{IsMenuItem, MenuItem};
        let menu = handle.state::<RecentMenu>();
        if let Ok(existing) = menu.0.items() { for item in existing { let _ = menu.0.remove(&item); } }
        let english = crate::native_menu::english();
        if items.is_empty() {
            if let Ok(item) = MenuItem::with_id(&handle, "no-recent", crate::native_menu::label("no-recent", english), false, None::<&str>) { let _ = menu.0.append(&item as &dyn IsMenuItem<tauri::Wry>); }
            return;
        }
        for entry in items {
            if let Ok(item) = MenuItem::with_id(&handle, format!("recent:{}:{}", entry.kind, entry.id), &entry.name, entry.available, None::<&str>) { let _ = menu.0.append(&item as &dyn IsMenuItem<tauri::Wry>); }
        }
    });
}

fn hash(bytes: &[u8]) -> String { crate::fs::sha256_hex(bytes) }
fn id_for(entry: &RecentEntry) -> String { hash(format!("{}:{}", entry.kind, entry.path).as_bytes())[..24].into() }
fn load(path: &Path) -> RecentFile {
    load_record::<RecentFile>(path, RECENT_LIMIT).filter(|record| record.schema_version == 1).unwrap_or(RecentFile { schema_version: 1, entries: vec![] })
}
fn remember_at(path: &Path, target: &Path, kind: &str) -> Result<(), String> {
    let Some(target) = target.to_str() else { return Ok(()); };
    let _lock = RECENT_LOCK.lock().map_err(|_| "IO_ERROR")?;
    let mut record = load(path);
    let last_opened = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| "IO_ERROR")?.as_secs();
    if let Some(entry) = record.entries.iter_mut().find(|entry| entry.path == target && entry.kind == kind) {
        entry.last_opened = last_opened;
    } else {
        record.entries.insert(0, RecentEntry { path: target.into(), kind: kind.into(), last_opened });
    }
    record.entries.truncate(20);
    save_record(path, &record, RECENT_LIMIT)
}
fn summaries(record: RecentFile) -> Vec<RecentSummary> {
    record.entries.into_iter().filter(|entry| entry.kind == "file" || entry.kind == "folder").map(|entry| {
        let path = Path::new(&entry.path);
        let available = fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && if entry.kind == "file" { m.is_file() } else { m.is_dir() });
        RecentSummary { id: id_for(&entry), name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| entry.path.clone()), kind: entry.kind, available, last_opened: entry.last_opened }
    }).collect()
}
fn find(app: &AppHandle, id: &str, kind: &str) -> Result<RecentEntry, String> {
    load(&storage(app)?).entries.into_iter().find(|entry| entry.kind == kind && id_for(entry) == id).ok_or("NOT_FOUND".into())
}
#[tauri::command(async)]
pub fn remember_recent_document(app: AppHandle, window: WebviewWindow, documents: State<'_, DocumentStore>, token: String) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    let path = PathBuf::from(draft_target(&documents, &token)?);
    remember_at(&storage(&app)?, &path, "file")?;
    refresh_menu(&app);
    #[cfg(target_os = "macos")]
    note_system_recent(&app, path);
    Ok(())
}
#[tauri::command(async)]
pub fn remember_recent_workspace(app: AppHandle, window: WebviewWindow, workspaces: State<'_, WorkspaceStore>, token: String) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    remember_at(&storage(&app)?, &workspace_path(&workspaces, &token)?, "folder")?;
    refresh_menu(&app);
    Ok(())
}
#[tauri::command(async)]
pub fn choose_recent_file(app: AppHandle, window: WebviewWindow, documents: State<'_, DocumentStore>, id: String) -> Result<Option<OpenDocument>, String> {
    crate::require_workspace_window(&window)?;
    let entry = find(&app, &id, "file")?;
    let path = validate_selected_file(Path::new(&entry.path))?;
    Ok(Some(open_granted_path(&documents, &path)?))
}
#[tauri::command(async)]
pub fn choose_recent_workspace(app: AppHandle, window: WebviewWindow, workspaces: State<'_, WorkspaceStore>, id: String) -> Result<Option<WorkspaceRoot>, String> {
    crate::require_workspace_window(&window)?;
    let entry = find(&app, &id, "folder")?;
    let path = PathBuf::from(entry.path);
    let meta = fs::symlink_metadata(&path).map_err(|_| "NOT_FOUND")?;
    if meta.file_type().is_symlink() || !meta.is_dir() { return Err("OUT_OF_SCOPE".into()); }
    Ok(Some(register_workspace(&workspaces, path, window.label())?))
}

const MAX_SESSION_TABS: usize = 20;
#[derive(Serialize, Deserialize, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
struct SessionRecord { schema_version: u32, paths: Vec<String>, active: Option<usize> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoredSession { documents: Vec<OpenDocument>, active: Option<usize>, missing: usize }

fn session_storage(app: &AppHandle) -> Result<PathBuf, String> { record_path(app, "session.json") }
fn load_session(path: &Path) -> SessionRecord {
    load_record::<SessionRecord>(path, SESSION_LIMIT).filter(|record| record.schema_version == 1).unwrap_or_default()
}
fn write_session(path: &Path, record: &SessionRecord) -> Result<(), String> {
    let _lock = RECENT_LOCK.lock().map_err(|_| "IO_ERROR")?;
    save_record(path, record, SESSION_LIMIT)
}
/// Keeps only tabs that can reopen, with `active` still pointing at the same tab. Open or repeated paths don't count as missing.
fn session_plan(record: SessionRecord, open: &HashSet<PathBuf>) -> (Vec<PathBuf>, Option<usize>, usize) {
    let (mut paths, mut active, mut missing, mut seen) = (Vec::new(), None, 0, open.clone());
    for (index, stored) in record.paths.into_iter().take(MAX_SESSION_TABS).enumerate() {
        match validate_selected_file(Path::new(&stored)) {
            Ok(path) if !seen.insert(path.clone()) => {}
            Ok(path) => { if record.active == Some(index) { active = Some(paths.len()); } paths.push(path); }
            Err(_) => missing += 1,
        }
    }
    (paths, active, missing)
}
/// Only the main window has a session to restore. The frontend sends tokens, so it can't add a path of its own.
#[tauri::command(async)]
pub fn remember_session(app: AppHandle, window: WebviewWindow, documents: State<'_, DocumentStore>, tokens: Vec<String>, active: Option<usize>) -> Result<(), String> {
    if window.label() != "main" { return Err("OUT_OF_SCOPE".into()); }
    let mut record = SessionRecord { schema_version: 1, paths: Vec::new(), active: None };
    for (index, token) in tokens.iter().take(MAX_SESSION_TABS).enumerate() {
        let Ok(path) = draft_target(&documents, token) else { continue };
        if active == Some(index) { record.active = Some(record.paths.len()); }
        record.paths.push(path);
    }
    write_session(&session_storage(&app)?, &record)
}
#[tauri::command(async)]
pub fn restore_session(app: AppHandle, window: WebviewWindow, documents: State<'_, DocumentStore>, open_tokens: Vec<String>) -> Result<RestoredSession, String> {
    if window.label() != "main" { return Err("OUT_OF_SCOPE".into()); }
    let open = open_tokens.iter().filter_map(|token| draft_target(&documents, token).ok()).map(PathBuf::from).collect::<HashSet<_>>();
    let (paths, planned, mut missing) = session_plan(load_session(&session_storage(&app)?), &open);
    let mut restored = Vec::with_capacity(paths.len());
    let mut active = None;
    for (index, path) in paths.iter().enumerate() {
        match open_granted_path(&documents, path) {
            Ok(document) => { if planned == Some(index) { active = Some(restored.len()); } restored.push(document); }
            Err(_) => missing += 1,
        }
    }
    Ok(RestoredSession { documents: restored, active, missing })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrupt_or_unknown_session_records_restore_nothing() {
        let dir = crate::fs::test_dir("session-bad"); let file = dir.join("session.json");
        fs::write(&file, b"not json").unwrap();
        assert_eq!(load_session(&file), SessionRecord::default());
        fs::write(&file, br#"{"schemaVersion":9,"paths":["/tmp/a.md"],"active":0}"#).unwrap();
        assert_eq!(load_session(&file), SessionRecord::default());
        let record = SessionRecord { schema_version: 1, paths: vec!["/tmp/a.md".into()], active: Some(0) };
        write_session(&file, &record).unwrap();
        assert_eq!(load_session(&file), record);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn session_plan_skips_missing_and_open_files_and_keeps_the_active_tab() {
        let dir = crate::fs::test_dir("session-plan");
        let (first, second, third) = (dir.join("first.md"), dir.join("second.md"), dir.join("third.md"));
        for path in [&first, &second, &third] { fs::write(path, b"x").unwrap(); }
        let paths = [first.clone(), dir.join("gone.md"), second.clone(), third.clone()].map(|path| path.to_string_lossy().into_owned()).to_vec();
        let (plan, active, missing) = session_plan(SessionRecord { schema_version: 1, paths: paths.clone(), active: Some(3) }, &HashSet::from([second.clone()]));
        assert_eq!(plan, vec![first.clone(), third.clone()]);
        assert_eq!((active, missing), (Some(1), 1));
        let (_, active, missing) = session_plan(SessionRecord { schema_version: 1, paths, active: Some(1) }, &HashSet::new());
        assert_eq!((active, missing), (None, 1));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn session_plan_rejects_links() {
        let dir = crate::fs::test_dir("session-link");
        fs::write(dir.join("real.md"), b"x").unwrap();
        crate::fs::test_link(dir.join("real.md"), dir.join("link.md")).unwrap();
        let (plan, _, missing) = session_plan(SessionRecord { schema_version: 1, paths: vec![dir.join("link.md").to_string_lossy().into_owned()], active: None }, &HashSet::new());
        assert!(plan.is_empty());
        assert_eq!(missing, 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn corrupt_recent_file_recovers_without_granting_paths() {
        let dir = crate::fs::test_dir("recent"); let file = dir.join("recent.json");
        fs::write(&file,b"not json").unwrap();
        assert!(load(&file).entries.is_empty());
        let note = dir.join("note.md"); fs::write(&note,b"hi").unwrap();
        remember_at(&file,&note,"file").unwrap();
        let items = summaries(load(&file));
        assert_eq!(items.len(),1); assert!(items[0].available);
        assert!(!items[0].id.contains("note"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn opening_an_existing_recent_item_keeps_manual_order() {
        let dir = crate::fs::test_dir("recent-order"); let file = dir.join("recent.json");
        let first = dir.join("first.md"); let second = dir.join("second.md");
        fs::write(&first, b"one").unwrap(); fs::write(&second, b"two").unwrap();
        remember_at(&file, &first, "file").unwrap();
        remember_at(&file, &second, "file").unwrap();
        remember_at(&file, &first, "file").unwrap();
        let entries = load(&file).entries;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, second.to_str().unwrap());
        assert_eq!(entries[1].path, first.to_str().unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn linked_recent_record_is_ignored() {
        let dir = crate::fs::test_dir("recent-link");
        fs::write(dir.join("outside.json"), br#"{"schemaVersion":1,"entries":[{"path":"/tmp/secret.md","kind":"file","lastOpened":1}]}"#).unwrap();
        crate::fs::test_link(dir.join("outside.json"), dir.join("recent.json")).unwrap();
        assert!(load(&dir.join("recent.json")).entries.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }
}
