use tauri::{ipc::Response, AppHandle, WebviewWindow};

fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 160 && !name.starts_with('.') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')) && !name.contains("..")
}

/// The paper textures of the reading styles (T98). The page already draws these files; an export reads them to
/// carry its paper inside the exported page.
const PAPERS: [&str; 5] = ["mint-", "paper-", "xuan-", "parchment-", "kraft-"];

/// Only built WOFF2 font files and paper texture layers under `/assets/` can be read, for embedding in exported
/// HTML and print pages, and the character maps and standard fonts the PDF renderer needs (T86): the webview's
/// CSP does not let it fetch them. These are the app's own bundled files; no document or user path is reachable
/// through this command.
pub(crate) fn allowed_path(path: &str) -> bool {
    if let Some(name) = path.strip_prefix("/assets/") {
        return plain_name(name) && (name.ends_with(".woff2") || (name.ends_with(".png") && PAPERS.iter().any(|paper| name.starts_with(paper))));
    }
    if let Some(name) = path.strip_prefix("/pdfjs/cmaps/") { return plain_name(name) && name.ends_with(".bcmap"); }
    if let Some(name) = path.strip_prefix("/pdfjs/standard_fonts/") { return plain_name(name) && (name.ends_with(".pfb") || name.ends_with(".ttf")); }
    false
}

/// The bytes of one of the app's own files that `allowed_path` lets through. For a path it does not hold, Tauri's
/// resolver answers with the entry page, as for an app with client-side routes; no file allowed here is HTML, so that
/// answer is turned back into "not there" (an export then uses system fonts, a phone asking for a font of another
/// version gets `NOT_FOUND` instead of a page cached under a font's name).
pub(crate) fn bundled<R: tauri::Runtime>(app: &AppHandle<R>, path: &str) -> Option<Vec<u8>> {
    app.asset_resolver().get(path.to_owned()).filter(|asset| asset.mime_type != "text/html").map(|asset| asset.bytes)
}

#[tauri::command(async)]
pub fn read_app_asset(app: AppHandle, window: WebviewWindow, path: String) -> Result<Response, String> {
    crate::require_page_label(window.label())?;
    if !allowed_path(&path) { return Err("OUT_OF_SCOPE".into()); }
    bundled(&app, &path).map(Response::new).ok_or_else(|| "ASSET_NOT_FOUND".into())
}

#[cfg(test)]
mod tests {
    use super::allowed_path;
    #[test]
    fn only_bundled_woff2_files_are_readable() {
        assert!(allowed_path("/assets/noto-serif-sc-116-400-normal-B1x_9a.woff2"));
        for path in ["/assets/mint-fibers-A3z.png", "/assets/kraft-fibers-B1x_9a.png", "/assets/paper-grain-Dk2.png", "/assets/xuan-laid-a.png", "/assets/parchment-pores-a.png"] { assert!(allowed_path(path), "{path}"); }
        for path in ["/assets/logo.png", "/assets/icon-kraft-.png", "/assets/kraft-/x.png", "/assets/kraft-..png", "/assets/kraft-a.png.js", "/kraft-a.png", "/assets/kraft-a.svg"] { assert!(!allowed_path(path), "{path}"); }
        for path in ["/assets/../index.html", "/assets/a/b.woff2", "/assets/x.js", "/etc/passwd", "assets/x.woff2", "/assets/.woff2", "/assets/x%2F.woff2", "/assets/x..woff2", "/node_modules/a.woff2", "/assets/x.woff2?"] {
            assert!(!allowed_path(path), "{path}");
        }
    }
    #[test]
    fn the_pdf_renderer_reads_only_its_character_maps_and_fonts() {
        for path in ["/pdfjs/cmaps/UniGB-UCS2-H.bcmap", "/pdfjs/cmaps/78-EUC-H.bcmap", "/pdfjs/standard_fonts/FoxitSerif.pfb", "/pdfjs/standard_fonts/LiberationSans-Regular.ttf"] { assert!(allowed_path(path), "{path}"); }
        for path in ["/pdfjs/cmaps/../../index.html", "/pdfjs/cmaps/a/b.bcmap", "/pdfjs/cmaps/x.js", "/pdfjs/standard_fonts/x.woff2", "/pdfjs/pdf.worker.mjs", "/pdfjs/cmaps/.bcmap", "/pdfjs/cmaps/", "/pdfjs/standard_fonts/x.pfb?", "pdfjs/cmaps/x.bcmap", "/pdfjs/cmaps/x%2e.bcmap"] {
            assert!(!allowed_path(path), "{path}");
        }
    }
}
