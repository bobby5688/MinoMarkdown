use crate::fs::app_data::{load_record, record_path, save_record};
use serde::{Deserialize, Serialize};
use std::{path::{Path, PathBuf}, sync::Mutex};
#[cfg(test)]
use std::fs;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

static SETTINGS_LOCK: Mutex<()> = Mutex::new(());
static MERGE_LOCK: Mutex<()> = Mutex::new(());
fn default_editor_width() -> String { "centered".into() }
fn default_language() -> String { "zh-CN".into() }
fn default_editor_font_size() -> u32 { 15 }
fn default_editor_line_height() -> String { "comfortable".into() }
fn default_show_sidebar() -> bool { true }
fn default_auto_save_seconds() -> u32 { 30 }
// Missing fields fall back to these values, which keep the look of settings written by older versions.
// `Settings::default()` holds the values for a new install instead.
fn legacy_day_theme() -> String { "white".into() }
fn legacy_night_theme() -> String { "dark".into() }
fn default_font() -> String { "auto".into() }
fn default_outline_width() -> u32 { 240 }
fn default_ai_width() -> u32 { 400 }
fn default_paragraph_spacing() -> String { "standard".into() }
fn legacy_measure() -> String { "unlimited".into() }
fn default_text_align() -> String { "left".into() }
fn default_table_style() -> String { "three-line".into() }
fn default_layout() -> String { "standard".into() }
fn default_emphasis() -> String { "italic".into() }
fn default_paper_pattern() -> String { "none".into() }
/// How block quotes are drawn (T131); `layouts.ts` lists the same IDs.
const QUOTE_STYLE_IDS: &[&str] = &["auto", "bar", "card", "indent"];
fn default_texture_strength() -> u32 { 60 }
fn default_diagram_style() -> String { "page".into() }
fn default_auto() -> String { "auto".into() }
fn default_latin_layout() -> String { "auto".into() }
fn default_true() -> bool { true }
fn default_export_style() -> String { "current".into() }
fn default_pdf_mode() -> String { "print".into() }
fn default_page_size() -> String { "a4".into() }
fn default_page_margin() -> String { "standard".into() }
/// The reading styles (T62, night styles revised in T74, four added in T123); `src/features/reading/styles.ts` lists the same IDs.
pub(crate) const STYLE_IDS: &[&str] = &["white", "mist", "contrast", "clay", "paper", "xuan", "parchment", "kraft", "mint", "peach", "linen", "moon", "cotton", "charcoal", "dark", "dusk"];
/// Style IDs of earlier versions and their replacements; the same table is `legacyStyleIds` in styles.ts.
const LEGACY_STYLE_IDS: &[(&str, &str)] = &[("light", "white"), ("blueprint", "white"), ("newsprint", "mist"), ("eink", "mist"), ("butter", "paper"), ("amber", "paper"), ("graphite", "dark"), ("ink", "charcoal"), ("black", "charcoal"), ("gray", "charcoal"), ("slate", "dark"), ("pine", "charcoal"), ("midnight", "dark"), ("wisteria", "cotton")];
fn is_style(id: &str) -> bool { STYLE_IDS.contains(&id) }
/// The layouts (T122): how headings, quotes and the page are set, chosen apart from the paper; `layouts.ts` lists the same IDs.
const LAYOUT_IDS: &[&str] = &["standard", "academic", "official", "technical", "typewriter"];
/// A font choice is `auto`, the ID of a bundled font, or `sys:<family>` naming a font installed on this Mac.
/// The family name ends up in generated CSS, so the characters that could leave a quoted CSS string are refused.
fn is_font_choice(value: &str) -> bool {
    if let Some(name) = value.strip_prefix("sys:") { return is_system_family_name(name); }
    !value.is_empty() && value.len() <= 32 && value.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
/// Whether a font family installed on the Mac may be chosen: `list_system_fonts` offers only names this accepts.
pub(crate) fn is_system_family_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 100 && name.trim() == name && !name.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '\\' | ',' | ';' | '{' | '}' | '<' | '>'))
}
/// The token roles of `syntaxRoleNames.ts`; a test there compares the two lists.
const SYNTAX_ROLES: &[&str] = &["keyword", "operator", "atom", "number", "string", "definition", "function", "variable", "property", "type", "comment", "meta", "invalid", "heading"];
/// The user's code colors (T111): the roles they changed, as `#rrggbb`, for day and for night styles.
/// A plain `#rrggbb` color, the only form of a user's color that may reach CSS.
fn is_hex_color(color: &str) -> bool { color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit()) }
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct CodeCustomColors { #[serde(default)] day: std::collections::BTreeMap<String, String>, #[serde(default)] night: std::collections::BTreeMap<String, String> }
impl CodeCustomColors {
    /// These values reach CSS, so only known roles and plain hex colors pass.
    fn valid(&self) -> bool {
        self.day.iter().chain(self.night.iter()).all(|(role, color)| SYNTAX_ROLES.contains(&role.as_str()) && is_hex_color(color))
    }
}
/// The colors a user may set for diagrams (T117); `diagramColorRoles` in `looks.ts` lists the same roles.
const DIAGRAM_COLOR_ROLES: &[&str] = &["accent", "node", "border", "line", "text"];
/// The font IDs offered for diagram labels; `diagramFontIds` in `looks.ts` lists the same.
const DIAGRAM_FONT_IDS: &[&str] = &["auto", "doc", "longcang", "mashan", "kai", "sans", "mono", "tech"];
fn is_diagram_font(value: &str) -> bool { value.strip_prefix("sys:").map_or_else(|| DIAGRAM_FONT_IDS.contains(&value), is_system_family_name) }
/// These values reach CSS, so only known roles and plain hex colors pass.
fn valid_diagram_colors(colors: &std::collections::BTreeMap<String, String>) -> bool {
    colors.iter().all(|(role, color)| DIAGRAM_COLOR_ROLES.contains(&role.as_str()) && is_hex_color(color))
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    schema_version: u32, theme: String, sidebar_width: u32, window_width: u32, window_height: u32,
    #[serde(default = "default_outline_width")] outline_width: u32, #[serde(default = "default_ai_width")] ai_width: u32,
    #[serde(default)] show_file_toolbar: bool, #[serde(default = "default_editor_width")] editor_width: String, #[serde(default = "default_language")] language: String, #[serde(default = "default_editor_font_size")] editor_font_size: u32, #[serde(default = "default_editor_line_height")] editor_line_height: String, #[serde(default = "default_show_sidebar")] show_sidebar: bool, #[serde(default)] show_outline: bool, #[serde(default)] auto_save: bool, #[serde(default = "default_auto_save_seconds")] auto_save_seconds: u32, #[serde(default)] restore_session: bool,
    #[serde(default = "legacy_day_theme")] day_theme: String, #[serde(default = "legacy_night_theme")] night_theme: String, #[serde(default = "default_font")] cjk_font: String, #[serde(default = "default_font")] latin_font: String, #[serde(default = "default_font")] code_font: String, #[serde(default = "default_auto")] code_colors: String, #[serde(default)] code_custom_colors: CodeCustomColors, #[serde(default = "default_paragraph_spacing")] paragraph_spacing: String, #[serde(default = "legacy_measure")] measure: String, #[serde(default = "default_text_align")] text_align: String, #[serde(default)] first_line_indent: bool, #[serde(default = "default_table_style")] table_style: String, #[serde(default = "default_layout")] layout: String, #[serde(default = "default_emphasis")] cjk_emphasis: String, #[serde(default = "default_auto")] quote_style: String, #[serde(default = "default_paper_pattern")] paper_pattern: String, #[serde(default = "default_diagram_style")] diagram_style: String, #[serde(default = "default_auto")] diagram_line: String, #[serde(default = "default_auto")] diagram_curve: String, #[serde(default = "default_auto")] diagram_fill: String, #[serde(default = "default_auto")] diagram_colors: String, #[serde(default)] diagram_custom_colors: std::collections::BTreeMap<String, String>, #[serde(default = "default_auto")] diagram_font: String, #[serde(default = "default_texture_strength")] texture_strength: u32, #[serde(default = "default_latin_layout")] latin_layout: String, #[serde(default = "default_true")] image_captions: bool, #[serde(default)] focus_mode: bool, #[serde(default = "default_true")] image_dimming: bool, #[serde(default = "default_true")] open_in_reading_mode: bool, #[serde(default = "default_export_style")] export_style: String, #[serde(default = "default_pdf_mode")] pdf_mode: String, #[serde(default = "default_page_size")] page_size: String, #[serde(default = "default_page_margin")] page_margin: String,
}
impl Default for Settings {
    fn default() -> Self { Self { schema_version: 1, theme: "system".into(), sidebar_width: 230, outline_width: default_outline_width(), ai_width: default_ai_width(), window_width: 1100, window_height: 760, show_file_toolbar: false, editor_width: default_editor_width(), language: default_language(), editor_font_size: 16, editor_line_height: default_editor_line_height(), show_sidebar: default_show_sidebar(), show_outline: false, auto_save: false, auto_save_seconds: default_auto_save_seconds(), restore_session: false, day_theme: "white".into(), night_theme: "dark".into(), cjk_font: default_font(), latin_font: default_font(), code_font: default_font(), code_colors: default_auto(), code_custom_colors: CodeCustomColors::default(), paragraph_spacing: default_paragraph_spacing(), measure: "36".into(), text_align: default_text_align(), first_line_indent: false, table_style: default_table_style(), layout: default_layout(), cjk_emphasis: default_emphasis(), quote_style: default_auto(), paper_pattern: default_paper_pattern(), diagram_style: default_diagram_style(), diagram_line: default_auto(), diagram_curve: default_auto(), diagram_fill: default_auto(), diagram_colors: default_auto(), diagram_custom_colors: Default::default(), diagram_font: default_auto(), texture_strength: default_texture_strength(), latin_layout: default_latin_layout(), image_captions: true, focus_mode: false, image_dimming: true, open_in_reading_mode: true, export_style: default_export_style(), pdf_mode: default_pdf_mode(), page_size: default_page_size(), page_margin: default_page_margin() } }
}
impl Settings {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn english(&self) -> bool { self.language == "en-US" }
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn page_size(&self) -> &str { &self.page_size }
    /// The same settings with the page drawn in this style, day and night, for one export (T151).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn in_style(self, id: &str) -> Self { Self { theme: id.into(), export_style: default_export_style(), ..self } }
}
/// The settings saved in an app data directory, or the defaults; nothing is created (T151).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn saved_in(app_data: &Path) -> Settings {
    std::fs::canonicalize(app_data).map(|directory| read_at(&directory.join("settings.json"))).unwrap_or_default()
}
fn valid(settings: &Settings) -> bool {
    settings.schema_version == 1 && matches!(settings.auto_save_seconds, 15 | 30 | 60 | 120 | 300) && (settings.theme == "system" || is_style(&settings.theme)) && is_style(&settings.day_theme) && is_style(&settings.night_theme) && matches!(settings.editor_width.as_str(), "centered" | "wide") && matches!(settings.language.as_str(), "zh-CN" | "en-US") && matches!(settings.editor_line_height.as_str(), "compact" | "comfortable" | "relaxed") && (13..=22).contains(&settings.editor_font_size) && (170..=520).contains(&settings.sidebar_width) && (180..=520).contains(&settings.outline_width) && (300..=640).contains(&settings.ai_width) && (720..=3000).contains(&settings.window_width) && (520..=2000).contains(&settings.window_height)
        && is_font_choice(&settings.cjk_font) && is_font_choice(&settings.latin_font) && is_font_choice(&settings.code_font) && matches!(settings.code_colors.as_str(), "auto" | "quiet" | "github" | "one" | "solarized" | "gruvbox" | "tokyo" | "custom") && settings.code_custom_colors.valid() && settings.texture_strength <= 100 && matches!(settings.latin_layout.as_str(), "auto" | "off")
        && matches!(settings.paragraph_spacing.as_str(), "compact" | "standard" | "relaxed") && matches!(settings.measure.as_str(), "30" | "36" | "42" | "unlimited") && matches!(settings.text_align.as_str(), "left" | "justify") && matches!(settings.table_style.as_str(), "three-line" | "grid" | "rounded") && LAYOUT_IDS.contains(&settings.layout.as_str()) && matches!(settings.cjk_emphasis.as_str(), "italic" | "kai" | "dot") && QUOTE_STYLE_IDS.contains(&settings.quote_style.as_str()) && matches!(settings.paper_pattern.as_str(), "none" | "grid" | "dots") && matches!(settings.diagram_style.as_str(), "page" | "program" | "hand" | "pencil" | "chalk" | "scifi" | "ink" | "color") && matches!(settings.diagram_fill.as_str(), "auto" | "wash" | "hatch" | "solid" | "none") && matches!(settings.diagram_colors.as_str(), "auto" | "ember" | "ocean" | "forest" | "grape" | "rose" | "graphite" | "custom") && valid_diagram_colors(&settings.diagram_custom_colors) && is_diagram_font(&settings.diagram_font) && matches!(settings.diagram_line.as_str(), "auto" | "solid" | "dashed" | "dotted") && matches!(settings.diagram_curve.as_str(), "auto" | "curved" | "angular" | "straight") && matches!(settings.export_style.as_str(), "current" | "plain") && matches!(settings.pdf_mode.as_str(), "print" | "screen") && matches!(settings.page_size.as_str(), "a4" | "letter") && matches!(settings.page_margin.as_str(), "narrow" | "standard" | "wide")
}
/// Rewrites values of older versions in place, before validation: retired style IDs (T62) and the
/// `fontPreset` / `editorFont` pair that `cjkFont` and `latinFont` replace (T68).
fn migrate(value: &mut serde_json::Value) {
    let Some(fields) = value.as_object_mut() else { return };
    for key in ["theme", "dayTheme", "nightTheme"] {
        let replacement = fields.get(key).and_then(|v| v.as_str()).and_then(|id| LEGACY_STYLE_IDS.iter().find(|(old, _)| *old == id)).map(|(_, new)| *new);
        if let Some(new) = replacement { fields.insert(key.into(), new.into()); }
    }
    // Fonts that are no longer offered: ChillHuoSong becomes Noto Serif SC, PingFang becomes Noto Sans SC.
    let retired = match fields.get("cjkFont").and_then(|v| v.as_str()) { Some("huosong") => Some("song"), Some("hei") => Some("sans"), _ => None };
    if let Some(new) = retired { fields.insert("cjkFont".into(), new.into()); }
    if fields.contains_key("cjkFont") || fields.contains_key("latinFont") { return; }
    let preset = fields.get("fontPreset").and_then(|v| v.as_str()).map(str::to_owned);
    let font = fields.get("editorFont").and_then(|v| v.as_str()).unwrap_or("system").to_owned();
    // `editorFont` predates presets: a font someone picked stayed in use until they chose a preset.
    let (cjk, latin) = match preset.as_deref() {
        Some("song") => ("song", "auto"), Some("kai") => ("kai", "auto"), Some("hei") => ("sans", "auto"), Some("auto") => ("auto", "auto"),
        _ => match font.as_str() {
            "pingfang" => ("sans", "auto"), "songti" => ("sys:Songti SC", "auto"), "kaiti" => ("sys:Kaiti SC", "auto"), "yahei" => ("sys:Microsoft YaHei", "auto"),
            "georgia" | "serif" => ("sys:Songti SC", "sys:Georgia"), "avenir" => ("sans", "sys:Avenir Next"), "mono" => ("sans", "mono"),
            _ => if preset.is_some() { ("sans", "auto") } else { ("auto", "auto") },
        },
    };
    fields.insert("cjkFont".into(), cjk.into());
    fields.insert("latinFont".into(), latin.into());
}
/// The most the settings record may hold on disk.
const RECORD_LIMIT: u64 = 64 * 1024;
fn path(app: &AppHandle) -> Result<PathBuf, String> { record_path(app, "settings.json") }
pub fn initial_language(app: &AppHandle) -> String { path(app).map(|file| read_at(&file).language).unwrap_or_else(|_| default_language()) }
fn read_at(path: &Path) -> Settings {
    let Some(mut value) = load_record::<serde_json::Value>(path, RECORD_LIMIT) else { return Settings::default() };
    migrate(&mut value);
    if let Ok(settings) = serde_json::from_value::<Settings>(value.clone()) {
        if valid(&settings) { return settings }
    }
    if value.get("schemaVersion").and_then(|v| v.as_u64()) == Some(1) {
        if let Some(fields) = value.as_object() { return field_by_field(fields); }
    }
    if value.get("schemaVersion").and_then(|v| v.as_u64()) == Some(0) {
        let mut settings = Settings::default();
        if let Some(theme) = value.get("theme").and_then(|v| v.as_str()) { if theme == "system" || is_style(theme) { settings.theme = theme.into(); settings.day_theme = legacy_day_theme(); settings.night_theme = legacy_night_theme(); settings.measure = legacy_measure(); } }
        if let Some(width) = value.get("sidebarWidth").and_then(|v| v.as_u64()) { if (170..=520).contains(&width) { settings.sidebar_width = width as u32; } }
        return settings;
    }
    Settings::default()
}
/// Reads a version 1 file that is not valid as a whole, such as one with a value a newer version wrote: every
/// value that is valid is kept, and each one that is not falls back on its own. A field missing from the file
/// takes the value that keeps the look of older versions, as when the whole file is valid.
fn field_by_field(file: &serde_json::Map<String, serde_json::Value>) -> Settings {
    let defaults = Settings::default();
    // The fields without a serde default are taken from a new install; every other one gets its serde default.
    let required = serde_json::json!({ "schemaVersion": 1, "theme": defaults.theme, "sidebarWidth": defaults.sidebar_width, "windowWidth": defaults.window_width, "windowHeight": defaults.window_height });
    let Ok(base) = serde_json::from_value::<Settings>(required) else { return defaults };
    let Ok(serde_json::Value::Object(mut fields)) = serde_json::to_value(&base) else { return defaults };
    if !valid(&base) { return defaults; }
    for (key, value) in file {
        if key == "schemaVersion" || !fields.contains_key(key) { continue; }
        let previous = fields.insert(key.clone(), value.clone());
        let accepted = serde_json::from_value::<Settings>(serde_json::Value::Object(fields.clone())).is_ok_and(|candidate| valid(&candidate));
        if !accepted { if let Some(previous) = previous { fields.insert(key.clone(), previous); } }
    }
    serde_json::from_value::<Settings>(serde_json::Value::Object(fields)).ok().filter(valid).unwrap_or(defaults)
}
fn write_at(path: &Path, settings: &Settings) -> Result<(), String> {
    if !valid(settings) { return Err("INVALID_SETTINGS".into()); }
    let _lock = SETTINGS_LOCK.lock().map_err(|_| "IO_ERROR")?;
    save_record(path, settings, RECORD_LIMIT)
}
/// The settings a phone reads documents with (T141): the look of the page, nothing about windows, the editor's
/// behaviour, exports or the AI. The phone starts from these and may change them on its side.
const READING_KEYS: &[&str] = &["language", "theme", "dayTheme", "nightTheme", "cjkFont", "latinFont", "codeFont", "codeColors", "codeCustomColors", "paragraphSpacing", "measure", "textAlign", "firstLineIndent", "tableStyle", "layout", "cjkEmphasis", "quoteStyle", "paperPattern", "diagramStyle", "diagramLine", "diagramCurve", "diagramFill", "diagramColors", "diagramCustomColors", "diagramFont", "textureStrength", "latinLayout", "imageCaptions", "imageDimming", "editorFontSize", "editorLineHeight"];

pub(crate) fn reading_of(settings: &Settings) -> serde_json::Value {
    let Ok(serde_json::Value::Object(fields)) = serde_json::to_value(settings) else { return serde_json::Value::Null };
    serde_json::Value::Object(fields.into_iter().filter(|(key, _)| READING_KEYS.contains(&key.as_str())).collect())
}

/// The reading settings as saved now, or the defaults.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn reading_settings(app: &AppHandle) -> serde_json::Value { reading_of(&path(app).map(|file| read_at(&file)).unwrap_or_default()) }

/// The defaults, for the development server that runs without the app (T141).
#[cfg(debug_assertions)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn default_reading() -> serde_json::Value { reading_of(&Settings::default()) }

#[tauri::command(async)]
pub fn get_settings(app: AppHandle, window: WebviewWindow) -> Result<Settings, String> {
    crate::require_app_window(&window)?;
    Ok(read_at(&path(&app)?))
}
fn merged(current: &Settings, patch: serde_json::Map<String, serde_json::Value>) -> Result<Settings, String> {
    let serde_json::Value::Object(mut fields) = serde_json::to_value(current).map_err(|_| "IO_ERROR")? else { return Err("IO_ERROR".into()) };
    for (key, value) in patch {
        if key == "schemaVersion" || !fields.contains_key(&key) { return Err("INVALID_SETTINGS".into()); }
        fields.insert(key, value);
    }
    let next: Settings = serde_json::from_value(serde_json::Value::Object(fields)).map_err(|_| "INVALID_SETTINGS")?;
    if valid(&next) { Ok(next) } else { Err("INVALID_SETTINGS".into()) }
}
/// Whether a change of settings shows in the native menu: only its language does.
fn menu_follows(current: &Settings, next: &Settings) -> bool { current.language != next.language }
/// Applies only the fields a window changed, so one window cannot write back another window's stale values.
#[tauri::command(async)]
pub fn update_settings(app: AppHandle, window: WebviewWindow, patch: serde_json::Map<String, serde_json::Value>) -> Result<Settings, String> {
    crate::require_app_window(&window)?;
    let file = path(&app)?;
    let (next, relabel) = { let _merge = MERGE_LOCK.lock().map_err(|_| "IO_ERROR")?; let current = read_at(&file); let next = merged(&current, patch)?; write_at(&file, &next)?; let relabel = menu_follows(&current, &next); (next, relabel) };
    // Most patches are a window size, a pane width or a font size, several a second while one is dragged.
    // The menu shows none of those, so it is rewritten only when the language changes (T99).
    if relabel {
        let menu_app = app.clone();
        let language = next.language.clone();
        // Native menu items may only be changed from the main thread.
        let _ = app.run_on_main_thread(move || crate::native_menu::set_language(&menu_app, &language));
        crate::recent::refresh_menu(&app);
        if let Some(settings) = app.get_webview_window(crate::windows::SETTINGS_WINDOW) { let _ = settings.set_title(crate::windows::settings_title(&next.language)); }
    }
    let _ = app.emit("settings-changed", &next);
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_phone_gets_only_the_reading_settings() {
        let reading = reading_of(&Settings::default());
        let fields = reading.as_object().unwrap();
        assert_eq!(fields.len(), READING_KEYS.len(), "every listed key is a setting");
        for key in ["dayTheme", "nightTheme", "cjkFont", "layout", "diagramStyle", "codeColors"] { assert!(fields.contains_key(key), "{key}"); }
        for key in ["windowWidth", "sidebarWidth", "autoSave", "restoreSession", "exportStyle", "aiWidth", "focusMode"] { assert!(!fields.contains_key(key), "{key}"); }
    }
    #[test]
    fn corrupt_and_old_settings_are_safe_and_do_not_touch_drafts() {
        let dir = crate::fs::test_dir("settings"); let file = dir.join("settings.json");
        let draft = dir.join("draft.md"); fs::write(&draft,b"draft kept").unwrap();
        fs::write(&file,b"broken").unwrap();
        assert_eq!(read_at(&file),Settings::default());
        fs::write(&file,br#"{"schemaVersion":0,"theme":"dark","sidebarWidth":300}"#).unwrap();
        assert_eq!(read_at(&file).theme,"dark");
        assert_eq!(read_at(&file).sidebar_width,300);
        fs::write(&file,br#"{"schemaVersion":1,"theme":"dark","sidebarWidth":300,"windowWidth":1100,"windowHeight":760}"#).unwrap();
        assert_eq!(read_at(&file).editor_width, "centered");
        assert_eq!(read_at(&file).language, "zh-CN");
        assert_eq!(read_at(&file).editor_font_size, 15);
        assert!(read_at(&file).show_sidebar);
        assert!(!read_at(&file).show_outline);
        assert!(!read_at(&file).auto_save);
        assert!(!read_at(&file).restore_session);
        assert_eq!(read_at(&file).auto_save_seconds, 30);
        // Fields added for reading styles keep the old look when an older file lacks them.
        let old = read_at(&file);
        assert_eq!((old.day_theme.as_str(), old.night_theme.as_str(), old.measure.as_str(), old.cjk_font.as_str(), old.latin_font.as_str()), ("white", "dark", "unlimited", "auto", "auto"));
        assert!(old.open_in_reading_mode && old.image_captions && old.image_dimming && !old.first_line_indent);
        assert_eq!((old.table_style.as_str(), old.texture_strength, old.latin_layout.as_str(), old.editor_font_size), ("three-line", 60, "auto", 15));
        assert_eq!((old.pdf_mode.as_str(), old.export_style.as_str(), old.page_size.as_str(), old.page_margin.as_str()), ("print", "current", "a4", "standard"));
        fs::write(&file,br#"{"schemaVersion":1,"theme":"dark","sidebarWidth":300,"windowWidth":1100,"windowHeight":760}"#).unwrap();
        write_at(&file,&read_at(&file)).unwrap();
        assert_eq!(read_at(&file).schema_version,1);
        let mut expanded = read_at(&file);
        expanded.theme = "mist".into();
        expanded.cjk_font = "sys:Songti SC".into();
        expanded.texture_strength = 100;
        write_at(&file, &expanded).unwrap();
        assert_eq!(read_at(&file), expanded);
        assert_eq!(fs::read(draft).unwrap(),b"draft kept");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn only_a_change_of_language_reaches_the_native_menu() {
        let current = Settings::default();
        let patch = |value: serde_json::Value| value.as_object().unwrap().clone();
        // What a window sends while it is resized, a pane is dragged or a slider moves.
        for change in [serde_json::json!({"windowWidth": 1300, "windowHeight": 900}), serde_json::json!({"sidebarWidth": 300}), serde_json::json!({"editorFontSize": 18}), serde_json::json!({"theme": "dark"}), serde_json::json!({"language": current.language})] {
            assert!(!menu_follows(&current, &merged(&current, patch(change.clone())).unwrap()), "{change}");
        }
        let other = if current.language == "en-US" { "zh-CN" } else { "en-US" };
        assert!(menu_follows(&current, &merged(&current, patch(serde_json::json!({"language": other}))).unwrap()));
    }
    #[test]
    fn patches_only_touch_named_fields_and_reject_unknown_ones() {
        let current = Settings { theme: "dark".into(), ..Settings::default() };
        let patch = |value: serde_json::Value| value.as_object().unwrap().clone();
        let next = merged(&current, patch(serde_json::json!({"windowWidth": 1300}))).unwrap();
        assert_eq!((next.window_width, next.theme.as_str()), (1300, "dark"));
        assert!(merged(&current, patch(serde_json::json!({"theme": "neon"}))).is_err());
        assert!(merged(&current, patch(serde_json::json!({"nope": 1}))).is_err());
        assert!(merged(&current, patch(serde_json::json!({"schemaVersion": 0}))).is_err());
    }
    #[test]
    fn rejects_values_outside_whitelist() {
        let mut settings = Settings { theme: "remote".into(), ..Settings::default() };
        assert!(!valid(&settings));
        settings = Settings::default(); settings.sidebar_width = 1;
        assert!(!valid(&settings));
        settings = Settings::default(); settings.editor_width = "stretched".into();
        assert!(!valid(&settings));
        settings = Settings::default(); settings.language = "fr-FR".into();
        assert!(!valid(&settings));
        settings = Settings::default(); settings.auto_save_seconds = 1;
        assert!(!valid(&settings));
        settings = Settings::default(); settings.editor_font_size = 40;
        assert!(!valid(&settings));
        settings = Settings::default(); settings.theme = "eink".into();
        assert!(!valid(&settings), "retired IDs are migrated on read and never written");
        settings = Settings::default(); settings.texture_strength = 101;
        assert!(!valid(&settings));
        let defaults = Settings::default();
        assert!(valid(&defaults));
        assert_eq!((defaults.day_theme.as_str(), defaults.night_theme.as_str(), defaults.measure.as_str()), ("white", "dark", "36"));
        for id in STYLE_IDS { settings = Settings::default(); settings.theme = (*id).into(); settings.night_theme = (*id).into(); assert!(valid(&settings), "{id}"); }
        for (field, value) in [("dayTheme", "neon"), ("nightTheme", "system"), ("cjkFont", "Comic Sans"), ("latinFont", "sys:a'b"), ("latinFont", "sys:"), ("cjkFont", "sys:x;y"), ("latinLayout", "always"), ("paragraphSpacing", "huge"), ("measure", "80"), ("textAlign", "center"), ("tableStyle", "dotted"), ("layout", "fancy"), ("cjkEmphasis", "bold"), ("quoteStyle", "bubble"), ("paperPattern", "stripes"), ("diagramStyle", "neon"), ("diagramLine", "wavy"), ("diagramCurve", "spline"), ("exportStyle", "remote"), ("pdfMode", "auto"), ("pageSize", "a3"), ("pageMargin", "none")] {
            assert!(merged(&Settings::default(), serde_json::json!({ field: value }).as_object().unwrap().clone()).is_err(), "{field}");
        }
        assert!(merged(&Settings::default(), serde_json::json!({"firstLineIndent": "yes"}).as_object().unwrap().clone()).is_err());
        assert_eq!(merged(&Settings::default(), serde_json::json!({"tableStyle": "grid"}).as_object().unwrap().clone()).unwrap().table_style, "grid");
        assert_eq!(merged(&Settings::default(), serde_json::json!({"tableStyle": "rounded"}).as_object().unwrap().clone()).unwrap().table_style, "rounded");
        // Layouts (T122): an older file keeps the standard layout, and every layout ID is accepted.
        assert_eq!(Settings::default().layout, "standard");
        // Focus mode (T135): off unless switched on, and a switch only.
        assert!(!Settings::default().focus_mode);
        assert!(merged(&Settings::default(), serde_json::json!({"focusMode": true}).as_object().unwrap().clone()).unwrap().focus_mode);
        assert!(merged(&Settings::default(), serde_json::json!({"focusMode": "on"}).as_object().unwrap().clone()).is_err());
        // Paper rulings (T132): none unless chosen.
        assert_eq!(Settings::default().paper_pattern, "none");
        for value in ["none", "grid", "dots"] { assert_eq!(merged(&Settings::default(), serde_json::json!({"paperPattern": value}).as_object().unwrap().clone()).unwrap().paper_pattern, value); }
        // Quote styles (T131): an older file leaves quotes to the style and the layout.
        assert_eq!(Settings::default().quote_style, "auto");
        for id in QUOTE_STYLE_IDS { assert_eq!(merged(&Settings::default(), serde_json::json!({"quoteStyle": id}).as_object().unwrap().clone()).unwrap().quote_style, *id); }
        // Chinese emphasis (T129): slanted as before unless the reader chooses the Kai face or emphasis dots.
        assert_eq!(Settings::default().cjk_emphasis, "italic");
        for value in ["italic", "kai", "dot"] { assert_eq!(merged(&Settings::default(), serde_json::json!({"cjkEmphasis": value}).as_object().unwrap().clone()).unwrap().cjk_emphasis, value); }
        for id in LAYOUT_IDS { assert_eq!(merged(&Settings::default(), serde_json::json!({"layout": id}).as_object().unwrap().clone()).unwrap().layout, *id); }
        // Code colors (T110): a settings file written before them keeps the reading style's own set.
        assert_eq!(Settings::default().code_colors, "auto");
        for scheme in ["auto", "quiet", "github", "one", "solarized", "gruvbox", "tokyo", "custom"] { assert_eq!(merged(&Settings::default(), serde_json::json!({"codeColors": scheme}).as_object().unwrap().clone()).unwrap().code_colors, scheme); }
        assert!(merged(&Settings::default(), serde_json::json!({"codeColors": "neon"}).as_object().unwrap().clone()).is_err());
        // Custom code colors (T111): known roles and hex colors only, since they reach CSS.
        assert_eq!(Settings::default().code_custom_colors, CodeCustomColors::default());
        let custom = merged(&Settings::default(), serde_json::json!({"codeColors": "custom", "codeCustomColors": {"day": {"variable": "#1A2b3c"}, "night": {"string": "#ffeedd", "keyword": "#000000"}}}).as_object().unwrap().clone()).unwrap();
        assert_eq!((custom.code_custom_colors.day["variable"].as_str(), custom.code_custom_colors.night.len()), ("#1A2b3c", 2));
        assert_eq!(merged(&custom, serde_json::json!({"codeCustomColors": {"day": {}}}).as_object().unwrap().clone()).unwrap().code_custom_colors, CodeCustomColors::default());
        for bad in [serde_json::json!({"day": {"variable": "red"}}), serde_json::json!({"day": {"variable": "#12345"}}), serde_json::json!({"night": {"variable": "#12345g"}}), serde_json::json!({"day": {"variable": "#123456;x"}}), serde_json::json!({"day": {"nope": "#123456"}}), serde_json::json!({"dusk": {}}), serde_json::json!({"day": {"variable": 3}}), serde_json::json!("custom")] {
            assert!(merged(&Settings::default(), serde_json::json!({ "codeCustomColors": bad.clone() }).as_object().unwrap().clone()).is_err(), "{bad}");
        }
        // Diagram looks: a settings file written before they existed draws diagrams on the page as before.
        assert_eq!(Settings::default().diagram_style, "page");
        for look in ["page", "program", "hand", "pencil", "chalk", "scifi", "ink", "color"] { assert_eq!(merged(&Settings::default(), serde_json::json!({"diagramStyle": look}).as_object().unwrap().clone()).unwrap().diagram_style, look); }
        // What can be changed within a look (T117): fill, color scheme, the user's own colors and the label font.
        let own = merged(&Settings::default(), serde_json::json!({"diagramFill": "wash", "diagramColors": "custom", "diagramCustomColors": {"accent": "#D9532B", "text": "#101010"}, "diagramFont": "sys:Hannotate SC"}).as_object().unwrap().clone()).unwrap();
        assert_eq!((own.diagram_fill.as_str(), own.diagram_colors.as_str(), own.diagram_custom_colors.len(), own.diagram_font.as_str()), ("wash", "custom", 2, "sys:Hannotate SC"));
        assert_eq!((Settings::default().diagram_fill.as_str(), Settings::default().diagram_colors.as_str(), Settings::default().diagram_font.as_str(), Settings::default().diagram_custom_colors.len()), ("auto", "auto", "auto", 0));
        for bad in [serde_json::json!({"diagramFill": "glitter"}), serde_json::json!({"diagramColors": "neon"}), serde_json::json!({"diagramFont": "comic"}), serde_json::json!({"diagramFont": "sys:a;b"}), serde_json::json!({"diagramCustomColors": {"glow": "#ffffff"}}), serde_json::json!({"diagramCustomColors": {"accent": "red"}}), serde_json::json!({"diagramCustomColors": {"accent": "url(x)"}})] {
            assert!(merged(&Settings::default(), bad.as_object().unwrap().clone()).is_err(), "{bad}");
        }
        let edges = merged(&Settings::default(), serde_json::json!({"diagramLine": "dotted", "diagramCurve": "angular"}).as_object().unwrap().clone()).unwrap();
        assert_eq!((Settings::default().diagram_line.as_str(), edges.diagram_line.as_str(), edges.diagram_curve.as_str()), ("auto", "dotted", "angular"));
        // The code font (T90) follows the same rule, and a settings file written before it existed reads as `auto`.
        assert_eq!(Settings::default().code_font, "auto");
        let code = merged(&Settings::default(), serde_json::json!({"codeFont": "fira-code"}).as_object().unwrap().clone()).unwrap();
        assert_eq!(code.code_font, "fira-code");
        assert_eq!(merged(&Settings::default(), serde_json::json!({"codeFont": "sys:Maple Mono"}).as_object().unwrap().clone()).unwrap().code_font, "sys:Maple Mono");
        for bad in ["sys:a'b", "sys:", "Fira Code", ""] { assert!(merged(&Settings::default(), serde_json::json!({"codeFont": bad}).as_object().unwrap().clone()).is_err(), "{bad}"); }
        let fonts = merged(&Settings::default(), serde_json::json!({"cjkFont": "sys:方正书宋 GBK", "latinFont": "source-serif"}).as_object().unwrap().clone()).unwrap();
        assert_eq!((fonts.cjk_font.as_str(), fonts.latin_font.as_str()), ("sys:方正书宋 GBK", "source-serif"));
        assert!(merged(&Settings::default(), serde_json::json!({"textureStrength": 300}).as_object().unwrap().clone()).is_err());
    }
    /// T78: pane widths default for a file written before they existed, are kept in range, and a width out of range is not accepted.
    #[test]
    fn pane_widths_default_and_are_range_checked() {
        let dir = crate::fs::test_dir("settings-panes"); let file = dir.join("settings.json");
        let write = |extra: &str| fs::write(&file, format!(r#"{{"schemaVersion":1,"theme":"dark","sidebarWidth":300,"windowWidth":1100,"windowHeight":760{extra}}}"#)).unwrap();
        write("");
        let read = read_at(&file);
        assert_eq!((read.sidebar_width, read.outline_width, read.ai_width, read.theme.as_str()), (300, 240, 400, "dark"));
        write(r#","sidebarWidth":520,"outlineWidth":520,"aiWidth":640"#);
        let read = read_at(&file);
        assert_eq!((read.sidebar_width, read.outline_width, read.ai_width), (520, 520, 640));
        for bad in [r#","outlineWidth":179"#, r#","outlineWidth":521"#, r#","aiWidth":299"#, r#","aiWidth":641"#] {
            write(bad);
            // Only the value out of range falls back; the others in the file are kept.
            let read = read_at(&file);
            assert_eq!((read.sidebar_width, read.outline_width, read.ai_width, read.theme.as_str()), (300, 240, 400, "dark"), "{bad}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// T62 and T68: a settings file of any earlier version keeps its other values and a matching look.
    #[test]
    fn older_style_ids_and_font_settings_are_migrated_on_read() {
        let dir = crate::fs::test_dir("settings-migrate"); let file = dir.join("settings.json");
        let write = |extra: &str| fs::write(&file, format!(r#"{{"schemaVersion":1,"sidebarWidth":300,"windowWidth":1100,"windowHeight":760,{extra}}}"#)).unwrap();
        for (old, new) in LEGACY_STYLE_IDS {
            assert!(is_style(new), "{new}");
            write(&format!(r#""theme":"{old}","dayTheme":"{old}","nightTheme":"{old}""#));
            let read = read_at(&file);
            assert_eq!((read.theme.as_str(), read.day_theme.as_str(), read.night_theme.as_str(), read.sidebar_width), (*new, *new, *new, 300), "{old}");
        }
        for id in STYLE_IDS { write(&format!(r#""theme":"{id}""#)); assert_eq!(read_at(&file).theme, *id); }
        write(r#""theme":"system","dayTheme":"butter","nightTheme":"graphite""#);
        assert_eq!((read_at(&file).theme.as_str(), read_at(&file).day_theme.as_str(), read_at(&file).night_theme.as_str()), ("system", "paper", "dark"));
        for (extra, cjk, latin) in [
            (r#""theme":"paper","editorFont":"kaiti""#, "sys:Kaiti SC", "auto"),
            (r#""theme":"paper","editorFont":"kaiti","fontPreset":"song""#, "song", "auto"),
            (r#""theme":"paper","editorFont":"georgia","fontPreset":"system""#, "sys:Songti SC", "sys:Georgia"),
            (r#""theme":"paper","editorFont":"system","fontPreset":"system""#, "sans", "auto"),
            (r#""theme":"paper","cjkFont":"hei","latinFont":"inter""#, "sans", "inter"),
            (r#""theme":"paper","cjkFont":"huosong""#, "song", "auto"),
            (r#""theme":"paper","fontPreset":"auto""#, "auto", "auto"),
            (r#""theme":"paper","fontPreset":"kai","cjkFont":"sans""#, "sans", "auto"),
        ] {
            write(extra);
            let read = read_at(&file);
            assert_eq!((read.cjk_font.as_str(), read.latin_font.as_str()), (cjk, latin), "{extra}");
            assert!(valid(&read));
        }
        write(r#""theme":"neon""#);
        let read = read_at(&file);
        assert_eq!((read.theme.as_str(), read.sidebar_width), (Settings::default().theme.as_str(), 300));
        fs::remove_dir_all(dir).unwrap();
    }
    /// A file with values this version does not know keeps everything else.
    #[test]
    fn unknown_values_fall_back_one_field_at_a_time() {
        let dir = crate::fs::test_dir("settings-fields"); let file = dir.join("settings.json");
        fs::write(&file, br#"{"schemaVersion":1,"theme":"paper","sidebarWidth":300,"windowWidth":1300,"windowHeight":900,"language":"en-US","diagramStyle":"future-style","cjkFont":"sys:a;b","editorFontSize":99,"autoSave":true,"futureField":1,"nightTheme":"dusk","measure":"42"}"#).unwrap();
        let read = read_at(&file);
        assert!(valid(&read));
        assert_eq!((read.theme.as_str(), read.sidebar_width, read.window_width, read.window_height, read.language.as_str(), read.night_theme.as_str(), read.measure.as_str(), read.auto_save), ("paper", 300, 1300, 900, "en-US", "dusk", "42", true));
        assert_eq!((read.diagram_style.as_str(), read.cjk_font.as_str(), read.editor_font_size), ("page", "auto", 15));
        // A required field that is invalid falls back to a new install's value; the rest stays.
        fs::write(&file, br#"{"schemaVersion":1,"theme":"neon","sidebarWidth":5,"windowWidth":1300,"windowHeight":900,"language":"en-US"}"#).unwrap();
        let read = read_at(&file);
        assert_eq!((read.theme.as_str(), read.sidebar_width, read.window_width, read.language.as_str()), ("system", 230, 1300, "en-US"));
        // Another schema version is not guessed at.
        fs::write(&file, br#"{"schemaVersion":2,"theme":"paper","sidebarWidth":300,"windowWidth":1300,"windowHeight":900}"#).unwrap();
        assert_eq!(read_at(&file), Settings::default());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn system_family_names_follow_the_settings_rule() {
        for good in ["PingFang SC", "方正书宋 GBK", "Avenir Next"] { assert!(is_system_family_name(good), "{good}"); assert!(is_font_choice(&format!("sys:{good}"))); }
        for bad in ["", " Lead", "a'b", "a\"b", "a,b", "a;b", "a{b", "a<b", "a\\b", "x\ty"] { assert!(!is_system_family_name(bad), "{bad}"); }
    }
    #[test]
    fn linked_settings_are_ignored() {
        let dir = crate::fs::test_dir("settings-link");
        fs::write(dir.join("outside.json"), br#"{"schemaVersion":1,"theme":"dark","sidebarWidth":300,"windowWidth":1100,"windowHeight":760}"#).unwrap();
        crate::fs::test_link(dir.join("outside.json"), dir.join("settings.json")).unwrap();
        assert_eq!(read_at(&dir.join("settings.json")), Settings::default());
        fs::remove_dir_all(dir).unwrap();
    }
}
