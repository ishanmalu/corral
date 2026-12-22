//! In-app model chat: OpenRouter (hundreds of models, incl. free ones and Kimi)
//! and Ollama (local, free). API keys live in the macOS Keychain only.
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const KEYCHAIN_SERVICE: &str = "dev.ishanmalu.corral";
const OPENROUTER: &str = "https://openrouter.ai/api/v1";
const OLLAMA: &str = "http://127.0.0.1:11434";

pub const PROVIDERS: &[&str] = &["openrouter", "ollama", "openai", "anthropic", "google", "groq", "custom"];

/// OpenAI-compatible providers: base URL (custom: the one you saved), and whether it needs a key.
pub fn base_url(provider: &str) -> Option<String> {
    Some(match provider {
        "openrouter" => OPENROUTER.into(),
        "openai" => "https://api.openai.com/v1".into(),
        "anthropic" => "https://api.anthropic.com/v1".into(),
        "google" => "https://generativelanguage.googleapis.com/v1beta/openai".into(),
        "groq" => "https://api.groq.com/openai/v1".into(),
        "custom" => key_get("custom-url")?.trim_end_matches('/').to_string(),
        _ => return None,
    })
}

/// Your own server. https anywhere; plain http only to this Mac or a private / Tailscale IP.
/// Changing the host forgets the old key, so a key never follows the address somewhere new.
pub fn set_custom_url(url: &str) -> Result<(), String> {
    let u = url::Url::parse(url.trim()).map_err(|_| "That isn't a web address.".to_string())?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err("Leave the user name out of the address.".into());
    }
    let host = u.host_str().ok_or("That address has no host.")?.trim_matches(['[', ']']).to_string();
    let ok = match u.scheme() {
        "https" => true,
        "http" => host == "localhost"
            || match host.parse::<std::net::IpAddr>() {
                Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])),
                Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback(),
                Err(_) => false,
            },
        _ => false,
    };
    if !ok {
        return Err("Use https://, or http:// only for this Mac or a private network address.".into());
    }
    let old_host = key_get("custom-url").and_then(|o| url::Url::parse(&o).ok()).and_then(|o| o.host_str().map(String::from));
    if old_host.as_deref() != u.host_str() {
        key_delete("custom")?;
    }
    entry("custom-url")?.set_password(u.as_str().trim_end_matches('/')).map_err(|e| e.to_string())
}

/// Names a caller may store a key under (not the endpoint address, not MCP secrets).
fn user_key_ok(provider: &str) -> bool {
    // "x" is the optional X API key for live posts in Model news; it isn't a model provider.
    provider == "x" || PROVIDERS.contains(&provider) && provider != "ollama"
}

pub fn set_user_key(provider: &str, key: &str) -> Result<(), String> {
    if !user_key_ok(provider) {
        return Err("Unknown provider.".into());
    }
    key_set(provider, key)
}

pub fn delete_user_key(provider: &str) -> Result<(), String> {
    if !user_key_ok(provider) {
        return Err("Unknown provider.".into());
    }
    if provider == "custom" {
        key_delete("custom-url")?;
    }
    key_delete(provider)
}

/// Chat models only: drop embedding, speech, image and moderation models from a lab's list.
fn chat_model(id: &str) -> bool {
    let i = id.to_lowercase();
    !["embed", "whisper", "tts", "dall-e", "moderation", "transcribe", "image", "audio", "realtime", "aqa", "imagen", "veo", "guard"].iter().any(|x| i.contains(x))
}

pub fn label(provider: &str) -> &str {
    match provider {
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "google" => "Google",
        "groq" => "Groq",
        "custom" => "your endpoint",
        _ => "OpenRouter",
    }
}

/// Request with the provider's auth headers.
fn authed(r: ureq::Request, provider: &str) -> Result<ureq::Request, String> {
    let key = key_get(provider);
    if key.is_none() && provider != "custom" {
        return Err(format!("Add your {} key in Settings → Models first.", label(provider)));
    }
    let mut r = r.set("X-Title", "Corral");
    if let Some(k) = key {
        r = r.set("Authorization", &format!("Bearer {k}"));
        if provider == "anthropic" {
            r = r.set("x-api-key", &k).set("anthropic-version", "2023-06-01");
        }
    }
    Ok(r)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Msg {
    pub role: String,
    pub content: String,
    /// Attached images as data URIs (data:image/png;base64,…).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

pub const MAX_IMAGES: usize = 4;
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// Checks attachments: images only, few, not huge.
pub fn check_images(images: &[String]) -> Result<(), String> {
    if images.len() > MAX_IMAGES {
        return Err(format!("At most {MAX_IMAGES} images per message."));
    }
    for i in images {
        if !i.starts_with("data:image/") || !i.contains(";base64,") {
            return Err("Only images can be attached.".into());
        }
        if i.len() > MAX_IMAGE_BYTES * 4 / 3 + 100 {
            return Err("An image is over 5 MB.".into());
        }
    }
    Ok(())
}

/// Messages in each provider's format (images as content parts / base64 list).
fn wire(provider: &str, messages: &[Msg]) -> serde_json::Value {
    let list: Vec<serde_json::Value> = messages
        .iter()
        .map(|m| {
            if m.images.is_empty() {
                return serde_json::json!({ "role": m.role, "content": m.content });
            }
            if provider == "ollama" {
                let b64: Vec<&str> = m.images.iter().filter_map(|i| i.split_once(";base64,").map(|x| x.1)).collect();
                serde_json::json!({ "role": m.role, "content": m.content, "images": b64 })
            } else {
                let mut parts = vec![serde_json::json!({ "type": "text", "text": m.content })];
                parts.extend(m.images.iter().map(|u| serde_json::json!({ "type": "image_url", "image_url": { "url": u } })));
                serde_json::json!({ "role": m.role, "content": parts })
            }
        })
        .collect();
    serde_json::Value::Array(list)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub free: bool,
    pub context: Option<u64>,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(120))
        .build()
}

/// The reply's lines, read on their own thread so Stop works even while the model says nothing.
fn lines(resp: ureq::Response, cancel: &AtomicBool) -> impl Iterator<Item = Result<String, String>> + '_ {
    let (tx, rx) = std::sync::mpsc::sync_channel(256);
    std::thread::spawn(move || {
        for l in BufReader::new(resp.into_reader()).lines() {
            if tx.send(l.map_err(|e| e.to_string())).is_err() {
                break;
            }
        }
    });
    std::iter::from_fn(move || loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(l) => return Some(l),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return None,
        }
    })
}

fn http_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .or_else(|| v.get("error"))
                        .and_then(|m| m.as_str().map(String::from))
                })
                .unwrap_or_else(|| body.chars().take(200).collect());
            match code {
                401 | 403 => format!("Key rejected ({code}): {msg}"),
                402 => format!("Out of credits ({code}): {msg}"),
                429 => format!("Rate limited ({code}): {msg}"),
                _ => format!("HTTP {code}: {msg}"),
            }
        }
        ureq::Error::Transport(t) => format!("Can't reach the provider: {t}"),
    }
}

fn entry(provider: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, provider).map_err(|e| e.to_string())
}

pub fn key_get(provider: &str) -> Option<String> {
    entry(provider).ok()?.get_password().ok().filter(|k| !k.is_empty())
}

/// Is a key saved? Looks without opening it, so macOS never asks for a password just to show a tick.
pub fn key_exists(provider: &str) -> bool {
    use security_framework::item::{ItemClass, ItemSearchOptions};
    ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(KEYCHAIN_SERVICE)
        .account(provider)
        .load_attributes(true)
        .search()
        .is_ok_and(|r| !r.is_empty())
}

pub fn key_set(provider: &str, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("The key is empty.".into());
    }
    entry(provider)?.set_password(key).map_err(|e| e.to_string())
}

pub fn key_delete(provider: &str) -> Result<(), String> {
    match entry(provider)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn ollama_running() -> bool {
    agent().get(&format!("{OLLAMA}/api/tags")).timeout(Duration::from_millis(800)).call().is_ok()
}

pub fn list(provider: &str) -> Result<Vec<ModelInfo>, String> {
    match provider {
        "openrouter" => {
            let v: serde_json::Value =
                agent().get(&format!("{OPENROUTER}/models")).call().map_err(http_err)?.into_json().map_err(|e| e.to_string())?;
            let mut out: Vec<ModelInfo> = v["data"]
                .as_array()
                .ok_or("Unexpected reply from OpenRouter")?
                .iter()
                .filter_map(|m| {
                    let id = m["id"].as_str()?.to_string();
                    if id.ends_with(":batch") {
                        return None;
                    }
                    let zero = |k: &str| m["pricing"][k].as_str().map(|p| p.parse::<f64>().map(|x| x == 0.0).unwrap_or(false)).unwrap_or(false);
                    Some(ModelInfo {
                        free: id.ends_with(":free") || (zero("prompt") && zero("completion")),
                        name: m["name"].as_str().unwrap_or(&id).to_string(),
                        context: m["context_length"].as_u64(),
                        id,
                    })
                })
                .collect();
            out.sort_by(|a, b| b.free.cmp(&a.free).then(a.name.cmp(&b.name)));
            Ok(out)
        }
        "ollama" => {
            let v: serde_json::Value = agent()
                .get(&format!("{OLLAMA}/api/tags"))
                .call()
                .map_err(|_| "Ollama isn't running. Start it with `ollama serve` or open the Ollama app.".to_string())?
                .into_json()
                .map_err(|e| e.to_string())?;
            Ok(v["models"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|m| m["name"].as_str())
                        .map(|n| ModelInfo { id: n.into(), name: n.into(), free: true, context: None })
                        .collect()
                })
                .unwrap_or_default())
        }
        p => {
            let base = base_url(p).ok_or_else(|| if p == "custom" { "Add your endpoint's address in Settings → Models first.".to_string() } else { format!("Unknown provider: {p}") })?;
            let v: serde_json::Value = authed(agent().get(&format!("{base}/models")), p)?.call().map_err(http_err)?.into_json().map_err(|e| e.to_string())?;
            let mut out: Vec<ModelInfo> = v["data"]
                .as_array()
                .or_else(|| v["models"].as_array())
                .ok_or("Unexpected reply listing models")?
                .iter()
                .filter_map(|m| {
                    let id = m["id"].as_str().or_else(|| m["name"].as_str())?.trim_start_matches("models/").to_string();
                    if !chat_model(&id) {
                        return None;
                    }
                    Some(ModelInfo { name: m["display_name"].as_str().unwrap_or(&id).to_string(), free: false, context: m["context_length"].as_u64().or(m["context_window"].as_u64()), id })
                })
                .collect();
            out.sort_by(|a, b| b.id.cmp(&a.id));
            Ok(out)
        }
    }
}

#[derive(Debug, PartialEq)]
enum Piece {
    Text(String),
    Done,
    Skip,
}

/// One line of OpenAI-style server-sent events.
fn sse_line(line: &str) -> Result<Piece, String> {
    let Some(data) = line.strip_prefix("data:").map(str::trim_start) else { return Ok(Piece::Skip) };
    if data == "[DONE]" {
        return Ok(Piece::Done);
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(data) else { return Ok(Piece::Skip) };
    if let Some(err) = v.pointer("/error/message").and_then(|m| m.as_str()) {
        return Err(err.to_string());
    }
    Ok(match v.pointer("/choices/0/delta/content").and_then(|c| c.as_str()) {
        Some(t) if !t.is_empty() => Piece::Text(t.to_string()),
        _ => Piece::Skip,
    })
}

/// One line of Ollama's NDJSON stream; the bool is "done".
fn ollama_line(line: &str) -> Result<(Piece, bool), String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Ok((Piece::Skip, false)) };
    if let Some(err) = v["error"].as_str() {
        return Err(err.to_string());
    }
    let piece = match v.pointer("/message/content").and_then(|c| c.as_str()) {
        Some(t) if !t.is_empty() => Piece::Text(t.to_string()),
        _ => Piece::Skip,
    };
    Ok((piece, v["done"].as_bool() == Some(true)))
}

/// Streams a reply. Calls `on_delta` per text chunk; stops early when `cancel` is set.
pub fn stream(
    provider: &str,
    model: &str,
    messages: &[Msg],
    cancel: &AtomicBool,
    on_delta: &mut dyn FnMut(&str),
) -> Result<String, String> {
    if provider != "ollama" {
        charge(provider)?;
    }
    let mut full = String::new();
    match provider {
        p if p != "ollama" => {
            let base = base_url(p).ok_or_else(|| if p == "custom" { "Add your endpoint's address in Settings → Models first.".to_string() } else { format!("Unknown provider: {p}") })?;
            let resp = authed(agent().post(&format!("{base}/chat/completions")), p)?
                .send_json(serde_json::json!({ "model": model, "messages": wire(p, messages), "stream": true }))
                .map_err(http_err)?;
            for line in lines(resp, cancel) {
                match sse_line(&line?)? {
                    Piece::Text(t) => {
                        full.push_str(&t);
                        on_delta(&t);
                    }
                    Piece::Done => break,
                    Piece::Skip => {}
                }
            }
        }
        "ollama" => {
            let resp = agent()
                .post(&format!("{OLLAMA}/api/chat"))
                .send_json(serde_json::json!({ "model": model, "messages": wire("ollama", messages), "stream": true }))
                .map_err(|e| match e {
                    ureq::Error::Transport(_) => "Ollama isn't running.".to_string(),
                    e => http_err(e),
                })?;
            for line in lines(resp, cancel) {
                let (piece, done) = ollama_line(&line?)?;
                if let Piece::Text(t) = piece {
                    full.push_str(&t);
                    on_delta(&t);
                }
                if done {
                    break;
                }
            }
        }
        _ => return Err(format!("Unknown provider: {provider}")),
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openrouter_stream() {
        assert_eq!(sse_line(": OPENROUTER PROCESSING").unwrap(), Piece::Skip);
        assert_eq!(sse_line("").unwrap(), Piece::Skip);
        assert_eq!(
            sse_line(r#"data: {"choices":[{"delta":{"content":"Hel"}}]}"#).unwrap(),
            Piece::Text("Hel".into())
        );
        assert_eq!(sse_line(r#"data:{"choices":[{"delta":{"role":"assistant"}}]}"#).unwrap(), Piece::Skip);
        assert_eq!(sse_line("data: [DONE]").unwrap(), Piece::Done);
        assert_eq!(sse_line(r#"data: {"error":{"message":"No credits"}}"#).unwrap_err(), "No credits");
    }

    #[test]
    fn images_go_out_in_each_providers_format() {
        let m = vec![Msg { role: "user".into(), content: "what is this".into(), images: vec!["data:image/png;base64,QUJD".into()] }];
        let or = wire("openrouter", &m);
        assert_eq!(or[0]["content"][1]["image_url"]["url"], "data:image/png;base64,QUJD");
        let ol = wire("ollama", &m);
        assert_eq!(ol[0]["images"][0], "QUJD");
        assert!(check_images(&["data:text/html;base64,PGI+".into()]).is_err());
        assert!(check_images(&vec!["data:image/png;base64,QQ==".to_string(); 5]).is_err());
        let plain = wire("openrouter", &[Msg { role: "user".into(), content: "hi".into(), images: vec![] }]);
        assert_eq!(plain[0]["content"], "hi");
    }

    #[test]
    fn parses_ollama_stream() {
        let (p, d) = ollama_line(r#"{"message":{"role":"assistant","content":"hi"},"done":false}"#).unwrap();
        assert_eq!((p, d), (Piece::Text("hi".into()), false));
        let (p, d) = ollama_line(r#"{"message":{"content":""},"done":true}"#).unwrap();
        assert_eq!((p, d), (Piece::Skip, true));
        assert_eq!(ollama_line(r#"{"error":"model not found"}"#).unwrap_err(), "model not found");
    }

    #[test]
    fn lists_real_openrouter_models() {
        // Network test: the public model list needs no key.
        let Ok(models) = list("openrouter") else { return };
        assert!(models.len() > 50);
        assert!(models.iter().any(|m| m.free));
        assert!(models.iter().all(|m| !m.id.ends_with(":batch")));
        assert!(models.first().map(|m| m.free).unwrap_or(false), "free models sort first");
    }
}

// ---- spending caps: requests per provider per month ----------------------------------

static SPEND_FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
static SPEND_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn init_spend(data_dir: &std::path::Path) {
    let _ = SPEND_FILE.set(data_dir.join("spend.json"));
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Spend {
    /// "2026-12"
    pub month: String,
    /// provider → requests this month
    pub used: std::collections::HashMap<String, u32>,
    /// provider → monthly cap (absent = no cap)
    pub caps: std::collections::HashMap<String, u32>,
}

fn this_month() -> String {
    chrono::Local::now().format("%Y-%m").to_string()
}

pub fn spend() -> Spend {
    let mut s: Spend = SPEND_FILE.get().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if s.month != this_month() {
        s.month = this_month();
        s.used.clear();
    }
    s
}

fn write_spend(s: &Spend) {
    if let Some(p) = SPEND_FILE.get() {
        if let Ok(b) = serde_json::to_vec_pretty(s) {
            let _ = std::fs::write(p, b);
        }
    }
}

pub fn set_cap(provider: &str, cap: Option<u32>) -> Result<Spend, String> {
    if !PROVIDERS.contains(&provider) {
        return Err("Unknown provider.".into());
    }
    let _g = SPEND_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut s = spend();
    match cap.filter(|c| *c > 0) {
        Some(c) => s.caps.insert(provider.into(), c),
        None => s.caps.remove(provider),
    };
    write_spend(&s);
    Ok(s)
}

/// Counts one request, or refuses it when the month's cap is reached.
fn charge(provider: &str) -> Result<(), String> {
    let _g = SPEND_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut s = spend();
    let used = s.used.get(provider).copied().unwrap_or(0);
    if let Some(cap) = s.caps.get(provider) {
        if used >= *cap {
            return Err(format!("{} is at its monthly cap ({cap} requests). Raise it in Settings → Models.", label(provider)));
        }
    }
    s.used.insert(provider.into(), used + 1);
    write_spend(&s);
    Ok(())
}
