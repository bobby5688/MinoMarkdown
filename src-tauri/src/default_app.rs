//! Making Mino the app that opens Markdown files from the Finder (the "default app" in the settings).
//! LaunchServices keeps one handler per content type; `.md` and `.markdown` are resolved to whatever type this Mac
//! gives them, because a Mac where no app declares `net.daringfireball.markdown` gives them a dynamic type.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{Manager, WebviewWindow};

/// The Markdown type most apps declare; always included besides what the extensions resolve to.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MARKDOWN_TYPE: &str = "net.daringfireball.markdown";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DefaultApp {
    /// Mino opens every Markdown type.
    pub is_default: bool,
    /// The name of the app that opens Markdown files now, when it is not Mino.
    pub current: Option<String>,
}

/// The `.app` folder the running executable sits in, or `None` for a development build run from `target/`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn bundle_of(executable: &Path) -> Option<PathBuf> {
    executable.ancestors().find(|path| path.extension().is_some_and(|ext| ext == "app") && path.join("Contents/Info.plist").is_file()).map(Path::to_path_buf)
}

/// The content types first, without duplicates, in a stable order.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn unique_types(types: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = Vec::new();
    for value in types { if !value.is_empty() && !seen.contains(&value) { seen.push(value); } }
    seen
}

#[cfg(target_os = "macos")]
mod launch_services {
    use core_foundation::{array::{CFArray, CFArrayRef}, base::{Boolean, TCFType}, error::CFErrorRef, string::{CFString, CFStringRef}, url::{CFURL, CFURLRef}};
    use std::path::Path;

    const ROLES_ALL: u32 = 0xFFFF_FFFF;

    // LaunchServices and the type functions are documented as safe to call from any thread.
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        static kUTTagClassFilenameExtension: CFStringRef;
        fn UTTypeCreatePreferredIdentifierForTag(tag_class: CFStringRef, tag: CFStringRef, conforming_to: CFStringRef) -> CFStringRef;
        fn LSCopyDefaultRoleHandlerForContentType(content_type: CFStringRef, role: u32) -> CFStringRef;
        fn LSSetDefaultRoleHandlerForContentType(content_type: CFStringRef, role: u32, bundle_id: CFStringRef) -> i32;
        fn LSCopyApplicationURLsForBundleIdentifier(bundle_id: CFStringRef, error: *mut CFErrorRef) -> CFArrayRef;
        fn LSRegisterURL(url: CFURLRef, update: Boolean) -> i32;
    }

    fn created(value: CFStringRef) -> Option<String> {
        (!value.is_null()).then(|| unsafe { CFString::wrap_under_create_rule(value) }.to_string())
    }

    pub fn type_for_extension(extension: &str) -> Option<String> {
        let tag = CFString::new(extension);
        created(unsafe { UTTypeCreatePreferredIdentifierForTag(kUTTagClassFilenameExtension, tag.as_concrete_TypeRef(), std::ptr::null()) })
    }

    pub fn handler(content_type: &str) -> Option<String> {
        let content_type = CFString::new(content_type);
        created(unsafe { LSCopyDefaultRoleHandlerForContentType(content_type.as_concrete_TypeRef(), ROLES_ALL) })
    }

    pub fn set_handler(content_type: &str, bundle_id: &str) -> bool {
        let (content_type, bundle_id) = (CFString::new(content_type), CFString::new(bundle_id));
        unsafe { LSSetDefaultRoleHandlerForContentType(content_type.as_concrete_TypeRef(), ROLES_ALL, bundle_id.as_concrete_TypeRef()) == 0 }
    }

    /// The file name of the app with this identifier, without `.app`.
    pub fn app_name(bundle_id: &str) -> Option<String> {
        let id = CFString::new(bundle_id);
        let urls = unsafe { LSCopyApplicationURLsForBundleIdentifier(id.as_concrete_TypeRef(), std::ptr::null_mut()) };
        if urls.is_null() { return None; }
        let urls: CFArray<CFURL> = unsafe { CFArray::wrap_under_create_rule(urls) };
        let first = urls.iter().next()?.to_path()?;
        first.file_stem().map(|name| name.to_string_lossy().into_owned())
    }

    /// Tells LaunchServices about this copy of the app, so a copy just moved into place can be chosen.
    pub fn register(bundle: &Path) {
        if let Some(url) = CFURL::from_path(bundle, true) { unsafe { LSRegisterURL(url.as_concrete_TypeRef(), 1); } }
    }
}

#[cfg(target_os = "macos")]
fn markdown_types() -> Vec<String> {
    let resolved = crate::file_kinds::MARKDOWN_EXTENSIONS.iter().filter_map(|ext| launch_services::type_for_extension(ext));
    unique_types(std::iter::once(MARKDOWN_TYPE.to_string()).chain(resolved))
}

#[cfg(target_os = "macos")]
fn state(bundle_id: &str) -> DefaultApp {
    let other = markdown_types().into_iter().filter_map(|content_type| match launch_services::handler(&content_type) {
        Some(handler) if handler.eq_ignore_ascii_case(bundle_id) => None,
        handler => Some(handler),
    }).next();
    match other {
        None => DefaultApp { is_default: true, current: None },
        Some(handler) => DefaultApp { is_default: false, current: handler.map(|id| launch_services::app_name(&id).unwrap_or(id)) },
    }
}

/// Windows shows the program behind `.md` by its description; whether it is this one is told by the executable.
#[cfg(windows)]
fn state(_: &str) -> DefaultApp {
    let own = std::env::current_exe().and_then(std::fs::canonicalize).ok();
    let is_own = |extension: &&str| crate::win32::associated_program(extension).and_then(|program| std::fs::canonicalize(program).ok()).is_some_and(|program| Some(program) == own);
    match crate::file_kinds::MARKDOWN_EXTENSIONS.iter().find(|extension| !is_own(extension)) {
        None => DefaultApp { is_default: true, current: None },
        Some(extension) => DefaultApp { is_default: false, current: crate::win32::associated_program(extension).and_then(|_| crate::win32::associated_name(extension)) },
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn state(_: &str) -> DefaultApp { DefaultApp { is_default: false, current: None } }

#[tauri::command(async)]
pub fn markdown_default_app(window: WebviewWindow) -> Result<DefaultApp, String> {
    crate::require_app_window(&window)?;
    Ok(state(&window.app_handle().config().identifier))
}

/// `NOT_BUNDLED` for a development build, which LaunchServices cannot open files with; `LAUNCH_SERVICES` when
/// macOS refused or Mino still is not the handler afterwards.
#[tauri::command(async)]
pub fn make_default_markdown_app(window: WebviewWindow) -> Result<DefaultApp, String> {
    crate::require_app_window(&window)?;
    // Windows lets only the user choose: its page for it opens, and the settings page asks again when it is shown.
    #[cfg(windows)]
    return if crate::win32::open_url("ms-settings:defaultapps") { Ok(state("")) } else { Err("LAUNCH_SERVICES".into()) };
    #[cfg(not(windows))]
    {
    let bundle = std::env::current_exe().ok().as_deref().and_then(bundle_of).ok_or("NOT_BUNDLED")?;
    let bundle_id = window.app_handle().config().identifier.clone();
    #[cfg(target_os = "macos")]
    {
        launch_services::register(&bundle);
        // Every type is tried, even after one fails.
        let failed = markdown_types().iter().filter(|content_type| !launch_services::set_handler(content_type, &bundle_id)).count();
        let now = state(&bundle_id);
        if failed == 0 && now.is_default { Ok(now) } else { Err("LAUNCH_SERVICES".into()) }
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (bundle, bundle_id); Err("LAUNCH_SERVICES".into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_executable_inside_an_app_bundle_counts() {
        let dir = crate::fs::test_dir("default-app");
        let macos = dir.join("Mino.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        assert_eq!(bundle_of(&macos.join("mino")), None);
        std::fs::write(dir.join("Mino.app/Contents/Info.plist"), "").unwrap();
        assert_eq!(bundle_of(&macos.join("mino")), Some(dir.join("Mino.app")));
        assert_eq!(bundle_of(Path::new("/tmp/target/debug/mino")), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn types_keep_their_first_place_and_drop_repeats() {
        let types = unique_types(["a", "b", "", "a", "c"].map(String::from));
        assert_eq!(types, ["a", "b", "c"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_mac_resolves_markdown_extensions() {
        let types = markdown_types();
        assert_eq!(types[0], MARKDOWN_TYPE);
        assert!(launch_services::type_for_extension("md").is_some_and(|value| !value.is_empty()));
    }
}
