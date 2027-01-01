use crate::{
    documents::{reading_document, DocumentStore, PATHS},
    fs::{
        app_data::{record_path, save_record},
        bounded_file::read_canonical_parent,
    },
};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Mutex};
use tauri::{AppHandle, State, WebviewWindow};

static WRITE: Mutex<()> = Mutex::new(());
const POSITIONS: &str = "markdown-positions.json";
const SIZE: u64 = 512 * 1024;

#[derive(Serialize, Deserialize, Default)]
struct Table<T> {
    version: u8,
    rows: Vec<(String, T)>,
}

fn read<T: serde::de::DeserializeOwned>(path: &Path, limit: u64) -> Result<Table<T>, String> {
    if std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(Table {
            version: 1,
            rows: Vec::new(),
        });
    }
    let bytes = read_canonical_parent(path, limit).map_err(|_| "READING_RECORD")?;
    serde_json::from_slice::<Table<T>>(&bytes)
        .ok()
        .filter(|r| r.version == 1)
        .ok_or("READING_RECORD".into())
}

fn key(path: &Path) -> String {
    crate::fs::sha256_hex(path.to_string_lossy().as_bytes())
}

impl<T> Table<T> {
    fn get(&self, id: &str) -> Option<&T> {
        self.rows.iter().find(|r| r.0 == id).map(|r| &r.1)
    }

    fn put(&mut self, id: String, value: T) {
        self.rows.retain(|r| r.0 != id);
        self.rows.insert(0, (id, value));
    }

    fn relocate(&mut self, old: &Path, new: &Path) -> bool {
        let mut changed = false;
        if self.rows.is_empty() {
            return false;
        }
        crate::fs::visit_files(new, |path| {
            if let Some(before) = crate::documents::moved_path(path, new, old) {
                let target = key(path);
                if self.get(&target).is_some() {
                    return;
                }
                let from = key(&before);
                if let Some(row) = self.rows.iter_mut().find(|r| r.0 == from) {
                    row.0 = target;
                    changed = true;
                }
            }
        });
        changed
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Place {
    digest: String,
    section: String,
    before: String,
    after: String,
    offset: f64,
    within: f64,
}

fn hash_ok(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Place {
    fn valid(&self) -> bool {
        hash_ok(&self.digest)
            && hash_ok(&self.section)
            && (self.before.is_empty() || hash_ok(&self.before))
            && (self.after.is_empty() || hash_ok(&self.after))
            && (0.0..=1.0).contains(&self.offset)
            && (0.0..=1.0).contains(&self.within)
    }
}

#[tauri::command(async)]
pub fn reading_position(
    app: AppHandle,
    window: WebviewWindow,
    store: State<'_, DocumentStore>,
    token: String,
) -> Result<Option<Place>, String> {
    crate::require_workspace_window(&window)?;
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let (path, _) = reading_document(&store, &token, window.label())?;
    Ok(read::<Place>(&record_path(&app, POSITIONS)?, SIZE)?
        .get(&key(&path))
        .filter(|p| p.valid())
        .cloned())
}

#[tauri::command(async)]
pub fn save_position(
    app: AppHandle,
    window: WebviewWindow,
    store: State<'_, DocumentStore>,
    token: String,
    place: Place,
) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    if !place.valid() {
        return Err("INVALID_POSITION".into());
    }
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let (path, _) = reading_document(&store, &token, window.label())?;
    let _guard = WRITE.lock().map_err(|_| "IO_ERROR")?;
    let file = record_path(&app, POSITIONS)?;
    let mut table = read::<Place>(&file, SIZE)?;
    table.put(key(&path), place);
    table.rows.truncate(500);
    save_record(&file, &table, SIZE)
}

pub fn relocate(app: &AppHandle, old: &Path, new: &Path) {
    let Ok(_guard) = WRITE.lock() else { return };
    let _ = relocate_shelf(app, old, new);
    migrate::<Notebook>(app, NOTES, NOTES_SIZE, old, new);
    migrate::<Place>(app, POSITIONS, SIZE, old, new);
}

fn migrate<T: Serialize + serde::de::DeserializeOwned>(
    app: &AppHandle,
    name: &str,
    size: u64,
    old: &Path,
    new: &Path,
) {
    let Ok(file) = record_path(app, name) else {
        return;
    };
    if let Ok(mut table) = read::<T>(&file, size) {
        if table.relocate(old, new) {
            let _ = save_record(&file, &table, size);
        }
    }
}

const NOTES: &str = "markdown-annotations.json";
const NOTES_SIZE: u64 = 32 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
struct Choice {
    index: u32,
    start: u32,
    revision: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Annotation {
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<Choice>,
    id: String,
    color: String,
    note: String,
    title: String,
    created: u64,
    digest: String,
    section: String,
    before: String,
    after: String,
    quote: String,
    left: String,
    right: String,
}

impl Annotation {
    fn valid(&self) -> bool {
        self.position
            .as_ref()
            .is_none_or(|p| p.revision.len() <= 128)
            && !self.id.is_empty()
            && self.id.len() <= 64
            && self.note.len() <= 65536
            && self.title.len() <= 8192
            && !self.quote.trim().is_empty()
            && self.quote.len() <= 16384
            && self.left.len() <= 128
            && self.right.len() <= 128
            && matches!(self.color.as_str(), "yellow" | "green" | "blue" | "pink")
            && hash_ok(&self.digest)
            && hash_ok(&self.section)
            && (self.before.is_empty() || hash_ok(&self.before))
            && (self.after.is_empty() || hash_ok(&self.after))
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Notebook {
    revision: String,
    generation: u64,
    items: Vec<Annotation>,
}

#[derive(Serialize)]
pub struct NoteView {
    generation: u64,
    changed: bool,
    items: Vec<Annotation>,
}

fn notes(
    file: &Path,
    id: String,
    revision: String,
    confirm: bool,
    update: Option<(u64, Vec<Annotation>)>,
) -> Result<NoteView, String> {
    let mut table = read::<Notebook>(file, NOTES_SIZE)?;
    let previous = table.get(&id);
    let generation = previous.map_or(0, |b| b.generation);
    let changed = previous.is_some_and(|b| b.revision != revision && !b.items.is_empty());
    if changed && !confirm {
        return Err("CONFIRM_DOCUMENT".into());
    }
    if let Some((expected, items)) = update {
        if generation != expected {
            return Err("CONFLICT".into());
        }
        let mut ids = std::collections::HashSet::new();
        if items.len() > 2000 || items.iter().any(|n| !n.valid() || !ids.insert(&n.id)) {
            return Err("INVALID_ANNOTATION".into());
        }
        let generation = generation.checked_add(1).ok_or("CONFLICT")?;
        table.put(
            id,
            Notebook {
                revision,
                generation,
                items: items.clone(),
            },
        );
        save_record(file, &table, NOTES_SIZE)?;
        Ok(NoteView {
            generation,
            changed: false,
            items,
        })
    } else {
        Ok(NoteView {
            generation,
            changed,
            items: previous.map_or_else(Vec::new, |b| b.items.clone()),
        })
    }
}

#[tauri::command(async)]
pub fn reading_notes(
    app: AppHandle,
    window: WebviewWindow,
    store: State<'_, DocumentStore>,
    token: String,
    confirm: bool,
    generation: Option<u64>,
    items: Option<Vec<Annotation>>,
) -> Result<NoteView, String> {
    crate::require_workspace_window(&window)?;
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let (path, revision) = reading_document(&store, &token, window.label())?;
    let _guard = WRITE.lock().map_err(|_| "IO_ERROR")?;
    let update = match (generation, items) {
        (None, None) => None,
        (Some(g), Some(v)) => Some((g, v)),
        _ => return Err("INVALID_ANNOTATION".into()),
    };
    notes(
        &record_path(&app, NOTES)?,
        key(&path),
        revision,
        confirm,
        update,
    )
}

const SHELF: &str = "reading-shelf.json";
const SHELF_SIZE: u64 = 4 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize, Default)]
struct Volume {
    path: std::path::PathBuf,
    revision: String,
    favorite: bool,
    finished: bool,
    seconds: u64,
    opened: u64,
    appearance: Option<Appearance>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Appearance {
    size: u8,
    line: String,
    theme: String,
}

#[derive(Serialize)]
pub struct ShelfItem {
    id: String,
    name: String,
    available: bool,
    favorite: bool,
    finished: bool,
    seconds: u64,
    opened: u64,
    appearance: Option<Appearance>,
    progress: f64,
}

fn shelf_item(id: &str, volume: &Volume, positions: &Table<Place>) -> ShelfItem {
    ShelfItem {
        id: id.to_owned(),
        name: volume
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        available: std::fs::symlink_metadata(&volume.path)
            .is_ok_and(|m| m.is_file() && !m.is_symlink()),
        favorite: volume.favorite,
        finished: volume.finished,
        seconds: volume.seconds,
        opened: volume.opened,
        appearance: volume.appearance.clone(),
        progress: positions
            .get(id)
            .filter(|p| p.valid())
            .map_or(0.0, |p| p.offset),
    }
}

#[tauri::command(async)]
pub fn reading_shelf(app: AppHandle, window: WebviewWindow) -> Result<Vec<ShelfItem>, String> {
    crate::require_workspace_window(&window)?;
    let rows = read::<Volume>(&record_path(&app, SHELF)?, SHELF_SIZE)?;
    let positions = read::<Place>(&record_path(&app, POSITIONS)?, SIZE).unwrap_or_else(|_| Table {
        version: 1,
        rows: vec![],
    });
    Ok(rows
        .rows
        .iter()
        .map(|(id, v)| shelf_item(id, v, &positions))
        .collect())
}

fn visit(
    table: &mut Table<Volume>,
    path: std::path::PathBuf,
    revision: String,
    now: u64,
) -> String {
    let id = key(&path);
    let mut volume = table.get(&id).cloned().unwrap_or_default();
    volume.opened = now;
    volume.path = path;
    volume.revision = revision;
    table.put(id.clone(), volume);
    if table.rows.len() > 500 {
        if let Some(i) = table
            .rows
            .iter()
            .rposition(|(_, v)| !v.favorite && !v.finished && v.appearance.is_none())
        {
            if i > 0 {
                table.rows.remove(i);
            }
        }
    }
    id
}

#[tauri::command(async)]
pub fn visit_book(
    app: AppHandle,
    window: WebviewWindow,
    store: State<'_, DocumentStore>,
    token: String,
) -> Result<ShelfItem, String> {
    crate::require_workspace_window(&window)?;
    let _paths = PATHS.read().map_err(|_| "IO_ERROR")?;
    let (path, revision) = reading_document(&store, &token, window.label())?;
    let _guard = WRITE.lock().map_err(|_| "IO_ERROR")?;
    let file = record_path(&app, SHELF)?;
    let mut rows = read::<Volume>(&file, SHELF_SIZE)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let id = visit(&mut rows, path, revision, now);
    save_record(&file, &rows, SHELF_SIZE)?;
    Ok(shelf_item(
        &id,
        &rows.rows[0].1,
        &Table {
            version: 1,
            rows: vec![],
        },
    ))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ShelfAction {
    Remove,
    Reset,
    Favorite { value: bool },
    Finish { value: bool },
    Time { seconds: u64 },
    Style { value: Option<Appearance> },
}

#[tauri::command(async)]
pub fn update_book(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
    action: ShelfAction,
) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    let _guard = WRITE.lock().map_err(|_| "IO_ERROR")?;
    let file = record_path(&app, SHELF)?;
    let mut rows = read::<Volume>(&file, SHELF_SIZE)?;
    let (_, item) = rows
        .rows
        .iter_mut()
        .find(|row| row.0 == id)
        .ok_or("NOT_FOUND")?;
    match action {
        ShelfAction::Remove => rows.rows.retain(|row| row.0 != id),
        ShelfAction::Reset => {
            let file = record_path(&app, POSITIONS)?;
            let mut positions = read::<Place>(&file, SIZE)?;
            positions.rows.retain(|row| row.0 != id);
            return save_record(&file, &positions, SIZE);
        }
        ShelfAction::Favorite { value } => item.favorite = value,
        ShelfAction::Finish { value } => item.finished = value,
        ShelfAction::Time { seconds } => {
            item.seconds = item.seconds.saturating_add(seconds.min(120))
        }
        ShelfAction::Style { value } => {
            if value.as_ref().is_some_and(|v| {
                !(12..=40).contains(&v.size)
                    || !matches!(v.line.as_str(), "compact" | "comfortable" | "relaxed")
                    || v.theme.len() > 48
            }) {
                return Err("INVALID_STYLE".into());
            }
            item.appearance = value;
        }
    }
    save_record(&file, &rows, SHELF_SIZE)
}

fn reopen(
    store: &DocumentStore,
    rows: &Table<Volume>,
    id: &str,
) -> Result<crate::documents::OpenDocument, String> {
    let item = rows.get(id).ok_or("NOT_FOUND")?;
    let path = crate::documents::validate_selected_file(&item.path)?;
    if key(&path) != id {
        return Err("OUT_OF_SCOPE".into());
    }
    let opened = crate::documents::open_granted_path(store, &path)?;
    if opened.kind != "markdown" || opened.revision != item.revision {
        store.release(&opened.token)?;
        return Err("RESELECT_FILE".into());
    }
    Ok(opened)
}

#[tauri::command(async)]
pub fn open_book(
    app: AppHandle,
    window: WebviewWindow,
    store: State<'_, DocumentStore>,
    id: String,
) -> Result<crate::documents::OpenDocument, String> {
    crate::require_workspace_window(&window)?;
    reopen(&store, &read(&record_path(&app, SHELF)?, SHELF_SIZE)?, &id)
}

fn relocate_shelf(app: &AppHandle, old: &Path, new: &Path) -> Result<(), String> {
    let file = record_path(app, SHELF)?;
    let mut rows = read::<Volume>(&file, SHELF_SIZE)?;
    let mut changed = false;
    for i in 0..rows.rows.len() {
        if let Some(next) = crate::documents::moved_path(&rows.rows[i].1.path, old, new) {
            let id = key(&next);
            if rows.get(&id).is_some() {
                continue;
            }
            rows.rows[i].0 = id;
            rows.rows[i].1.path = next;
            changed = true;
        }
    }
    if changed {
        save_record(&file, &rows, SHELF_SIZE)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_keeps_favorites_without_recent_entries_and_checks_revision() {
        let dir = crate::fs::test_dir("reading-shelf");
        let path = dir.join("first.md");
        std::fs::write(&path, "chapter").unwrap();
        let store = DocumentStore::default();
        let mut rows = Table {
            version: 1,
            rows: vec![],
        };
        let id = visit(
            &mut rows,
            path.clone(),
            crate::fs::sha256_hex(b"chapter"),
            0,
        );
        rows.rows[0].1.favorite = true;
        for i in 1..=505 {
            visit(
                &mut rows,
                dir.join(i.to_string()).join("first.md"),
                "x".into(),
                i,
            );
        }
        assert_eq!(rows.rows.len(), 500);
        assert!(rows.get(&id).unwrap().favorite);
        assert!(reopen(&store, &rows, "fake").is_err());
        assert!(reopen(&store, &rows, &id).is_ok());
        std::fs::write(&path, "changed").unwrap();
        assert_eq!(
            reopen(&store, &rows, &id).err().as_deref(),
            Some("RESELECT_FILE")
        );
        std::fs::remove_dir_all(dir).unwrap();
        assert!(reopen(&store, &rows, &id).is_err());
    }

    #[test]
    fn notes_detect_stale_writers_reused_paths_and_invalid_records() {
        let dir = crate::fs::test_dir("notes");
        let file = dir.join(NOTES);
        let item = Annotation {
            position: None,
            id: "x".into(),
            color: "green".into(),
            quote: "中文".into(),
            title: "".into(),
            note: "note".into(),
            created: 1,
            digest: "1".repeat(16),
            section: "2".repeat(16),
            before: "".into(),
            after: "".into(),
            left: "".into(),
            right: "".into(),
        };
        let write = |generation, items| {
            notes(
                &file,
                "a".into(),
                "v".into(),
                false,
                Some((generation, items)),
            )
        };
        assert_eq!(write(0, vec![item.clone()]).unwrap().generation, 1);
        let before = std::fs::read(&file).unwrap();
        assert!(write(0, vec![]).is_err());
        assert!(write(1, vec![item.clone(), item.clone()]).is_err());
        assert!(write(1, vec![item; 2001]).is_err());
        assert!(notes(&file, "a".into(), "other".into(), false, None).is_err());
        assert!(
            notes(&file, "a".into(), "other".into(), true, None)
                .unwrap()
                .changed
        );
        assert!(notes(&file, "copy".into(), "v".into(), false, None)
            .unwrap()
            .items
            .is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(write(1, vec![]).unwrap().items.is_empty());
        std::fs::write(&file, "damaged").unwrap();
        assert!(write(0, vec![]).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"damaged");
        assert!(notes(&dir, "x".into(), "v".into(), false, Some((0, vec![]))).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn progress_requires_a_token_and_valid_fractions() {
        assert!(reading_document(&DocumentStore::default(), "unknown", "main").is_err());
        let mut p = Place {
            digest: "a".repeat(16),
            section: "b".repeat(16),
            before: String::new(),
            after: String::new(),
            offset: 1.0,
            within: 0.1,
        };
        assert!(p.valid());
        p.offset = 1.1;
        assert!(!p.valid());
        p.within = f64::NAN;
        p.offset = 0.0;
        assert!(!p.valid());
    }

    #[test]
    fn damaged_or_newer_records_are_not_replaced_and_moves_follow_parents() {
        let dir = crate::fs::test_dir("reading-migration");
        let file = dir.join(POSITIONS);
        let mut table = read::<u32>(&file, SIZE).unwrap();
        table.put(key(&dir.join("old/book.md")), 3);
        let new = dir.join("new");
        std::fs::create_dir(&new).unwrap();
        std::fs::write(new.join("book.md"), "test").unwrap();
        assert!(table.relocate(&dir.join("old"), &new));
        assert_eq!(table.get(&key(&new.join("book.md"))), Some(&3));
        table.put(key(&dir.join("old/book.md")), 7);
        assert!(!table.relocate(&dir.join("old"), &new));
        assert_eq!(table.get(&key(&dir.join("old/book.md"))), Some(&7));
        assert_eq!(table.get(&key(&new.join("book.md"))), Some(&3));
        std::fs::write(&file, "invalid").unwrap();
        assert!(read::<u32>(&file, SIZE).is_err());
        table.version = 2;
        save_record(&file, &table, SIZE).unwrap();
        assert!(read::<u32>(&file, SIZE).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
