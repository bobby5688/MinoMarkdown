use std::path::Path;

/// What a file is opened as (T81). This module is the only list of supported extensions: `documents.rs`,
/// `workspace.rs`, `open_intents.rs` and the frontend's `kinds.ts` (compared by a test) all follow it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocumentKind { Markdown, Text, Code, Pdf, Image }

pub const MARKDOWN_EXTENSIONS: &[&str] = &["md", "markdown"];
pub const TEXT_EXTENSIONS: &[&str] = &["txt", "text"];
pub const CODE_EXTENSIONS: &[&str] = &["log", "json", "jsonc", "yaml", "yml", "toml", "xml", "csv", "tsv", "ini", "conf", "cfg", "properties", "sh", "bash", "zsh", "py", "js", "mjs", "cjs", "jsx", "ts", "tsx", "rs", "go", "java", "kt", "swift", "c", "h", "cpp", "cc", "hpp", "cs", "rb", "php", "lua", "sql", "css", "scss", "less", "html", "htm", "vue", "tex", "diff", "patch", "bat", "ps1", "gradle"];
pub const PDF_EXTENSIONS: &[&str] = &["pdf"];
/// Image files opened on their own (T155). The content decides what a file really is (`image_mime`).
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "tif", "tiff", "heic", "avif"];

/// Text documents, as before.
pub const MAX_TEXT_BYTES: u64 = 20 * 1024 * 1024;
/// A PDF is read in ranges and never held whole in the webview, so it may be larger.
pub const MAX_PDF_BYTES: u64 = 200 * 1024 * 1024;
/// The most one image may hold, wherever it is read, staged or written.
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

impl DocumentKind {
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        let extension = extension.as_str();
        if MARKDOWN_EXTENSIONS.contains(&extension) { Some(Self::Markdown) }
        else if TEXT_EXTENSIONS.contains(&extension) { Some(Self::Text) }
        else if CODE_EXTENSIONS.contains(&extension) { Some(Self::Code) }
        else if PDF_EXTENSIONS.contains(&extension) { Some(Self::Pdf) }
        else if IMAGE_EXTENSIONS.contains(&extension) { Some(Self::Image) }
        else { None }
    }

    pub fn as_str(self) -> &'static str {
        match self { Self::Markdown => "markdown", Self::Text => "text", Self::Code => "code", Self::Pdf => "pdf", Self::Image => "image" }
    }

    /// Kinds whose content is text: they can be edited, saved, searched and created.
    pub fn is_text(self) -> bool { !matches!(self, Self::Pdf | Self::Image) }

    pub fn max_bytes(self) -> u64 { match self { Self::Pdf => MAX_PDF_BYTES, Self::Image => MAX_IMAGE_BYTES, _ => MAX_TEXT_BYTES } }
}

/// True for a path whose content is text and may be written by the app.
pub fn is_text_path(path: &Path) -> bool { DocumentKind::of(path).is_some_and(DocumentKind::is_text) }

/// The lower-case extension of a supported file.
pub fn extension(path: &Path) -> Option<String> {
    DocumentKind::of(path)?;
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

/// A PDF starts with its header within the first 1024 bytes.
pub fn looks_like_pdf(head: &[u8]) -> bool {
    head[..head.len().min(1024)].windows(5).any(|window| window == b"%PDF-")
}

/// The type of an image, told from its first bytes whatever its name says: a JPEG named `.png` is still shown,
/// and anything that is not an image is `None`. SVG is text, so it is looked for in the first kilobyte.
pub fn image_mime(head: &[u8]) -> Option<&'static str> {
    let brand = if head.len() >= 12 && &head[4..8] == b"ftyp" { &head[8..12] } else { &[] };
    if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) { Some("image/png") }
    else if head.starts_with(&[0xff, 0xd8, 0xff]) { Some("image/jpeg") }
    else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") { Some("image/gif") }
    else if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" { Some("image/webp") }
    else if head.len() >= 14 && head.starts_with(b"BM") { Some("image/bmp") }
    else if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") { Some("image/tiff") }
    else if head.len() >= 6 && head.starts_with(&[0, 0, 1, 0]) { Some("image/x-icon") }
    else if matches!(brand, b"avif" | b"avis") { Some("image/avif") }
    else if matches!(brand, b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1") { Some("image/heic") }
    else if looks_like_svg(head) { Some("image/svg+xml") }
    else { None }
}

fn looks_like_svg(head: &[u8]) -> bool {
    let head = &head[..head.len().min(1024)];
    let text = String::from_utf8_lossy(head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head));
    text.trim_start().starts_with('<') && !text.contains('\0') && (text.contains("<svg") || text.contains("<!DOCTYPE svg"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_extension_whatever_its_case() {
        for (name, kind) in [("a.md", DocumentKind::Markdown), ("a.MARKDOWN", DocumentKind::Markdown), ("小说.TXT", DocumentKind::Text), ("a.text", DocumentKind::Text), ("a.json", DocumentKind::Code), ("server.LOG", DocumentKind::Code), ("a.tar.yml", DocumentKind::Code), ("a.PDF", DocumentKind::Pdf), ("照片.PNG", DocumentKind::Image), ("a.jpeg", DocumentKind::Image), ("logo.svg", DocumentKind::Image)] {
            assert_eq!(DocumentKind::of(Path::new(name)), Some(kind), "{name}");
        }
        for name in ["a", "a.docx", "a.epub", "a.psd", ".png", ".txt", "a.md.bak", "a.exe", "a."] { assert_eq!(DocumentKind::of(Path::new(name)), None, "{name}"); }
    }

    #[test]
    fn no_extension_is_listed_twice() {
        let all: Vec<_> = [MARKDOWN_EXTENSIONS, TEXT_EXTENSIONS, CODE_EXTENSIONS, PDF_EXTENSIONS, IMAGE_EXTENSIONS].concat();
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(all.len(), unique.len());
        assert!(all.iter().all(|extension| !extension.is_empty() && extension.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())));
    }

    #[test]
    fn pdf_and_images_are_read_only_and_only_pdf_is_large() {
        assert!(DocumentKind::Markdown.is_text() && DocumentKind::Text.is_text() && DocumentKind::Code.is_text() && !DocumentKind::Pdf.is_text() && !DocumentKind::Image.is_text());
        assert!(is_text_path(Path::new("a.txt")) && !is_text_path(Path::new("a.pdf")) && !is_text_path(Path::new("a.png")) && !is_text_path(Path::new("a.docx")));
        assert_eq!(DocumentKind::Image.max_bytes(), MAX_IMAGE_BYTES);
        assert_eq!(DocumentKind::Pdf.max_bytes(), 200 * 1024 * 1024);
        assert_eq!(DocumentKind::Text.max_bytes(), 20 * 1024 * 1024);
    }

    #[test]
    fn a_pdf_header_is_found_near_the_start_only() {
        assert!(looks_like_pdf(b"%PDF-1.7\n"));
        assert!(looks_like_pdf(&[b"\xef\xbb\xbfjunk ".as_slice(), b"%PDF-1.4"].concat()));
        assert!(!looks_like_pdf(b"PK\x03\x04"));
        assert!(!looks_like_pdf(b""));
        assert!(!looks_like_pdf(&[vec![b' '; 2000], b"%PDF-1.4".to_vec()].concat()));
    }

    #[test]
    fn an_image_is_told_by_its_content() {
        let heif = |brand: &[u8]| [&[0, 0, 0, 24][..], b"ftyp", brand, &[0; 8]].concat();
        for (bytes, mime) in [
            (b"\x89PNG\r\n\x1a\n....".to_vec(), "image/png"), (vec![0xff, 0xd8, 0xff, 0xe0], "image/jpeg"), (b"GIF89a..".to_vec(), "image/gif"),
            (b"RIFF\0\0\0\0WEBPVP8 ".to_vec(), "image/webp"), (b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0".to_vec(), "image/bmp"), (b"II*\0\x08\0\0\0".to_vec(), "image/tiff"),
            (b"MM\0*\0\0\0\x08".to_vec(), "image/tiff"), (vec![0, 0, 1, 0, 1, 0], "image/x-icon"), (heif(b"heic"), "image/heic"), (heif(b"avif"), "image/avif"),
            (b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(), "image/svg+xml"), (b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!-- drawn by hand -->\n<svg/>".to_vec(), "image/svg+xml"),
        ] { assert_eq!(image_mime(&bytes), Some(mime), "{mime}"); }
        for bytes in [&b""[..], b"plain text", b"<html><body>no drawing</body></html>", b"%PDF-1.7", b"PK\x03\x04", b"BM", &heif(b"mp42"), b"<svg\0"] { assert_eq!(image_mime(bytes), None, "{bytes:?}"); }
    }
}
