mod documents;
mod drafts;
mod fs;
mod markdown_images;
mod workspace;
mod snapshots;
mod open_intents;
mod open_path;
mod recent;
mod settings;
mod staging;
mod windows;
mod native_menu;
mod app_assets;
mod ai;
mod keychain;
mod system_fonts;
mod file_kinds;
mod text_encoding;
mod positions;
mod reading;
#[cfg(windows)]
mod speech;
mod context_menu;
mod pdf_export;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "macos")]
mod cli;
#[cfg(not(target_os = "macos"))]
#[path = "cli_off.rs"]
mod cli;
mod default_app;
// Phone viewing (T140–T142). The settings page of T142 turns it on.
#[cfg(target_os = "macos")]
mod remote;

/// The phone viewing server without the app, for development only (`cargo run --example remote_dev_server`).
#[cfg(all(target_os = "macos", debug_assertions))]
#[doc(hidden)]
pub fn remote_dev_server(args: &[String]) -> Result<(), String> { remote::dev::run(args) }

use tauri::{Emitter, Manager};
use tauri::menu::Submenu;
#[cfg(not(windows))]
use tauri::menu::{Menu, MenuItemKind, PredefinedMenuItem};

pub(crate) fn is_workspace_window(label: &str) -> bool { label == "main" || label.starts_with("workspace-") }
/// The first line of every command: only the app's own document windows may call it.
pub(crate) fn require_workspace_window(window: &tauri::WebviewWindow) -> Result<(), String> { require_workspace_label(window.label()) }
pub(crate) fn require_workspace_label(label: &str) -> Result<(), String> { if is_workspace_window(label) { Ok(()) } else { Err("OUT_OF_SCOPE".into()) } }
/// The settings window (T113) is one of the app's windows but holds no document: it may read and change settings,
/// list fonts and manage the AI configuration, and nothing that touches a file or a document.
pub(crate) fn is_app_window(label: &str) -> bool { is_workspace_window(label) || label == windows::SETTINGS_WINDOW }
pub(crate) fn require_app_window(window: &tauri::WebviewWindow) -> Result<(), String> { if is_app_window(window.label()) { Ok(()) } else { Err("OUT_OF_SCOPE".into()) } }
/// The commands a page needs to be drawn for export: a document window's, or the one of `mino export` (T150).
pub(crate) fn require_page_label(label: &str) -> Result<(), String> { require_workspace_label(label).or_else(|_| cli::require_export_label(label)) }
fn focused_workspace(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    app.webview_windows().into_values().find(|window| is_workspace_window(window.label()) && window.is_focused().unwrap_or(false))
        .or_else(|| app.state::<windows::ActiveWindow>().0.lock().ok().and_then(|label| app.get_webview_window(&label)))
        .or_else(|| app.get_webview_window("main"))
        .or_else(|| app.webview_windows().into_values().find(|window| is_workspace_window(window.label())))
}

/// Whether a webview may load this URL as a page or a frame: only the app's own entry page (the bundled one, or
/// Vite's in a development build) and empty frames. A link that escaped the frontend's own handling, a remote
/// page, and any other page of the app's origin (a relative link such as `notes.md` resolves there) are refused.
fn navigation_allowed(url: &tauri::Url, development: bool) -> bool {
    // The bundled page is loaded as `tauri://localhost`, whose path is empty: only http(s) URLs get "/" for free.
    let entry = matches!(url.path(), "" | "/" | "/index.html");
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost") && entry,
        // WebView2 shows the app's own pages under this address.
        "http" if cfg!(windows) && url.host_str() == Some("tauri.localhost") => url.port().is_none() && entry,
        "http" if development => url.host_str() == Some("127.0.0.1") && url.port() == Some(1420) && entry,
        "about" => matches!(url.path(), "blank" | "srcdoc"),
        _ => false,
    }
}

/// Runs what makes a window. On Windows a window made inside an event handler waits forever for its webview, which
/// needs the event loop that is waiting for it, so there it gets a thread of its own.
fn off_the_event_loop(app: &tauri::AppHandle, work: impl FnOnce(&tauri::AppHandle) + Send + 'static) {
    #[cfg(windows)]
    {
        let app = app.clone();
        std::thread::spawn(move || work(&app));
    }
    #[cfg(not(windows))]
    work(app);
}

/// Does what a menu item says, chosen in the menu or by its shortcut.
fn menu_chosen(app: &tauri::AppHandle, id: &str) {
    if id == "quit" {
        for window in app.webview_windows().into_values().filter(|window| is_workspace_window(window.label())) {
            let _ = app.emit_to(window.label(), "app-quit-requested", ());
        }
    } else if id == "new-window" {
        off_the_event_loop(app, |app| { let _ = windows::create(app, &app.state::<windows::TransferStore>(), None); });
    } else if let Some(rest) = id.strip_prefix(context_menu::PREFIX) {
        // A right-click menu item never runs as the main-menu item of the same name (T105), and it goes
        // to the window that showed the menu, which need not be the focused one.
        if let Some((label, id)) = context_menu::target(rest) {
            if app.get_webview_window(label).is_some() { context_menu::chosen(app, label, id); }
        }
    } else if matches!(id, "preferences" | "phone-viewing") {
        // Opened from here and not through a document window, so the menu item also works while the
        // settings window itself is in front. Phone Viewing opens its page (T142).
        let id = id.to_owned();
        off_the_event_loop(app, move |app| {
            if windows::open_settings(app, (id == "phone-viewing").then_some("remote")).is_err() {
                if let Some(window) = focused_workspace(app) { let _ = app.emit_to(window.label(), "menu-action", id); }
            }
        });
    } else if id == "close-tab" && windows::settings_focused(app) {
        // ⌘W closes the window in front: the settings window, not a document behind it.
        windows::close_settings(app);
    } else if let Some(window) = focused_workspace(app) {
        let _ = app.emit_to(window.label(), "menu-action", id);
    }
}

/// Route accelerators to their original webview even when focus changes before dispatch.
#[cfg(windows)]
fn dispatch_shortcut(app: &tauri::AppHandle, label: &str, id: &str) {
    if app.get_webview_window(label).is_none() { return; }
    match id {
        "quit" | "new-window" | "preferences" => menu_chosen(app, id),
        "close-tab" if label == windows::SETTINGS_WINDOW => windows::close_settings(app),
        _ if is_workspace_window(label) => { let _ = app.emit_to(label, "menu-action", id); }
        _ => {}
    }
}

/// The shortcuts of the menu while the page has the keyboard, which is nearly always: WebView2 is another process, and
/// the keys it gets never reach the message loop where Windows looks them up in the menu.
#[cfg(windows)]
fn shortcut_for_window(label: &str, id: &str) -> bool {
    is_workspace_window(label) || (label == windows::SETTINGS_WINDOW && matches!(id, "close-tab" | "quit" | "new-window" | "preferences"))
}

#[cfg(windows)]
unsafe fn menu_shortcuts(app: tauri::AppHandle, label: String, controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller) -> windows_core::Result<()> {
    use webview2_com::{AcceleratorKeyPressedEventHandler, Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PHYSICAL_KEY_STATUS}};
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        let (mut kind, mut key, mut status) = (Default::default(), 0, COREWEBVIEW2_PHYSICAL_KEY_STATUS::default());
        args.KeyEventKind(&mut kind)?;
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN { return Ok(()); }
        args.VirtualKey(&mut key)?;
        let Some(id) = win32::menu_modifiers().and_then(|(shift, alt)| native_menu::for_key(key, shift, alt)) else { return Ok(()) };
        if !shortcut_for_window(&label, id) { return Ok(()); }
        args.SetHandled(true)?;
        args.PhysicalKeyStatus(&mut status)?;
        // A key held down repeats; only zooming goes on with it.
        if status.WasKeyDown.as_bool() && !id.starts_with("zoom-") { return Ok(()); }
        // Not from inside the webview's own event, which the action may close.
        let handle = app.clone();
        let origin = label.clone();
        tauri::async_runtime::spawn(async move {
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || dispatch_shortcut(&app, &origin, id));
        });
        Ok(())
    }));
    controller.add_AcceleratorKeyPressed(&handler, &mut 0)
}

fn navigation_guard() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("mino-navigation")
        .on_navigation(|_webview, url| navigation_allowed(url, cfg!(debug_assertions)))
        .on_webview_ready(|webview| {
            // The browser's own keys would reload the page (Ctrl+R, F5) and lose what is not saved, or open its find
            // bar and print dialog in place of the app's.
            #[cfg(windows)]
            let (app, label) = (webview.app_handle().clone(), webview.label().to_owned());
            #[cfg(windows)]
            let _ = webview.with_webview(move |webview| unsafe {
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
                use windows_core::Interface;
                let settings = webview.controller().CoreWebView2().and_then(|view| view.Settings()).and_then(|settings| settings.cast::<ICoreWebView2Settings3>());
                if let Ok(settings) = settings { let _ = settings.SetAreBrowserAcceleratorKeysEnabled(false); }
                let _ = menu_shortcuts(app, label, &webview.controller());
            });
            #[cfg(not(windows))]
            let _ = webview;
        })
        .build()
}

/// The files Windows starts the program with, or passes on when it is started again, go to the window in front.
#[cfg(windows)]
fn open_arguments(app: &tauri::AppHandle, args: &[String], folder: &std::path::Path) {
    let urls: Vec<_> = args.iter().filter_map(|path| tauri::Url::from_file_path(folder.join(path)).ok()).collect();
    let target = focused_workspace(app).map_or_else(|| "main".to_owned(), |window| window.label().to_owned());
    if open_intents::enqueue_opened(&app.state::<open_intents::IntentStore>(), &urls, &target) { let _ = app.emit_to(target.as_str(), "open-intents-available", ()); }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    // Started with arguments it is the command `mino export` (T150); Finder, the Dock and `open` pass none.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if cli::requested(&args) { cli::run(&args, context) }
    let builder = tauri::Builder::default();
    // First of all plugins: a second start hands over its files and ends before it touches anything.
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, folder| {
        open_arguments(app, args.get(1..).unwrap_or_default(), std::path::Path::new(&folder));
        if let Some(window) = focused_workspace(app) { let _ = window.unminimize(); let _ = window.set_focus(); }
    }));
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(navigation_guard())
        .register_asynchronous_uri_scheme_protocol("mino-asset", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let label = ctx.webview_label().to_owned();
            tauri::async_runtime::spawn_blocking(move || responder.respond(documents::asset_response(&app, &label, request.uri().path())));
        })
        .manage(staging::StagingStore::default())
        .manage(drafts::DraftClaims::default())
        .manage(workspace::WorkspaceStore::default())
        .manage(workspace::SearchState::default())
        .manage(snapshots::SnapshotStore::default())
        .manage(open_intents::IntentStore::default())
        .manage(windows::TransferStore::default())
        .manage(windows::ActiveWindow::default())
        .manage(windows::SettingsTab::default())
        .manage(ai::AiState::default());
    #[cfg(target_os = "macos")]
    let builder = builder.manage(remote::service::RemoteService::default());
    builder
        .setup(|app| {
            app.manage(documents::DocumentStore::new(app.path().app_data_dir()?));
            let handle = app.handle();
            windows::show_if_webview_stalls(handle.clone(), "main".into());
            // Listing recent files asks the disk about each of them, and one on a volume that does not answer
            // would hold up the launch. The list is read off the main thread and the menu filled in when it is ready (T99).
            let recent_handle = handle.clone();
            std::thread::spawn(move || recent::refresh_menu(&recent_handle));
            #[cfg(target_os = "macos")]
            native_menu::install_dock_menu(handle);
            // Phone viewing starts again when the user left it on (T142); otherwise nothing listens.
            #[cfg(target_os = "macos")]
            {
                let remote_handle = handle.clone();
                tauri::async_runtime::spawn(async move { remote_handle.state::<remote::service::RemoteService>().resume(&remote_handle).await });
            }
            #[cfg(windows)]
            {
                let args: Vec<_> = std::env::args().skip(1).collect();
                if let Ok(folder) = std::env::current_dir() { open_arguments(handle, &args, &folder); }
            }
            Ok(())
        })
        .menu(|app| {
            // The settings file is read once at launch; the menu is built in its language and remembers it.
            let english = settings::initial_language(app) == "en-US";
            native_menu::built_in(english);
            let recent_menu = Submenu::with_id(app, "open-recent", native_menu::label("open-recent", english), true)?;
            app.manage(recent::RecentMenu(recent_menu.clone()));
            #[cfg(windows)]
            return native_menu::for_windows(app, english, &recent_menu);
            #[cfg(not(windows))]
            {
            let menu = Menu::default(app)?;
            for item in menu.items()? {
                if let MenuItemKind::Submenu(submenu) = item {
                    let title = submenu.text()?;
                    if title == "File" || title == "文件" {
                        submenu.prepend_items(&[
                            &native_menu::item(app, "new", english)?,
                            &native_menu::item(app, "new-window", english)?,
                            &native_menu::item(app, "open", english)?,
                            &native_menu::item(app, "open-folder", english)?,
                            &native_menu::item(app, "open-path", english)?,
                            &recent_menu,
                            &PredefinedMenuItem::separator(app)?,
                            &native_menu::item(app, "save", english)?,
                            &native_menu::item(app, "save-as", english)?,
                            &native_menu::item(app, "recover-drafts", english)?,
                            &native_menu::item(app, "close-tab", english)?,
                            &PredefinedMenuItem::separator(app)?,
                            &native_menu::item(app, "export-md", english)?,
                            &native_menu::item(app, "export-text", english)?,
                            &native_menu::item(app, "export-pdf", english)?,
                            &native_menu::item(app, "export-html", english)?,
                            &PredefinedMenuItem::separator(app)?,
                            &native_menu::item(app, "print", english)?,
                            &PredefinedMenuItem::separator(app)?,
                        ])?;
                    } else if title == "Edit" || title == "编辑" {
                        submenu.append_items(&[
                            &PredefinedMenuItem::separator(app)?,
                            &native_menu::item(app, "find", english)?,
                        ])?;
                    } else if title == "View" || title == "视图" {
                        submenu.prepend_items(&[
                            &native_menu::item(app, "toggle-reading", english)?,
                            &native_menu::item(app, "toggle-source", english)?,
                            &native_menu::item(app, "view-toolbar", english)?,
                            &native_menu::item(app, "view-sidebar", english)?,
                            &native_menu::item(app, "view-outline", english)?,
                            &PredefinedMenuItem::separator(app)?,
                            &native_menu::item(app, "zoom-in", english)?,
                            &native_menu::item(app, "zoom-out", english)?,
                            &native_menu::item(app, "zoom-reset", english)?,
                            &PredefinedMenuItem::separator(app)?,
                        ])?;
                    } else if title == app.package_info().name || title == "Mino" {
                        submenu.insert_items(&[
                            &native_menu::item(app, "preferences", english)?,
                            &native_menu::item(app, "phone-viewing", english)?,
                            &PredefinedMenuItem::separator(app)?,
                        ], 2)?;
                        for existing in submenu.items()? {
                            if let MenuItemKind::Predefined(item) = existing {
                                let text = item.text()?;
                                if text.starts_with("Quit ") || text.starts_with("退出") {
                                    submenu.remove(&item)?;
                                }
                            }
                        }
                        submenu.append(&native_menu::item(app, "quit", english)?)?;
                    }
                }
            }
            let format_position = menu.items()?.iter().position(|item| matches!(item, MenuItemKind::Submenu(submenu) if submenu.text().is_ok_and(|title| title == "Edit" || title == "编辑"))).map_or(0, |index| index + 1);
            let format_menu = native_menu::format_menu(app, english)?;
            menu.insert(&format_menu, format_position)?;
            Ok(menu)
            }
        })
        .on_menu_event(|app, event| menu_chosen(app, event.id().as_ref()))
        .on_window_event(|window, event| {
            if !is_workspace_window(window.label()) { return; }
            if let tauri::WindowEvent::Destroyed = event {
                #[cfg(windows)]
                speech::close(window.label());
                // A stream for a window that is gone would run to its end for nobody.
                window.app_handle().state::<ai::AiState>().cancel_window(window.label());
                // Its tabs are gone, so the files they showed may open elsewhere, and their grants end.
                documents::release_window(&window.app_handle().state::<documents::DocumentStore>(), window.label());
                workspace::release_window(&window.app_handle().state::<workspace::WorkspaceStore>(), window.label());
                window.app_handle().state::<drafts::DraftClaims>().release_window(window.label());
            }
            if let tauri::WindowEvent::Focused(true) = event {
                if let Ok(mut active) = window.app_handle().state::<windows::ActiveWindow>().0.lock() { *active = window.label().into(); }
            }
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                // A drop from Finder leaves Finder in front, and macOS spends the next click on bringing this
                // window forward instead of delivering it. The window that took the drop comes forward now.
                let _ = window.set_focus();
                if paths.is_empty() {
                    let _ = window.app_handle().emit_to(window.label(), "open-intents-empty-drop", ());
                } else if open_intents::enqueue_dropped(&window.app_handle().state::<open_intents::IntentStore>(), paths, window.label()) {
                    let _ = window.app_handle().emit_to(window.label(), "open-intents-available", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_assets::read_app_asset,
            documents::open_document,
            pdf_export::export_pdf,
            pdf_export::print_page,
            documents::release_document,
            documents::claim_document,
            documents::choose_unsaved_action,
            documents::ask_first,
            documents::check_document_revision,
            documents::read_disk_version,
            documents::reload_document,
            documents::read_document_range,
            positions::get_reading_position,
            positions::set_reading_position,
            #[cfg(windows)] speech::local_speech,
            reading::reading_shelf,
            reading::visit_book,
            reading::open_book,
            reading::update_book,
            reading::reading_notes,
            reading::reading_position,
            reading::save_position,
            native_menu::set_menu_state,
            context_menu::show_context_menu,
            context_menu::reveal_in_finder,
            context_menu::copy_file_path,
            context_menu::write_clipboard_text,
            context_menu::rename_document,
            context_menu::trash_document,
            documents::save_conflict_copy,
            documents::save_as_document,
            documents::save_document,
            staging::stage_binary,
            staging::read_staged,
            documents::export_html,
            documents::save_note_beside,
            drafts::write_draft,
            drafts::list_drafts,
            drafts::read_draft,
            drafts::discard_draft,
            workspace::choose_workspace,
            workspace::list_children,
            workspace::search_workspace,
            workspace::open_workspace_document,
            workspace::release_workspace,
            workspace::create_workspace_entry,
            workspace::rename_workspace_entry,
            workspace::move_workspace_entry,
            workspace::trash_workspace_entry,
            workspace::workspace_entry_contents,
            snapshots::create_snapshot,
            snapshots::release_snapshot,
            snapshots::read_snapshot,
            snapshots::export_snapshot_md,
            open_intents::take_open_intents,
            open_intents::open_intent_document,
            open_intents::open_intent_workspace,
            open_intents::read_intent_image,
            open_intents::discard_open_intent,
            open_path::open_path,
            recent::remember_recent_document,
            recent::remember_recent_workspace,
            recent::choose_recent_file,
            recent::choose_recent_workspace,
            recent::remember_session,
            recent::restore_session,
            settings::get_settings,
            settings::update_settings,
            windows::create_workspace_window,
            windows::open_settings_window,
            windows::settings_window_ready,
            windows::close_settings_window,
            windows::show_workspace_window,
            windows::open_external,
            windows::take_window_transfer,
            windows::close_workspace_window,
            system_fonts::list_system_fonts,
            default_app::markdown_default_app,
            default_app::make_default_markdown_app,
            ai::ai_get_config,
            ai::ai_set_config,
            ai::ai_set_key,
            ai::ai_clear_key,
            ai::ai_add_provider, ai::ai_remove_provider, ai::ai_list_models,
            ai::ai_chat,
            ai::ai_cancel,
            #[cfg(target_os = "macos")] remote::service::remote_view,
            #[cfg(target_os = "macos")] remote::service::remote_indicator,
            #[cfg(target_os = "macos")] remote::service::remote_set_enabled,
            #[cfg(target_os = "macos")] remote::service::remote_set_keep_awake,
            #[cfg(target_os = "macos")] remote::service::remote_pick_folder,
            #[cfg(target_os = "macos")] remote::service::remote_share_open_folder,
            #[cfg(target_os = "macos")] remote::service::remote_unshare_folder,
            #[cfg(target_os = "macos")] remote::service::remote_remove_device,
            #[cfg(target_os = "macos")] remote::service::remote_set_password,
            #[cfg(target_os = "macos")] remote::service::remote_set_share_open,
            #[cfg(target_os = "macos")] remote::service::remote_set_allow_delete,
        ])
        .build(context)
        .expect("failed to build Mino")
        .run(|_app, _event| {
            #[cfg(target_os = "macos")]
            let (app, event) = (_app, _event);
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = event {
                let target = focused_workspace(app).map(|window| window.label().to_owned()).unwrap_or_else(|| "main".into());
                if open_intents::enqueue_opened(&app.state::<open_intents::IntentStore>(), &urls, &target) {
                    if let Some(window) = app.get_webview_window(&target) {
                        let _ = app.emit_to(window.label(), "open-intents-available", ());
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::navigation_allowed;

    #[cfg(windows)]
    #[test]
    fn settings_shortcuts_never_edit_the_background_document() {
        for id in ["save", "save-as", "find", "format-bold", "toggle-reading", "zoom-in", "print", "new"] {
            assert!(!super::shortcut_for_window("settings", id));
            assert!(super::shortcut_for_window("workspace-2", id));
        }
        assert!(super::shortcut_for_window("settings", "close-tab"));
        assert!(!super::shortcut_for_window("unknown", "close-tab"));
    }

    #[test]
    fn webviews_only_load_the_entry_page_of_the_app() {
        let url = |raw: &str| tauri::Url::parse(raw).unwrap();
        // `tauri://localhost` without a slash is what the release build loads; the URL parser leaves its path empty.
        for ok in ["tauri://localhost", "tauri://localhost/", "tauri://localhost/index.html", "tauri://localhost/index.html?ui-preview=editor#x", "about:blank", "about:srcdoc"] {
            assert!(navigation_allowed(&url(ok), false), "{ok}");
        }
        assert!(navigation_allowed(&url("http://127.0.0.1:1420/"), true));
        assert!(navigation_allowed(&url("http://127.0.0.1:1420/index.html?ui-file=a.md"), true));
        for bad in ["http://127.0.0.1:1420/", "https://example.com/", "http://example.com/index.html", "tauri://localhost/notes.md", "tauri://localhost/assets/x.html", "tauri://evil/index.html",
            "file:///etc/passwd", "mino-asset://localhost/x", "data:text/html,hi", "blob:tauri://localhost/1", "javascript:alert(1)", "ipc://localhost/cmd"] {
            assert!(!navigation_allowed(&url(bad), false), "{bad}");
        }
        // WebView2's form of the same address, and only there.
        assert_eq!(navigation_allowed(&url("http://tauri.localhost/"), false), cfg!(windows));
        for bad in ["http://tauri.localhost/notes.md", "http://tauri.localhost:81/", "http://mino-asset.localhost/", "https://tauri.localhost/"] { assert!(!navigation_allowed(&url(bad), false), "{bad}"); }
        for bad in ["http://127.0.0.1:1421/", "http://localhost:1420/notes.md", "http://127.0.0.1:1420/docs/a.md"] { assert!(!navigation_allowed(&url(bad), true), "{bad}"); }
    }
}
