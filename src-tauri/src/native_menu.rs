use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "macos")]
use std::sync::OnceLock;
use tauri::AppHandle;
#[cfg(target_os = "macos")]
use tauri::Manager;
use tauri::menu::MenuItemKind;

static ENGLISH: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn label(id: &str, english: bool) -> &'static str {
    match (id, english) {
        ("new", true) => "New Document", ("new", false) => "新建文档",
        ("new-window", true) => "New Window", ("new-window", false) => "新建窗口",
        ("open", true) => "Open File…", ("open", false) => "打开文件…",
        ("open-folder", true) => "Open Folder…", ("open-folder", false) => "打开文件夹…",
        ("open-path", true) => "Open Path…", ("open-path", false) => "打开路径…",
        ("save", true) => "Save", ("save", false) => "保存",
        ("save-as", true) => "Save As…", ("save-as", false) => "另存为…",
        ("recover-drafts", true) => "Recover Drafts…", ("recover-drafts", false) => "恢复草稿…",
        ("close-tab", true) => "Close Document", ("close-tab", false) => "关闭当前文档",
        ("export-md", true) => "Export Markdown and Images…", ("export-md", false) => "导出 Markdown 与图片…",
        ("export-html", true) => "Export HTML…", ("export-html", false) => "导出 HTML…",
        ("print", true) => "Print…", ("print", false) => "打印…",
        ("export-pdf", true) => "Export PDF…", ("export-pdf", false) => "导出 PDF…",
        ("view-toolbar", true) => "Toggle File Toolbar", ("view-toolbar", false) => "显示或隐藏操作栏",
        ("view-sidebar", true) => "Toggle Sidebar", ("view-sidebar", false) => "显示或隐藏文件栏",
        ("view-outline", true) => "Toggle Outline", ("view-outline", false) => "显示或隐藏大纲",
        ("zoom-in", true) => "Increase Text Size", ("zoom-in", false) => "放大文本",
        ("zoom-out", true) => "Decrease Text Size", ("zoom-out", false) => "缩小文本",
        ("zoom-reset", true) => "Actual Text Size", ("zoom-reset", false) => "恢复默认文本大小",
        ("format", true) => "Format", ("format", false) => "格式",
        ("format-paragraph", true) => "Paragraph", ("format-paragraph", false) => "正文",
        ("format-heading1", true) => "Heading 1", ("format-heading1", false) => "标题 1",
        ("format-heading2", true) => "Heading 2", ("format-heading2", false) => "标题 2",
        ("format-heading3", true) => "Heading 3", ("format-heading3", false) => "标题 3",
        ("format-heading4", true) => "Heading 4", ("format-heading4", false) => "标题 4",
        ("format-heading5", true) => "Heading 5", ("format-heading5", false) => "标题 5",
        ("format-heading6", true) => "Heading 6", ("format-heading6", false) => "标题 6",
        ("format-bold", true) => "Bold", ("format-bold", false) => "加粗",
        ("format-italic", true) => "Italic", ("format-italic", false) => "斜体",
        ("format-strike", true) => "Strikethrough", ("format-strike", false) => "删除线",
        ("format-inline-code", true) => "Inline Code", ("format-inline-code", false) => "行内代码",
        ("format-bullet", true) => "Bulleted List", ("format-bullet", false) => "项目列表",
        ("format-ordered", true) => "Numbered List", ("format-ordered", false) => "编号列表",
        ("format-task", true) => "Task List", ("format-task", false) => "任务列表",
        ("format-quote", true) => "Quote", ("format-quote", false) => "引用",
        ("format-code-block", true) => "Code Block", ("format-code-block", false) => "代码块",
        ("format-link", true) => "Insert Link…", ("format-link", false) => "插入链接…",
        ("transform", true) => "Transform Text", ("transform", false) => "转换文本",
        ("transform-upper", true) => "Uppercase", ("transform-upper", false) => "转为大写",
        ("transform-lower", true) => "Lowercase", ("transform-lower", false) => "转为小写",
        ("transform-title", true) => "Capitalize Words", ("transform-title", false) => "单词首字母大写",
        ("transform-cjk-spacing", true) => "Add Spaces Between CJK and Latin", ("transform-cjk-spacing", false) => "中英文之间加空格",
        ("transform-full-punct", true) => "Full-width Punctuation", ("transform-full-punct", false) => "标点转全角",
        ("transform-half-punct", true) => "Half-width Punctuation", ("transform-half-punct", false) => "标点转半角",
        ("preferences", true) => "Settings…", ("preferences", false) => "设置…",
        ("phone-viewing", true) => "Phone Viewing…", ("phone-viewing", false) => "手机查看…",
        ("open-recent", true) => "Open Recent", ("open-recent", false) => "打开最近使用",
        ("no-recent", true) => "No Recent Items", ("no-recent", false) => "没有最近使用的项目",
        ("export-text", true) => "Export Text-only Markdown…", ("export-text", false) => "导出仅正文 Markdown…",
        ("toggle-reading", true) => "Reading Mode", ("toggle-reading", false) => "阅读模式",
        ("toggle-source", true) => "Switch Source / Visual Mode", ("toggle-source", false) => "切换源码 / 可视化模式",
        ("find", true) => "Find and Replace…", ("find", false) => "查找和替换…",
        ("quit", true) => "Quit Mino", ("quit", false) => "退出 Mino",
        // The menus of the Windows menu bar; macOS brings its own.
        ("menu-file", true) => "File", ("menu-file", false) => "文件",
        ("menu-edit", true) => "Edit", ("menu-edit", false) => "编辑",
        ("menu-view", true) => "View", ("menu-view", false) => "视图",
        // Right-click menus (T105, `context_menu.rs`).
        ("cut", true) => "Cut", ("cut", false) => "剪切",
        ("copy", true) => "Copy", ("copy", false) => "拷贝",
        ("paste", true) => "Paste", ("paste", false) => "粘贴",
        ("select-all", true) => "Select All", ("select-all", false) => "全选",
        ("paste-plain", true) => "Paste as Plain Text", ("paste-plain", false) => "粘贴为纯文本",
        ("copy-markdown", true) => "Copy as Markdown", ("copy-markdown", false) => "拷贝为 Markdown",
        ("copy-plain", true) => "Copy as Plain Text", ("copy-plain", false) => "拷贝为纯文本",
        ("find-selection", true) => "Find Selection", ("find-selection", false) => "查找选中的文字",
        ("search-folder", true) => "Search in Open Folders", ("search-folder", false) => "在文件夹中搜索",
        ("ai", true) => "AI Assistant", ("ai", false) => "AI 助手",
        ("reading-mark", true) => "Highlight", ("reading-mark", false) => "划线",
        ("mark-yellow", true) => "Yellow", ("mark-yellow", false) => "黄色",
        ("mark-green", true) => "Green", ("mark-green", false) => "绿色",
        ("mark-blue", true) => "Blue", ("mark-blue", false) => "蓝色",
        ("mark-pink", true) => "Pink", ("mark-pink", false) => "粉色",
        ("mark-note", true) => "Add note", ("mark-note", false) => "添加批注",
        ("ai-explain", true) => "Explain", ("ai-explain", false) => "解释",
        ("ai-translate", true) => "Translate", ("ai-translate", false) => "翻译",
        ("ai-rewrite", true) => "Rewrite", ("ai-rewrite", false) => "改写",
        ("ai-continue", true) => "Continue Writing", ("ai-continue", false) => "续写",
        ("ai-ask", true) => "Ask AI…", ("ai-ask", false) => "询问 AI…",
        ("paragraph", true) => "Paragraph", ("paragraph", false) => "段落",
        ("insert", true) => "Insert", ("insert", false) => "插入",
        ("insert-table", true) => "Table", ("insert-table", false) => "表格",
        ("insert-rule", true) => "Horizontal Rule", ("insert-rule", false) => "分隔线",
        ("format-clear", true) => "Clear Formatting", ("format-clear", false) => "清除格式",
        ("export", true) => "Export", ("export", false) => "导出",
        ("reveal", true) if cfg!(windows) => "Show in File Explorer", ("reveal", false) if cfg!(windows) => "在文件资源管理器中显示",
        ("reveal", true) => "Show in Finder", ("reveal", false) => "在访达中显示",
        ("copy-path", true) => "Copy File Path", ("copy-path", false) => "拷贝文件路径",
        ("rename", true) => "Rename…", ("rename", false) => "重命名…",
        ("trash", true) if cfg!(windows) => "Move to Recycle Bin…", ("trash", false) if cfg!(windows) => "移到回收站…",
        ("trash", true) => "Move to Trash…", ("trash", false) => "移到废纸篓…",
        ("open-link", true) => "Open Link", ("open-link", false) => "打开链接",
        ("copy-link", true) => "Copy Link Address", ("copy-link", false) => "拷贝链接地址",
        ("edit-link", true) => "Edit Link…", ("edit-link", false) => "编辑链接…",
        ("move-window", true) => "Move to New Window", ("move-window", false) => "移到新窗口",
        ("close", true) => "Close", ("close", false) => "关闭",
        ("close-others", true) => "Close Other Documents", ("close-others", false) => "关闭其他文档",
        ("close-right", true) => "Close Documents to the Right", ("close-right", false) => "关闭右侧文档",
        ("close-all", true) => "Close All Documents", ("close-all", false) => "关闭所有文档",
        ("open-entry", true) => "Open", ("open-entry", false) => "打开",
        ("new-file", true) => "New File…", ("new-file", false) => "新建文件…",
        ("new-folder", true) => "New Folder…", ("new-folder", false) => "新建文件夹…",
        ("refresh", true) => "Refresh", ("refresh", false) => "刷新",
        ("close-folder", true) => "Close This Folder", ("close-folder", false) => "关闭这个文件夹",
        ("close-root-folder", true) => "Close Its Root Folder", ("close-root-folder", false) => "关闭所在的根文件夹",
        ("close-all-folders", true) => "Close All Folders", ("close-all-folders", false) => "关闭全部文件夹",
        _ => "",
    }
}

/// Keyboard shortcuts of the menu items `lib.rs` builds, in menu order. Kept here so tests can check them.
pub const MENU_ITEMS: &[(&str, Option<&str>)] = &[
    ("new", Some("Cmd+N")),
    ("new-window", Some("Cmd+Shift+N")),
    ("open", Some("Cmd+O")),
    ("open-folder", Some("Cmd+Shift+O")),
    ("open-path", Some("Cmd+Alt+O")),
    ("save", Some("Cmd+S")),
    ("save-as", Some("Cmd+Shift+S")),
    ("recover-drafts", None),
    ("close-tab", Some("Cmd+W")),
    ("export-md", None),
    ("export-text", None),
    ("export-pdf", None),
    ("export-html", None),
    ("print", Some("Cmd+P")),
    ("find", Some("Cmd+F")),
    ("toggle-reading", Some("Cmd+Shift+R")),
    ("toggle-source", None),
    ("view-toolbar", None),
    ("view-sidebar", None),
    ("view-outline", None),
    ("zoom-in", Some("Cmd+=")),
    ("zoom-out", Some("Cmd+-")),
    ("zoom-reset", Some("Cmd+0")),
    ("preferences", Some("Cmd+,")),
    ("phone-viewing", None),
    ("quit", Some("Cmd+Q")),
    ("format-paragraph", Some("Cmd+Alt+0")),
    ("format-heading1", Some("Cmd+Alt+1")),
    ("format-heading2", Some("Cmd+Alt+2")),
    ("format-heading3", Some("Cmd+Alt+3")),
    ("format-heading4", Some("Cmd+Alt+4")),
    ("format-heading5", Some("Cmd+Alt+5")),
    ("format-heading6", Some("Cmd+Alt+6")),
    ("format-bold", Some("Cmd+B")),
    ("format-italic", Some("Cmd+I")),
    ("format-strike", Some("Cmd+Alt+X")),
    ("format-inline-code", Some("Cmd+E")),
    ("format-bullet", Some("Cmd+Alt+8")),
    ("format-ordered", Some("Cmd+Alt+7")),
    ("format-task", None),
    ("format-quote", Some("Cmd+Shift+B")),
    ("format-code-block", Some("Cmd+Alt+C")),
    ("format-link", Some("Cmd+K")),
    ("transform-upper", None),
    ("transform-lower", None),
    ("transform-title", None),
    ("transform-cjk-spacing", None),
    ("transform-full-punct", None),
    ("transform-half-punct", None),
];

/// A menu item with the label and shortcut this file gives its id.
pub fn item(app: &AppHandle, id: &str, english: bool) -> tauri::Result<tauri::menu::MenuItem<tauri::Wry>> {
    tauri::menu::MenuItem::with_id(app, id, label(id, english), true, accelerator(id))
}

/// The shortcut of a menu item; `Cmd` in the table is the Ctrl key outside macOS, where it would mean the Windows key.
pub fn accelerator(id: &str) -> Option<String> {
    let shortcut = MENU_ITEMS.iter().find(|(item, _)| *item == id).and_then(|(_, shortcut)| *shortcut)?;
    Some(if cfg!(target_os = "macos") { shortcut.to_owned() } else { shortcut.replacen("Cmd", "Ctrl", 1) })
}

/// The menu item a key belongs to, held with Ctrl; `key` is a Windows virtual-key code. Cut, copy, paste and Select All
/// are not here: the page does those itself.
#[cfg(windows)]
pub fn for_key(key: u32, shift: bool, alt: bool) -> Option<&'static str> {
    // Ctrl++ on the number row, plus the numeric keypad's add and subtract keys.
    if !alt {
        match key {
            0xBB | 0x6B => return Some("zoom-in"),
            0x6D => return Some("zoom-out"),
            _ => {}
        }
    }
    let name = match key {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key)?,
        0xBC => ',',
        0xBD => '-',
        _ => return None,
    };
    let wanted = format!("Cmd+{}{}{name}", if shift { "Shift+" } else { "" }, if alt { "Alt+" } else { "" });
    MENU_ITEMS.iter().find(|(id, shortcut)| *shortcut == Some(wanted.as_str()) && !matches!(*id, "open-path" | "phone-viewing")).map(|(id, _)| *id)
}

/// A menu of the items named, in order; an empty name is a separator.
fn menu_of(app: &AppHandle, id: &str, english: bool, items: &[&str]) -> tauri::Result<tauri::menu::Submenu<tauri::Wry>> {
    let menu = tauri::menu::Submenu::with_id(app, id, label(id, english), true)?;
    for id in items {
        if id.is_empty() { menu.append(&tauri::menu::PredefinedMenuItem::separator(app)?)?; } else { menu.append(&item(app, id, english)?)?; }
    }
    Ok(menu)
}

/// The Format menu, the same on every system.
pub fn format_menu(app: &AppHandle, english: bool) -> tauri::Result<tauri::menu::Submenu<tauri::Wry>> {
    let menu = menu_of(app, "format", english, &[
        "format-paragraph", "format-heading1", "format-heading2", "format-heading3", "format-heading4", "format-heading5", "format-heading6", "",
        "format-bold", "format-italic", "format-strike", "format-inline-code", "",
        "format-bullet", "format-ordered", "format-task", "format-quote", "format-code-block", "",
        "format-link", "",
    ])?;
    menu.append(&menu_of(app, "transform", english, &["transform-upper", "transform-lower", "transform-title", "transform-cjk-spacing", "transform-full-punct", "transform-half-punct"])?)?;
    Ok(menu)
}

/// The menu bar of a Windows window. Tauri's default menu is made for macOS: here the settings and Quit are in File.
/// "Open Path…" is left out, since the file dialog of Windows takes a pasted path, and so is phone viewing, which
/// Windows does not have yet.
#[cfg(windows)]
pub fn for_windows(app: &AppHandle, english: bool, recent: &tauri::menu::Submenu<tauri::Wry>) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::PredefinedMenuItem;
    let file = menu_of(app, "menu-file", english, &[
        "new", "new-window", "open", "open-folder", "", "save", "save-as", "recover-drafts", "close-tab", "",
        "export-md", "export-text", "export-pdf", "export-html", "", "print", "", "preferences", "", "quit",
    ])?;
    file.insert(recent, 4)?;
    let edit = tauri::menu::Submenu::with_id_and_items(app, "menu-edit", label("menu-edit", english), true, &[
        &PredefinedMenuItem::cut(app, Some(label("cut", english)))?,
        &PredefinedMenuItem::copy(app, Some(label("copy", english)))?,
        &PredefinedMenuItem::paste(app, Some(label("paste", english)))?,
        &PredefinedMenuItem::select_all(app, Some(label("select-all", english)))?,
        &PredefinedMenuItem::separator(app)?,
        &item(app, "find", english)?,
    ])?;
    let view = menu_of(app, "menu-view", english, &["toggle-reading", "toggle-source", "view-toolbar", "view-sidebar", "view-outline", "", "zoom-in", "zoom-out", "zoom-reset"])?;
    tauri::menu::Menu::with_items(app, &[&file, &edit, &format_menu(app, english)?, &view])
}

/// The language the menu is in, without reading the settings file again.
pub fn english() -> bool { ENGLISH.load(Ordering::Relaxed) }
/// Records the language the menu was just built in.
pub fn built_in(english: bool) { ENGLISH.store(english, Ordering::Relaxed); }

pub fn set_language(app: &AppHandle, language: &str) {
    let english = language == "en-US";
    ENGLISH.store(english, Ordering::Relaxed);
    if let Some(menu) = app.menu() {
        if let Ok(items) = menu.items() {
            for item in items {
                relabel(&item, english);
            }
        }
    }
}

/// Whether a menu item applies to the kind of document in front (T88). The frontend refuses the same actions
/// on its own, so this only keeps the menu honest.
pub fn enabled_for(id: &str, kind: &str) -> bool {
    let formatting = id == "format" || id == "transform" || id.starts_with("format-") || id.starts_with("transform-");
    match kind {
        // A PDF is read-only: nothing to save, export, print from here or switch to source.
        "pdf" => !(formatting || matches!(id, "save" | "save-as" | "export-md" | "export-text" | "export-pdf" | "export-html" | "print" | "toggle-source" | "toggle-reading")),
        // An image is only looked at (T155), and has no text to find.
        "image" => enabled_for(id, "pdf") && id != "find",
        // Text and source files have no Markdown structure.
        "text" | "code" => !(formatting || matches!(id, "export-md" | "export-text" | "toggle-source")),
        _ => true,
    }
}

/// Whether `set_document_kind` decides if this item is enabled. Items it does not build itself, such as the
/// entries of Open Recent (enabled when their file is reachable) and its "No Recent Items", keep their state.
pub fn follows_document_kind(id: &str) -> bool {
    id == "format" || id == "transform" || MENU_ITEMS.iter().any(|(item, _)| *item == id)
}

/// Must run on the main thread.
pub fn set_document_kind(app: &AppHandle, kind: &str) {
    fn apply(item: &MenuItemKind<tauri::Wry>, kind: &str) {
        match item {
            MenuItemKind::MenuItem(item) => {
                let id = item.id().as_ref().to_owned();
                if follows_document_kind(&id) { let _ = item.set_enabled(enabled_for(&id, kind)); }
            }
            MenuItemKind::Submenu(submenu) => {
                let id = submenu.id().as_ref().to_owned();
                // Open Recent manages its own entries (`recent.rs`).
                if id == "open-recent" { return; }
                if follows_document_kind(&id) { let _ = submenu.set_enabled(enabled_for(&id, kind)); }
                if let Ok(children) = submenu.items() { for child in &children { apply(child, kind); } }
            }
            _ => {}
        }
    }
    if let Some(menu) = app.menu() {
        if let Ok(items) = menu.items() { for item in &items { apply(item, kind); } }
    }
}

/// The kind the menu was last set for. Every window reports its kind each time it is focused; when the kind
/// is the one already applied there is nothing to change, and walking the menu to set some sixty items to the
/// state they already have is skipped (T99).
static APPLIED_KIND: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
fn kind_changes(kind: &str) -> bool {
    let Ok(mut applied) = APPLIED_KIND.lock() else { return true };
    if *applied == kind { return false; }
    kind.clone_into(&mut applied);
    true
}

#[tauri::command]
pub fn set_menu_state(app: AppHandle, window: tauri::WebviewWindow, kind: String) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    if !matches!(kind.as_str(), "markdown" | "text" | "code" | "pdf" | "image") { return Err("INVALID_KIND".into()); }
    if !kind_changes(&kind) { return Ok(()); }
    let handle = app.clone();
    app.run_on_main_thread(move || set_document_kind(&handle, &kind)).map_err(|_| "IO_ERROR".into())
}

fn relabel(item: &MenuItemKind<tauri::Wry>, english: bool) {
    match item {
        MenuItemKind::MenuItem(item) => {
            let translated = label(item.id().as_ref(), english);
            if !translated.is_empty() { let _ = item.set_text(translated); }
        }
        MenuItemKind::Submenu(submenu) => {
            let translated = label(submenu.id().as_ref(), english);
            if !translated.is_empty() { let _ = submenu.set_text(translated); }
            if let Ok(children) = submenu.items() {
                for child in &children { relabel(child, english); }
            }
        }
        // Cut, copy and paste of the Windows menu bar have no id of ours; their text tells which they are.
        #[cfg(windows)]
        MenuItemKind::Predefined(item) => {
            let Ok(text) = item.text() else { return };
            if let Some(id) = ["cut", "copy", "paste", "select-all"].into_iter().find(|id| label(id, !english) == text) { let _ = item.set_text(label(id, english)); }
        }
        _ => {}
    }
}

#[cfg(target_os = "macos")]
pub fn install_dock_menu(app: &AppHandle) {
    use objc2::{ffi, runtime::{AnyClass, AnyObject, Imp, Sel}};
    let _ = APP.set(app.clone());
    // Tao owns the application delegate. Add only the optional Dock callbacks to its class.
    unsafe {
        let Some(class) = AnyClass::get(c"TaoAppDelegateParent") else { return };
        let dock: Imp = std::mem::transmute(dock_menu as extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject);
        let action: Imp = std::mem::transmute(new_window as extern "C" fn(*mut AnyObject, Sel, *mut AnyObject));
        let terminate: Imp = std::mem::transmute(should_terminate as extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> isize);
        let _ = ffi::class_addMethod(class as *const _ as *mut _, objc2::sel!(applicationDockMenu:), dock, c"@@:@".as_ptr());
        let _ = ffi::class_addMethod(class as *const _ as *mut _, objc2::sel!(minoNewWindow:), action, c"v@:@".as_ptr());
        let _ = ffi::class_addMethod(class as *const _ as *mut _, objc2::sel!(applicationShouldTerminate:), terminate, c"q@:@".as_ptr());
    }
}

#[cfg(target_os = "macos")]
extern "C" fn dock_menu(this: *mut objc2::runtime::AnyObject, _: objc2::runtime::Sel, _: *mut objc2::runtime::AnyObject) -> *mut objc2::runtime::AnyObject {
    use objc2::{rc::Retained, runtime::AnyObject, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSMenu, NSMenuItem};
    use objc2_foundation::NSString;
    let Some(mtm) = MainThreadMarker::new() else { return std::ptr::null_mut() };
    let menu = NSMenu::new(mtm);
    let title = NSString::from_str(label("new-window", ENGLISH.load(Ordering::Relaxed)));
    let empty = NSString::from_str("");
    let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &title, Some(objc2::sel!(minoNewWindow:)), &empty) };
    unsafe { item.setTarget(this.as_ref()) };
    menu.addItem(&item);
    Retained::autorelease_return(menu).cast::<AnyObject>()
}

#[cfg(target_os = "macos")]
extern "C" fn new_window(_: *mut objc2::runtime::AnyObject, _: objc2::runtime::Sel, _: *mut objc2::runtime::AnyObject) {
    if let Some(app) = APP.get() {
        let _ = crate::windows::create(app, &app.state::<crate::windows::TransferStore>(), None);
    }
}

#[cfg(target_os = "macos")]
extern "C" fn should_terminate(_: *mut objc2::runtime::AnyObject, _: objc2::runtime::Sel, _: *mut objc2::runtime::AnyObject) -> isize {
    use tauri::Emitter;
    if let Some(app) = APP.get() {
        let windows: Vec<_> = app.webview_windows().into_values()
            .filter(|window| crate::is_workspace_window(window.label()))
            .collect();
        if !windows.is_empty() {
            for window in windows { let _ = app.emit_to(window.label(), "app-quit-requested", ()); }
            return 0; // NSTerminateCancel: Webviews close after their save/confirm flow.
        }
    }
    1 // NSTerminateNow
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[cfg(windows)]
    #[test]
    fn windows_zoom_keys_include_plus_and_the_keypad() {
        assert_eq!(for_key(0xBB, true, false), Some("zoom-in"));
        assert_eq!(for_key(0x6B, false, false), Some("zoom-in"));
        assert_eq!(for_key(0x6D, false, false), Some("zoom-out"));
        assert_eq!(for_key(0xBB, true, true), None);
    }
    #[cfg(windows)]
    #[test]
    fn every_shortcut_is_found_by_its_key() {
        for (id, shortcut) in MENU_ITEMS.iter().filter(|(id, _)| *id != "open-path") {
            let Some(shortcut) = shortcut else { continue };
            let key = match shortcut.chars().last().unwrap() { '=' => 0xBB, ',' => 0xBC, '-' => 0xBD, name => name as u32 };
            assert_eq!(for_key(key, shortcut.contains("Shift"), shortcut.contains("Alt")), Some(*id));
        }
        // Copy and the page's own undo stay with the page.
        assert!([b'C', b'V', b'X', b'A', b'Z'].iter().all(|key| for_key(*key as u32, false, false).is_none()));
        assert_eq!(for_key(b'O' as u32, false, true), None);
    }
    #[test]
    fn the_menu_is_set_again_only_when_the_kind_of_document_changes() {
        // The first report of a kind applies it; the same kind again, as on every window focus, does not.
        assert!(kind_changes("pdf"));
        assert!(!kind_changes("pdf"));
        assert!(!kind_changes("pdf"));
        assert!(kind_changes("markdown"));
        assert!(!kind_changes("markdown"));
        assert!(kind_changes("pdf"));
    }
    #[test]
    fn the_language_the_menu_was_built_in_is_remembered() {
        built_in(true);
        assert!(english());
        built_in(false);
        assert!(!english());
    }

    #[test]
    fn reading_mode_has_its_shortcut_and_both_labels() {
        let command = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
        assert_eq!(accelerator("toggle-reading"), Some(format!("{command}+Shift+R")));
        assert_eq!(label("toggle-reading", false), "阅读模式");
        assert_eq!(label("toggle-reading", true), "Reading Mode");
        // ⌘E stays with inline code; reading mode did not take it.
        assert_eq!(accelerator("format-inline-code"), Some(format!("{command}+E")));
    }

    #[test]
    fn menu_items_follow_the_kind_of_document() {
        for (id, _) in MENU_ITEMS { assert!(enabled_for(id, "markdown"), "{id}"); }
        for id in ["save", "save-as", "export-md", "export-text", "export-pdf", "export-html", "print", "toggle-source", "toggle-reading", "format", "format-bold", "transform-upper"] { assert!(!enabled_for(id, "pdf"), "{id}"); }
        for id in ["new", "open", "open-folder", "open-path", "close-tab", "find", "zoom-in", "zoom-out", "zoom-reset", "view-outline", "view-sidebar", "preferences", "quit", "new-window", "recover-drafts"] { for kind in ["pdf", "text", "code"] { assert!(enabled_for(id, kind), "{id} {kind}"); } }
        for id in ["find", "save", "save-as", "export-pdf", "print", "toggle-reading", "format-bold"] { assert!(!enabled_for(id, "image"), "{id}"); }
        for id in ["open", "close-tab", "zoom-in", "zoom-out", "zoom-reset", "view-sidebar", "preferences"] { assert!(enabled_for(id, "image"), "{id}"); }
        for kind in ["text", "code"] {
            for id in ["save", "save-as", "export-pdf", "export-html", "print", "toggle-reading"] { assert!(enabled_for(id, kind), "{id} {kind}"); }
            for id in ["export-md", "export-text", "toggle-source", "format", "format-heading1", "format-link", "transform", "transform-lower"] { assert!(!enabled_for(id, kind), "{id} {kind}"); }
        }
    }

    #[test]
    fn only_the_items_the_menu_builds_follow_the_kind_of_document() {
        for (id, _) in MENU_ITEMS { assert!(follows_document_kind(id), "{id}"); }
        assert!(follows_document_kind("format") && follows_document_kind("transform"));
        for id in ["no-recent", "recent:markdown:abc", "open-recent", "ctx:copy", "", "about"] { assert!(!follows_document_kind(id), "{id}"); }
    }

    #[test]
    fn every_menu_item_is_labeled_in_both_languages_and_shortcuts_do_not_collide() {
        let mut seen = HashSet::new();
        for (id, shortcut) in MENU_ITEMS {
            assert!(!label(id, false).is_empty() && !label(id, true).is_empty(), "{id}");
            if let Some(shortcut) = shortcut { assert!(seen.insert(*shortcut), "{id} reuses {shortcut}"); }
        }
        let ids: HashSet<_> = MENU_ITEMS.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids.len(), MENU_ITEMS.len());
        assert!(ids.contains("toggle-reading"));
    }
}
