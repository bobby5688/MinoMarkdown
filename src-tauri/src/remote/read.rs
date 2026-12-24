//! What the phone may read inside a shared folder (T140): folder listings, documents, pieces of a PDF, images, the
//! app's own fonts and textures, and search. Nothing here writes; `entry` only finds what the phone may delete.
//!
//! The phone names a file by a path inside the shared folder. `mino_remote_protocol::split_relative` lets only plain
//! names through, and here every folder on the way is opened from the shared folder's handle without following a
//! link, so neither a link nor `..` can lead outside it. The sidebar's rules decide what is listed and readable.

use crate::file_kinds::{self, DocumentKind};
use crate::fs::{directory_entries, entry_c_name, missing_or_refused, open_canonical_directory, open_directory_at, open_file_at, stat_at};
use mino_remote_protocol::{codes, split_relative, Document, Entry, ListPage, SearchHit, SearchResults, PAGE_SIZE, MAX_RANGE};
use std::{ffi::OsStr, fs::File, path::Path};

/// The parts of `path`, refused when any of them is a name the sidebar never shows (`.git`, `node_modules`, …).
fn parts(path: &str) -> Result<Vec<&str>, String> {
    let parts = split_relative(path)?;
    if parts.iter().any(|part| crate::workspace::ignored(part)) { return Err(codes::OUT_OF_SCOPE.into()); }
    Ok(parts)
}

/// Opens a folder inside the shared folder `root`, one level at a time and never through a link.
fn open_folder(root: &Path, parts: &[&str]) -> Result<File, String> {
    let mut folder = open_canonical_directory(root, codes::NOT_FOUND)?;
    for part in parts {
        let name = entry_c_name(OsStr::new(part))?;
        folder = open_directory_at(&folder, &name).map_err(|error| missing_or_refused(&error))?;
    }
    Ok(folder)
}

/// What the phone lists and reads: the files the sidebar shows, apart from image files, which Mino Reader has no
/// view for (T155). The images a document shows still come through `image`.
pub(crate) fn readable(name: &Path) -> bool { DocumentKind::of(name).is_some_and(|kind| kind != DocumentKind::Image) }

/// Opens a regular file inside the shared folder, with its kind. `O_NONBLOCK` keeps a FIFO from blocking.
fn open_document(root: &Path, path: &str) -> Result<(File, DocumentKind), String> {
    let parts = parts(path)?;
    let (name, folders) = parts.split_last().ok_or(codes::OUT_OF_SCOPE)?;
    let kind = DocumentKind::of(Path::new(name)).filter(|_| readable(Path::new(name))).ok_or(codes::UNSUPPORTED_FORMAT)?;
    let file = open_regular(root, folders, name)?;
    Ok((file, kind))
}

fn open_regular(root: &Path, folders: &[&str], name: &str) -> Result<File, String> {
    let folder = open_folder(root, folders)?;
    let file = open_file_at(&folder, &entry_c_name(OsStr::new(name))?, libc::O_NONBLOCK).map_err(|error| missing_or_refused(&error))?;
    if !file.metadata().map_err(|_| codes::IO_ERROR)?.is_file() { return Err(codes::OUT_OF_SCOPE.into()); }
    Ok(file)
}

/// One page of a folder, listed as the sidebar lists it: folders and the files the app opens, no hidden or ignored
/// names, no links, folders first.
pub fn list(root: &Path, path: &str, offset: usize) -> Result<ListPage, String> {
    let folder = open_folder(root, &parts(path)?)?;
    let mut children = Vec::new();
    for name in directory_entries(&folder).map_err(|_| "PERMISSION_DENIED")? {
        let Some(text) = name.to_str() else { continue };
        if crate::workspace::ignored(text) || split_relative(text).is_err() { continue; }
        let Ok(Some(stat)) = stat_at(&folder, &entry_c_name(&name)?) else { continue };
        let directory = match stat.st_mode & libc::S_IFMT {
            libc::S_IFDIR => true,
            libc::S_IFREG if readable(Path::new(text)) => false,
            _ => continue,
        };
        let modified = (!directory).then(|| u64::try_from(stat.st_mtime).unwrap_or(0));
        children.push(Entry { name: text.to_owned(), directory, modified });
    }
    children.sort_by_cached_key(|entry| crate::workspace::listing_order(&entry.name, entry.directory));
    let total = children.len();
    let entries: Vec<Entry> = children.into_iter().skip(offset).take(PAGE_SIZE).collect();
    let next_offset = (offset + entries.len() < total).then_some(offset + entries.len());
    Ok(ListPage { entries, next_offset })
}

/// The full path of a file or folder the phone lists, for moving it to the Trash (T148): never the shared folder
/// itself, and only what `list` shows (a folder, or a file the app opens), reached without following a link.
pub fn entry(root: &Path, path: &str) -> Result<std::path::PathBuf, String> {
    let parts = parts(path)?;
    let (name, folders) = parts.split_last().ok_or(codes::OUT_OF_SCOPE)?;
    let folder = open_folder(root, folders)?;
    let stat = stat_at(&folder, &entry_c_name(OsStr::new(name))?)?.ok_or(codes::NOT_FOUND)?;
    match stat.st_mode & libc::S_IFMT {
        libc::S_IFDIR => {}
        libc::S_IFREG if readable(Path::new(name)) => {}
        _ => return Err(codes::OUT_OF_SCOPE.into()),
    }
    let base = std::fs::canonicalize(root).map_err(|_| codes::NOT_FOUND)?;
    Ok(parts.iter().fold(base, |path, part| path.join(part)))
}

/// What stands for a PDF's identity between requests: its device, inode, size and modification time. A file
/// written over or put in its place gets another one.
fn stamp(file: &File) -> Result<(u64, String), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().map_err(|_| codes::IO_ERROR)?;
    let identity = format!("{}:{}:{}:{}:{}", meta.dev(), meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec());
    Ok((meta.len(), crate::fs::sha256_hex(identity.as_bytes())[..32].to_owned()))
}

/// A document to show on the phone. Text is decoded as the desktop decodes it and sent as UTF-8 without a byte
/// order mark; a binary file behind a text extension is `UNSUPPORTED_FORMAT`, as on the desktop. A PDF is only
/// described here; its bytes come through `range`.
pub fn document(root: &Path, path: &str) -> Result<Document, String> {
    let (file, kind) = open_document(root, path)?;
    if kind == DocumentKind::Pdf {
        let (size, revision) = stamp(&file)?;
        if size > file_kinds::MAX_PDF_BYTES { return Err(codes::FILE_TOO_LARGE.into()); }
        let mut head = vec![0u8; size.min(1024) as usize];
        std::os::unix::fs::FileExt::read_exact_at(&file, &mut head, 0).map_err(|_| codes::IO_ERROR)?;
        if !file_kinds::looks_like_pdf(&head) { return Err(codes::UNSUPPORTED_FORMAT.into()); }
        return Ok(Document { kind: kind.as_str().into(), size, revision, text: None, encoding: None });
    }
    let bytes = crate::fs::bounded_file::read_open(file, kind.max_bytes(), codes::FILE_TOO_LARGE)?;
    let decoded = crate::text_encoding::decode(&bytes)?;
    let text = decoded.text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(decoded.text);
    Ok(Document { kind: kind.as_str().into(), size: bytes.len() as u64, revision: crate::fs::sha256_hex(&bytes), text: Some(text), encoding: Some(decoded.encoding.label()) })
}

/// The revision `document` would give now, without decoding: what `watch` compares. `None` when the file is gone,
/// out of reach or no longer readable.
pub fn revision(root: &Path, path: &str) -> Option<String> {
    let (mut file, kind) = open_document(root, path).ok()?;
    if kind == DocumentKind::Pdf { return stamp(&file).ok().map(|(_, revision)| revision); }
    if file.metadata().ok()?.len() > kind.max_bytes() { return None; }
    crate::fs::sha256_of_reader(&mut file).ok()
}

/// A piece of a PDF, refused with `CHANGED` once the file is no longer the one `document` described.
pub fn range(root: &Path, path: &str, revision: &str, offset: u64, length: u64) -> Result<Vec<u8>, String> {
    let (file, kind) = open_document(root, path)?;
    if kind != DocumentKind::Pdf { return Err(codes::OUT_OF_SCOPE.into()); }
    if length == 0 || length > MAX_RANGE { return Err(codes::INVALID_RANGE.into()); }
    let (size, current) = stamp(&file)?;
    if current != revision { return Err(codes::CHANGED.into()); }
    if offset >= size { return Err(codes::INVALID_RANGE.into()); }
    let mut bytes = vec![0u8; length.min(size - offset) as usize];
    std::os::unix::fs::FileExt::read_exact_at(&file, &mut bytes, offset).map_err(|_| codes::IO_ERROR)?;
    Ok(bytes)
}

/// An image a document shows, with its type: the raster images and SVG the editor displays, under the image limit.
/// The phone works out the path from the document (`resolve_reference`); here it is only another path inside the
/// shared folder, which may go through a folder the listing hides (`assets/`), but never a hidden one.
pub fn image(root: &Path, path: &str) -> Result<(Vec<u8>, &'static str), String> {
    // Images usually sit in `assets/`, which the sidebar hides; only the protocol's rules apply to them.
    let parts = split_relative(path)?;
    let (name, folders) = parts.split_last().ok_or(codes::OUT_OF_SCOPE)?;
    let mime = crate::documents::display_mime(name).ok_or(codes::UNSUPPORTED_FORMAT)?;
    let file = open_regular(root, folders, name)?;
    Ok((crate::fs::bounded_file::read_open(file, file_kinds::MAX_IMAGE_BYTES, "IMAGE_TOO_LARGE")?, mime))
}

/// Searches the shared folder with the sidebar's search. A hit whose path the phone could not ask for (a name
/// the protocol refuses) is left out.
pub fn search(root: &Path, query: &str, canceled: &impl Fn() -> bool) -> Result<SearchResults, String> {
    if query.trim().chars().count() > mino_remote_protocol::MAX_QUERY_CHARS { return Err(codes::INVALID_QUERY.into()); }
    let Some((hits, truncated, skipped)) = crate::workspace::search_root(root, query, canceled)? else { return Ok(SearchResults::default()) };
    let hits = hits.into_iter().filter(|hit| parts(&hit.relative).is_ok()).map(|hit| SearchHit {
        name: hit.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
        path: hit.relative, line: hit.line, snippet: hit.snippet, occurrence: hit.occurrence,
    }).collect();
    Ok(SearchResults { hits, truncated, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    /// A shared folder with documents, images, hidden and ignored entries, and links that point outside it.
    fn shared() -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = crate::fs::test_dir("remote-read");
        let root = dir.join("shared");
        let outside = dir.join("outside");
        for folder in [&root, &outside, &root.join("notes"), &root.join("notes/assets"), &root.join(".git"), &root.join("node_modules"), &root.join("Zeta")] { fs::create_dir_all(folder).unwrap(); }
        fs::write(root.join("readme.md"), "# 你好\n").unwrap();
        fs::write(root.join("notes/b.md"), "\u{feff}正文 needle\n").unwrap();
        fs::write(root.join("notes/assets/x.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(root.join("notes/photo.heic"), b"x").unwrap();
        fs::write(root.join("notes/data.json"), "{\"needle\":1}").unwrap();
        fs::write(root.join(".hidden.md"), "secret").unwrap();
        fs::write(root.join(".git/config"), "secret").unwrap();
        fs::write(root.join("node_modules/a.md"), "needle").unwrap();
        fs::write(root.join("archive.txt"), b"PK\x03\x04\x00\x00binary\xff\xfe\x00").unwrap();
        fs::write(root.join("Alpha.txt"), "alpha").unwrap();
        fs::write(root.join("doc.pdf"), b"%PDF-1.7\n0123456789").unwrap();
        fs::write(root.join("fake.pdf"), b"not a pdf").unwrap();
        // An image file is in the sidebar on the Mac but not on the phone (T155).
        fs::write(root.join("photo.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(root.join(".mino-backup-readme.md-1.bak"), "old").unwrap();
        fs::write(outside.join("secret.md"), "needle outside").unwrap();
        fs::write(outside.join("secret.png"), b"\x89PNG").unwrap();
        symlink(outside.join("secret.md"), root.join("linked.md")).unwrap();
        symlink(&outside, root.join("linked-folder")).unwrap();
        symlink(outside.join("secret.png"), root.join("notes/assets/linked.png")).unwrap();
        (dir, root)
    }

    #[test]
    fn a_listing_shows_what_the_sidebar_shows_and_nothing_through_links() {
        let (dir, root) = shared();
        let top = list(&root, "", 0).unwrap();
        let names: Vec<_> = top.entries.iter().map(|entry| (entry.name.as_str(), entry.directory)).collect();
        assert_eq!(names, vec![("notes", true), ("Zeta", true), ("Alpha.txt", false), ("archive.txt", false), ("doc.pdf", false), ("fake.pdf", false), ("readme.md", false)]);
        assert_eq!(top.next_offset, None);
        let notes: Vec<_> = list(&root, "notes", 0).unwrap().entries.into_iter().map(|entry| entry.name).collect();
        // `assets/` is hidden from listings as in the sidebar; its images are still read through `image`.
        assert_eq!(notes, vec!["b.md", "data.json"]);
        for path in ["linked-folder", ".git", "node_modules", "../outside", "/", "readme.md", "missing"] { assert!(list(&root, path, 0).is_err(), "{path}"); }
        assert_eq!(list(&root, "missing", 0), Err("NOT_FOUND".into()));
        assert_eq!(list(&root, "linked-folder", 0), Err("OUT_OF_SCOPE".into()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_listing_comes_in_pages() {
        let dir = crate::fs::test_dir("remote-pages");
        for index in 0..(PAGE_SIZE + 5) { fs::write(dir.join(format!("{index:04}.md")), "").unwrap(); }
        let first = list(&dir, "", 0).unwrap();
        assert_eq!((first.entries.len(), first.next_offset), (PAGE_SIZE, Some(PAGE_SIZE)));
        let second = list(&dir, "", PAGE_SIZE).unwrap();
        assert_eq!((second.entries.len(), second.next_offset), (5, None));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn documents_are_read_as_utf8_and_refused_outside_or_when_binary() {
        let (dir, root) = shared();
        let readme = document(&root, "readme.md").unwrap();
        assert_eq!((readme.kind.as_str(), readme.text.as_deref(), readme.encoding.as_deref()), ("markdown", Some("# 你好\n"), Some("UTF-8")));
        assert_eq!(readme.revision, crate::fs::sha256_hex("# 你好\n".as_bytes()));
        assert_eq!(document(&root, "notes/b.md").unwrap().text.as_deref(), Some("正文 needle\n"));
        assert_eq!(document(&root, "notes/data.json").unwrap().kind, "code");
        assert_eq!(document(&root, "archive.txt"), Err("UNSUPPORTED_FORMAT".into()));
        assert_eq!(document(&root, "notes/photo.heic"), Err("UNSUPPORTED_FORMAT".into()));
        assert_eq!(document(&root, "linked.md"), Err("OUT_OF_SCOPE".into()));
        assert_eq!(document(&root, "linked-folder/secret.md"), Err("OUT_OF_SCOPE".into()));
        assert_eq!(document(&root, "missing.md"), Err("NOT_FOUND".into()));
        assert_eq!(document(&root, "notes"), Err("UNSUPPORTED_FORMAT".into()));
        for path in ["../outside/secret.md", ".hidden.md", ".git/config", "node_modules/a.md", ".mino-backup-readme.md-1.bak", "/etc/hosts", "notes/../readme.md", ""] {
            assert_eq!(document(&root, path), Err("OUT_OF_SCOPE".into()), "{path}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn other_encodings_are_sent_as_utf8() {
        let dir = crate::fs::test_dir("remote-encodings");
        let (gb, _, _) = encoding_rs::GB18030.encode("中文文本，用于检测编码。");
        fs::write(dir.join("gb.txt"), &gb).unwrap();
        let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain("UTF-16 文本".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        fs::write(dir.join("u16.txt"), &utf16).unwrap();
        let gb_document = document(&dir, "gb.txt").unwrap();
        assert_eq!((gb_document.text.as_deref(), gb_document.encoding.as_deref()), (Some("中文文本，用于检测编码。"), Some("GB18030")));
        assert_eq!(document(&dir, "u16.txt").unwrap().text.as_deref(), Some("UTF-16 文本"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_document_over_the_limit_is_refused() {
        let dir = crate::fs::test_dir("remote-large");
        let file = fs::File::create(dir.join("big.md")).unwrap();
        file.set_len(file_kinds::MAX_TEXT_BYTES + 1).unwrap();
        assert_eq!(document(&dir, "big.md"), Err("FILE_TOO_LARGE".into()));
        assert_eq!(revision(&dir, "big.md"), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pdf_is_read_in_ranges_while_it_stays_the_same_file() {
        let (dir, root) = shared();
        let pdf = document(&root, "doc.pdf").unwrap();
        assert_eq!((pdf.kind.as_str(), pdf.size, pdf.text.clone()), ("pdf", 19, None));
        assert_eq!(range(&root, "doc.pdf", &pdf.revision, 0, 5).unwrap(), b"%PDF-");
        assert_eq!(range(&root, "doc.pdf", &pdf.revision, 15, 100).unwrap(), b"6789");
        assert_eq!(range(&root, "doc.pdf", &pdf.revision, 19, 1), Err("INVALID_RANGE".into()));
        assert_eq!(range(&root, "doc.pdf", &pdf.revision, 0, 0), Err("INVALID_RANGE".into()));
        assert_eq!(range(&root, "doc.pdf", &pdf.revision, 0, MAX_RANGE + 1), Err("INVALID_RANGE".into()));
        assert_eq!(range(&root, "readme.md", &pdf.revision, 0, 1), Err("OUT_OF_SCOPE".into()));
        assert_eq!(document(&root, "fake.pdf"), Err("UNSUPPORTED_FORMAT".into()));
        assert_eq!(document(&root, "photo.png"), Err("UNSUPPORTED_FORMAT".into()));
        assert_eq!(entry(&root, "photo.png"), Err("OUT_OF_SCOPE".into()));
        fs::write(root.join("replacement.pdf"), b"%PDF-1.4\nother content").unwrap();
        fs::rename(root.join("replacement.pdf"), root.join("doc.pdf")).unwrap();
        assert_eq!(range(&root, "doc.pdf", &pdf.revision, 0, 5), Err("CHANGED".into()));
        assert_ne!(revision(&root, "doc.pdf"), Some(pdf.revision));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn revisions_follow_changes_and_vanish_with_the_file() {
        let (dir, root) = shared();
        let before = revision(&root, "readme.md").unwrap();
        assert_eq!(before, document(&root, "readme.md").unwrap().revision);
        fs::write(root.join("readme.md"), "# changed\n").unwrap();
        assert_ne!(revision(&root, "readme.md").unwrap(), before);
        fs::remove_file(root.join("readme.md")).unwrap();
        assert_eq!(revision(&root, "readme.md"), None);
        assert_eq!(revision(&root, "linked.md"), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn images_are_read_inside_the_shared_folder_only() {
        let (dir, root) = shared();
        assert_eq!(image(&root, "notes/assets/x.png").unwrap(), (b"\x89PNG\r\n\x1a\n".to_vec(), "image/png"));
        assert_eq!(image(&root, "notes/assets/linked.png"), Err("OUT_OF_SCOPE".into()));
        assert_eq!(image(&root, "linked-folder/secret.png"), Err("OUT_OF_SCOPE".into()));
        assert_eq!(image(&root, "../outside/secret.png"), Err("OUT_OF_SCOPE".into()));
        assert_eq!(image(&root, "readme.md"), Err("UNSUPPORTED_FORMAT".into()));
        assert_eq!(image(&root, "notes/assets/missing.png"), Err("NOT_FOUND".into()));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn search_finds_what_the_sidebar_finds_and_nothing_outside() {
        let (dir, root) = shared();
        let results = search(&root, "NEEDLE", &|| false).unwrap();
        let mut paths: Vec<_> = results.hits.iter().map(|hit| hit.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, vec!["notes/b.md", "notes/data.json"]);
        assert_eq!(results.hits.iter().find(|hit| hit.path == "notes/b.md").unwrap().name, "b.md");
        assert_eq!(search(&root, "  ", &|| false).unwrap(), SearchResults::default());
        assert_eq!(search(&root, &"x".repeat(300), &|| false), Err("INVALID_QUERY".into()));
        assert_eq!(search(&root, "needle", &|| true), Err("SEARCH_CANCELED".into()));
        fs::remove_dir_all(dir).unwrap();
    }
}
