//! Export from the command line (T150–T154): `mino export <file> --to pdf|html`.
//!
//! The page is the one the menu exports, drawn by the same frontend in a window that is never shown, in a process of
//! its own that has no Dock icon, takes no focus and writes nothing but the output file. The paths the user typed are
//! the grant, as a system dialog's choice is; they stay in Rust, and the page can neither see nor change them.
use crate::{documents::{open_granted_path, DocumentStore}, file_kinds::DocumentKind, settings, snapshots, staging::{DiskAsset, StagedAsset, StagingStore}};
use serde::Serialize;
use std::{ffi::OsString, fs, io::Write, path::{Path, PathBuf}, sync::atomic::{AtomicBool, Ordering}, time::Duration};
use tauri::{AppHandle, Manager, State, WebviewWindow};

/// The window the page is drawn in. `main.tsx` repeats the label.
pub(crate) const EXPORT_WINDOW: &str = "export";
/// How long the page may take before it hands its result back.
const PAGE_TIMEOUT: Duration = Duration::from_secs(300);
/// How long the event loop has to end the process before it is ended outright.
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format { Pdf, Html }
impl Format {
    fn of(name: &str) -> Option<Self> { if name.eq_ignore_ascii_case("pdf") { Some(Self::Pdf) } else if name.eq_ignore_ascii_case("html") { Some(Self::Html) } else { None } }
    fn as_str(self) -> &'static str { match self { Self::Pdf => "pdf", Self::Html => "html" } }
}

#[derive(PartialEq, Eq, Debug)]
struct Request { input: PathBuf, to: Format, output: Option<PathBuf>, style: Option<String>, force: bool }
#[derive(PartialEq, Eq, Debug)]
enum Command { Help, Version, Export(Request) }
/// What is wrong with the command line, with the word it is about.
#[derive(PartialEq, Eq, Debug)]
enum Usage { NoCommand, UnknownCommand(String), UnknownOption(String), MissingValue(String), NoInput, ManyInputs(String), UnknownFormat(String), NoFormat, WrongExtension(&'static str), UnknownStyle(String) }

/// Why an export failed: a fixed code for scripts, and the path or address it is about.
#[derive(PartialEq, Eq, Debug)]
struct Failure { code: String, detail: Option<String> }
impl Failure {
    fn about(code: &str, path: &Path) -> Self { Self { code: code.into(), detail: Some(path.display().to_string()) } }
}

/// Whether the process was started as a command. Finder, the Dock and `open` pass no arguments; what macOS and Xcode
/// may add themselves (`-psn_…`, `-NS…`, `-Apple…`) still starts the app.
pub(crate) fn requested(args: &[OsString]) -> bool {
    args.first().is_some_and(|first| !["-psn_", "-NS", "-Apple"].iter().any(|own| first.to_string_lossy().starts_with(own)))
}

fn parse(args: &[OsString]) -> Result<Command, Usage> {
    let shown = |arg: &OsString| arg.to_string_lossy().into_owned();
    match args.first().map(shown).as_deref() {
        None => return Err(Usage::NoCommand),
        Some("--help" | "-h" | "help") => return Ok(Command::Help),
        Some("--version" | "-V") => return Ok(Command::Version),
        Some("export") => {}
        Some(other) if other.starts_with('-') => return Err(Usage::UnknownOption(other.into())),
        Some(other) => return Err(Usage::UnknownCommand(other.into())),
    }
    let (mut input, mut to, mut output, mut style, mut force, mut only_files) = (None, None, None, None, false, false);
    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        let text = shown(arg);
        if only_files || !text.starts_with('-') || text == "-" {
            if input.replace(PathBuf::from(arg)).is_some() { return Err(Usage::ManyInputs(text)); }
            continue;
        }
        // `--to=pdf` and `--to pdf` are the same.
        let (name, joined) = match text.split_once('=') { Some((name, value)) if name.starts_with("--") => (name.to_owned(), Some(OsString::from(value))), _ => (text.clone(), None) };
        let mut value = || joined.clone().or_else(|| rest.next().cloned()).filter(|value| !value.is_empty()).ok_or(Usage::MissingValue(name.clone()));
        match name.as_str() {
            "--to" => { let format = value()?; to = Some(format.to_str().and_then(Format::of).ok_or_else(|| Usage::UnknownFormat(shown(&format)))?); }
            "-o" | "--output" => output = Some(PathBuf::from(value()?)),
            "--style" => { let id = shown(&value()?); if !settings::STYLE_IDS.contains(&id.as_str()) { return Err(Usage::UnknownStyle(id)); } style = Some(id); }
            "--force" if joined.is_none() => force = true,
            "--help" | "-h" => return Ok(Command::Help),
            "--" => only_files = true,
            _ => return Err(Usage::UnknownOption(text)),
        }
    }
    let input = input.ok_or(Usage::NoInput)?;
    let named = output.as_deref().and_then(Path::extension).and_then(|extension| extension.to_str()).and_then(Format::of);
    let to = to.or(named).ok_or(Usage::NoFormat)?;
    if output.is_some() && named != Some(to) { return Err(Usage::WrongExtension(to.as_str())); }
    Ok(Command::Export(Request { input, to, output, style, force }))
}

/// Everything about the export that is known before a window exists: the document is read and the output is checked,
/// so a wrong path fails at once.
pub(crate) struct Job { documents: DocumentStore, token: String, name: String, kind: &'static str, source: String, to: Format, output: PathBuf, force: bool, settings: settings::Settings, english: bool, ended: AtomicBool }

fn prepare(request: Request, app_data: &Path, settings: settings::Settings) -> Result<Job, Failure> {
    let path = fs::canonicalize(&request.input).map_err(|error| Failure::about(if error.kind() == std::io::ErrorKind::PermissionDenied { "PERMISSION_DENIED" } else { "NOT_FOUND" }, &request.input))?;
    if !path.is_file() { return Err(Failure::about("INVALID_PATH", &path)); }
    if !DocumentKind::of(&path).is_some_and(DocumentKind::is_text) { return Err(Failure::about("UNSUPPORTED_FORMAT", &path)); }
    let output = output_path(&request.output.unwrap_or_else(|| request.input.with_extension(request.to.as_str())))?;
    check_output(&output, &path, request.force)?;
    let documents = DocumentStore::new(app_data.to_owned());
    let document = open_granted_path(&documents, &path).map_err(|code| {
        // The path is resolved and is a regular file, so an open that is refused is one the user may not read.
        Failure::about(if code == "OUT_OF_SCOPE" { "PERMISSION_DENIED" } else { &code }, &path)
    })?;
    let settings = match &request.style { Some(style) => settings.in_style(style), None => settings };
    let english = settings.english();
    Ok(Job { documents, token: document.token, name: document.name, kind: document.kind, source: document.markdown, to: request.to, output, force: request.force, settings, english, ended: AtomicBool::new(false) })
}

/// The output with its folder resolved; the folder must exist.
fn output_path(path: &Path) -> Result<PathBuf, Failure> {
    let invalid = || Failure::about("INVALID_PATH", path);
    let name = path.file_name().ok_or_else(invalid)?;
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent = fs::canonicalize(parent).map_err(|_| Failure::about("NOT_FOUND", parent))?;
    if !parent.is_dir() { return Err(invalid()); }
    Ok(parent.join(name))
}

fn check_output(output: &Path, input: &Path, force: bool) -> Result<(), Failure> {
    use std::os::unix::fs::MetadataExt;
    let Ok(there) = fs::symlink_metadata(output) else { return Ok(()) };
    let same = fs::metadata(input).is_ok_and(|input| (input.dev(), input.ino()) == (there.dev(), there.ino()));
    if !there.is_file() || same { return Err(Failure::about("INVALID_PATH", output)); }
    if force { Ok(()) } else { Err(Failure::about("EXISTS", output)) }
}

/// Puts the finished file in place whole: written beside the target, then renamed over it.
fn write_output(output: &Path, bytes: &[u8], force: bool) -> Result<(), Failure> {
    let failed = |error: std::io::Error| Failure::about(if error.kind() == std::io::ErrorKind::PermissionDenied { "PERMISSION_DENIED" } else { "IO_ERROR" }, output);
    let part = output.with_file_name(format!(".mino-export-{}.tmp", std::process::id()));
    let written = fs::OpenOptions::new().write(true).create_new(true).open(&part).and_then(|mut file| { file.write_all(bytes)?; file.sync_all() }).map_err(failed)
        .and_then(|()| match fs::symlink_metadata(output) {
            Ok(there) if !there.is_file() => Err(Failure::about("INVALID_PATH", output)),
            Ok(_) if !force => Err(Failure::about("EXISTS", output)),
            _ => fs::rename(&part, output).map_err(failed),
        });
    if written.is_err() { let _ = fs::remove_file(&part); }
    written
}

fn usage_text(english: bool) -> String {
    let styles = settings::STYLE_IDS.join(" ");
    if english {
        format!("Usage: mino export <file> [--to pdf|html] [-o <output>] [--style <ID>] [--force]\n\nExports a Markdown, text or source file as the page Mino shows, in Mino's current settings.\n\n  --to pdf|html      The format; without it, the extension of the output decides\n  -o, --output PATH  The output file; without it, beside the source with the new extension\n  --style ID         The reading style for this export only\n  --force            Replace the output file if it exists\n  --help, --version\n\nStyles: {styles}\nExit codes: 0 done (the output path is printed), 1 failed, 2 wrong command")
    } else {
        format!("用法：mino export <文件> [--to pdf|html] [-o <输出文件>] [--style <风格ID>] [--force]\n\n把 Markdown、纯文本或源代码文件按 Mino 当前的设置导出成 PDF 或 HTML。\n\n  --to pdf|html      格式；省略时看输出文件的扩展名\n  -o, --output 路径  输出文件；省略时写在源文件旁边，同名换扩展名\n  --style 风格ID     只在这一次使用的阅读风格\n  --force            输出文件已存在时覆盖\n  --help、--version\n\n风格：{styles}\n退出码：0 成功（打印输出文件的路径），1 失败，2 命令写错")
    }
}

fn usage_problem(usage: &Usage, english: bool) -> String {
    let styles = settings::STYLE_IDS.join(" ");
    match (usage, english) {
        (Usage::NoCommand, true) => "a command is needed".into(),
        (Usage::NoCommand, false) => "没有写命令".into(),
        (Usage::UnknownCommand(word), true) => format!("unknown command: {word}"),
        (Usage::UnknownCommand(word), false) => format!("不认识的命令：{word}"),
        (Usage::UnknownOption(word), true) => format!("unknown option: {word}"),
        (Usage::UnknownOption(word), false) => format!("不认识的选项：{word}"),
        (Usage::MissingValue(word), true) => format!("{word} needs a value"),
        (Usage::MissingValue(word), false) => format!("{word} 后面缺少内容"),
        (Usage::NoInput, true) => "name the file to export".into(),
        (Usage::NoInput, false) => "没有写要导出的文件".into(),
        (Usage::ManyInputs(word), true) => format!("one file at a time; unexpected: {word}"),
        (Usage::ManyInputs(word), false) => format!("一次只能导出一个文件，多出来的是：{word}"),
        (Usage::UnknownFormat(word), true) => format!("unknown format: {word} (use pdf or html)"),
        (Usage::UnknownFormat(word), false) => format!("不认识的格式：{word}（可用 pdf、html）"),
        (Usage::NoFormat, true) => "say which format: --to pdf or --to html".into(),
        (Usage::NoFormat, false) => "没有指定格式：加上 --to pdf 或 --to html".into(),
        (Usage::WrongExtension(extension), true) => format!("the output file must end in .{extension}"),
        (Usage::WrongExtension(extension), false) => format!("输出文件的扩展名要是 .{extension}"),
        (Usage::UnknownStyle(word), true) => format!("unknown style: {word}\nStyles: {styles}"),
        (Usage::UnknownStyle(word), false) => format!("不认识的风格：{word}\n可用的风格：{styles}"),
    }
}

/// What each code means, in Chinese and in English. A code missing here is still printed, as a failed export.
const MESSAGES: &[(&str, &str, &str)] = &[
    ("NOT_FOUND", "找不到文件或文件夹", "no such file or folder"),
    ("PERMISSION_DENIED", "没有权限读写", "permission denied"),
    ("INVALID_PATH", "不是可以使用的文件，或输出就是源文件本身", "not a usable file, or the output is the source itself"),
    ("UNSUPPORTED_FORMAT", "不支持导出这种文件", "this kind of file cannot be exported"),
    ("DOCUMENT_TOO_LARGE", "文件太大", "the file is too large"),
    ("EXISTS", "输出文件已存在，加 --force 才覆盖", "the output file exists; use --force to replace it"),
    ("IMAGE_MISSING", "文档里的图片读不到（只能用文档所在文件夹里的本地图片）", "an image of the document cannot be read (only local images in the document's folder can be used)"),
    ("INVALID_IMAGE", "文档里的图片已损坏或格式不对", "an image of the document is damaged or not what its name says"),
    ("IMAGE_TOO_LARGE", "文档里的图片太大", "an image of the document is too large"),
    ("SNAPSHOT_TOO_LARGE", "文档里的图片太多或总共太大", "the document has too many images, or they are too large together"),
    ("EXPORT_RESOURCE_SHARED_REFERENCE", "文档里有图片和链接共用同一个引用定义，请分开写", "an image and a link of the document share one reference definition; give each its own"),
    ("EXPORT_TOO_LARGE", "导出的页面太大", "the exported page is too large"),
    ("IO_ERROR", "读写文件失败", "reading or writing a file failed"),
    ("TIMEOUT", "生成页面超时", "the page took too long"),
    ("EXPORT_FAILED", "导出失败", "the export failed"),
];
fn message(code: &str, english: bool) -> &'static str {
    let known = |code: &str| MESSAGES.iter().find(|(name, ..)| *name == code).map(|(_, chinese, plain)| if english { *plain } else { *chinese });
    known(code).or_else(|| known("EXPORT_FAILED")).unwrap_or_default()
}

/// One line for standard error. An address written in a document may hold terminal control codes, which are dropped.
fn failure_line(failure: &Failure, english: bool) -> String {
    let detail: String = failure.detail.iter().flat_map(|detail| detail.chars()).filter(|c| !c.is_control()).take(1000).collect();
    let text = message(&failure.code, english);
    if detail.is_empty() { format!("{}: {text}", failure.code) } else { format!("{}: {text}{}{detail}", failure.code, if english { ": " } else { "：" }) }
}

/// Printing fails when the reader of a pipe has gone; the exit code still says how it went.
fn print(text: &str) { let _ = writeln!(std::io::stdout(), "{text}"); }
fn complain(text: &str) { let _ = writeln!(std::io::stderr(), "{text}"); }

/// Runs the command and ends the process.
pub(crate) fn run(args: &[OsString], context: tauri::Context<tauri::Wry>) -> ! {
    // Where Tauri puts the app data directory; nothing is created or written there.
    let app_data = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support").join(&context.config().identifier);
    let settings = settings::saved_in(&app_data);
    let english = settings.english();
    let request = match parse(args) {
        Ok(Command::Help) => { print(&usage_text(english)); std::process::exit(0) }
        Ok(Command::Version) => { print(&format!("mino {}", env!("CARGO_PKG_VERSION"))); std::process::exit(0) }
        Ok(Command::Export(request)) => request,
        Err(usage) => { complain(&format!("mino: {}\n\n{}", usage_problem(&usage, english), usage_text(english))); std::process::exit(2) }
    };
    match prepare(request, &app_data, settings) {
        Ok(job) => export(job, context),
        Err(failure) => { complain(&failure_line(&failure, english)); std::process::exit(1) }
    }
}

fn export(job: Job, mut context: tauri::Context<tauri::Wry>) -> ! {
    context.config_mut().app.windows.clear();
    #[allow(unused_mut)]
    let mut app = tauri::Builder::default()
        .enable_macos_default_menu(false)
        .plugin(crate::navigation_guard())
        .manage(StagingStore::default())
        .manage(job)
        .setup(|app| {
            // Nothing is kept from this webview, so it leaves the data of the app's own windows alone. A page that is
            // never shown counts as in the background, where its timers would be slowed down.
            tauri::WebviewWindowBuilder::new(app, EXPORT_WINDOW, tauri::WebviewUrl::App("index.html".into()))
                .title("Mino").inner_size(1100.0, 760.0).visible(false).focused(false).incognito(true)
                .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled).build()?;
            let handle = app.handle().clone();
            std::thread::spawn(move || { std::thread::sleep(PAGE_TIMEOUT); fail(&handle, Failure { code: "TIMEOUT".into(), detail: None }); });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![cli_job, cli_images, cli_finish, cli_fail, crate::app_assets::read_app_asset, crate::staging::read_staged])
        .build(context)
        .expect("failed to build Mino");
    // Not in the Dock and never in front: the user goes on working in whatever they are in.
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Prohibited);
    app.run(|_, _| {});
    std::process::exit(1)
}

/// The first result of the page is the only one.
fn ends(app: &AppHandle) -> bool { !app.state::<Job>().ended.swap(true, Ordering::SeqCst) }

fn end(app: &AppHandle, result: Result<(), Failure>) {
    let job = app.state::<Job>();
    let code = match result {
        Ok(()) => { print(&job.output.display().to_string()); 0 }
        Err(failure) => { complain(&failure_line(&failure, job.english)); 1 }
    };
    app.exit(code);
    std::thread::spawn(move || { std::thread::sleep(EXIT_TIMEOUT); std::process::exit(code) });
}

fn fail(app: &AppHandle, failure: Failure) { if ends(app) { end(app, Err(failure)); } }

pub(crate) fn require_export_label(label: &str) -> Result<(), String> { if label == EXPORT_WINDOW { Ok(()) } else { Err("OUT_OF_SCOPE".into()) } }

#[derive(Serialize)]
pub(crate) struct JobOut { name: String, kind: &'static str, source: String, to: &'static str, settings: settings::Settings }

/// What to draw. No path is in it.
#[tauri::command(async)]
pub(crate) fn cli_job(window: WebviewWindow, job: State<'_, Job>) -> Result<JobOut, String> {
    require_export_label(window.label())?;
    Ok(JobOut { name: job.name.clone(), kind: job.kind, source: job.source.clone(), to: job.to.as_str(), settings: job.settings.clone() })
}

/// The images the document names, read under the document's own grant as the window's export reads them.
#[tauri::command(async)]
pub(crate) fn cli_images(app: AppHandle, window: WebviewWindow, job: State<'_, Job>, staging: State<'_, StagingStore>, disk_assets: Vec<DiskAsset>, page_images: Vec<DiskAsset>) -> Result<Vec<StagedAsset>, String> {
    require_export_label(window.label())?;
    images(&job, disk_assets, page_images).and_then(|images| staging.put_all(images).map_err(|code| Failure { code, detail: None })).map_err(|failure| {
        let code = failure.code.clone();
        fail(&app, failure);
        code
    })
}

fn images(job: &Job, disk_assets: Vec<DiskAsset>, page_images: Vec<DiskAsset>) -> Result<Vec<crate::staging::HeldAsset>, Failure> {
    let failure = |(code, url): (String, Option<String>)| Failure { code: if code == "EXPORT_RESOURCE_MISSING" { "IMAGE_MISSING".into() } else { code }, detail: url };
    let (mut assets, pages) = snapshots::document_images(&job.documents, Some(&job.token), &[], 0, disk_assets, page_images).map_err(failure)?;
    for asset in &assets { crate::documents::validate_image(&asset.bytes, &asset.mime).map_err(|code| failure((code, Some(asset.url.clone()))))?; }
    assets.extend(pages);
    Ok(assets)
}

/// The finished page: written as it is, or printed to a PDF first.
#[tauri::command]
pub(crate) async fn cli_finish(app: AppHandle, window: WebviewWindow, html: String, paper: String, omitted_html: u32, failed_diagrams: u32, font_fallback: bool) -> Result<(), String> {
    require_export_label(window.label())?;
    if !ends(&app) { return Ok(()); }
    let handle = app.clone();
    let done = tauri::async_runtime::spawn_blocking(move || {
        let job = app.state::<Job>();
        let result = finished_bytes(&app, &job, html, &paper).map_err(|code| Failure { code, detail: None }).and_then(|bytes| write_output(&job.output, &bytes, job.force));
        if result.is_ok() { for note in notes(omitted_html, failed_diagrams, font_fallback, job.english) { complain(&note); } }
        end(&app, result);
    }).await;
    // The watchdog no longer acts once the page has ended, so a panic here must end the process itself.
    if done.is_err() { end(&handle, Err(Failure { code: "EXPORT_FAILED".into(), detail: None })); }
    Ok(())
}

fn finished_bytes(app: &AppHandle, job: &Job, html: String, paper: &str) -> Result<Vec<u8>, String> {
    match job.to {
        Format::Html => { crate::pdf_export::check_page(&html)?; Ok(html.into_bytes()) }
        Format::Pdf => crate::pdf_export::render(app, html, &job.name, paper, job.settings.page_size()),
    }
}

/// What the page could not carry, for standard error; the export still succeeded.
fn notes(omitted_html: u32, failed_diagrams: u32, font_fallback: bool, english: bool) -> Vec<String> {
    let mut notes = Vec::new();
    if omitted_html > 0 { notes.push(if english { format!("Note: {omitted_html} piece(s) of raw HTML were left out") } else { format!("提示：{omitted_html} 处原始 HTML 未输出") }); }
    if failed_diagrams > 0 { notes.push(if english { format!("Note: {failed_diagrams} diagram(s) could not be drawn and are shown as code") } else { format!("提示：{failed_diagrams} 张图表无法渲染，已保留代码") }); }
    if font_fallback { notes.push(if english { "Note: the fonts could not be embedded; system fonts are used".into() } else { "提示：字体未能内嵌，已改用系统字体".into() }); }
    notes
}

/// The page could not be made. A code it does not know how to name is an export that failed, with what it said.
#[tauri::command]
pub(crate) fn cli_fail(app: AppHandle, window: WebviewWindow, code: String, detail: Option<String>) -> Result<(), String> {
    require_export_label(window.label())?;
    let plain = !code.is_empty() && code.len() <= 40 && code.bytes().all(|byte| byte.is_ascii_uppercase() || byte == b'_');
    fail(&app, if plain { Failure { code, detail } } else { Failure { code: "EXPORT_FAILED".into(), detail: Some(code) } });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> { words.iter().map(OsString::from).collect() }
    fn parsed(words: &[&str]) -> Result<Command, Usage> { parse(&args(words)) }
    fn request(input: &Path, output: Option<&Path>, force: bool) -> Request { Request { input: input.into(), to: Format::Html, output: output.map(Into::into), style: None, force } }
    fn prepared(dir: &Path, request: Request) -> Result<Job, Failure> { prepare(request, &dir.join("no-app-data"), settings::Settings::default()) }
    fn code(result: Result<Job, Failure>) -> String { result.err().map(|failure| failure.code).unwrap_or_default() }

    #[test]
    fn only_a_command_line_leaves_the_app() {
        for app in [&[][..], &["-psn_0_12345"], &["-NSDocumentRevisionsDebugMode", "YES"], &["-AppleLanguages", "(en)"]] { assert!(!requested(&args(app)), "{app:?}"); }
        for command in [&["export", "a.md"][..], &["--help"], &["-h"], &["wrong"], &["--wrong"]] { assert!(requested(&args(command)), "{command:?}"); }
    }

    #[test]
    fn a_command_is_read_in_any_order() {
        let full = Command::Export(Request { input: "笔记 1.md".into(), to: Format::Pdf, output: Some("out/a.PDF".into()), style: Some("kraft".into()), force: true });
        assert_eq!(parsed(&["export", "笔记 1.md", "--to", "pdf", "-o", "out/a.PDF", "--style", "kraft", "--force"]).as_ref(), Ok(&full));
        assert_eq!(parsed(&["export", "--force", "--style=kraft", "--output=out/a.PDF", "笔记 1.md"]).as_ref(), Ok(&full));
        assert_eq!(parsed(&["export", "--to", "HTML", "--", "-a.md"]), Ok(Command::Export(Request { input: "-a.md".into(), to: Format::Html, output: None, style: None, force: false })));
        for help in [&["--help"][..], &["-h"], &["help"], &["export", "--help"]] { assert_eq!(parsed(help), Ok(Command::Help)); }
        assert_eq!(parsed(&["--version"]), Ok(Command::Version));
    }

    #[test]
    fn a_wrong_command_says_what_is_wrong() {
        for (words, usage) in [
            (&[][..], Usage::NoCommand), (&["exprot", "a.md"], Usage::UnknownCommand("exprot".into())), (&["--pdf"], Usage::UnknownOption("--pdf".into())),
            (&["export"], Usage::NoInput), (&["export", "a.md"], Usage::NoFormat), (&["export", "a.md", "--to"], Usage::MissingValue("--to".into())),
            (&["export", "a.md", "--to="], Usage::MissingValue("--to".into())), (&["export", "a.md", "--to", "docx"], Usage::UnknownFormat("docx".into())),
            (&["export", "a.md", "b.md", "--to", "pdf"], Usage::ManyInputs("b.md".into())), (&["export", "a.md", "--force=yes"], Usage::UnknownOption("--force=yes".into())),
            (&["export", "a.md", "--to", "pdf", "-o", "a.html"], Usage::WrongExtension("pdf")), (&["export", "a.md", "--to", "html", "-o", "a"], Usage::WrongExtension("html")),
            (&["export", "a.md", "-o", "a.txt"], Usage::NoFormat), (&["export", "a.md", "--to", "pdf", "--style", "neon"], Usage::UnknownStyle("neon".into())),
        ] { assert_eq!(parsed(words), Err(usage), "{words:?}"); }
        assert!(usage_problem(&Usage::UnknownStyle("neon".into()), true).contains("kraft"));
    }

    #[test]
    fn every_message_is_in_both_languages() {
        for (code, chinese, english) in MESSAGES { assert!(!chinese.is_ascii() && english.is_ascii() && !english.is_empty(), "{code}"); }
        assert_eq!(message("SOMETHING_NEW", true), "the export failed");
        assert_eq!(failure_line(&Failure { code: "IMAGE_MISSING".into(), detail: Some("a\u{1b}[31m.png".into()) }, true).matches('\u{1b}').count(), 0);
        assert_eq!(notes(1, 2, true, false).len(), 3);
        assert!(notes(0, 0, false, false).is_empty());
    }

    #[test]
    fn only_readable_text_files_are_exported() {
        let dir = crate::fs::test_dir("cli-input");
        let write = |name: &str, bytes: &[u8]| { let path = dir.join(name); fs::write(&path, bytes).unwrap(); path };
        assert_eq!(code(prepared(&dir, request(&dir.join("none.md"), None, false))), "NOT_FOUND");
        assert_eq!(code(prepared(&dir, request(&dir, None, false))), "INVALID_PATH");
        assert_eq!(code(prepared(&dir, request(&write("a.pdf", b"%PDF-1.4"), None, false))), "UNSUPPORTED_FORMAT");
        assert_eq!(code(prepared(&dir, request(&write("a.docx", b"PK"), None, false))), "UNSUPPORTED_FORMAT");
        assert_eq!(code(prepared(&dir, request(&write("binary.md", &[0, 1, 2, 0, 255, 0, 0, 7]), None, false))), "UNSUPPORTED_FORMAT");
        let large = dir.join("large.txt");
        fs::File::create(&large).unwrap().set_len(crate::file_kinds::MAX_TEXT_BYTES + 1).unwrap();
        assert_eq!(code(prepared(&dir, request(&large, None, false))), "DOCUMENT_TOO_LARGE");
        let locked = write("locked.md", b"text");
        fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
        assert_eq!(code(prepared(&dir, request(&locked, None, false))), "PERMISSION_DENIED");
        let note = write("笔记.md", "# 标题".as_bytes());
        let job = prepared(&dir, request(&note, None, false)).ok().unwrap();
        assert_eq!((job.name.as_str(), job.kind, job.source.as_str(), job.output.clone()), ("笔记.md", "markdown", "# 标题", dir.join("笔记.html")));
        let link = dir.join("link.md");
        std::os::unix::fs::symlink(&note, &link).unwrap();
        assert_eq!(prepared(&dir, request(&link, None, false)).ok().unwrap().source, "# 标题");
        // Nothing is made where the app keeps its data.
        assert!(!dir.join("no-app-data").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_output_is_never_a_surprise() {
        let dir = crate::fs::test_dir("cli-output");
        let note = dir.join("page.html"); fs::write(&note, b"<p>source</p>").unwrap();
        // An HTML source exported beside itself would replace itself, by name or by a hard link.
        assert_eq!(code(prepared(&dir, request(&note, None, true))), "INVALID_PATH");
        let hard = dir.join("hard.html"); fs::hard_link(&note, &hard).unwrap();
        assert_eq!(code(prepared(&dir, request(&note, Some(&hard), true))), "INVALID_PATH");
        let folder = dir.join("folder.html"); fs::create_dir(&folder).unwrap();
        assert_eq!(code(prepared(&dir, request(&note, Some(&folder), true))), "INVALID_PATH");
        let link = dir.join("link.html"); std::os::unix::fs::symlink(dir.join("elsewhere.html"), &link).unwrap();
        assert_eq!(code(prepared(&dir, request(&note, Some(&link), true))), "INVALID_PATH");
        assert_eq!(code(prepared(&dir, request(&note, Some(&dir.join("none/a.html")), true))), "NOT_FOUND");
        let old = dir.join("old.html"); fs::write(&old, b"old").unwrap();
        assert_eq!(code(prepared(&dir, request(&note, Some(&old), false))), "EXISTS");
        assert!(prepared(&dir, request(&note, Some(&old), true)).is_ok());

        assert_eq!(write_output(&old, b"new", false).unwrap_err().code, "EXISTS");
        assert_eq!(fs::read(&old).unwrap(), b"old");
        write_output(&old, b"new", true).unwrap();
        assert_eq!(fs::read(&old).unwrap(), b"new");
        assert_eq!(write_output(&folder, b"new", true).unwrap_err().code, "INVALID_PATH");
        write_output(&dir.join("fresh.html"), b"fresh", false).unwrap();
        assert!(fs::read_dir(&dir).unwrap().all(|entry| !entry.unwrap().file_name().to_string_lossy().starts_with(".mino-export")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn images_come_from_the_folder_of_the_document_only() {
        let dir = crate::fs::test_dir("cli-images");
        let docs = dir.join("docs"); fs::create_dir(&docs).unwrap();
        let png = include_bytes!("../../tests/fixtures/assets/synthetic-2x2.png");
        fs::write(docs.join("in.png"), png).unwrap(); fs::write(dir.join("out.png"), png).unwrap(); fs::write(docs.join("bad.png"), b"no image").unwrap();
        let note = docs.join("note.md"); fs::write(&note, b"text").unwrap();
        let job = prepared(&dir, request(&note, None, false)).ok().unwrap();
        let named = |relative: &str| vec![DiskAsset { url: relative.into(), relative: relative.into() }];
        assert_eq!(images(&job, named("in.png"), vec![]).unwrap()[0].bytes, png);
        for missing in ["none.png", "../out.png", dir.join("out.png").to_str().unwrap()] {
            assert_eq!(images(&job, named(missing), vec![]).err(), Some(Failure { code: "IMAGE_MISSING".into(), detail: Some(missing.into()) }));
        }
        assert_eq!(images(&job, named("bad.png"), vec![]).err().map(|failure| failure.code).as_deref(), Some("INVALID_IMAGE"));
        // An image only raw HTML names is left out when it is missing, as in the window's export.
        assert!(images(&job, vec![], named("none.png")).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_style_applies_to_this_export_only() {
        let dir = crate::fs::test_dir("cli-style");
        let note = dir.join("a.md"); fs::write(&note, b"a").unwrap();
        let styled = prepared(&dir, Request { style: Some("kraft".into()), ..request(&note, None, false) }).ok().unwrap();
        assert_eq!(serde_json::to_value(&styled.settings).unwrap()["theme"], "kraft");
        assert!(!dir.join("no-app-data").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_export_window_reaches_its_own_commands_only() {
        // Its process registers no other command, and every other one refuses its label as well.
        assert!(require_export_label(EXPORT_WINDOW).is_ok());
        for label in ["main", "workspace-1", "settings", "export-1"] { assert!(require_export_label(label).is_err(), "{label}"); }
        assert!(crate::require_workspace_label(EXPORT_WINDOW).is_err() && !crate::is_app_window(EXPORT_WINDOW));
        assert!(crate::require_page_label(EXPORT_WINDOW).is_ok() && crate::require_page_label("main").is_ok() && crate::require_page_label("settings").is_err());
        let source = include_str!("cli.rs");
        let handler = source.split("generate_handler![").nth(1).unwrap().split(']').next().unwrap();
        assert_eq!(handler, "cli_job, cli_images, cli_finish, cli_fail, crate::app_assets::read_app_asset, crate::staging::read_staged");
        for file in [include_str!("app_assets.rs"), include_str!("staging.rs")] { assert_eq!(file.matches("require_page_label(window.label())").count(), 1); }
    }
}
