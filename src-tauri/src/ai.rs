//! OpenAI-compatible chat. Every request leaves from Rust, so the webview needs no network access.
//! The API key lives in the macOS Keychain and never reaches `ai.json`, error codes or events.
use crate::fs::app_data::{load_record, record_path, save_record};
#[cfg(any(target_os = "macos", windows))]
use crate::keychain::KeychainStore;
#[cfg(any(test, not(any(target_os = "macos", windows))))]
use crate::keychain::MemoryStore;
use crate::keychain::SecretStore;
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::{BTreeMap, BTreeSet, HashMap}, io::Read, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc, Arc, Mutex}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager, Url, WebviewWindow};

const KEYCHAIN_SERVICE: &str = "app.mino.markdown.ai";
const CONFIG_LIMIT_BYTES: u64 = 16 * 1024;
const MAX_BASE_URL_CHARS: usize = 300;
const MAX_MODEL_CHARS: usize = 100;
/// Stands for a model not chosen yet; the page replaces it from the service's list (`AUTO_MODEL` in client.ts).
const AUTO_MODEL: &str = "auto-select";
const MAX_KEY_CHARS: usize = 400;
const MAX_MESSAGES: usize = 64;
const MAX_CONTENT_BYTES: usize = 600 * 1024;
const MAX_CONCURRENT: usize = 4;
const MAX_SSE_LINE_BYTES: usize = 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const MAX_MODELS: usize = 500;
const MAX_MODELS_BYTES: usize = 1024 * 1024;
const POLL: Duration = Duration::from_millis(20);

static CONFIG_LOCK: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------------------------------
// Configuration

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct AiConfig {
    schema_version: u32,
    enabled: bool,
    consented: bool,
    provider: String,
    base_url: String,
    model: String,
    /// The wire protocol of the selected provider: `openai` (chat completions) or `anthropic` (messages).
    #[serde(default = "default_api", skip_serializing_if = "is_default_api")]
    api: String,
    /// The address and model of providers that are not selected, so that switching back restores them.
    /// A provider that is still on its defaults has no entry, and files written before this field read as empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    providers: BTreeMap<String, ProviderMemory>,
    /// Providers the user added, by id, with the name shown for each. Their address, model and protocol are kept
    /// like any other provider's: in the fields above while selected, in `providers` otherwise.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    custom_providers: BTreeMap<String, String>,
}

fn default_api() -> String { "openai".into() }
/// The default is left out of the file, so one written before protocols could be chosen stays as it was.
fn is_default_api(api: &str) -> bool { api == "openai" }

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
struct ProviderMemory {
    base_url: String,
    model: String,
    #[serde(default = "default_api", skip_serializing_if = "is_default_api")]
    api: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self { schema_version: 1, enabled: false, consented: false, provider: "deepseek".into(), base_url: "https://api.deepseek.com/v1".into(), model: "deepseek-chat".into(), api: default_api(), providers: BTreeMap::new(), custom_providers: BTreeMap::new() }
    }
}

/// Which providers have a key stored. The keys themselves never leave the secret store.
type KeyStatus = BTreeMap<String, bool>;

#[derive(Clone, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigView {
    #[serde(flatten)]
    config: AiConfig,
    /// Whether the selected provider has a key.
    has_key: bool,
    keys: KeyStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AiConfigPatch {
    enabled: Option<bool>,
    consented: Option<bool>,
    provider: Option<String>,
    base_url: Option<String>,
    model: Option<String>,
    api: Option<String>,
}

const BUILT_IN: [&str; 4] = ["deepseek", "openai", "anthropic", "custom"];
const MAX_CUSTOM_PROVIDERS: usize = 24;
const MAX_PROVIDER_NAME_CHARS: usize = 40;

fn is_built_in(id: &str) -> bool { BUILT_IN.contains(&id) }
fn is_provider(config: &AiConfig, id: &str) -> bool { is_built_in(id) || config.custom_providers.contains_key(id) }
fn is_api(api: &str) -> bool { matches!(api, "openai" | "anthropic") }

/// The id of a provider the user adds: lower-case words joined by hyphens, starting with a letter. It names the
/// provider's keychain item, so the built-in names are not available.
fn valid_provider_id(id: &str) -> bool {
    (1..=32).contains(&id.len()) && !is_built_in(id) && id.as_bytes()[0].is_ascii_lowercase()
        && id.split('-').all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

fn valid_provider_name(name: &str) -> bool {
    !name.is_empty() && name.trim() == name && name.chars().count() <= MAX_PROVIDER_NAME_CHARS && !name.chars().any(char::is_control)
}

/// The base URL and model a provider starts with. `custom` has none and keeps what is configured.
fn provider_defaults(provider: &str) -> Option<(&'static str, &'static str)> {
    match provider {
        "deepseek" => Some(("https://api.deepseek.com/v1", "deepseek-chat")),
        "openai" => Some(("https://api.openai.com/v1", "gpt-4o-mini")),
        "anthropic" => Some(("https://api.anthropic.com", "claude-opus-5-6")),
        _ => None,
    }
}

/// The one protocol a fixed service speaks. The user's own providers and `custom` may speak either.
fn fixed_api(provider: &str) -> Option<&'static str> {
    match provider {
        "deepseek" | "openai" => Some("openai"),
        "anthropic" => Some("anthropic"),
        _ => None,
    }
}

fn is_loopback(url: &Url) -> bool { matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")) }

/// Accepts `https://…`, and `http://…` only for loopback hosts. User info, queries and fragments are rejected.
fn parse_base_url(raw: &str) -> Option<Url> {
    if raw.is_empty() || raw.chars().count() > MAX_BASE_URL_CHARS || raw.chars().any(|c| !c.is_ascii_graphic() || c == '\\') { return None; }
    let lower = raw.to_ascii_lowercase();
    if !lower.starts_with("https://") && !lower.starts_with("http://") { return None; }
    let url = Url::parse(raw).ok()?;
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() { return None; }
    if url.host_str().is_none_or(str::is_empty) { return None; }
    match url.scheme() {
        "https" => Some(url),
        "http" if is_loopback(&url) => Some(url),
        _ => None,
    }
}

fn valid_model(model: &str) -> bool {
    (1..=MAX_MODEL_CHARS).contains(&model.len()) && model.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'/' | b'-'))
}

fn valid(config: &AiConfig) -> bool {
    config.schema_version == 1 && is_provider(config, &config.provider) && parse_base_url(&config.base_url).is_some() && valid_model(&config.model) && is_api(&config.api)
        // The fixed services speak one protocol each; only an address the user chose can speak either.
        && fixed_api(&config.provider).is_none_or(|api| config.api == api)
        && config.providers.iter().all(|(id, memory)| is_provider(config, id) && parse_base_url(&memory.base_url).is_some() && valid_model(&memory.model) && is_api(&memory.api))
        && config.custom_providers.len() <= MAX_CUSTOM_PROVIDERS
        && config.custom_providers.iter().all(|(id, name)| valid_provider_id(id) && valid_provider_name(name))
}

/// Scheme, host and port of a base URL, as requests to it would reach them.
fn origin_of(raw: &str) -> Option<String> { parse_base_url(raw).map(|url| url.origin().ascii_serialization()) }

fn apply_patch(current: &AiConfig, patch: serde_json::Value) -> Result<AiConfig, String> {
    let patch: AiConfigPatch = serde_json::from_value(patch).map_err(|_| "AI_INVALID_CONFIG")?;
    let mut next = current.clone();
    if let Some(enabled) = patch.enabled { next.enabled = enabled; }
    if let Some(consented) = patch.consented { next.consented = consented; }
    if let Some(provider) = patch.provider {
        if provider != next.provider {
            if !is_provider(&next, &provider) { return Err("AI_INVALID_CONFIG".into()); }
            // The provider being left keeps its address, model and protocol for the next time it is selected.
            let leaving = std::mem::replace(&mut next.provider, provider);
            if provider_defaults(&leaving) == Some((next.base_url.as_str(), next.model.as_str())) { next.providers.remove(&leaving); }
            else { next.providers.insert(leaving, ProviderMemory { base_url: next.base_url.clone(), model: next.model.clone(), api: next.api.clone() }); }
            // The new one returns to what it was last set to, or starts from its own defaults, unless the
            // same patch names the values. `custom` has no defaults and starts from the current values.
            if let Some(memory) = next.providers.remove(&next.provider) {
                next.base_url = memory.base_url;
                next.model = memory.model;
                next.api = memory.api;
            } else if let Some((base_url, model)) = provider_defaults(&next.provider) {
                next.base_url = base_url.into();
                next.model = model.into();
                next.api = fixed_api(&next.provider).unwrap_or("openai").into();
            }
        }
    }
    if let Some(base_url) = patch.base_url { next.base_url = base_url.trim().into(); }
    if let Some(model) = patch.model { next.model = model.trim().into(); }
    if let Some(api) = patch.api { next.api = api; }
    // Consent is given for the service it was asked for. When requests would go to another origin (another
    // provider or another address), it has to be given again, unless this same patch gives it.
    if origin_of(&current.base_url) != origin_of(&next.base_url) && patch.consented != Some(true) { next.consented = false; }
    if valid(&next) { Ok(next) } else { Err("AI_INVALID_CONFIG".into()) }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewProvider {
    id: String,
    name: String,
    base_url: String,
    model: String,
    api: String,
}

/// Adds a provider of the user's own and selects it. Selecting it moves requests to its address, so consent is
/// asked again, as for any change of address.
fn add_provider(current: &AiConfig, spec: serde_json::Value) -> Result<AiConfig, String> {
    let spec: NewProvider = serde_json::from_value(spec).map_err(|_| "AI_INVALID_CONFIG")?;
    let (id, name) = (spec.id.trim(), spec.name.trim());
    if !valid_provider_id(id) || !valid_provider_name(name) { return Err("AI_INVALID_CONFIG".into()); }
    if current.custom_providers.contains_key(id) { return Err("AI_PROVIDER_EXISTS".into()); }
    if current.custom_providers.len() >= MAX_CUSTOM_PROVIDERS { return Err("AI_TOO_MANY_PROVIDERS".into()); }
    let mut next = current.clone();
    next.custom_providers.insert(id.into(), name.into());
    next.providers.insert(id.into(), ProviderMemory { base_url: spec.base_url.trim().into(), model: spec.model.trim().into(), api: spec.api });
    apply_patch(&next, serde_json::json!({ "provider": id }))
}

/// Removes a provider the user added. If it is the selected one, DeepSeek is selected in its place.
fn remove_provider(current: &AiConfig, id: &str) -> Result<AiConfig, String> {
    if !current.custom_providers.contains_key(id) { return Err("AI_INVALID_CONFIG".into()); }
    let mut next = if current.provider == id { apply_patch(current, serde_json::json!({ "provider": "deepseek" }))? } else { current.clone() };
    next.custom_providers.remove(id);
    next.providers.remove(id);
    if valid(&next) { Ok(next) } else { Err("AI_INVALID_CONFIG".into()) }
}

fn path(app: &AppHandle) -> Result<PathBuf, String> { record_path(app, "ai.json") }

/// A missing, oversized, linked, corrupt or invalid file reads as the defaults, which keep AI off.
fn read_at(path: &Path) -> AiConfig {
    load_record::<AiConfig>(path, CONFIG_LIMIT_BYTES).map(adopt_built_in).filter(valid).unwrap_or_default()
}

/// Claude became a built-in service under the id the Anthropic preset gave a provider the user added. Such a provider
/// is taken over by the built-in one, with its address, model and key (the keychain item has the same name), rather
/// than making the whole file invalid.
fn adopt_built_in(mut config: AiConfig) -> AiConfig {
    for id in BUILT_IN {
        if config.custom_providers.remove(id).is_none() { continue; }
        let Some(api) = fixed_api(id) else { continue };
        if config.provider == id { config.api = api.into(); }
        if let Some(memory) = config.providers.get_mut(id) { memory.api = api.into(); }
    }
    config
}

fn write_at(path: &Path, config: &AiConfig) -> Result<(), String> {
    if !valid(config) { return Err("AI_INVALID_CONFIG".into()); }
    save_record(path, config, CONFIG_LIMIT_BYTES)
}

fn update_at(path: &Path, patch: serde_json::Value) -> Result<AiConfig, String> {
    change_at(path, |current| apply_patch(current, patch))
}

/// Reads the configuration, changes it and writes it back, one writer at a time.
fn change_at(path: &Path, change: impl FnOnce(&AiConfig) -> Result<AiConfig, String>) -> Result<AiConfig, String> {
    let _lock = CONFIG_LOCK.lock().map_err(|_| "IO_ERROR")?;
    let next = change(&read_at(path))?;
    write_at(path, &next)?;
    Ok(next)
}

// ---------------------------------------------------------------------------------------------
// Secrets

/// API keys are kept one per provider id, as generic passwords; failures are reported as `AI_KEYCHAIN`.
const KEYCHAIN_ERROR: &str = "AI_KEYCHAIN";

/// A key is trimmed and must be 1–400 printable ASCII characters without spaces or quotes. A pasted
/// `NAME=value` line from an env file is refused too: sent as it is, the service would only answer 401.
fn clean_key(key: &str) -> Result<&str, String> {
    let key = key.trim();
    if key.is_empty() || key.len() > MAX_KEY_CHARS || !key.bytes().all(|b| (0x21..=0x7e).contains(&b) && b != b'"' && b != b'\'') { return Err("AI_INVALID_KEY".into()); }
    if key.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')) { return Err("AI_INVALID_KEY".into()); }
    Ok(key)
}

fn view(config: AiConfig, secrets: &dyn SecretStore) -> AiConfigView {
    let keys: KeyStatus = BUILT_IN.iter().copied().chain(config.custom_providers.keys().map(String::as_str)).map(|id| (id.to_owned(), secrets.has(id))).collect();
    let has_key = keys.get(&config.provider).copied().unwrap_or(false);
    AiConfigView { config, has_key, keys }
}

/// The keychain account a key command works on: the named provider, or the selected one.
fn key_account(config: &AiConfig, provider: Option<&str>) -> Result<String, String> {
    match provider {
        None => Ok(config.provider.clone()),
        Some(id) if is_provider(config, id) => Ok(id.into()),
        Some(_) => Err("AI_INVALID_CONFIG".into()),
    }
}

/// The origin requests of `provider` would go to under `config`: the selected one's address; for another, the address
/// it had when last selected, or its default, or (for `custom`, which has none) the current one it would start from.
fn provider_origin(config: &AiConfig, provider: &str) -> Option<String> {
    if provider == config.provider { return origin_of(&config.base_url); }
    let remembered = config.providers.get(provider).map(|memory| memory.base_url.as_str());
    origin_of(remembered.or_else(|| provider_defaults(provider).map(|(url, _)| url)).unwrap_or(&config.base_url))
}

/// A key is stored with the origin it was entered for (`origin` + newline + key), and is only ever sent there.
/// Changing the address, from the settings or from a script that got into the page, cannot send it elsewhere:
/// the user has to enter the key again for the new address.
fn seal(origin: &str, key: &str) -> String { format!("{origin}\n{key}") }

/// The origin a stored key is for, and the key. One stored before keys carried their origin is for its
/// provider's default address; a `custom` one, which has none, for the address configured now.
fn unseal<'a>(stored: &'a str, provider: &str) -> (Option<String>, &'a str) {
    match stored.split_once('\n') {
        Some((origin, key)) => (Some(origin.to_owned()), key),
        None => (provider_defaults(provider).and_then(|(url, _)| origin_of(url)), stored),
    }
}

fn store_key(config: AiConfig, secrets: &dyn SecretStore, provider: Option<&str>, key: &str) -> Result<AiConfigView, String> {
    let account = key_account(&config, provider)?;
    let origin = provider_origin(&config, &account).ok_or("AI_INVALID_CONFIG")?;
    secrets.set(&account, &seal(&origin, clean_key(key)?))?;
    Ok(view(config, secrets))
}

fn remove_key(config: AiConfig, secrets: &dyn SecretStore, provider: Option<&str>) -> Result<AiConfigView, String> {
    secrets.delete(&key_account(&config, provider)?)?;
    Ok(view(config, secrets))
}

// ---------------------------------------------------------------------------------------------
// In-flight requests

pub struct AiState {
    secrets: Box<dyn SecretStore>,
    requests: Mutex<HashMap<String, InFlight>>,
    /// HTTP threads still alive, including those of requests that were cancelled and are waiting for a read
    /// to return. They count against `MAX_CONCURRENT` too.
    http_threads: Arc<AtomicUsize>,
}

/// A registered request: the window it answers to and its cancel flag.
struct InFlight {
    window: String,
    cancel: Arc<AtomicBool>,
}

impl Default for AiState {
    fn default() -> Self {
        #[cfg(any(target_os = "macos", windows))]
        let secrets: Box<dyn SecretStore> = Box::new(KeychainStore { service: KEYCHAIN_SERVICE, error: KEYCHAIN_ERROR });
        #[cfg(not(any(target_os = "macos", windows)))]
        let secrets: Box<dyn SecretStore> = Box::new(MemoryStore::default());
        Self { secrets, requests: Mutex::new(HashMap::new()), http_threads: Arc::default() }
    }
}

/// Keeps a request registered until it is dropped.
struct Ticket<'a> {
    state: &'a AiState,
    id: String,
    cancel: Arc<AtomicBool>,
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        if let Ok(mut requests) = self.state.requests.lock() { requests.remove(&self.id); }
    }
}

impl AiState {
    /// Registers a request so that `ai_cancel` can reach it. An id that is already in flight is refused.
    fn begin(&self, id: &str, window: &str) -> Result<Ticket<'_>, String> {
        let mut requests = self.requests.lock().map_err(|_| "AI_BUSY")?;
        if requests.contains_key(id) { return Err("AI_INVALID_REQUEST".into()); }
        let cancel = Arc::new(AtomicBool::new(false));
        requests.insert(id.into(), InFlight { window: window.into(), cancel: cancel.clone() });
        Ok(Ticket { state: self, id: id.into(), cancel })
    }
    fn active(&self) -> usize { self.requests.lock().map(|requests| requests.len()).unwrap_or(usize::MAX) }
    /// Cancels a request of this window. Another window's request is left alone.
    fn cancel(&self, id: &str, window: &str) -> bool {
        let Ok(requests) = self.requests.lock() else { return false };
        requests.get(id).filter(|request| request.window == window).map(|request| request.cancel.store(true, Ordering::SeqCst)).is_some()
    }
    /// Cancels every request of a window that is gone, so no stream keeps running for nobody. Returns how many.
    pub fn cancel_window(&self, window: &str) -> usize {
        let Ok(requests) = self.requests.lock() else { return 0 };
        requests.values().filter(|request| request.window == window).map(|request| request.cancel.store(true, Ordering::SeqCst)).count()
    }
}

// ---------------------------------------------------------------------------------------------
// Chat

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatRequest {
    request_id: String,
    messages: Vec<ChatMessage>,
    #[serde(default)]
    temperature: Option<f32>,
    /// How much the model thinks before it answers: `low`, `medium` or `high`. Absent, the service decides.
    #[serde(default)]
    effort: Option<String>,
}

#[derive(Serialize)]
struct WireBody<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
}

#[derive(Clone, Copy)]
struct Timing {
    /// The longest a DNS lookup or a TCP connect may take.
    connect: Duration,
    /// The longest the server may stay silent, before or during the response.
    idle: Duration,
    /// Deltas that arrive within this window are delivered together.
    flush: Duration,
}

const TIMING: Timing = Timing { connect: Duration::from_secs(15), idle: Duration::from_secs(60), flush: Duration::from_millis(30) };
/// A model that thinks hard may send nothing for minutes before its answer starts.
const CHAT_TIMING: Timing = Timing { idle: Duration::from_secs(180), ..TIMING };

struct ChatCall {
    base_url: String,
    model: String,
    /// `openai` or `anthropic`: which endpoint, headers, body and stream events the service speaks.
    api: String,
    key: Option<String>,
    messages: Vec<ChatMessage>,
    temperature: Option<f32>,
    effort: Option<String>,
    /// The live HTTP thread count this call's thread is counted in.
    threads: Arc<AtomicUsize>,
}

/// Counts a thread as live from its creation until it is dropped at the end of the thread.
struct LiveThread(Arc<AtomicUsize>);
impl LiveThread {
    fn new(count: Arc<AtomicUsize>) -> Self { count.fetch_add(1, Ordering::SeqCst); Self(count) }
}
impl Drop for LiveThread {
    fn drop(&mut self) { self.0.fetch_sub(1, Ordering::SeqCst); }
}

fn valid_request_id(id: &str) -> bool { (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') }

fn valid_shape(request: &ChatRequest) -> bool {
    request.messages.iter().all(|message| matches!(message.role.as_str(), "system" | "user" | "assistant"))
        && request.temperature.is_none_or(|value| value.is_finite() && (0.0..=2.0).contains(&value))
        && request.effort.as_deref().is_none_or(|level| matches!(level, "low" | "medium" | "high"))
}

fn too_large(messages: &[ChatMessage]) -> bool {
    messages.is_empty() || messages.len() > MAX_MESSAGES || messages.iter().map(|message| message.content.len()).sum::<usize>() > MAX_CONTENT_BYTES
}

/// Reads server-sent events from arbitrary byte chunks. Only whole lines are decoded, so a chunk may end
/// in the middle of a line or of a multi-byte character.
#[derive(Default)]
struct SseParser {
    line: Vec<u8>,
    saw_data: bool,
    done: bool,
    /// Events are Anthropic's (`content_block_delta` … `message_stop`), not chat-completion chunks.
    anthropic: bool,
}

impl SseParser {
    /// Appends the text of every finished delta to `out`. Returns true once `[DONE]` has been read.
    fn feed(&mut self, bytes: &[u8], out: &mut String) -> Result<bool, String> {
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            if self.done { break; }
            if self.line.len() + piece.len() > MAX_SSE_LINE_BYTES { return Err("AI_BAD_RESPONSE".into()); }
            self.line.extend_from_slice(piece);
            if self.line.last() == Some(&b'\n') {
                let line = std::mem::take(&mut self.line);
                self.take_line(&line, out)?;
            }
        }
        Ok(self.done)
    }
    /// Handles the end of the body. A body without a single event is not a chat stream.
    fn finish(&mut self, out: &mut String) -> Result<(), String> {
        if !self.done && !self.line.is_empty() {
            let line = std::mem::take(&mut self.line);
            self.take_line(&line, out)?;
        }
        if self.done || self.saw_data { Ok(()) } else { Err("AI_BAD_RESPONSE".into()) }
    }
    fn take_line(&mut self, line: &[u8], out: &mut String) -> Result<(), String> {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        // Blank lines end an event and lines that start with a colon are comments.
        if line.is_empty() || line[0] == b':' { return Ok(()); }
        let line = std::str::from_utf8(line).map_err(|_| "AI_BAD_RESPONSE")?;
        let Some(data) = line.strip_prefix("data:") else { return Ok(()) };
        let data = data.trim();
        if data.is_empty() { return Ok(()); }
        if data == "[DONE]" { self.done = true; return Ok(()); }
        let value: serde_json::Value = serde_json::from_str(data).map_err(|_| "AI_BAD_RESPONSE")?;
        if !value.is_object() || value.get("error").is_some_and(|error| !error.is_null()) { return Err("AI_BAD_RESPONSE".into()); }
        self.saw_data = true;
        if self.anthropic {
            match value.get("type").and_then(|kind| kind.as_str()) {
                Some("error") => return Err("AI_BAD_RESPONSE".into()),
                Some("message_stop") => self.done = true,
                // Only the text of the answer is taken; thinking and tool blocks carry other delta types.
                Some("content_block_delta") => if let Some(text) = value.pointer("/delta/text").and_then(|text| text.as_str()) { out.push_str(text); },
                _ => {}
            }
            return Ok(());
        }
        if let Some(text) = value.pointer("/choices/0/delta/content").and_then(|content| content.as_str()) { out.push_str(text); }
        Ok(())
    }
}

enum Wire {
    Bytes(Vec<u8>),
    End,
    Fail(String),
}

/// Sets a flag when dropped, which tells the HTTP thread to stop once the caller has returned.
struct StopOnDrop(Arc<AtomicBool>);
impl Drop for StopOnDrop {
    fn drop(&mut self) { self.0.store(true, Ordering::SeqCst); }
}

fn transport_code(error: &ureq::Error) -> &'static str {
    match error {
        ureq::Error::Protocol(_) | ureq::Error::Http(_) | ureq::Error::BodyExceedsLimit(_) => "AI_BAD_RESPONSE",
        _ => "AI_NETWORK",
    }
}

/// The one way requests are made: no redirects, bounded waits, system certificates, and no proxy for loopback.
/// `total` bounds a whole request; a chat stream has no such bound because an answer may take minutes.
fn http_agent(loopback: bool, timing: Timing, total: Option<Duration>) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let mut config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        // Redirects are never followed, so the key cannot travel to another host.
        .max_redirects(0)
        .user_agent("Mino")
        .timeout_global(total)
        .timeout_resolve(Some(timing.connect))
        .timeout_connect(Some(timing.connect))
        .timeout_send_request(Some(timing.idle))
        .timeout_send_body(Some(timing.idle))
        .timeout_recv_response(Some(timing.idle))
        .timeout_per_read(Some(timing.idle))
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build());
    if loopback { config = config.proxy(None); }
    config.build().into()
}

const ANTHROPIC_VERSION: &str = "2023-06-01";
/// Anthropic's API requires a ceiling on the answer; this leaves room for a long rewrite of a document section.
/// Current Claude models think before they answer, and the thinking counts against this ceiling too.
const ANTHROPIC_MAX_TOKENS: u32 = 32000;

/// How each protocol carries the key: a bearer token, or Anthropic's own header beside the API version.
fn auth_headers(anthropic: bool, key: Option<&str>) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    if anthropic { headers.push(("anthropic-version", ANTHROPIC_VERSION.to_owned())); }
    if let Some(key) = key { headers.push(if anthropic { ("x-api-key", key.to_owned()) } else { ("Authorization", format!("Bearer {key}")) }); }
    headers
}

/// The address of an endpoint under a base URL. An OpenAI-style base ends in its version (`…/v1`) and the path
/// follows it. Anthropic's base is the host, with or without `/v1`, and the path always goes under `/v1`.
fn endpoint(url: &Url, anthropic: bool, path: &str) -> String {
    let base = url.as_str().trim_end_matches('/');
    if anthropic { format!("{}/v1/{path}", base.strip_suffix("/v1").unwrap_or(base)) } else { format!("{base}/{path}") }
}

/// The body of an Anthropic messages request: system text apart, the conversation after it.
fn anthropic_body(model: &str, messages: &[ChatMessage], temperature: Option<f32>, effort: Option<&str>) -> serde_json::Value {
    let system = messages.iter().filter(|message| message.role == "system").map(|message| message.content.as_str()).collect::<Vec<_>>().join("\n\n");
    let turns: Vec<&ChatMessage> = messages.iter().filter(|message| message.role != "system").collect();
    let mut body = serde_json::json!({ "model": model, "max_tokens": ANTHROPIC_MAX_TOKENS, "messages": turns, "stream": true });
    if !system.is_empty() { body["system"] = system.into(); }
    if let Some(temperature) = temperature { body["temperature"] = temperature.into(); }
    if let Some(effort) = effort { body["output_config"] = serde_json::json!({ "effort": effort }); }
    body
}

/// Sends the request and forwards the raw response body. Runs on its own thread because socket reads block.
#[allow(clippy::too_many_arguments)]
fn http_worker(endpoint: &str, anthropic: bool, loopback: bool, key: Option<&str>, body: &[u8], timing: Timing, stop: &AtomicBool, sender: &mpsc::SyncSender<Wire>) -> Result<(), String> {
    let agent = http_agent(loopback, timing, None);
    let mut request = agent.post(endpoint).header("Content-Type", "application/json").header("Accept", "text/event-stream");
    for (name, value) in auth_headers(anthropic, key) { request = request.header(name, value); }
    let response = request.send(body).map_err(|error| transport_code(&error))?;
    let status = response.status().as_u16();
    // The body of a failed response is dropped unread: it may quote the key or the prompt.
    if !(200..300).contains(&status) { return Err(format!("AI_HTTP_{status}")); }
    let mut reader = response.into_body().into_reader();
    let mut buffer = [0u8; 8192];
    let mut total = 0usize;
    loop {
        if stop.load(Ordering::SeqCst) { return Ok(()); }
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => {
                total += count;
                if total > MAX_RESPONSE_BYTES { return Err("AI_BAD_RESPONSE".into()); }
                if sender.send(Wire::Bytes(buffer[..count].to_vec())).is_err() { return Ok(()); }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err("AI_NETWORK".into()),
        }
    }
}

/// Streams one chat completion and hands the reply text to `sink` in order. Needs no Tauri runtime.
/// Returns as soon as `cancel` is set, even while the socket is silent.
fn stream_chat(call: ChatCall, timing: Timing, cancel: &AtomicBool, sink: &mut dyn FnMut(&str)) -> Result<(), String> {
    if cancel.load(Ordering::SeqCst) { return Err("AI_CANCELLED".into()); }
    let url = parse_base_url(&call.base_url).ok_or("AI_INVALID_CONFIG")?;
    let loopback = is_loopback(&url);
    let anthropic = call.api == "anthropic";
    // The normalized form is sent, so the host that was validated is the host that is contacted.
    let endpoint = endpoint(&url, anthropic, if anthropic { "messages" } else { "chat/completions" });
    let body = if anthropic { serde_json::to_vec(&anthropic_body(&call.model, &call.messages, call.temperature, call.effort.as_deref())) }
        else { serde_json::to_vec(&WireBody { model: &call.model, messages: &call.messages, stream: true, temperature: call.temperature, reasoning_effort: call.effort.as_deref() }) }.map_err(|_| "AI_BAD_RESPONSE")?;
    let key = call.key;
    let stop = Arc::new(AtomicBool::new(false));
    let _stop_on_return = StopOnDrop(stop.clone());
    let (sender, receiver) = mpsc::sync_channel::<Wire>(32);
    let live = LiveThread::new(call.threads.clone());
    std::thread::Builder::new().name("mino-ai-http".into()).spawn(move || {
        let _live = live;
        let last = match http_worker(&endpoint, anthropic, loopback, key.as_deref(), &body, timing, &stop, &sender) { Ok(()) => Wire::End, Err(code) => Wire::Fail(code) };
        let _ = sender.send(last);
    }).map_err(|_| "AI_NETWORK")?;

    let mut parser = SseParser { anthropic, ..SseParser::default() };
    let mut pending = String::new();
    let mut last_flush = Instant::now();
    let mut last_activity = Instant::now();
    // The HTTP thread enforces the real timeouts. This one only covers a thread that never reports back.
    let silence_limit = timing.connect * 2 + timing.idle * 2;
    loop {
        if cancel.load(Ordering::SeqCst) { return Err("AI_CANCELLED".into()); }
        let outcome = match receiver.recv_timeout(POLL) {
            Ok(Wire::Bytes(bytes)) => {
                last_activity = Instant::now();
                match parser.feed(&bytes, &mut pending) { Ok(true) => Some(Ok(())), Ok(false) => None, Err(code) => Some(Err(code)) }
            }
            Ok(Wire::End) => Some(parser.finish(&mut pending)),
            Ok(Wire::Fail(code)) => Some(Err(code)),
            Err(mpsc::RecvTimeoutError::Timeout) => if last_activity.elapsed() > silence_limit { Some(Err("AI_NETWORK".into())) } else { None },
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Err("AI_NETWORK".into())),
        };
        if !pending.is_empty() && (outcome.is_some() || last_flush.elapsed() >= timing.flush) {
            sink(&pending);
            pending.clear();
            last_flush = Instant::now();
        }
        if let Some(result) = outcome { return result; }
    }
}

/// The gates every network request passes, in their documented order. Returns the key to send, if any.
fn check_access(config: &AiConfig, secrets: &dyn SecretStore) -> Result<Option<String>, String> {
    if !config.enabled { return Err("AI_DISABLED".into()); }
    if !config.consented { return Err("AI_NO_CONSENT".into()); }
    let loopback = parse_base_url(&config.base_url).is_some_and(|url| is_loopback(&url));
    let key = match secrets.get(&config.provider) {
        Ok(Some(stored)) => {
            let (bound, key) = unseal(&stored, &config.provider);
            let here = origin_of(&config.base_url);
            if bound.is_none() || bound == here { Some(key.to_owned()) }
            // A key for another address is never sent. A local model needs none, so it goes on without it.
            else if loopback { None }
            else { return Err("AI_KEY_ORIGIN".into()); }
        }
        Ok(None) => None,
        // A local model needs no key, so a keychain that cannot be read does not stop it.
        Err(_) if loopback => None,
        Err(code) => return Err(code),
    };
    if key.is_none() && !loopback { return Err("AI_NO_KEY".into()); }
    Ok(key)
}

/// The gates of a chat: those of every request, then the size of the messages.
fn check_gates(config: &AiConfig, secrets: &dyn SecretStore, messages: &[ChatMessage]) -> Result<Option<String>, String> {
    let key = check_access(config, secrets)?;
    if config.model == AUTO_MODEL { return Err("AI_NO_MODEL".into()); }
    if too_large(messages) { return Err("AI_TOO_LARGE".into()); }
    Ok(key)
}

/// Reads the ids out of a model list: newest first where the service dates them (`created` in seconds, or
/// `created_at` in ISO 8601), then by name, without repeats, and only ids a config accepts. The list is the
/// `data` array of OpenAI and Anthropic, or, as some gateways answer, a `models` array or an object keyed by id.
fn parse_models(body: &[u8]) -> Result<Vec<String>, String> {
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| "AI_BAD_RESPONSE")?;
    // One service dates its models in one way, so the two forms never have to be compared with each other.
    let dated = |id: &str, model: &serde_json::Value| {
        let seconds = model.get("created").and_then(serde_json::Value::as_i64).unwrap_or(0);
        let date = model.get("created_at").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
        (Reverse((seconds, date)), id.to_owned())
    };
    let mut listed: Vec<_> = match (value.get("data"), value.get("models")) {
        (Some(serde_json::Value::Array(rows)), _) | (_, Some(serde_json::Value::Array(rows))) => rows.iter().filter_map(|row| Some(dated(row.get("id")?.as_str()?, row))).collect(),
        (_, Some(serde_json::Value::Object(rows))) => rows.iter().map(|(id, row)| dated(id, row)).collect(),
        _ => return Err("AI_BAD_RESPONSE".into()),
    };
    listed.sort();
    let mut seen = BTreeSet::new();
    Ok(listed.into_iter().map(|(_, id)| id).filter(|id| valid_model(id) && seen.insert(id.clone())).take(MAX_MODELS).collect())
}

/// Asks the service which models it offers. Only the key is sent; no document content is involved.
fn fetch_models(base_url: &str, api: &str, key: Option<&str>, timing: Timing) -> Result<Vec<String>, String> {
    let url = parse_base_url(base_url).ok_or("AI_INVALID_CONFIG")?;
    let anthropic = api == "anthropic";
    // Anthropic pages its list; one large page holds every model it has.
    let endpoint = endpoint(&url, anthropic, if anthropic { "models?limit=1000" } else { "models" });
    let agent = http_agent(is_loopback(&url), timing, Some(timing.connect + timing.idle));
    let mut request = agent.get(&endpoint).header("Accept", "application/json");
    for (name, value) in auth_headers(anthropic, key) { request = request.header(name, value); }
    let response = request.call().map_err(|error| transport_code(&error))?;
    let status = response.status().as_u16();
    // As with chat, the body of a failed response is dropped unread.
    if !(200..300).contains(&status) { return Err(format!("AI_HTTP_{status}")); }
    let mut body = Vec::new();
    response.into_body().into_reader().take(MAX_MODELS_BYTES as u64 + 1).read_to_end(&mut body).map_err(|_| "AI_NETWORK")?;
    if body.len() > MAX_MODELS_BYTES { return Err("AI_BAD_RESPONSE".into()); }
    parse_models(&body)
}

/// The whole of `ai_list_models` apart from reading the config file.
fn list_models(config: &AiConfig, secrets: &dyn SecretStore, timing: Timing) -> Result<Vec<String>, String> {
    let key = check_access(config, secrets)?;
    fetch_models(&config.base_url, &config.api, key.as_deref(), timing)
}

/// The whole of `ai_chat` apart from reading the config file and emitting events.
fn run_chat(config: &AiConfig, state: &AiState, ticket: &Ticket, request: ChatRequest, timing: Timing, sink: &mut dyn FnMut(&str)) -> Result<(), String> {
    if !valid_shape(&request) { return Err("AI_INVALID_REQUEST".into()); }
    let key = check_gates(config, state.secrets.as_ref(), &request.messages)?;
    if state.active() > MAX_CONCURRENT || state.http_threads.load(Ordering::SeqCst) >= MAX_CONCURRENT { return Err("AI_BUSY".into()); }
    let call = ChatCall { base_url: config.base_url.clone(), model: config.model.clone(), api: config.api.clone(), key, messages: request.messages, temperature: request.temperature, effort: request.effort, threads: state.http_threads.clone() };
    stream_chat(call, timing, &ticket.cancel, sink)
}

// ---------------------------------------------------------------------------------------------
// Commands

fn publish(app: &AppHandle, view: AiConfigView) -> AiConfigView {
    let _ = app.emit("ai-config-changed", &view);
    view
}

#[tauri::command(async)]
pub fn ai_get_config(app: AppHandle, window: WebviewWindow, state: tauri::State<AiState>) -> Result<AiConfigView, String> {
    crate::require_app_window(&window)?;
    Ok(view(read_at(&path(&app)?), state.secrets.as_ref()))
}

#[tauri::command(async)]
pub fn ai_set_config(app: AppHandle, window: WebviewWindow, state: tauri::State<AiState>, patch: serde_json::Value) -> Result<AiConfigView, String> {
    crate::require_app_window(&window)?;
    let next = update_at(&path(&app)?, patch)?;
    Ok(publish(&app, view(next, state.secrets.as_ref())))
}

#[tauri::command(async)]
pub fn ai_set_key(app: AppHandle, window: WebviewWindow, state: tauri::State<AiState>, key: String, provider: Option<String>) -> Result<AiConfigView, String> {
    crate::require_app_window(&window)?;
    let saved = store_key(read_at(&path(&app)?), state.secrets.as_ref(), provider.as_deref(), &key)?;
    Ok(publish(&app, saved))
}

#[tauri::command(async)]
pub fn ai_clear_key(app: AppHandle, window: WebviewWindow, state: tauri::State<AiState>, provider: Option<String>) -> Result<AiConfigView, String> {
    crate::require_app_window(&window)?;
    let cleared = remove_key(read_at(&path(&app)?), state.secrets.as_ref(), provider.as_deref())?;
    Ok(publish(&app, cleared))
}

/// Adds a provider of the user's own (an id, a name, an address, a model and a protocol) and selects it.
#[tauri::command(async)]
pub fn ai_add_provider(app: AppHandle, window: WebviewWindow, state: tauri::State<AiState>, provider: serde_json::Value) -> Result<AiConfigView, String> {
    crate::require_app_window(&window)?;
    let next = change_at(&path(&app)?, |current| add_provider(current, provider))?;
    Ok(publish(&app, view(next, state.secrets.as_ref())))
}

/// Removes a provider the user added: its key first, so no key is left behind without a provider, then its entry.
#[tauri::command(async)]
pub fn ai_remove_provider(app: AppHandle, window: WebviewWindow, state: tauri::State<AiState>, provider: String) -> Result<AiConfigView, String> {
    crate::require_app_window(&window)?;
    let file = path(&app)?;
    if !read_at(&file).custom_providers.contains_key(&provider) { return Err("AI_INVALID_CONFIG".into()); }
    state.secrets.delete(&provider)?;
    let next = change_at(&file, |current| remove_provider(current, &provider))?;
    Ok(publish(&app, view(next, state.secrets.as_ref())))
}

/// The model ids the selected provider offers, sorted. Passes the same gates as a chat and sends no document content.
#[tauri::command(async)]
pub fn ai_list_models(app: AppHandle, window: WebviewWindow, state: tauri::State<AiState>) -> Result<Vec<String>, String> {
    crate::require_app_window(&window)?;
    list_models(&read_at(&path(&app)?), state.secrets.as_ref(), TIMING)
}

fn chat_blocking(app: &AppHandle, label: &str, request: serde_json::Value) -> Result<(), String> {
    // Nothing is emitted for these two failures: the id is unusable, or it belongs to a stream that is still running.
    let request: ChatRequest = serde_json::from_value(request).map_err(|_| "AI_INVALID_REQUEST")?;
    if !valid_request_id(&request.request_id) { return Err("AI_INVALID_REQUEST".into()); }
    let state = app.state::<AiState>();
    let ticket = state.begin(&request.request_id, label)?;
    let id = request.request_id.clone();
    let result = path(app).and_then(|file| {
        let config = read_at(&file);
        run_chat(&config, &state, &ticket, request, CHAT_TIMING, &mut |text| {
            let _ = app.emit_to(label, "ai-stream", serde_json::json!({ "requestId": id, "kind": "delta", "text": text }));
        })
    });
    drop(ticket);
    let _ = match &result {
        Ok(()) => app.emit_to(label, "ai-stream", serde_json::json!({ "requestId": id, "kind": "done" })),
        Err(code) => app.emit_to(label, "ai-stream", serde_json::json!({ "requestId": id, "kind": "error", "code": code })),
    };
    result
}

/// Resolves when the stream has ended. The reply itself arrives through `ai-stream` events.
#[tauri::command]
pub async fn ai_chat(app: AppHandle, window: WebviewWindow, request: serde_json::Value) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    let label = window.label().to_owned();
    // A stream can last minutes, so it runs on the blocking pool and leaves the command threads free.
    tauri::async_runtime::spawn_blocking(move || chat_blocking(&app, &label, request)).await.map_err(|_| "AI_NETWORK".to_string())?
}

/// Stops a running request. An id that is not in flight is ignored.
#[tauri::command(async)]
pub fn ai_cancel(window: WebviewWindow, state: tauri::State<AiState>, request_id: String) -> Result<(), String> {
    crate::require_workspace_window(&window)?;
    state.cancel(&request_id, window.label());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write, net::{TcpListener, TcpStream}, thread};

    const FAST: Timing = Timing { connect: Duration::from_secs(3), idle: Duration::from_secs(5), flush: Duration::ZERO };
    const SSE_HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
    const SECRET: &str = "sk-test-SECRET-0123456789";

    /// Serves one connection on an ephemeral loopback port and returns the base URL that reaches it.
    fn serve(handler: impl FnOnce(TcpStream) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || { if let Ok((stream, _)) = listener.accept() { handler(stream); } });
        format!("http://127.0.0.1:{port}/v1")
    }

    /// Reads one HTTP request and returns its head and body.
    fn read_request(stream: &mut TcpStream) -> (String, String) {
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 4096];
        let head_end = loop {
            if let Some(at) = bytes.windows(4).position(|window| window == b"\r\n\r\n") { break at + 4; }
            let count = stream.read(&mut buffer).unwrap();
            assert!(count > 0, "request ended early");
            bytes.extend_from_slice(&buffer[..count]);
        };
        let head = String::from_utf8(bytes[..head_end].to_vec()).unwrap();
        let length: usize = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|value| value.trim().parse().unwrap())).unwrap_or(0);
        while bytes.len() < head_end + length {
            let count = stream.read(&mut buffer).unwrap();
            assert!(count > 0, "body ended early");
            bytes.extend_from_slice(&buffer[..count]);
        }
        (head, String::from_utf8(bytes[head_end..head_end + length].to_vec()).unwrap())
    }

    /// Writes each piece as its own TCP segment so the client sees the chosen chunk boundaries.
    fn write_pieces(stream: &mut TcpStream, pieces: &[&[u8]]) {
        stream.set_nodelay(true).unwrap();
        for piece in pieces {
            stream.write_all(piece).unwrap();
            stream.flush().unwrap();
            thread::sleep(Duration::from_millis(15));
        }
    }

    fn delta(text: &str) -> String { format!("data: {}\n\n", serde_json::json!({ "id": "c1", "choices": [{ "index": 0, "delta": { "content": text } }] })) }
    fn message(role: &str, content: &str) -> ChatMessage { ChatMessage { role: role.into(), content: content.into() } }
    fn call(base_url: &str, key: Option<&str>) -> ChatCall {
        ChatCall { base_url: base_url.into(), model: "deepseek-chat".into(), api: "openai".into(), key: key.map(str::to_owned), messages: vec![message("system", "简洁回答"), message("user", "你好")], temperature: None, effort: None, threads: Arc::default() }
    }
    fn collect(call: ChatCall, timing: Timing, cancel: &AtomicBool) -> (Result<(), String>, Vec<String>) {
        let mut deltas = Vec::new();
        let result = stream_chat(call, timing, cancel, &mut |text| deltas.push(text.to_owned()));
        (result, deltas)
    }
    fn temp_dir(name: &str) -> PathBuf {
        crate::fs::test_dir(&format!("ai-{name}"))
    }
    fn patch(current: &AiConfig, value: serde_json::Value) -> Result<AiConfig, String> { apply_patch(current, value) }
    fn memory_state() -> AiState { AiState { secrets: Box::new(MemoryStore::default()), requests: Mutex::new(HashMap::new()), http_threads: Arc::default() } }
    fn ready_config(base_url: &str) -> AiConfig {
        AiConfig { schema_version: 1, enabled: true, consented: true, provider: "custom".into(), base_url: base_url.into(), model: "local-model".into(), api: default_api(), providers: BTreeMap::new(), custom_providers: BTreeMap::new() }
    }
    fn request(messages: Vec<ChatMessage>) -> ChatRequest { ChatRequest { request_id: "r1".into(), messages, temperature: None, effort: None } }
    fn run(config: &AiConfig, state: &AiState, request: ChatRequest) -> (Result<(), String>, String) {
        let ticket = state.begin(&request.request_id, "main").unwrap();
        let mut text = String::new();
        let result = run_chat(config, state, &ticket, request, FAST, &mut |delta| text.push_str(delta));
        (result, text)
    }

    #[test]
    fn sse_parser_survives_any_chunk_boundary() {
        let body = format!(": keep-alive\r\n\r\nevent: message\r\ndata: {{\"choices\":[{{\"delta\":{{\"role\":\"assistant\"}}}}]}}\r\n\r\n{}data:{{\"choices\":[{{\"delta\":{{\"content\":\"，世界 🌏\"}}}}]}}\r\n\r\ndata: {{\"choices\":[],\"usage\":{{\"total_tokens\":3}}}}\n\ndata: [DONE]\n\ndata: {{\"choices\":[{{\"delta\":{{\"content\":\"ignored\"}}}}]}}\n\n", delta("你好"));
        for size in [1, 2, 3, 5, 7, 64, body.len()] {
            let mut parser = SseParser::default();
            let mut text = String::new();
            let mut done = false;
            for chunk in body.as_bytes().chunks(size) { done = parser.feed(chunk, &mut text).unwrap(); }
            assert!(done, "chunk size {size}");
            parser.finish(&mut text).unwrap();
            assert_eq!(text, "你好，世界 🌏", "chunk size {size}");
        }
    }

    #[test]
    fn sse_parser_accepts_a_body_that_ends_without_done_and_rejects_non_streams() {
        let mut parser = SseParser::default();
        let mut text = String::new();
        // The last line has no line break before the body ends.
        assert_eq!(parser.feed(format!("{}data: {{\"choices\":[{{\"delta\":{{\"content\":\"尾\"}}}}]}}", delta("头")).as_bytes(), &mut text), Ok(false));
        assert_eq!(parser.finish(&mut text), Ok(()));
        assert_eq!(text, "头尾");

        let mut empty = SseParser::default();
        assert_eq!(empty.finish(&mut String::new()), Err("AI_BAD_RESPONSE".into()));
        let mut plain_json = SseParser::default();
        assert_eq!(plain_json.feed(b"{\"choices\":[{\"message\":{\"content\":\"not a stream\"}}]}\n", &mut String::new()), Ok(false));
        assert_eq!(plain_json.finish(&mut String::new()), Err("AI_BAD_RESPONSE".into()));
        let mut malformed = SseParser::default();
        assert_eq!(malformed.feed(b"data: {\"choices\": [\n\n", &mut String::new()), Err("AI_BAD_RESPONSE".into()));
        let mut in_band_error = SseParser::default();
        assert_eq!(in_band_error.feed(b"data: {\"error\":{\"message\":\"overloaded\"}}\n\n", &mut String::new()), Err("AI_BAD_RESPONSE".into()));
        let mut bad_utf8 = SseParser::default();
        assert_eq!(bad_utf8.feed(b"data: \xff\xfe\n", &mut String::new()), Err("AI_BAD_RESPONSE".into()));
        let mut only_done = SseParser::default();
        assert_eq!(only_done.feed(b"data: [DONE]\n", &mut String::new()), Ok(true));
        assert_eq!(only_done.finish(&mut String::new()), Ok(()));
    }

    #[test]
    fn stream_assembles_deltas_in_order_across_split_utf8_and_crlf() {
        let base = serve(|mut stream| {
            read_request(&mut stream);
            let first = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\r\n\r\n".as_bytes();
            let split = first.windows(3).position(|window| window == "你".as_bytes()).unwrap() + 1;
            let second = delta("，世界");
            let third = "data: {\"choices\":[{\"delta\":{\"content\":\"！\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n";
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), b": ping\r\n\r\nda", &first[2..split], &first[split..], &second.as_bytes()[..9], &second.as_bytes()[9..], third.as_bytes()]);
        });
        let (result, deltas) = collect(call(&base, Some(SECRET)), FAST, &AtomicBool::new(false));
        assert_eq!(result, Ok(()));
        assert_eq!(deltas.concat(), "你好，世界！");
        assert!(deltas.len() >= 2, "{deltas:?}");
        assert!(deltas.iter().all(|text| !text.is_empty()));
    }

    #[test]
    fn small_deltas_are_coalesced() {
        let base = serve(|mut stream| {
            read_request(&mut stream);
            let body: String = (0..40).map(|index| delta(&index.to_string())).collect();
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), body.as_bytes(), b"data: [DONE]\n\n"]);
        });
        let timing = Timing { flush: Duration::from_millis(30), ..FAST };
        let (result, deltas) = collect(call(&base, None), timing, &AtomicBool::new(false));
        assert_eq!(result, Ok(()));
        assert_eq!(deltas.concat(), (0..40).map(|index| index.to_string()).collect::<String>());
        assert!(deltas.len() < 10, "{}", deltas.len());
    }

    #[test]
    fn anthropic_requests_use_its_endpoint_headers_and_body_and_its_stream_is_read() {
        let (sender, receiver) = mpsc::channel();
        let base = serve(move |mut stream| {
            sender.send(read_request(&mut stream)).unwrap();
            let event = |value: serde_json::Value| format!("event: {}\ndata: {value}\n\n", value["type"].as_str().unwrap());
            write_pieces(&mut stream, &[
                SSE_HEAD.as_bytes(),
                event(serde_json::json!({ "type": "message_start", "message": { "id": "m1" } })).as_bytes(),
                event(serde_json::json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "不该出现" } })).as_bytes(),
                event(serde_json::json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "你" } })).as_bytes(),
                b"event: ping\ndata: {\"type\":\"ping\"}\n\n",
                event(serde_json::json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "好" } })).as_bytes(),
                event(serde_json::json!({ "type": "message_stop" })).as_bytes(),
                event(serde_json::json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "之后的不读" } })).as_bytes(),
            ]);
        });
        // The base may be the host or end in `/v1`: the request goes to `/v1/messages` either way.
        let mut anthropic = call(&base, Some(SECRET));
        anthropic.api = "anthropic".into();
        anthropic.model = "claude-test".into();
        anthropic.temperature = Some(0.5);
        anthropic.effort = Some("low".into());
        let (result, deltas) = collect(anthropic, FAST, &AtomicBool::new(false));
        assert_eq!((result, deltas.concat().as_str()), (Ok(()), "你好"));
        let (head, body) = receiver.recv().unwrap();
        assert!(head.starts_with("POST /v1/messages HTTP/1.1\r\n"), "{head}");
        let head = head.to_ascii_lowercase();
        assert!(head.contains(&format!("\r\nx-api-key: {}\r\n", SECRET.to_ascii_lowercase())), "{head}");
        assert!(head.contains("\r\nanthropic-version: 2023-06-01\r\n"), "{head}");
        assert!(!head.contains("authorization"), "{head}");
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body, serde_json::json!({ "model": "claude-test", "max_tokens": 32000, "stream": true, "temperature": 0.5, "output_config": { "effort": "low" }, "system": "简洁回答", "messages": [{ "role": "user", "content": "你好" }] }));

        let url = |raw: &str| parse_base_url(raw).unwrap();
        assert_eq!(endpoint(&url("https://api.anthropic.com"), true, "messages"), "https://api.anthropic.com/v1/messages");
        assert_eq!(endpoint(&url("https://api.anthropic.com/v1/"), true, "messages"), "https://api.anthropic.com/v1/messages");
        assert_eq!(endpoint(&url("https://gateway.example/anthropic"), true, "models?limit=1000"), "https://gateway.example/anthropic/v1/models?limit=1000");
        assert_eq!(endpoint(&url("https://api.openai.com/v1"), false, "chat/completions"), "https://api.openai.com/v1/chat/completions");

        // An error event ends the stream with the fixed code, and its text is not passed on.
        let base = serve(move |mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), b"event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"secret detail\"}}\n\n"]);
        });
        let mut failing = call(&base, Some(SECRET));
        failing.api = "anthropic".into();
        let (result, deltas) = collect(failing, FAST, &AtomicBool::new(false));
        assert_eq!((result, deltas.len()), (Err("AI_BAD_RESPONSE".into()), 0));

        // The model list is asked for with the same headers.
        let (sender, receiver) = mpsc::channel();
        let base = serve(move |mut stream| {
            sender.send(read_request(&mut stream).0).unwrap();
            write_pieces(&mut stream, &[json_response("200 OK", r#"{"data":[{"id":"claude-b","type":"model"},{"id":"claude-a"}],"has_more":false}"#).as_bytes()]);
        });
        assert_eq!(fetch_models(&base, "anthropic", Some(SECRET), FAST), Ok(vec!["claude-a".to_owned(), "claude-b".to_owned()]));
        let head = receiver.recv().unwrap();
        assert!(head.starts_with("GET /v1/models?limit=1000 HTTP/1.1\r\n"), "{head}");
        assert!(head.to_ascii_lowercase().contains("\r\nx-api-key: "), "{head}");
    }

    #[test]
    fn model_lists_of_gateways_are_read_in_their_other_shapes() {
        assert_eq!(parse_models(br#"{"models":[{"id":"b"},{"id":"a"},{"name":"no-id"}]}"#), Ok(vec!["a".to_owned(), "b".to_owned()]));
        assert_eq!(parse_models(br#"{"models":{"z/one":{"limit":1},"bad id":{}}}"#), Ok(vec!["z/one".to_owned()]));
        assert_eq!(parse_models(br#"{"object":"list"}"#), Err("AI_BAD_RESPONSE".into()));
    }

    #[test]
    fn a_chat_without_a_chosen_model_is_refused_but_the_list_can_be_asked_for() {
        let config = AiConfig { model: AUTO_MODEL.into(), ..ready_config("http://127.0.0.1:9/v1") };
        let state = memory_state();
        assert!(valid(&config));
        assert_eq!(check_gates(&config, state.secrets.as_ref(), &[message("user", "你好")]), Err("AI_NO_MODEL".into()));
        assert_eq!(check_access(&config, state.secrets.as_ref()), Ok(None));
    }

    #[test]
    fn a_model_list_with_dates_is_read_newest_first() {
        assert_eq!(parse_models(br#"{"data":[{"id":"a-old","created":100},{"id":"undated"},{"id":"z-new","created":300},{"id":"b-old","created":100}]}"#).unwrap(), ["z-new", "a-old", "b-old", "undated"]);
        assert_eq!(parse_models(br#"{"data":[{"id":"a","created_at":"2025-02-19T00:00:00Z"},{"id":"b","created_at":"2026-12-01T00:00:00Z"}]}"#).unwrap(), ["b", "a"]);
    }

    #[test]
    fn a_provider_added_from_the_old_anthropic_preset_becomes_the_built_in_one() {
        let mut stored = AiConfig { enabled: true, consented: true, ..AiConfig::default() };
        stored.custom_providers.insert("anthropic".into(), "Anthropic".into());
        stored.custom_providers.insert("mine".into(), "我的".into());
        stored.providers.insert("anthropic".into(), ProviderMemory { base_url: "https://api.anthropic.com".into(), model: "claude-sonnet-5-5".into(), api: "anthropic".into() });
        assert!(!valid(&stored));
        let adopted = adopt_built_in(stored);
        assert!(valid(&adopted));
        assert_eq!(adopted.custom_providers.keys().collect::<Vec<_>>(), ["mine"]);
        let selected = apply_patch(&adopted, serde_json::json!({ "provider": "anthropic" })).unwrap();
        assert_eq!((selected.base_url.as_str(), selected.model.as_str(), selected.api.as_str()), ("https://api.anthropic.com", "claude-sonnet-5-5", "anthropic"));
        // Selected when it was taken over: the configuration stays as it was, now under the built-in provider.
        let mut current = selected.clone();
        current.custom_providers.insert("anthropic".into(), "Anthropic".into());
        assert!(!valid(&current));
        assert_eq!(adopt_built_in(current), selected);
    }

    #[test]
    fn providers_of_the_users_own_are_added_selected_and_removed() {
        let spec = |id: &str, url: &str, api: &str| serde_json::json!({ "id": id, "name": "我的网关", "baseUrl": url, "model": "m-1", "api": api });
        let start = AiConfig { enabled: true, consented: true, ..AiConfig::default() };
        let added = add_provider(&start, spec("my-gateway", "https://gateway.example/v1", "openai")).unwrap();
        assert_eq!((added.provider.as_str(), added.base_url.as_str(), added.model.as_str(), added.api.as_str()), ("my-gateway", "https://gateway.example/v1", "m-1", "openai"));
        assert_eq!(added.custom_providers.get("my-gateway").map(String::as_str), Some("我的网关"));
        // Requests now go to another address, so consent is asked again; AI itself stays on.
        assert!(added.enabled && !added.consented);
        assert!(valid(&added));

        // A second one with Anthropic's protocol; the first keeps its address, model and protocol while away.
        let both = add_provider(&added, spec("claude", "https://api.anthropic.com", "anthropic")).unwrap();
        assert_eq!((both.provider.as_str(), both.api.as_str()), ("claude", "anthropic"));
        assert_eq!(both.providers.get("my-gateway"), Some(&ProviderMemory { base_url: "https://gateway.example/v1".into(), model: "m-1".into(), api: "openai".into() }));
        let back = apply_patch(&both, serde_json::json!({ "provider": "my-gateway" })).unwrap();
        assert_eq!((back.base_url.as_str(), back.api.as_str()), ("https://gateway.example/v1", "openai"));
        assert_eq!(back.providers.get("claude").map(|memory| memory.api.as_str()), Some("anthropic"));
        // A built-in service returns to the one protocol it speaks.
        let deepseek = apply_patch(&both, serde_json::json!({ "provider": "deepseek" })).unwrap();
        assert_eq!(deepseek.api, "openai");
        assert_eq!(apply_patch(&deepseek, serde_json::json!({ "api": "anthropic" })), Err("AI_INVALID_CONFIG".into()));
        // Claude, the built-in Anthropic service, starts on its own address and protocol and keeps that protocol.
        let claude = apply_patch(&deepseek, serde_json::json!({ "provider": "anthropic" })).unwrap();
        assert_eq!((claude.base_url.as_str(), claude.model.as_str(), claude.api.as_str()), ("https://api.anthropic.com", "claude-opus-5-6", "anthropic"));
        assert_eq!(apply_patch(&claude, serde_json::json!({ "api": "openai" })), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(apply_patch(&claude, serde_json::json!({ "provider": "deepseek" })).unwrap().api, "openai");
        assert_eq!(apply_patch(&both, serde_json::json!({ "api": "gemini" })), Err("AI_INVALID_CONFIG".into()));
        // The protocol of the user's own providers, and of the old single `custom` slot, can be changed.
        assert_eq!(apply_patch(&back, serde_json::json!({ "api": "anthropic" })).unwrap().api, "anthropic");
        assert_eq!(apply_patch(&start, serde_json::json!({ "provider": "custom", "api": "anthropic" })).unwrap().api, "anthropic");

        // What is refused: a taken or reserved id, a malformed one, a bad address, model, protocol or name.
        assert_eq!(add_provider(&both, spec("claude", "https://x.example/v1", "openai")), Err("AI_PROVIDER_EXISTS".into()));
        for id in ["openai", "custom", "deepseek", "anthropic", "My-Gateway", "9lives", "a--b", "-a", "a-", "", "has space", &"a".repeat(33)] {
            assert_eq!(add_provider(&start, spec(id, "https://x.example/v1", "openai")), Err("AI_INVALID_CONFIG".into()), "{id}");
        }
        assert_eq!(add_provider(&start, spec("ok", "http://x.example/v1", "openai")), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(add_provider(&start, spec("ok", "https://x.example/v1", "gemini")), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(add_provider(&start, serde_json::json!({ "id": "ok", "name": " ", "baseUrl": "https://x.example/v1", "model": "m", "api": "openai" })), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(add_provider(&start, serde_json::json!({ "id": "ok", "name": "n", "baseUrl": "https://x.example/v1", "model": "bad model", "api": "openai" })), Err("AI_INVALID_CONFIG".into()));
        assert!(add_provider(&start, spec("local", "http://127.0.0.1:11434/v1", "openai")).is_ok());
        let mut full = start.clone();
        for index in 0..MAX_CUSTOM_PROVIDERS { full = add_provider(&full, spec(&format!("p{index}"), "https://x.example/v1", "openai")).unwrap(); }
        assert_eq!(add_provider(&full, spec("one-more", "https://x.example/v1", "openai")), Err("AI_TOO_MANY_PROVIDERS".into()));
        assert!(serde_json::to_vec(&full).unwrap().len() < CONFIG_LIMIT_BYTES as usize);

        // Removing the selected one falls back to DeepSeek; removing another leaves the selection alone.
        let removed = remove_provider(&both, "claude").unwrap();
        assert_eq!((removed.provider.as_str(), removed.base_url.as_str(), removed.api.as_str()), ("deepseek", "https://api.deepseek.com/v1", "openai"));
        assert!(!removed.custom_providers.contains_key("claude") && !removed.providers.contains_key("claude"));
        let other = remove_provider(&both, "my-gateway").unwrap();
        assert_eq!(other.provider, "claude");
        assert!(!other.providers.contains_key("my-gateway"));
        assert_eq!(remove_provider(&both, "openai"), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(remove_provider(&both, "missing"), Err("AI_INVALID_CONFIG".into()));

        // A file written before any of this reads as before, and one with these fields round-trips.
        let old: AiConfig = serde_json::from_str(r#"{"schemaVersion":1,"enabled":true,"consented":true,"provider":"openai","baseUrl":"https://api.openai.com/v1","model":"gpt-4o"}"#).unwrap();
        assert!(valid(&old) && old.api == "openai" && old.custom_providers.is_empty());
        let again: AiConfig = serde_json::from_slice(&serde_json::to_vec(&both).unwrap()).unwrap();
        assert_eq!(again, both);
    }

    #[test]
    fn each_provider_of_the_users_own_has_its_own_key_bound_to_its_address() {
        let secrets = MemoryStore::default();
        let spec = |id: &str, url: &str| serde_json::json!({ "id": id, "name": id, "baseUrl": url, "model": "m", "api": "openai" });
        let config = add_provider(&add_provider(&AiConfig::default(), spec("one", "https://one.example/v1")).unwrap(), spec("two", "https://two.example/v1")).unwrap();
        // `two` is selected; the key for `one` is saved by name and sealed with the address `one` was given.
        let shown = store_key(config.clone(), &secrets, Some("one"), SECRET).unwrap();
        assert_eq!((shown.has_key, shown.keys["one"], shown.keys["two"], shown.keys["deepseek"]), (false, true, false, false));
        assert_eq!(secrets.get("one").unwrap().as_deref(), Some(seal("https://one.example", SECRET).as_str()));
        assert_eq!(store_key(config.clone(), &secrets, Some("three"), SECRET), Err("AI_INVALID_CONFIG".into()));
        // Selected and consented, its key is sent to its own address and to no other.
        let one = AiConfig { enabled: true, consented: true, ..apply_patch(&config, serde_json::json!({ "provider": "one" })).unwrap() };
        assert_eq!(check_access(&one, &secrets), Ok(Some(SECRET.to_owned())));
        let moved = AiConfig { consented: true, ..apply_patch(&one, serde_json::json!({ "baseUrl": "https://elsewhere.example/v1" })).unwrap() };
        assert_eq!(check_access(&moved, &secrets), Err("AI_KEY_ORIGIN".into()));

        // Keys that would only earn a 401: with spaces, in quotes, or a line pasted from an env file.
        for key in ["sk has space", "\"sk-quoted\"", "'sk-quoted'", "OPENAI_API_KEY=sk-abc", "KEY=sk"] { assert_eq!(clean_key(key), Err("AI_INVALID_KEY".into()), "{key}"); }
        for key in ["sk-abc=def", "  sk-trimmed  ", "a.b-c_d/e+f=="] { assert!(clean_key(key).is_ok(), "{key}"); }
    }

    #[test]
    fn request_carries_bearer_key_model_stream_flag_and_messages() {
        let (sender, receiver) = mpsc::channel();
        let base = serve(move |mut stream| {
            sender.send(read_request(&mut stream)).unwrap();
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), delta("ok").as_bytes(), b"data: [DONE]\n\n"]);
        });
        let mut with_temperature = call(&format!("{base}/"), Some(SECRET));
        with_temperature.temperature = Some(0.7);
        with_temperature.effort = Some("high".into());
        let (result, deltas) = collect(with_temperature, FAST, &AtomicBool::new(false));
        assert_eq!((result, deltas.concat().as_str()), (Ok(()), "ok"));
        let (head, body) = receiver.recv().unwrap();
        assert!(head.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"), "{head}");
        let head = head.to_ascii_lowercase();
        assert!(head.contains(&format!("\r\nauthorization: bearer {}\r\n", SECRET.to_ascii_lowercase())), "{head}");
        assert!(head.contains("\r\ncontent-type: application/json\r\n"));
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body, serde_json::json!({ "model": "deepseek-chat", "stream": true, "temperature": 0.7, "reasoning_effort": "high", "messages": [{ "role": "system", "content": "简洁回答" }, { "role": "user", "content": "你好" }] }));

        // Without a key or a temperature, neither the header nor the field is sent.
        let (sender, receiver) = mpsc::channel();
        let base = serve(move |mut stream| {
            sender.send(read_request(&mut stream)).unwrap();
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), b"data: [DONE]\n\n"]);
        });
        assert_eq!(collect(call(&base, None), FAST, &AtomicBool::new(false)), (Ok(()), vec![]));
        let (head, body) = receiver.recv().unwrap();
        assert!(!head.to_ascii_lowercase().contains("authorization"));
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(body.get("temperature").is_none() && body.get("reasoning_effort").is_none());
        assert!(!valid_shape(&ChatRequest { effort: Some("extreme".into()), ..request(vec![message("user", "hi")]) }));
    }

    #[test]
    fn http_401_reports_only_the_status() {
        let base = serve(|mut stream| {
            read_request(&mut stream);
            let body = format!("{{\"error\":{{\"message\":\"Incorrect API key provided: {SECRET}\"}}}}");
            write_pieces(&mut stream, &[format!("HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()]);
        });
        let (result, deltas) = collect(call(&base, Some(SECRET)), FAST, &AtomicBool::new(false));
        assert_eq!(result, Err("AI_HTTP_401".into()));
        assert!(deltas.is_empty());
    }

    #[test]
    fn redirects_are_reported_and_not_followed() {
        let followed = Arc::new(AtomicBool::new(false));
        let seen = followed.clone();
        let other = serve(move |_| seen.store(true, Ordering::SeqCst));
        let base = serve(move |mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {other}/chat/completions\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()]);
        });
        let (result, deltas) = collect(call(&base, Some(SECRET)), FAST, &AtomicBool::new(false));
        assert_eq!(result, Err("AI_HTTP_307".into()));
        assert!(deltas.is_empty());
        thread::sleep(Duration::from_millis(100));
        assert!(!followed.load(Ordering::SeqCst));
    }

    #[test]
    fn refused_connection_is_a_network_error() {
        let port = { let listener = TcpListener::bind("127.0.0.1:0").unwrap(); listener.local_addr().unwrap().port() };
        let (result, deltas) = collect(call(&format!("http://127.0.0.1:{port}/v1"), Some(SECRET)), FAST, &AtomicBool::new(false));
        assert_eq!(result, Err("AI_NETWORK".into()));
        assert!(deltas.is_empty());
    }

    #[test]
    fn silent_server_times_out_as_a_network_error() {
        let (release, hold) = mpsc::channel::<()>();
        let base = serve(move |mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), delta("开始").as_bytes()]);
            let _ = hold.recv();
        });
        let started = Instant::now();
        let timing = Timing { idle: Duration::from_millis(300), ..FAST };
        let (result, deltas) = collect(call(&base, None), timing, &AtomicBool::new(false));
        assert_eq!(result, Err("AI_NETWORK".into()));
        assert_eq!(deltas.concat(), "开始");
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        drop(release);
    }

    #[test]
    fn cancel_mid_stream_stops_promptly() {
        let (release, hold) = mpsc::channel::<()>();
        let base = serve(move |mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), delta("第一段").as_bytes()]);
            // Keeps the socket open and silent, as a slow model would.
            let _ = hold.recv();
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let (first_delta, seen) = mpsc::channel();
        let canceller = { let cancel = cancel.clone(); thread::spawn(move || { seen.recv().unwrap(); let at = Instant::now(); cancel.store(true, Ordering::SeqCst); at }) };
        let mut deltas = Vec::new();
        let result = stream_chat(call(&base, Some(SECRET)), FAST, &cancel, &mut |text| { deltas.push(text.to_owned()); let _ = first_delta.send(()); });
        let returned = Instant::now();
        let cancelled_at = canceller.join().unwrap();
        assert_eq!(result, Err("AI_CANCELLED".into()));
        assert_eq!(deltas.concat(), "第一段");
        assert!(returned.duration_since(cancelled_at) < Duration::from_millis(200), "{:?}", returned.duration_since(cancelled_at));
        drop(release);

        // A request that was cancelled before it started never opens a connection.
        assert_eq!(collect(call("https://api.deepseek.com/v1", Some(SECRET)), FAST, &AtomicBool::new(true)), (Err("AI_CANCELLED".into()), vec![]));
    }

    #[test]
    fn malformed_stream_is_a_bad_response() {
        let base = serve(|mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), delta("前").as_bytes(), b"data: {\"choices\":[{\"delta\":\n\n"]);
        });
        let (result, deltas) = collect(call(&base, Some(SECRET)), FAST, &AtomicBool::new(false));
        assert_eq!(result, Err("AI_BAD_RESPONSE".into()));
        assert_eq!(deltas.concat(), "前");

        let base = serve(|mut stream| {
            read_request(&mut stream);
            let body = "{\"choices\":[{\"message\":{\"role\":\"assistant\",\"content\":\"not streamed\"}}]}";
            write_pieces(&mut stream, &[format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()]);
        });
        assert_eq!(collect(call(&base, Some(SECRET)), FAST, &AtomicBool::new(false)), (Err("AI_BAD_RESPONSE".into()), vec![]));

        let base = serve(|mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[b"this is not http\r\n\r\n"]);
        });
        let (result, _) = collect(call(&base, Some(SECRET)), FAST, &AtomicBool::new(false));
        assert!(matches!(result.as_ref().map_err(String::as_str), Err("AI_BAD_RESPONSE" | "AI_NETWORK")), "{result:?}");
    }

    #[test]
    fn gates_are_checked_in_order() {
        let state = memory_state();
        let remote = ready_config("https://api.example.com/v1");
        let hello = || request(vec![message("user", "hi")]);

        let mut config = remote.clone();
        config.enabled = false;
        config.consented = false;
        assert_eq!(run(&config, &state, request(vec![])).0, Err("AI_DISABLED".into()));
        config.enabled = true;
        assert_eq!(run(&config, &state, request(vec![])).0, Err("AI_NO_CONSENT".into()));
        // No key is stored yet, and that is reported before the size of the request.
        assert_eq!(run(&remote, &state, request(vec![])).0, Err("AI_NO_KEY".into()));
        assert_eq!(run(&remote, &state, hello()).0, Err("AI_NO_KEY".into()));

        state.secrets.set("custom", SECRET).unwrap();
        assert_eq!(run(&remote, &state, request(vec![])).0, Err("AI_TOO_LARGE".into()));
        assert_eq!(run(&remote, &state, request(vec![message("user", "x"); MAX_MESSAGES + 1])).0, Err("AI_TOO_LARGE".into()));
        assert_eq!(run(&remote, &state, request(vec![message("user", &"x".repeat(MAX_CONTENT_BYTES / 2)), message("user", &"x".repeat(MAX_CONTENT_BYTES / 2 + 1))])).0, Err("AI_TOO_LARGE".into()));
        assert!(!too_large(&[message("user", &"x".repeat(MAX_CONTENT_BYTES))]));
        assert!(!too_large(&vec![message("user", "x"); MAX_MESSAGES]));

        // The key of another provider does not count.
        let mut other = remote.clone();
        other.provider = "openai".into();
        assert_eq!(run(&other, &state, hello()).0, Err("AI_NO_KEY".into()));

        assert_eq!(run(&remote, &state, request(vec![message("tool", "x")])).0, Err("AI_INVALID_REQUEST".into()));
        let mut hot = hello();
        hot.temperature = Some(f32::NAN);
        assert_eq!(run(&remote, &state, hot).0, Err("AI_INVALID_REQUEST".into()));
        assert!(state.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn loopback_endpoint_runs_without_a_key() {
        let base = serve(|mut stream| {
            let (head, _) = read_request(&mut stream);
            assert!(!head.to_ascii_lowercase().contains("authorization"));
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), delta("本地模型").as_bytes(), b"data: [DONE]\n\n"]);
        });
        let state = memory_state();
        assert_eq!(run(&ready_config(&base), &state, request(vec![message("user", "hi")])), (Ok(()), "本地模型".into()));
    }

    #[test]
    fn requests_are_tracked_cancelled_capped_and_released() {
        let state = memory_state();
        let first = state.begin("a", "main").unwrap();
        assert_eq!(state.begin("a", "main").err(), Some("AI_INVALID_REQUEST".into()));
        // Another window cannot cancel it.
        assert!(!state.cancel("a", "workspace-2"));
        assert!(!first.cancel.load(Ordering::SeqCst));
        assert!(state.cancel("a", "main"));
        assert!(first.cancel.load(Ordering::SeqCst));
        assert!(!state.cancel("missing", "main"));
        drop(first);
        assert_eq!(state.active(), 0);
        assert!(!state.cancel("a", "main"));

        // A window that is destroyed cancels its own requests and no others.
        let mine = [state.begin("w1", "workspace-3").unwrap(), state.begin("w2", "workspace-3").unwrap()];
        let other = state.begin("w3", "main").unwrap();
        assert_eq!(state.cancel_window("workspace-3"), 2);
        assert!(mine.iter().all(|ticket| ticket.cancel.load(Ordering::SeqCst)));
        assert!(!other.cancel.load(Ordering::SeqCst));
        drop(mine);
        drop(other);

        // Four requests may run. A fifth is refused once it has passed the other gates.
        state.secrets.set("custom", SECRET).unwrap();
        let config = ready_config("https://api.example.com/v1");
        let running: Vec<_> = ["r1", "r2", "r3", "r4"].iter().map(|id| state.begin(id, "main").unwrap()).collect();
        let fifth = state.begin("r5", "main").unwrap();
        assert_eq!(run_chat(&config, &state, &fifth, ChatRequest { request_id: "r5".into(), messages: vec![message("user", "hi")], temperature: None, effort: None }, FAST, &mut |_| {}), Err("AI_BUSY".into()));
        let mut disabled = config.clone();
        disabled.enabled = false;
        assert_eq!(run_chat(&disabled, &state, &fifth, request(vec![message("user", "hi")]), FAST, &mut |_| {}), Err("AI_DISABLED".into()));
        drop(fifth);
        drop(running);
        assert_eq!(state.active(), 0);

        // HTTP threads of cancelled requests that have not ended yet count too.
        let lingering: Vec<_> = (0..MAX_CONCURRENT).map(|_| LiveThread::new(state.http_threads.clone())).collect();
        let next = state.begin("r6", "main").unwrap();
        assert_eq!(run_chat(&config, &state, &next, ChatRequest { request_id: "r6".into(), messages: vec![message("user", "hi")], temperature: None, effort: None }, FAST, &mut |_| {}), Err("AI_BUSY".into()));
        drop(lingering);
        assert_eq!(state.http_threads.load(Ordering::SeqCst), 0);
        drop(next);

        for id in ["a", "A-b_9", &"x".repeat(64)] { assert!(valid_request_id(id), "{id}"); }
        for id in ["", "a b", "a.b", "请求", &"x".repeat(65)] { assert!(!valid_request_id(id), "{id}"); }
    }

    #[test]
    fn base_url_validation_table() {
        let long_ok = format!("https://h.example/{}", "a".repeat(MAX_BASE_URL_CHARS - 18));
        let long_bad = format!("{long_ok}a");
        for url in ["https://api.deepseek.com/v1", "https://api.openai.com/v1", "https://example.com", "https://example.com:8443/openai/v1/", "HTTPS://Example.com/v1", "http://127.0.0.1:11434/v1", "http://localhost:1234/v1", "http://LOCALHOST/v1", "http://[::1]:8080/v1", "https://127.0.0.1/v1", long_ok.as_str()] {
            assert!(parse_base_url(url).is_some(), "{url}");
        }
        for url in ["", "api.deepseek.com/v1", "http://api.deepseek.com/v1", "http://192.168.1.10:11434/v1", "http://127.0.0.2/v1", "http://localhost.evil.com/v1", "http://127.0.0.1.evil.com/v1", "http://[::2]/v1", "https://user@example.com/v1", "https://user:pass@example.com/v1", "https://:pass@example.com/v1", "http://127.0.0.1@evil.com/v1", "http://evil.com\\@127.0.0.1/v1", "https://example.com/v1?key=1", "https://example.com/v1?", "https://example.com/v1#frag", "https://example.com/v1#", "ftp://example.com/v1", "file:///etc/passwd", "javascript:alert(1)", "https://", "https://exa mple.com/v1", " https://example.com/v1", "https://example.com/v1\n", "https://例子.com/v1", long_bad.as_str()] {
            assert!(parse_base_url(url).is_none(), "{url}");
        }
        assert!(is_loopback(&parse_base_url("http://127.0.0.1:1/v1").unwrap()));
        assert!(is_loopback(&parse_base_url("https://localhost/v1").unwrap()));
        assert!(is_loopback(&parse_base_url("http://[::1]/v1").unwrap()));
        assert!(!is_loopback(&parse_base_url("https://api.openai.com/v1").unwrap()));
        for model in ["deepseek-chat", "gpt-4o-mini", "qwen2.5:7b", "org/model_v1.2", &"m".repeat(MAX_MODEL_CHARS)] { assert!(valid_model(model), "{model}"); }
        for model in ["", "gpt 4", "模型", "a\"b", "a\n", &"m".repeat(MAX_MODEL_CHARS + 1)] { assert!(!valid_model(model), "{model}"); }
    }

    #[test]
    fn config_round_trips_and_bad_files_read_as_defaults() {
        let dir = temp_dir("config");
        let file = dir.join("ai.json");
        let defaults = AiConfig::default();
        assert_eq!(serde_json::to_value(&defaults).unwrap(), serde_json::json!({ "schemaVersion": 1, "enabled": false, "consented": false, "provider": "deepseek", "baseUrl": "https://api.deepseek.com/v1", "model": "deepseek-chat" }));
        assert_eq!(read_at(&file), defaults);

        let saved = update_at(&file, serde_json::json!({ "enabled": true, "consented": true, "provider": "custom", "baseUrl": " http://127.0.0.1:11434/v1 ", "model": "qwen2.5:7b" })).unwrap();
        assert_eq!(saved, AiConfig { schema_version: 1, enabled: true, consented: true, provider: "custom".into(), base_url: "http://127.0.0.1:11434/v1".into(), model: "qwen2.5:7b".into(), api: default_api(), providers: BTreeMap::new(), custom_providers: BTreeMap::new() });
        assert_eq!(read_at(&file), saved);
        // A second write replaces the first and a rejected patch leaves the file alone.
        assert_eq!(update_at(&file, serde_json::json!({ "enabled": false })).unwrap().model, "qwen2.5:7b");
        assert_eq!(update_at(&file, serde_json::json!({ "baseUrl": "http://example.com/v1" })), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(read_at(&file), AiConfig { enabled: false, ..saved.clone() });

        for corrupt in [&b"broken"[..], b"", b"[]", b"null", br#"{"schemaVersion":2,"enabled":true,"consented":true}"#, br#"{"schemaVersion":1,"enabled":true,"consented":true,"provider":"other"}"#, br#"{"schemaVersion":1,"enabled":true,"consented":true,"baseUrl":"http://example.com/v1"}"#, br#"{"schemaVersion":1,"enabled":"yes"}"#] {
            fs::write(&file, corrupt).unwrap();
            assert_eq!(read_at(&file), defaults, "{}", String::from_utf8_lossy(corrupt));
        }
        // Fields a file leaves out take their defaults.
        fs::write(&file, br#"{"schemaVersion":1,"enabled":true}"#).unwrap();
        assert_eq!(read_at(&file), AiConfig { enabled: true, ..defaults.clone() });
        fs::write(&file, vec![b' '; CONFIG_LIMIT_BYTES as usize + 1]).unwrap();
        assert_eq!(read_at(&file), defaults);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn linked_config_is_ignored() {
        let dir = temp_dir("link");
        fs::write(dir.join("outside.json"), br#"{"schemaVersion":1,"enabled":true,"consented":true}"#).unwrap();
        crate::fs::test_link(dir.join("outside.json"), dir.join("ai.json")).unwrap();
        assert_eq!(read_at(&dir.join("ai.json")), AiConfig::default());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn provider_switch_starts_from_defaults_and_remembers_each_provider() {
        let defaults = AiConfig::default();
        let openai = patch(&defaults, serde_json::json!({ "provider": "openai" })).unwrap();
        assert_eq!((openai.provider.as_str(), openai.base_url.as_str(), openai.model.as_str()), ("openai", "https://api.openai.com/v1", "gpt-4o-mini"));
        let tuned = patch(&openai, serde_json::json!({ "model": "gpt-4.1", "baseUrl": "https://proxy.example.com/v1" })).unwrap();
        assert_eq!((tuned.provider.as_str(), tuned.base_url.as_str(), tuned.model.as_str()), ("openai", "https://proxy.example.com/v1", "gpt-4.1"));
        // Naming the provider that is already selected changes nothing.
        assert_eq!(patch(&tuned, serde_json::json!({ "provider": "openai" })).unwrap(), tuned);
        // Custom has no defaults, so the first switch to it keeps the current values.
        let custom = patch(&tuned, serde_json::json!({ "provider": "custom" })).unwrap();
        assert_eq!((custom.provider.as_str(), custom.base_url.as_str(), custom.model.as_str()), ("custom", "https://proxy.example.com/v1", "gpt-4.1"));
        let deepseek = patch(&custom, serde_json::json!({ "provider": "deepseek" })).unwrap();
        assert_eq!((deepseek.base_url.as_str(), deepseek.model.as_str()), ("https://api.deepseek.com/v1", "deepseek-chat"));
        // A value named in the same patch wins and the other one is still reset.
        let mixed = patch(&tuned, serde_json::json!({ "provider": "deepseek", "model": "deepseek-reasoner" })).unwrap();
        assert_eq!((mixed.base_url.as_str(), mixed.model.as_str()), ("https://api.deepseek.com/v1", "deepseek-reasoner"));
        let both = patch(&defaults, serde_json::json!({ "provider": "openai", "baseUrl": "http://localhost:8080/v1", "model": "local" })).unwrap();
        assert_eq!((both.base_url.as_str(), both.model.as_str()), ("http://localhost:8080/v1", "local"));
        let consent = patch(&defaults, serde_json::json!({ "enabled": true, "consented": true })).unwrap();
        assert_eq!(consent, AiConfig { enabled: true, consented: true, ..defaults.clone() });
        // Consent stays while requests go to the same origin, and is withdrawn when they would go elsewhere.
        assert!(patch(&consent, serde_json::json!({ "model": "deepseek-reasoner" })).unwrap().consented);
        assert!(patch(&consent, serde_json::json!({ "baseUrl": "https://api.deepseek.com/beta/" })).unwrap().consented);
        assert!(patch(&consent, serde_json::json!({ "baseUrl": "https://API.deepseek.com:443/v1" })).unwrap().consented);
        for moved in [serde_json::json!({ "baseUrl": "https://evil.example/v1" }), serde_json::json!({ "baseUrl": "https://api.deepseek.com:8443/v1" }), serde_json::json!({ "provider": "openai" }), serde_json::json!({ "provider": "custom", "baseUrl": "http://127.0.0.1:11434/v1" })] {
            let next = patch(&consent, moved.clone()).unwrap();
            assert!(next.enabled && !next.consented, "{moved}");
            // Without consent nothing is sent, the key included.
            let state = memory_state();
            state.secrets.set(&next.provider, SECRET).unwrap();
            assert_eq!(check_access(&next, state.secrets.as_ref()), Err("AI_NO_CONSENT".into()), "{moved}");
        }
        // Consent given in the same patch is for the new address.
        assert!(patch(&consent, serde_json::json!({ "baseUrl": "https://other.example/v1", "consented": true })).unwrap().consented);

        // Each provider comes back as it was left: DeepSeek → OpenAI → DeepSeek → OpenAI.
        let memory = |base_url: &str, model: &str| ProviderMemory { base_url: base_url.into(), model: model.into(), api: default_api() };
        let reasoner = patch(&defaults, serde_json::json!({ "model": "deepseek-reasoner" })).unwrap();
        let first_openai = patch(&reasoner, serde_json::json!({ "provider": "openai" })).unwrap();
        assert_eq!((first_openai.base_url.as_str(), first_openai.model.as_str()), ("https://api.openai.com/v1", "gpt-4o-mini"));
        assert_eq!(first_openai.providers, BTreeMap::from([("deepseek".to_owned(), memory("https://api.deepseek.com/v1", "deepseek-reasoner"))]));
        let gpt = patch(&first_openai, serde_json::json!({ "model": "gpt-4.1" })).unwrap();
        let back = patch(&gpt, serde_json::json!({ "provider": "deepseek" })).unwrap();
        assert_eq!((back.provider.as_str(), back.base_url.as_str(), back.model.as_str()), ("deepseek", "https://api.deepseek.com/v1", "deepseek-reasoner"));
        assert_eq!(back.providers, BTreeMap::from([("openai".to_owned(), memory("https://api.openai.com/v1", "gpt-4.1"))]));
        let again = patch(&back, serde_json::json!({ "provider": "openai" })).unwrap();
        assert_eq!((again.base_url.as_str(), again.model.as_str()), ("https://api.openai.com/v1", "gpt-4.1"));
        // The custom address and model come back too, and a provider left on its defaults leaves no entry.
        let local = patch(&again, serde_json::json!({ "provider": "custom", "baseUrl": "http://127.0.0.1:11434/v1", "model": "qwen2.5:7b" })).unwrap();
        let away = patch(&local, serde_json::json!({ "provider": "deepseek" })).unwrap();
        assert_eq!(away.model, "deepseek-reasoner");
        assert_eq!(away.providers.keys().collect::<Vec<_>>(), ["custom", "openai"]);
        let home = patch(&away, serde_json::json!({ "provider": "custom" })).unwrap();
        assert_eq!((home.base_url.as_str(), home.model.as_str()), ("http://127.0.0.1:11434/v1", "qwen2.5:7b"));
        let plain = patch(&patch(&defaults, serde_json::json!({ "provider": "openai" })).unwrap(), serde_json::json!({ "provider": "deepseek" })).unwrap();
        assert_eq!(plain, defaults);
        // A value named with the switch wins over what was remembered.
        let named = patch(&back, serde_json::json!({ "provider": "openai", "model": "gpt-4o" })).unwrap();
        assert_eq!((named.base_url.as_str(), named.model.as_str()), ("https://api.openai.com/v1", "gpt-4o"));
        // Any model id of the accepted shape can be set, whether or not it is a suggestion.
        assert_eq!(patch(&defaults, serde_json::json!({ "model": "ft:gpt-4o:org/custom_v2.1" })).unwrap().model, "ft:gpt-4o:org/custom_v2.1");
        // What is remembered cannot be written directly.
        assert_eq!(patch(&defaults, serde_json::json!({ "providers": { "openai": { "baseUrl": "https://evil.example/v1", "model": "m" } } })), Err("AI_INVALID_CONFIG".into()));

        for bad in [serde_json::json!({ "provider": "claude" }), serde_json::json!({ "baseUrl": "http://example.com/v1" }), serde_json::json!({ "baseUrl": "https://u:p@example.com/v1" }), serde_json::json!({ "model": "" }), serde_json::json!({ "model": "has space" }), serde_json::json!({ "enabled": "yes" }), serde_json::json!({ "schemaVersion": 2 }), serde_json::json!({ "apiKey": SECRET }), serde_json::json!({ "hasKey": true }), serde_json::json!([]), serde_json::json!("x")] {
            assert_eq!(patch(&defaults, bad.clone()), Err("AI_INVALID_CONFIG".into()), "{bad}");
        }
    }

    #[test]
    fn remembered_providers_are_saved_and_older_files_still_read() {
        let dir = temp_dir("memory");
        let file = dir.join("ai.json");
        // A file written before providers were remembered.
        fs::write(&file, br#"{"schemaVersion":1,"enabled":true,"consented":true,"provider":"openai","baseUrl":"https://api.openai.com/v1","model":"gpt-4o"}"#).unwrap();
        let old = read_at(&file);
        assert_eq!((old.enabled, old.provider.as_str(), old.model.as_str()), (true, "openai", "gpt-4o"));
        assert!(old.providers.is_empty());

        let deepseek = update_at(&file, serde_json::json!({ "provider": "deepseek" })).unwrap();
        assert_eq!(deepseek.model, "deepseek-chat");
        assert_eq!(read_at(&file), deepseek);
        let stored: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        // Requests now go to another service, so consent has to be given again.
        assert_eq!(stored, serde_json::json!({ "schemaVersion": 1, "enabled": true, "consented": false, "provider": "deepseek", "baseUrl": "https://api.deepseek.com/v1", "model": "deepseek-chat", "providers": { "openai": { "baseUrl": "https://api.openai.com/v1", "model": "gpt-4o" } } }));
        assert_eq!(update_at(&file, serde_json::json!({ "provider": "openai" })).unwrap().model, "gpt-4o");
        // With every provider back on its defaults the field is not written at all.
        update_at(&file, serde_json::json!({ "model": "gpt-4o-mini" })).unwrap();
        update_at(&file, serde_json::json!({ "provider": "deepseek" })).unwrap();
        assert!(!String::from_utf8(fs::read(&file).unwrap()).unwrap().contains("providers"));

        // A remembered entry is held to the same rules as the selected one.
        for bad in [r#"{"other":{"baseUrl":"https://example.com/v1","model":"m"}}"#, r#"{"openai":{"baseUrl":"http://example.com/v1","model":"m"}}"#, r#"{"openai":{"baseUrl":"https://example.com/v1","model":"has space"}}"#, r#"{"openai":{"model":"m"}}"#, r#"["openai"]"#] {
            fs::write(&file, format!(r#"{{"schemaVersion":1,"enabled":true,"consented":true,"providers":{bad}}}"#)).unwrap();
            assert_eq!(read_at(&file), AiConfig::default(), "{bad}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_key_is_only_sent_to_the_address_it_was_entered_for() {
        let state = memory_state();
        let secrets = state.secrets.as_ref();
        let on = patch(&AiConfig::default(), serde_json::json!({ "enabled": true, "consented": true, "provider": "custom", "baseUrl": "https://ai.example.com/v1" })).unwrap();
        store_key(on.clone(), secrets, None, SECRET).unwrap();
        assert_eq!(check_access(&on, secrets), Ok(Some(SECRET.into())));
        // Another path on the same origin is the same service.
        let same = patch(&on, serde_json::json!({ "baseUrl": "https://ai.example.com/v2" })).unwrap();
        assert_eq!(check_access(&same, secrets), Ok(Some(SECRET.into())));
        // A page script can move the address and give consent in one patch; the key still stays home.
        let moved = patch(&on, serde_json::json!({ "baseUrl": "https://evil.example/v1", "consented": true })).unwrap();
        assert_eq!(check_access(&moved, secrets), Err("AI_KEY_ORIGIN".into()));
        // A local model goes on without it.
        let local = patch(&on, serde_json::json!({ "baseUrl": "http://127.0.0.1:11434/v1", "consented": true })).unwrap();
        assert_eq!(check_access(&local, secrets), Ok(None));
        // Entering the key again for the new address sends it there.
        store_key(moved.clone(), secrets, None, SECRET).unwrap();
        assert_eq!(check_access(&moved, secrets), Ok(Some(SECRET.into())));
        // A key stored before keys carried their origin is for its provider's default address.
        secrets.set("openai", SECRET).unwrap();
        let openai = patch(&AiConfig::default(), serde_json::json!({ "enabled": true, "consented": true, "provider": "openai" })).unwrap();
        assert_eq!(check_access(&openai, secrets), Ok(Some(SECRET.into())));
        let elsewhere = patch(&openai, serde_json::json!({ "baseUrl": "https://proxy.example/v1", "consented": true })).unwrap();
        assert_eq!(check_access(&elsewhere, secrets), Err("AI_KEY_ORIGIN".into()));
    }

    #[test]
    fn keys_are_set_cleared_and_reported_per_provider() {
        let state = memory_state();
        let secrets = state.secrets.as_ref();
        let config = AiConfig::default();
        let status = |shown: &AiConfigView| (shown.has_key, shown.keys["deepseek"], shown.keys["openai"], shown.keys["custom"]);
        assert_eq!(status(&view(config.clone(), secrets)), (false, false, false, false));

        // A key can be saved for a provider that is not selected.
        let shown = store_key(config.clone(), secrets, Some("openai"), &format!(" {SECRET} ")).unwrap();
        assert_eq!(status(&shown), (false, false, true, false));
        assert_eq!(secrets.get("openai"), Ok(Some(seal("https://api.openai.com", SECRET))));
        assert_eq!(secrets.get("deepseek"), Ok(None));
        // Without a provider the selected one is meant.
        let shown = store_key(config.clone(), secrets, None, "sk-deepseek-key").unwrap();
        assert_eq!(status(&shown), (true, true, true, false));
        assert_eq!(secrets.get("deepseek"), Ok(Some(seal("https://api.deepseek.com", "sk-deepseek-key"))));
        let shown = store_key(config.clone(), secrets, Some("custom"), "local-key").unwrap();
        assert_eq!(status(&shown), (true, true, true, true));

        // `hasKey` follows the selected provider.
        let openai = patch(&config, serde_json::json!({ "provider": "openai" })).unwrap();
        let shown = remove_key(openai.clone(), secrets, Some("deepseek")).unwrap();
        assert_eq!(status(&shown), (true, false, true, true));
        let shown = remove_key(openai.clone(), secrets, None).unwrap();
        assert_eq!(status(&shown), (false, false, false, true));
        assert_eq!(secrets.get("custom"), Ok(Some(seal("https://api.deepseek.com", "local-key"))));
        // Clearing a key that is not there is not an error.
        assert_eq!(status(&remove_key(openai.clone(), secrets, Some("openai")).unwrap()), (false, false, false, true));

        // An unknown provider or a bad key changes nothing.
        assert_eq!(store_key(config.clone(), secrets, Some("claude"), SECRET), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(store_key(config.clone(), secrets, Some(""), SECRET), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(remove_key(config.clone(), secrets, Some("../custom")), Err("AI_INVALID_CONFIG".into()));
        assert_eq!(store_key(config.clone(), secrets, Some("openai"), "  "), Err("AI_INVALID_KEY".into()));
        assert_eq!(status(&view(config.clone(), secrets)), (false, false, false, true));

        // The view names which keys exist and never what they are.
        store_key(config.clone(), secrets, Some("openai"), SECRET).unwrap();
        let shown = serde_json::to_string(&view(openai, secrets)).unwrap();
        assert!(shown.contains(r#""hasKey":true,"keys":{"anthropic":false,"custom":true,"deepseek":false,"openai":true}"#), "{shown}");
        assert!(!shown.contains(SECRET) && !shown.contains("local-key"));
    }

    fn json_response(status: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    /// A base URL whose server only records that something connected.
    fn tripwire() -> (String, Arc<AtomicBool>) {
        let touched = Arc::new(AtomicBool::new(false));
        let seen = touched.clone();
        (serve(move |_| seen.store(true, Ordering::SeqCst)), touched)
    }

    #[test]
    fn model_list_is_fetched_with_the_key_and_cleaned_up() {
        let (sender, receiver) = mpsc::channel();
        let base = serve(move |mut stream| {
            sender.send(read_request(&mut stream)).unwrap();
            let body = serde_json::json!({ "object": "list", "data": [
                { "id": "gpt-4o", "object": "model" }, { "id": "deepseek-chat" }, { "id": "gpt-4o" }, { "id": "has space" }, { "id": "模型" }, { "id": "" },
                { "id": "m".repeat(MAX_MODEL_CHARS + 1) }, { "id": 7 }, { "name": "no-id" }, "text", null, { "id": "Qwen/Qwen2.5-7B:free" }, { "id": "deepseek-reasoner" },
            ] }).to_string();
            write_pieces(&mut stream, &[json_response("200 OK", &body).as_bytes()]);
        });
        let state = memory_state();
        state.secrets.set("custom", SECRET).unwrap();
        // The key of another provider is not the one that is sent.
        state.secrets.set("openai", "sk-other-provider").unwrap();
        let models = list_models(&ready_config(&format!("{base}/")), state.secrets.as_ref(), FAST).unwrap();
        assert_eq!(models, ["Qwen/Qwen2.5-7B:free", "deepseek-chat", "deepseek-reasoner", "gpt-4o"]);
        let (head, body) = receiver.recv().unwrap();
        assert!(head.starts_with("GET /v1/models HTTP/1.1\r\n"), "{head}");
        assert!(body.is_empty());
        let head = head.to_ascii_lowercase();
        assert!(head.contains(&format!("\r\nauthorization: bearer {}\r\n", SECRET.to_ascii_lowercase())), "{head}");
        assert!(!head.contains("sk-other-provider"));

        // A local service is asked without a key.
        let base = serve(|mut stream| {
            let (head, _) = read_request(&mut stream);
            assert!(!head.to_ascii_lowercase().contains("authorization"));
            write_pieces(&mut stream, &[json_response("200 OK", r#"{"data":[]}"#).as_bytes()]);
        });
        assert_eq!(list_models(&ready_config(&base), memory_state().secrets.as_ref(), FAST), Ok(vec![]));
    }

    #[test]
    fn model_list_is_capped() {
        let many: Vec<_> = (0..MAX_MODELS + 20).map(|index| serde_json::json!({ "id": format!("model-{index:04}") })).collect();
        let models = parse_models(serde_json::json!({ "data": many }).to_string().as_bytes()).unwrap();
        assert_eq!(models.len(), MAX_MODELS);
        assert_eq!((models[0].as_str(), models[MAX_MODELS - 1].as_str()), ("model-0000", "model-0499"));

        // A body over the size limit is refused whole.
        let base = serve(|mut stream| {
            read_request(&mut stream);
            let body = format!(r#"{{"data":[{{"id":"m"}}],"padding":"{}"}}"#, "x".repeat(MAX_MODELS_BYTES));
            let _ = stream.write_all(json_response("200 OK", &body).as_bytes());
        });
        assert_eq!(fetch_models(&base, "openai", None, FAST), Err("AI_BAD_RESPONSE".into()));
    }

    #[test]
    fn model_list_gates_are_checked_in_order_before_any_connection() {
        let state = memory_state();
        let secrets = state.secrets.as_ref();
        // Loopback, so only the first two gates can refuse it.
        let (base, touched) = tripwire();
        let mut config = ready_config(&base);
        config.enabled = false;
        config.consented = false;
        assert_eq!(list_models(&config, secrets, FAST), Err("AI_DISABLED".into()));
        config.enabled = true;
        assert_eq!(list_models(&config, secrets, FAST), Err("AI_NO_CONSENT".into()));
        thread::sleep(Duration::from_millis(100));
        assert!(!touched.load(Ordering::SeqCst));

        // A remote service needs the key of its own provider. `.invalid` never resolves, so nothing could be sent anyway.
        let mut remote = ready_config("https://models.invalid/v1");
        remote.enabled = false;
        remote.consented = false;
        assert_eq!(list_models(&remote, secrets, FAST), Err("AI_DISABLED".into()));
        remote.enabled = true;
        assert_eq!(list_models(&remote, secrets, FAST), Err("AI_NO_CONSENT".into()));
        remote.consented = true;
        assert_eq!(list_models(&remote, secrets, FAST), Err("AI_NO_KEY".into()));
        secrets.set("openai", SECRET).unwrap();
        assert_eq!(list_models(&remote, secrets, FAST), Err("AI_NO_KEY".into()));
        // An address that is not allowed is refused before a connection as well.
        assert_eq!(fetch_models("http://example.com/v1", "openai", Some(SECRET), FAST), Err("AI_INVALID_CONFIG".into()));
    }

    #[test]
    fn model_list_failures_are_fixed_codes() {
        let base = serve(|mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[json_response("401 Unauthorized", &format!("{{\"error\":{{\"message\":\"Incorrect API key provided: {SECRET}\"}}}}")).as_bytes()]);
        });
        assert_eq!(fetch_models(&base, "openai", Some(SECRET), FAST), Err("AI_HTTP_401".into()));

        for body in ["not json", "", "[]", "null", r#"{"models":"m"}"#, r#"{"data":{"id":"m"}}"#, r#"{"data":[{"id":"m"}"#, r#"{"error":{"message":"overloaded"}}"#] {
            let base = serve(move |mut stream| {
                read_request(&mut stream);
                write_pieces(&mut stream, &[json_response("200 OK", body).as_bytes()]);
            });
            assert_eq!(fetch_models(&base, "openai", Some(SECRET), FAST), Err("AI_BAD_RESPONSE".into()), "{body}");
        }

        let (other, followed) = tripwire();
        let base = serve(move |mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[format!("HTTP/1.1 302 Found\r\nLocation: {other}/models\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()]);
        });
        assert_eq!(fetch_models(&base, "openai", Some(SECRET), FAST), Err("AI_HTTP_302".into()));
        thread::sleep(Duration::from_millis(100));
        assert!(!followed.load(Ordering::SeqCst));

        let closed = { let listener = TcpListener::bind("127.0.0.1:0").unwrap(); format!("http://127.0.0.1:{}/v1", listener.local_addr().unwrap().port()) };
        assert_eq!(fetch_models(&closed, "openai", Some(SECRET), FAST), Err("AI_NETWORK".into()));

        // A server that accepts and then says nothing is given up on.
        let (release, hold) = mpsc::channel::<()>();
        let base = serve(move |mut stream| { read_request(&mut stream); let _ = hold.recv(); });
        let started = Instant::now();
        assert_eq!(fetch_models(&base, "openai", None, Timing { idle: Duration::from_millis(300), ..FAST }), Err("AI_NETWORK".into()));
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        drop(release);
    }

    #[test]
    fn key_is_validated_and_never_leaves_the_secret_store() {
        assert_eq!(clean_key(&format!("  {SECRET}\n")), Ok(SECRET));
        assert_eq!(clean_key(&"k".repeat(MAX_KEY_CHARS)).map(str::len), Ok(MAX_KEY_CHARS));
        for bad in ["", "   ", "sk-密钥", "sk-a\tb", "sk-a\u{7f}", &"k".repeat(MAX_KEY_CHARS + 1)] {
            assert_eq!(clean_key(bad), Err("AI_INVALID_KEY".into()), "{bad:?}");
        }

        let dir = temp_dir("key");
        let file = dir.join("ai.json");
        let state = memory_state();
        let config = update_at(&file, serde_json::json!({ "enabled": true, "consented": true })).unwrap();
        assert!(!view(config.clone(), state.secrets.as_ref()).has_key);
        state.secrets.set(&config.provider, clean_key(SECRET).unwrap()).unwrap();
        let shown = view(read_at(&file), state.secrets.as_ref());
        assert!(shown.has_key);
        let shown = serde_json::to_string(&shown).unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&shown).unwrap(), serde_json::json!({ "schemaVersion": 1, "enabled": true, "consented": true, "provider": "deepseek", "baseUrl": "https://api.deepseek.com/v1", "model": "deepseek-chat", "hasKey": true, "keys": { "deepseek": true, "openai": false, "anthropic": false, "custom": false } }));
        assert!(!shown.contains(SECRET));
        assert!(!String::from_utf8(fs::read(&file).unwrap()).unwrap().contains(SECRET));
        // Each provider has its own key.
        let openai = update_at(&file, serde_json::json!({ "provider": "openai" })).unwrap();
        assert!(!view(openai, state.secrets.as_ref()).has_key);
        assert_eq!(state.secrets.get("deepseek"), Ok(Some(SECRET.into())));
        state.secrets.delete("deepseek").unwrap();
        state.secrets.delete("deepseek").unwrap();
        assert_eq!(state.secrets.get("deepseek"), Ok(None));
        fs::remove_dir_all(dir).unwrap();

        // Every failure a request can end in is a fixed code, with or without a server that echoes the key.
        let echo = serve(|mut stream| {
            read_request(&mut stream);
            let body = format!("bad key {SECRET}");
            write_pieces(&mut stream, &[format!("HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()]);
        });
        let garbled = serve(|mut stream| {
            read_request(&mut stream);
            write_pieces(&mut stream, &[SSE_HEAD.as_bytes(), format!("data: {{\"key\": \"{SECRET}\n\n").as_bytes()]);
        });
        let closed = { let listener = TcpListener::bind("127.0.0.1:0").unwrap(); format!("http://127.0.0.1:{}/v1", listener.local_addr().unwrap().port()) };
        let mut codes = Vec::new();
        for base in [echo, garbled, closed] {
            let (result, deltas) = collect(call(&base, Some(SECRET)), FAST, &AtomicBool::new(false));
            assert!(deltas.iter().all(|text| !text.contains(SECRET)));
            codes.push(result.unwrap_err());
        }
        assert_eq!(codes, ["AI_HTTP_500", "AI_BAD_RESPONSE", "AI_NETWORK"]);
    }

    /// Exercises the real login keychain under a throwaway service name, so it only runs when asked for:
    /// `cargo test --lib --manifest-path src-tauri/Cargo.toml keychain_store -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "writes to the login keychain"]
    fn keychain_store_round_trips() {
        let store = KeychainStore { service: "app.mino.markdown.ai.selftest", error: KEYCHAIN_ERROR };
        let account = format!("selftest-{}", std::process::id());
        store.delete(&account).unwrap();
        assert!(!store.has(&account));
        assert_eq!(store.get(&account), Ok(None));
        store.set(&account, "first").unwrap();
        store.set(&account, SECRET).unwrap();
        assert!(store.has(&account));
        assert_eq!(store.get(&account), Ok(Some(SECRET.into())));
        store.delete(&account).unwrap();
        store.delete(&account).unwrap();
        assert!(!store.has(&account));
        assert_eq!(store.get(&account), Ok(None));
    }
}
