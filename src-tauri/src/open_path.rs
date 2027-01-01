//! Opens a file or folder by a path the user types or pastes (T139). The panel is native, so the path never comes
//! from the webview: like a system dialog, what is typed here is the user's own grant.
use crate::open_intents::{enqueue_typed, IntentStore, IntentSummary};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, WebviewWindow};

/// Asks for a path until it can be opened or the user cancels. The window then opens the intent returned.
#[tauri::command]
pub async fn open_path(app: AppHandle, window: WebviewWindow) -> Result<Option<IntentSummary>, String> {
    crate::require_workspace_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let home = app.path().home_dir().map_err(|_| "IO_ERROR")?;
        let mut asked = None;
        loop {
            let Some(text) = mac::ask(&window, asked.take())? else { return Ok(None) };
            let found = resolve(&text, &home).and_then(|path| enqueue_typed(&app.state::<IntentStore>(), &path, window.label()));
            match found {
                Ok(intent) => return Ok(Some(intent)),
                Err(code) => asked = Some((text, code)),
            }
        }
    }).await.map_err(|_| "IO_ERROR".to_string())?
}

/// The real path of what was typed. The first reading of the text that exists is taken.
fn resolve(text: &str, home: &Path) -> Result<PathBuf, String> {
    let mut failure = "INVALID_PATH";
    for path in readings(text, home) {
        match std::fs::canonicalize(&path) {
            Ok(real) => return Ok(real),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => failure = "PERMISSION_DENIED",
            Err(_) if failure != "PERMISSION_DENIED" => failure = "NOT_FOUND",
            Err(_) => {}
        }
    }
    Err(failure.into())
}

/// The absolute paths the text may mean: as it is, with the Terminal's backslashes removed, and without a line number.
fn readings(text: &str, home: &Path) -> Vec<PathBuf> {
    let mut text = text.trim();
    for quote in ['"', '\'', '`'] {
        if let Some(inner) = text.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) { text = inner.trim(); break; }
    }
    if text.starts_with("file://") {
        return tauri::Url::parse(text).ok().and_then(|url| url.to_file_path().ok()).into_iter().collect();
    }
    let mut texts = vec![text.to_owned(), unescaped(text)];
    for index in 0..2 {
        let mut rest = texts[index].as_str();
        // `:12` and `:12:3`, as compilers and search tools print.
        while let Some((path, number)) = rest.rsplit_once(':') {
            if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) { break; }
            rest = path;
        }
        let rest = rest.to_owned();
        texts.push(rest);
    }
    texts.into_iter().filter_map(|text| {
        let path = if text == "~" { home.to_owned() } else if let Some(rest) = text.strip_prefix("~/") { home.join(rest) } else { PathBuf::from(text) };
        path.is_absolute().then_some(path)
    }).collect()
}

fn unescaped(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character == '\\' { plain.extend(characters.next()); } else { plain.push(character); }
    }
    plain
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn message(code: Option<&str>, english: bool) -> &'static str {
    match (code, english) {
        (None, true) => "Paste the full path of a file or folder.",
        (None, false) => "粘贴文件或文件夹的完整路径。",
        (Some("NOT_FOUND"), true) => "There is no file or folder at this path.",
        (Some("NOT_FOUND"), false) => "这个路径上没有文件或文件夹，请检查后再试。",
        (Some("PERMISSION_DENIED"), true) => "Mino is not allowed to read this path.",
        (Some("PERMISSION_DENIED"), false) => "没有权限读取这个路径。",
        (Some("INVALID_PATH"), true) => "Enter a full path that starts with / or ~/.",
        (Some("INVALID_PATH"), false) => "请输入以 / 或 ~/ 开头的完整路径。",
        (Some("UNSUPPORTED_FILE_TYPE"), true) => "Mino cannot open this type of file.",
        (Some("UNSUPPORTED_FILE_TYPE"), false) => "不支持打开这种类型的文件。",
        (Some(_), true) => "This path could not be opened.",
        (Some(_), false) => "无法打开这个路径。",
    }
}

/// Not needed on Windows, whose file dialog takes a typed or pasted path; the menu leaves the item out.
#[cfg(not(target_os = "macos"))]
mod mac {
    pub fn ask(_window: &tauri::WebviewWindow, _again: Option<(String, String)>) -> Result<Option<String>, String> { Err("UNSUPPORTED_PLATFORM".into()) }
}

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject, MainThreadMarker};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    use std::sync::mpsc::{self, Sender};
    use tauri::WebviewWindow;

    /// NSAlertFirstButtonReturn.
    const FIRST_BUTTON: isize = 1000;

    /// Shows the panel as a sheet on the window and waits for it; `None` when canceled. `again` is the text that
    /// could not be opened and why. Must not be called on the main thread.
    pub fn ask(window: &WebviewWindow, again: Option<(String, String)>) -> Result<Option<String>, String> {
        let (answer, answered) = mpsc::channel();
        let host = window.clone();
        window.run_on_main_thread(move || show(&host, again, answer)).map_err(|_| "IO_ERROR")?;
        // The sender goes with the sheet, so a window that is closed under it counts as a cancel.
        Ok(answered.recv().ok().flatten())
    }

    fn show(window: &WebviewWindow, again: Option<(String, String)>, answer: Sender<Option<String>>) {
        if MainThreadMarker::new().is_none() { return; }
        let Ok(host) = window.ns_window() else { return };
        let host = host.cast::<AnyObject>();
        let english = crate::native_menu::english();
        let string = NSString::from_str;
        unsafe {
            // One panel at a time; the one just answered has been taken off the window already.
            let sheet: Option<Retained<AnyObject>> = msg_send![host, attachedSheet];
            if again.is_none() && sheet.is_some() { return; }
            let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
            let _: () = msg_send![&*alert, setMessageText: &*string(if english { "Open Path" } else { "打开路径" })];
            let _: () = msg_send![&*alert, setInformativeText: &*string(super::message(again.as_ref().map(|(_, code)| code.as_str()), english))];
            let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*string(if english { "Open" } else { "打开" })];
            let cancel: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*string(if english { "Cancel" } else { "取消" })];
            let _: () = msg_send![&*cancel, setKeyEquivalent: &*string("\u{1b}")];
            let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(420.0, 24.0));
            let field: Retained<AnyObject> = msg_send![msg_send![class!(NSTextField), alloc], initWithFrame: frame];
            let _: () = msg_send![&*field, setPlaceholderString: &*string("/Users/…/note.md")];
            if let Some((text, _)) = &again { let _: () = msg_send![&*field, setStringValue: &*string(text)]; }
            // A long path stays on one line and scrolls.
            let cell: Retained<AnyObject> = msg_send![&*field, cell];
            let _: () = msg_send![&*cell, setUsesSingleLineMode: true];
            let _: () = msg_send![&*cell, setWraps: false];
            let _: () = msg_send![&*cell, setScrollable: true];
            let _: () = msg_send![&*alert, setAccessoryView: &*field];
            let _: () = msg_send![&*alert, layout];
            let panel: Retained<AnyObject> = msg_send![&*alert, window];
            let _: () = msg_send![&*panel, setInitialFirstResponder: &*field];
            let shown = panel.clone();
            let done = RcBlock::new(move |response: isize| {
                let text: Retained<NSString> = msg_send![&*field, stringValue];
                let _ = answer.send((response == FIRST_BUTTON).then(|| text.to_string()));
                // Off the window now, so that the panel can come back with the reason a path was refused.
                let _: () = msg_send![&*shown, orderOut: Option::<&AnyObject>::None];
            });
            let _: () = msg_send![&*alert, beginSheetModalForWindow: host, completionHandler: &*done];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn pasted_paths_are_read_the_way_they_are_copied() {
        let root = crate::fs::test_dir("open-path");
        let root = std::fs::canonicalize(root).unwrap();
        let note = root.join("my note.md");
        std::fs::write(&note, b"hi").unwrap();
        let plain = note.to_str().unwrap();
        let escaped = plain.replace(' ', "\\ ");
        for text in [plain.to_owned(), format!("  {plain}\n"), format!("\"{plain}\""), format!("'{plain}'"), escaped.clone(), format!("{escaped}:12"), format!("{plain}:12:3"), "~/my note.md".into(), tauri::Url::from_file_path(&note).unwrap().to_string()] {
            assert_eq!(resolve(&text, &root).as_deref(), Ok(note.as_path()), "{text}");
        }
        assert_eq!(resolve("~", &root).as_deref(), Ok(root.as_path()));
        assert_eq!(resolve(&format!("{}/", root.display()), &root).as_deref(), Ok(root.as_path()));
        // A name that really ends in a number after a colon wins over the line number.
        let odd = root.join("my note.md:12");
        std::fs::write(&odd, b"hi").unwrap();
        assert_eq!(resolve(odd.to_str().unwrap(), &root).as_deref(), Ok(odd.as_path()));
        // A link is opened as the file it leads to.
        std::os::unix::fs::symlink(&note, root.join("link.md")).unwrap();
        assert_eq!(resolve("~/link.md", &root).as_deref(), Ok(note.as_path()));
        assert_eq!(resolve("~/missing.md", &root), Err("NOT_FOUND".into()));
        for text in ["", "note.md", "https://example.com/a.md", "\""] { assert_eq!(resolve(text, &root), Err("INVALID_PATH".into()), "{text}"); }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_typed_path_is_a_file_a_folder_or_refused() {
        let root = crate::fs::test_dir("open-path-kind");
        let (note, other) = (root.join("note.md"), root.join("sheet.docx"));
        std::fs::write(&note, b"hi").unwrap();
        std::fs::write(&other, b"hi").unwrap();
        let store = IntentStore::default();
        let kind = |path: &Path| enqueue_typed(&store, path, "main").map(|intent| serde_json::to_value(intent).unwrap()["kind"].clone());
        assert_eq!(kind(&note).unwrap(), "document");
        // Asked for again at once, it opens again.
        assert_eq!(kind(&note).unwrap(), "document");
        assert_eq!(kind(&root).unwrap(), "folder");
        assert_eq!(kind(&other), Err("UNSUPPORTED_FILE_TYPE".into()));
        std::fs::remove_dir_all(root).unwrap();
    }
}
