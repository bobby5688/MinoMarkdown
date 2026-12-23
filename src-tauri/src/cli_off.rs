//! `mino export` outside macOS: not available yet, because the page is drawn and printed by macOS (`cli.rs`). Asking for it says
//! so instead of opening a window. Any other arguments are files: Windows starts the app with the ones to open.
use std::ffi::OsString;

pub(crate) fn requested(args: &[OsString]) -> bool {
    args.first().is_some_and(|first| ["export", "help", "--help", "-h", "--version", "-V"].iter().any(|word| first == word))
}

pub(crate) fn run(args: &[OsString], _context: tauri::Context<tauri::Wry>) -> ! {
    #[cfg(windows)]
    crate::win32::attach_console();
    if args.first().is_some_and(|first| first == "--version" || first == "-V") {
        println!("mino {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0)
    }
    eprintln!("UNSUPPORTED_PLATFORM: Windows 版暂不支持命令行导出，请在窗口里导出 HTML / command-line export is not available on Windows yet; export HTML from the window");
    std::process::exit(1)
}

/// There is no export window here.
pub(crate) fn require_export_label(_label: &str) -> Result<(), String> { Err("OUT_OF_SCOPE".into()) }

#[cfg(test)]
mod tests {
    #[test]
    fn files_to_open_are_not_a_command() {
        let asked = |word: &str| super::requested(&[word.into()]);
        assert!(asked("export") && asked("--help") && asked("--version"));
        assert!(!asked(r"C:\notes\export") && !asked("note.md") && !super::requested(&[]));
    }
}
