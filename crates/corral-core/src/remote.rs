//! Phone companion: an optional (off by default) small HTTP server that serves a
//! phone-friendly page and a JSON API to watch chats, answer approvals, send or
//! queue prompts and see usage from your phone.
//!
//! Security:
//! - Binds only to the address you pick (default 127.0.0.1; your Tailscale IP to
//!   reach it from your phone).
//! - Pairing: a long random code, shown in Settings as a URL (code in the `#`
//!   fragment, so it never reaches a server log or a query string) and QR code.
//!   The page trades it once for an HttpOnly, SameSite=Strict cookie; the code
//!   then rotates. Every comparison is constant time.
//! - Failed attempts are rate limited per client address.
//! - Tokens are never logged. Writes need a JSON body (no simple cross-site forms).
use crate::{now, store, Core};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[path = "remote_extra.rs"]
mod extra;

const PAGE: &str = include_str!("remote.html");
const COOKIE: &str = "corral_s";
pub const DEFAULT_PORT: u16 = 7428;
const MAX_BODY: u64 = 64 * 1024;
/// Failed attempts allowed per client within `WINDOW_MS` before it's refused.
const MAX_FAILS: u32 = 5;
const WINDOW_MS: u64 = 60_000;
/// A pairing code works for 10 minutes (a photo of the QR is useless after that).
const CODE_TTL_MS: u64 = 10 * 60_000;
/// A phone unseen for 30 days is signed out on this Mac, not just in its cookie.
const DEVICE_TTL_MS: u64 = 30 * 24 * 3_600_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub paired_at: u64,
    pub last_seen: u64,
    /// The cookie value. Never sent to the desktop UI.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    secret: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    code: String,
    /// When the pairing code was made: it works for `CODE_TTL_MS`, then a new one is shown.
    #[serde(default)]
    code_at: u64,
    #[serde(default)]
    devices: Vec<Device>,
}

fn default_bind() -> String {
    "127.0.0.1".into()
}
fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: false, bind: default_bind(), port: DEFAULT_PORT, code: new_token(), code_at: now(), devices: vec![] }
    }
}

/// What Settings shows.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub enabled: bool,
    pub bind: String,
    pub port: u16,
    pub running: bool,
    pub error: Option<String>,
    /// Pairing URL (code in the fragment).
    pub url: String,
    /// The same URL as a QR code (SVG).
    pub qr: String,
    pub devices: Vec<Device>,
    pub tailscale: Option<String>,
}

/// 256 bits from the OS RNG (two v4 UUIDs), hex.
pub fn new_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Constant-time comparison (time depends only on the lengths).
pub fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Per-client failed-attempt counter in fixed windows.
#[derive(Default)]
pub struct Limiter {
    fails: HashMap<String, (u64, u32)>,
}

impl Limiter {
    pub fn blocked(&mut self, who: &str, now: u64) -> bool {
        match self.fails.get(who) {
            Some((start, n)) if now.saturating_sub(*start) < WINDOW_MS => *n >= MAX_FAILS,
            Some(_) => {
                self.fails.remove(who);
                false
            }
            None => false,
        }
    }
    pub fn fail(&mut self, who: &str, now: u64) {
        if self.fails.len() > 4096 {
            self.fails.retain(|_, (s, _)| now.saturating_sub(*s) < WINDOW_MS);
        }
        let e = self.fails.entry(who.to_string()).or_insert((now, 0));
        if now.saturating_sub(e.0) >= WINDOW_MS {
            *e = (now, 0);
        }
        e.1 += 1;
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
struct Global {
    running: Option<Running>,
    error: Option<String>,
    /// The core whose phone link should be up. Tried again until it is.
    wanted: Option<std::sync::Weak<Core>>,
}

impl Global {
    fn up(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.handle.as_ref().is_some_and(|h| !h.is_finished()))
    }
}

fn global() -> &'static Mutex<Global> {
    static G: OnceLock<Mutex<Global>> = OnceLock::new();
    G.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Serialises reads and writes of remote.json.
fn cfg_lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(Default::default)
}

fn cfg_path(dir: &Path) -> PathBuf {
    dir.join("remote.json")
}

fn load(dir: &Path) -> Config {
    fresh_code(store::read_json(&cfg_path(dir)))
}

fn fresh_code(mut c: Config) -> Config {
    if c.code.len() < 32 || now().saturating_sub(c.code_at) > CODE_TTL_MS {
        c.code = new_token();
        c.code_at = now();
    }
    c
}

fn save(dir: &Path, c: &Config) -> Result<(), String> {
    store::write_safe(&cfg_path(dir), &serde_json::to_string_pretty(c).map_err(|e| e.to_string())?)
}

fn update<T>(dir: &Path, f: impl FnOnce(&mut Config) -> T) -> Result<T, String> {
    let _g = lock(cfg_lock());
    // Never save over paired phones that just couldn't be read.
    let mut c = fresh_code(store::read_kept(&cfg_path(dir))?);
    let out = f(&mut c);
    save(dir, &c)?;
    Ok(out)
}

/// Your Tailscale IPv4, when `tailscale ip -4` works.
pub fn tailscale_ip() -> Option<String> {
    let cands = ["tailscale", "/Applications/Tailscale.app/Contents/MacOS/Tailscale", "/usr/local/bin/tailscale", "/opt/homebrew/bin/tailscale"];
    cands.iter().find_map(|c| {
        let o = std::process::Command::new(c).args(["ip", "-4"]).output().ok()?;
        let s = String::from_utf8_lossy(&o.stdout).lines().next()?.trim().to_string();
        (o.status.success() && s.parse::<std::net::Ipv4Addr>().is_ok()).then_some(s)
    })
    .or_else(cgnat_ip)
}

/// The app's CLI can fail when started from a GUI app; Tailscale's address is the one in 100.64.0.0/10.
fn cgnat_ip() -> Option<String> {
    let o = std::process::Command::new("/sbin/ifconfig").output().ok()?;
    String::from_utf8_lossy(&o.stdout).lines().find_map(|l| {
        let ip: std::net::Ipv4Addr = l.trim().strip_prefix("inet ")?.split_whitespace().next()?.parse().ok()?;
        let [a, b, ..] = ip.octets();
        (a == 100 && (64..128).contains(&b)).then(|| ip.to_string())
    })
}

/// This Mac or your Tailscale address only. The link is plain HTTP: Tailscale encrypts it, ordinary
/// Wi-Fi doesn't, and whoever reads it could approve commands here.
fn valid_bind(b: &str) -> bool {
    match b.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || (ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])),
        Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback() || ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        Err(_) => false,
    }
}

const BIND_HELP: &str = "Use this Mac's Tailscale address (100.…), or 127.0.0.1. On ordinary Wi-Fi the link isn't encrypted, so someone on the same network could control Corral.";

/// The Host header must name this server (stops DNS-rebinding pages from reaching it).
fn host_ok(host: &str, bind: &str, port: u16) -> bool {
    let h = host.trim().to_lowercase();
    let b = if bind.contains(':') { format!("[{bind}]") } else { bind.to_string() };
    let mut ok = vec![format!("{b}:{port}")];
    if bind == "127.0.0.1" || bind == "::1" {
        ok.push(format!("localhost:{port}"));
    }
    ok.contains(&h)
}

fn host_for_url(bind: &str, ts: Option<&str>) -> String {
    match bind {
        "0.0.0.0" | "::" => ts.unwrap_or("127.0.0.1").to_string(),
        b if b.contains(':') => format!("[{b}]"),
        b => b.to_string(),
    }
}

/// QR code for `text` as an SVG string.
pub fn qr_svg(text: &str) -> String {
    use qrcode::render::svg;
    qrcode::QrCode::new(text.as_bytes())
        .map(|q| q.render::<svg::Color>().min_dimensions(200, 200).dark_color(svg::Color("#0b0b0c")).light_color(svg::Color("#ffffff")).build())
        .unwrap_or_default()
}

// ---- Core API -----------------------------------------------------------------

impl Core {
    /// Settings, pairing URL and QR, paired devices. Runs `tailscale`: call off the UI thread.
    pub fn remote_status(&self) -> Status {
        let c = {
            let _g = lock(cfg_lock());
            match store::read_kept(&cfg_path(&self.data_dir)).map(fresh_code) {
                Ok(c) => {
                    let _ = save(&self.data_dir, &c);
                    c
                }
                Err(_) => load(&self.data_dir),
            }
        };
        let tailscale = tailscale_ip();
        let url = format!("http://{}:{}/#pair={}", host_for_url(&c.bind, tailscale.as_deref()), c.port, c.code);
        let g = lock(global());
        Status {
            enabled: c.enabled,
            bind: c.bind.clone(),
            port: c.port,
            running: g.up(),
            error: g.error.clone(),
            qr: qr_svg(&url),
            url,
            devices: c.devices.iter().map(|d| Device { secret: String::new(), ..d.clone() }).collect(),
            tailscale,
        }
    }

    pub fn remote_regenerate(&self) -> Result<(), String> {
        update(&self.data_dir, |c| { c.code = new_token(); c.code_at = now(); })
    }

    pub fn remote_revoke(&self, device: &str) -> Result<(), String> {
        update(&self.data_dir, |c| c.devices.retain(|d| d.id != device))
    }
}

/// Saves the settings and starts, restarts or stops the server to match.
pub fn configure(core: &Arc<Core>, enabled: bool, bind: &str, port: u16) -> Result<(), String> {
    let bind = bind.trim();
    if !valid_bind(bind) {
        return Err(BIND_HELP.into());
    }
    if port < 1024 {
        return Err("Pick a port from 1024 up.".into());
    }
    update(&core.data_dir, |c| {
        c.enabled = enabled;
        c.bind = bind.to_string();
        c.port = port;
    })?;
    apply(core)
}

/// Starts the server if it's enabled (call at launch), else stops it.
pub fn apply(core: &Arc<Core>) -> Result<(), String> {
    let _one = lock(starting());
    keep_up();
    start(core)
}

fn starting() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(Default::default)
}

/// Brings the link back by itself: after a restart Corral is often up before Tailscale has its
/// address, and a network error can end a server that was fine.
fn keep_up() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(RETRY);
            revive();
        });
    });
}

#[cfg(not(test))]
const RETRY: std::time::Duration = std::time::Duration::from_secs(15);
#[cfg(test)]
const RETRY: std::time::Duration = std::time::Duration::from_millis(300);

fn revive() {
    let _one = lock(starting());
    let core = {
        let g = lock(global());
        if g.up() { None } else { g.wanted.as_ref().and_then(|w| w.upgrade()) }
    };
    if let Some(core) = core {
        let _ = start(&core);
    }
}

fn start(core: &Arc<Core>) -> Result<(), String> {
    let c = load(&core.data_dir);
    stop();
    lock(global()).error = None;
    if !c.enabled {
        return Ok(());
    }
    lock(global()).wanted = Some(Arc::downgrade(core));
    if !valid_bind(&c.bind) {
        lock(global()).error = Some(BIND_HELP.into());
        return Err(BIND_HELP.into());
    }
    let addr = if c.bind.contains(':') { format!("[{}]:{}", c.bind, c.port) } else { format!("{}:{}", c.bind, c.port) };
    match listen(&addr) {
        Ok(server) => {
            let stop = Arc::new(AtomicBool::new(false));
            let (s2, core2) = (stop.clone(), core.clone());
            let handle = std::thread::Builder::new().name("corral-remote".into()).spawn(move || serve(server, core2, s2)).map_err(|e| e.to_string())?;
            lock(global()).running = Some(Running { stop, handle: Some(handle) });
            Ok(())
        }
        Err(e) => {
            let msg = format!("Couldn't listen on {addr}: {e}");
            lock(global()).error = Some(msg.clone());
            Err(msg)
        }
    }
}

/// Connections take the listener's keep-alive, so a phone that vanished doesn't hold one forever.
fn listen(addr: &str) -> Result<tiny_http::Server, Box<dyn std::error::Error + Send + Sync>> {
    use std::os::fd::AsRawFd;
    let l = std::net::TcpListener::bind(addr)?;
    let on: libc::c_int = 1;
    // SAFETY: `on` outlives the call and its size is passed along.
    unsafe {
        libc::setsockopt(l.as_raw_fd(), libc::SOL_SOCKET, libc::SO_KEEPALIVE, (&raw const on).cast(), std::mem::size_of_val(&on) as libc::socklen_t);
    }
    tiny_http::Server::from_listener(l, None)
}

pub fn stop() {
    lock(global()).wanted = None;
    let r = lock(global()).running.take();
    if let Some(mut r) = r {
        r.stop.store(true, Ordering::Relaxed);
        if let Some(h) = r.handle.take() {
            let _ = h.join();
        }
    }
}

// ---- HTTP ---------------------------------------------------------------------

type Resp = tiny_http::Response<std::io::Cursor<Vec<u8>>>;

fn header(k: &str, v: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes())
        .unwrap_or_else(|_| tiny_http::Header::from_bytes(&b"X-Corral"[..], &b"1"[..]).expect("static header"))
}

fn with_common(r: Resp) -> Resp {
    r.with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("X-Frame-Options", "DENY"))
        .with_header(header("Referrer-Policy", "no-referrer"))
}

fn json(code: u16, v: &serde_json::Value) -> Resp {
    with_common(tiny_http::Response::from_string(v.to_string()).with_status_code(code).with_header(header("Content-Type", "application/json")))
}

fn err(code: u16, msg: &str) -> Resp {
    json(code, &serde_json::json!({ "error": msg }))
}

#[cfg(not(test))]
const SLOT: std::time::Duration = std::time::Duration::from_secs(120);
#[cfg(test)]
const SLOT: std::time::Duration = std::time::Duration::from_secs(2);

fn serve(server: tiny_http::Server, core: Arc<Core>, stop: Arc<AtomicBool>) {
    let limiter = Arc::new(Mutex::new(Limiter::default()));
    // Each request on its own thread (few at a time), so one slow client can't freeze the rest.
    let busy = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // Pairing needs no cookie, so it gets its own few slots: a stranger sending slowly can't fill the rest.
    let pairing = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // Requests to pair that gave up their place but never ended: enough of those, and pairing waits.
    let stuck = Arc::new(());
    /// A request in progress. Its place is given up when it's done (even by a panic), or after a
    /// while: a phone that left halfway through sending may never finish.
    struct Slot(Arc<std::sync::atomic::AtomicUsize>, AtomicBool);
    impl Slot {
        fn free(&self) {
            if !self.1.swap(true, Ordering::Relaxed) {
                self.0.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
    impl Drop for Slot {
        fn drop(&mut self) {
            self.free();
        }
    }
    let mut open: Vec<(std::time::Instant, std::sync::Weak<Slot>)> = vec![];
    while !stop.load(Ordering::Relaxed) {
        open.retain(|(at, s)| match s.upgrade() {
            Some(s) if at.elapsed() > SLOT => {
                s.free();
                false
            }
            s => s.is_some(),
        });
        let mut req = match server.recv_timeout(std::time::Duration::from_millis(250)) {
            Ok(Some(r)) => r,
            Ok(None) => continue,
            // It takes no more connections after an error: end here, and keep_up starts a new one.
            Err(_) => return,
        };
        let pair = req.url().starts_with("/api/pair");
        let (busy, max) = if pair { (&pairing, 2) } else { (&busy, 8) };
        if busy.load(Ordering::Relaxed) >= max || (pair && Arc::strong_count(&stuck) > 32) {
            let _ = req.respond(err(503, "Busy, try again."));
            continue;
        }
        busy.fetch_add(1, Ordering::Relaxed);
        let (core, limiter) = (core.clone(), limiter.clone());
        let slot = Arc::new(Slot(busy.clone(), AtomicBool::new(false)));
        open.push((std::time::Instant::now(), Arc::downgrade(&slot)));
        let held = pair.then(|| stuck.clone());
        std::thread::spawn(move || {
            let (_slot, _held) = (slot, held);
            let resp = handle(&core, &limiter, &mut req);
            let _ = req.respond(resp);
        });
    }
}

fn header_val(req: &tiny_http::Request, name: &str) -> String {
    req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str().to_string()).unwrap_or_default()
}

fn paired_cookie(secret: &str) -> tiny_http::Header {
    header("Set-Cookie", &format!("{COOKIE}={secret}; HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000"))
}

fn cookie_value(req: &tiny_http::Request) -> Option<String> {
    header_val(req, "Cookie").split(';').find_map(|p| p.trim().strip_prefix(&format!("{COOKIE}=")).map(str::to_string))
}

fn body(req: &mut tiny_http::Request) -> Result<serde_json::Value, Resp> {
    body_up_to(req, MAX_BODY)
}

fn body_up_to(req: &mut tiny_http::Request, max: u64) -> Result<serde_json::Value, Resp> {
    if !header_val(req, "Content-Type").starts_with("application/json") {
        return Err(err(415, "JSON only."));
    }
    let mut s = String::new();
    req.as_reader().take(max).read_to_string(&mut s).map_err(|_| err(400, "Bad body."))?;
    serde_json::from_str(&s).map_err(|_| err(400, "Bad JSON."))
}

/// Device whose secret matches the cookie (checks every device, constant time each).
fn authed(dir: &Path, cookie: &str) -> Option<String> {
    let _g = lock(cfg_lock());
    let mut c = load(dir);
    let mut hit = None;
    for d in &c.devices {
        if ct_eq(&d.secret, cookie) {
            hit = Some(d.id.clone());
        }
    }
    let id = hit?;
    let t = now();
    if c.devices.iter().any(|d| d.id == id && t.saturating_sub(d.last_seen) > DEVICE_TTL_MS) {
        c.devices.retain(|d| d.id != id);
        let _ = save(dir, &c);
        return None;
    }
    if let Some(d) = c.devices.iter_mut().find(|d| d.id == id) {
        if t.saturating_sub(d.last_seen) > 60_000 {
            d.last_seen = t;
            let _ = save(dir, &c);
        }
    }
    Some(id)
}

fn device_name(ua: &str) -> String {
    let ua = ua.to_lowercase();
    let os = [("cfnetwork", "iPhone app"), ("iphone", "iPhone"), ("ipad", "iPad"), ("android", "Android"), ("mac os", "Mac")].iter().find(|(k, _)| ua.contains(k)).map(|x| x.1).unwrap_or("Browser");
    let br = if ua.contains("crios") || (ua.contains("chrome") && !ua.contains("edg")) {
        "Chrome"
    } else if ua.contains("firefox") || ua.contains("fxios") {
        "Firefox"
    } else if ua.contains("safari") {
        "Safari"
    } else {
        ""
    };
    format!("{os} {br}").trim().to_string()
}

fn handle(core: &Arc<Core>, limiter: &Mutex<Limiter>, req: &mut tiny_http::Request) -> Resp {
    let who = req.remote_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    let t = now();
    let path = req.url().split(['?', '#']).next().unwrap_or("").to_string();
    let method = req.method().clone();
    use tiny_http::Method::{Get, Post};
    {
        let c = load(&core.data_dir);
        if !host_ok(&header_val(req, "Host"), &c.bind, c.port) {
            return err(421, "Wrong host.");
        }
        // Writes only from this page itself.
        let origin = header_val(req, "Origin");
        if matches!(method, Post) && !origin.is_empty() && origin.to_lowercase() != format!("http://{}", header_val(req, "Host").to_lowercase()) {
            return err(403, "Wrong origin.");
        }
        // Every write carries Corral's own header (the page and the iPhone app send it).
        if matches!(method, Post) && header_val(req, "X-Corral") != "1" {
            return err(403, "Missing header.");
        }
    }

    if matches!(method, Get) && (path == "/" || path == "/index.html") {
        return with_common(
            tiny_http::Response::from_string(PAGE)
                .with_header(header("Content-Type", "text/html; charset=utf-8"))
                .with_header(header("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")),
        );
    }
    if lock(limiter).blocked(&who, t) {
        return err(429, "Too many tries. Wait a minute.");
    }
    if matches!(method, Post) && path == "/api/pair" {
        let b = match body(req) {
            Ok(b) => b,
            Err(r) => return r,
        };
        let code = b.get("code").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let name = device_name(&header_val(req, "User-Agent"));
        let secret = new_token();
        let paired = update(&core.data_dir, |c| {
            if !ct_eq(&c.code, &code) {
                return false;
            }
            c.code = new_token(); // single use
            c.code_at = t;
            let id = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
            c.devices.push(Device { id, name, paired_at: t, last_seen: t, secret: secret.clone() });
            true
        });
        return match paired {
            Ok(true) => json(200, &serde_json::json!({ "ok": true })).with_header(paired_cookie(&secret)),
            Ok(false) => {
                lock(limiter).fail(&who, t);
                err(401, "That pairing code isn't valid. Make a new one in Corral → Settings → Phone.")
            }
            Err(e) => err(500, &e),
        };
    }
    // Only a wrong cookie counts against the rate limit, not having none (the page polls).
    let cookie = cookie_value(req);
    let Some(device) = cookie.as_deref().and_then(|c| authed(&core.data_dir, c)) else {
        if cookie.is_some() {
            lock(limiter).fail(&who, t);
        }
        return err(401, "Not paired.");
    };
    match (method, path.as_str()) {
        // The phone's cookie runs for 30 days from the last time it asked, not from pairing.
        (Get, "/api/state") => json(200, &state(core)).with_header(paired_cookie(cookie.as_deref().unwrap_or(""))),
        (Post, "/api/approve") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return r,
            };
            let id = b.get("chat").and_then(|v| v.as_str()).unwrap_or("");
            let allow = b.get("allow").and_then(|v| v.as_bool()).unwrap_or(false);
            // Only the request the phone was shown: a newer one must be seen first.
            let Some(since) = b.get("since").and_then(|v| v.as_u64()) else {
                return err(400, "Missing which request this answers.");
            };
            match core.answer_shown(id, since, allow) {
                Ok(()) => json(200, &serde_json::json!({ "ok": true })),
                Err(e) => err(409, &e),
            }
        }
        (Post, "/api/prompt") => {
            let b = match body(req) {
                Ok(b) => b,
                Err(r) => return r,
            };
            let id = b.get("chat").and_then(|v| v.as_str()).unwrap_or("");
            let text = b.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
            if text.is_empty() || text.len() > 20_000 {
                return err(400, "Write a prompt.");
            }
            // A phone may talk to agents, never type into a plain shell or SSH terminal.
            if core.chat_profile(id).is_none_or(|p| matches!(p.agent.as_str(), "shell" | "ssh")) {
                return err(403, "Prompts from the phone go to agent chats only.");
            }
            // "!" runs the rest as a shell command in Claude, without asking.
            if crate::autopilot::plain_text(text).trim_start().starts_with('!') {
                return err(403, "Shell commands (!) can't be sent from the phone.");
            }
            // Queued prompts go when a turn ends. The phone can be behind: with no turn on, send it now.
            let r = if b.get("queue").and_then(|v| v.as_bool()).unwrap_or(false) && core.mid_turn(id) { core.queue_prompt(id, text).map(|_| ()) } else { core.send_prompt(id, text) };
            match r {
                Ok(()) => json(200, &serde_json::json!({ "ok": true })),
                Err(e) => err(400, &e),
            }
        }
        (Post, "/api/logout") => {
            let _ = core.remote_revoke(&device);
            json(200, &serde_json::json!({ "ok": true })).with_header(header("Set-Cookie", &format!("{COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")))
        }
        _ => extra::route(core, req, &path).unwrap_or_else(|| err(404, "Not found.")),
    }
}

// ---- data for the page ----------------------------------------------------------

fn state(core: &Core) -> serde_json::Value {
    let approvals = core.approvals();
    let waiting: Vec<&str> = approvals.iter().map(|a| a.chat_id.as_str()).collect();
    let running = core.sessions.running();
    let structured = core.structured_running();
    let streaming: Vec<String> = lock(&core.streams).keys().cloned().collect();
    let db = lock(&core.db);
    let chats: Vec<serde_json::Value> = db
        .chats
        .iter()
        .filter(|c| !c.archived)
        .filter_map(|c| {
            let p = db.profiles.iter().find(|p| p.id == c.profile_id)?;
            let live = running.contains(&c.id) || structured.contains(&c.id) || streaming.contains(&c.id);
            let last = core.last_event(&c.id).map(|(k, _)| k);
            let st = if waiting.contains(&c.id.as_str()) {
                "waiting"
            } else if streaming.contains(&c.id) || (live && last.as_deref() == Some("working")) {
                "working"
            } else {
                "idle"
            };
            Some(serde_json::json!({
                "id": c.id, "title": c.title, "account": p.name, "color": p.color, "agent": p.agent, "provider": p.provider,
                "folder": Path::new(c.origin.as_deref().unwrap_or(&c.cwd)).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                "state": st, "running": live, "queue": c.auto.queue, "pausedUntil": c.auto.resume_at, "lastActive": c.last_active,
            }))
        })
        .collect();
    let usage: Vec<serde_json::Value> = db
        .profiles
        .iter()
        .filter_map(|p| {
            let j = std::fs::read_to_string(core.hooks.usage_for(&p.id)).ok()?;
            let l = crate::autopilot::limits(&j);
            let w = |w: Option<crate::autopilot::Win>| w.map(|w| serde_json::json!({ "used": w.used.round(), "resetsAt": w.resets_at }));
            (l.session.is_some() || l.weekly.is_some()).then(|| serde_json::json!({ "account": p.name, "color": p.color, "session": w(l.session), "weekly": w(l.weekly) }))
        })
        .collect();
    serde_json::json!({ "chats": chats, "approvals": approvals, "usage": usage, "now": now() })
}

/// Last `n` lines of a chat as plain text.
fn tail(core: &Core, id: &str, n: usize) -> String {
    let text = if core.chat_is_structured(id) {
        return structured_text(core, id, n);
    } else {
        let hist = core.chat_history(id);
        if !hist.is_empty() {
            hist.iter().map(|m| format!("{}: {}", if m.role == "user" { "You" } else { "AI" }, m.content)).collect::<Vec<_>>().join("\n\n")
        } else if let Some(t) = claude_transcript(core, id) {
            t
        } else {
            screen_text(core, id)
        }
    };
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// A chat view's messages, from the end of its log (days of use make it big). Kept until it grows.
fn structured_text(core: &Core, id: &str, n: usize) -> String {
    static LAST: Mutex<Option<(PathBuf, u64, String)>> = Mutex::new(None);
    let path = core.structured_path(id);
    let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let kept = lock(&LAST).as_ref().filter(|(p, l, _)| *p == path && *l == len).map(|x| x.2.clone());
    let text = kept.unwrap_or_else(|| {
        let t = log_messages(&path).unwrap_or_default();
        *lock(&LAST) = Some((path, len, t.clone()));
        t
    });
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// What a terminal chat shows, to read on a phone. Kept until there's new output: the phone asks every few seconds.
fn screen_text(core: &Core, id: &str) -> String {
    static LAST: Mutex<Option<(String, u64, String)>> = Mutex::new(None);
    let end = core.sessions.end(id);
    if let Some((i, e, t)) = &*lock(&LAST) {
        if i == id && *e == end {
            return t.clone();
        }
    }
    let Some(out) = core.sessions.output(id) else { return String::new() };
    let agent = {
        let db = lock(&core.db);
        db.chats.iter().find(|c| c.id == id).and_then(|c| db.profiles.iter().find(|p| p.id == c.profile_id)).is_some_and(|p| p.agent != "shell" && p.agent != "ssh")
    };
    let end = out.start + out.data.len() as u64;
    let text = crate::screen::readable(&crate::screen::replay(&out), agent);
    *lock(&LAST) = Some((id.into(), end, text.clone()));
    text
}

/// How much of a log's end the phone reads (logs can be over 100 MB), and how far back it goes when
/// that was nearly all tool output.
const LOG_TAIL: u64 = 8 * 1024 * 1024;
const LOG_FAR: u64 = 48 * 1024 * 1024;

/// A log's last messages.
fn log_messages(path: &std::path::Path) -> Option<String> {
    let read = |max| Some(messages(crate::replay::tail(path, max)?.lines()));
    let out = read(LOG_TAIL)?;
    if out.lines().count() < 200 && std::fs::metadata(path).is_ok_and(|m| m.len() > LOG_TAIL) {
        return read(LOG_FAR);
    }
    Some(out)
}

/// A terminal Claude chat's own transcript (Claude's .jsonl, named in its hook input), as messages.
/// Far more readable on a phone than the screen, which Claude draws with cursor moves.
fn claude_transcript(core: &Core, id: &str) -> Option<String> {
    let named = std::fs::read_to_string(core.hooks.stop_for(id)).ok().and_then(|raw| {
        let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
        Some(PathBuf::from(v.get("transcript_path")?.as_str()?))
    });
    // During a chat's first turn no hook has named it yet: find it by the session.
    let path = named.or_else(|| {
        let (p, session) = {
            let db = lock(&core.db);
            let c = db.chats.iter().find(|c| c.id == id)?;
            (db.profiles.iter().find(|p| p.id == c.profile_id && p.agent == "claude")?.clone(), c.agent_session.clone()?)
        };
        crate::replay::find_log(&p, &session)
    })?;
    // Only ever a Claude session log, never another file a hook input might name.
    if path.extension()? != "jsonl" || !path.components().any(|c| c.as_os_str() == "projects") {
        return None;
    }
    // Kept until the log grows: the phone asks every few seconds.
    static LAST: Mutex<Option<(PathBuf, u64, String)>> = Mutex::new(None);
    let len = std::fs::metadata(&path).ok()?.len();
    if let Some((p, l, t)) = &*lock(&LAST) {
        if *p == path && *l == len {
            return (!t.is_empty()).then(|| t.clone());
        }
    }
    let out = log_messages(&path)?;
    *lock(&LAST) = Some((path, len, out.clone()));
    (!out.is_empty()).then_some(out)
}

/// Events as messages with a blank line between them, which is how the phone tells them apart.
fn messages<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut out: Vec<String> = vec![];
    for m in lines.filter_map(structured_line).filter_map(|l| phone_text(&l)) {
        if out.last() != Some(&m) {
            out.push(m);
        }
    }
    out.join("\n\n")
}

/// A message for the phone: tool calls ([Bash], [Read]…) and runs of blank lines dropped.
fn phone_text(msg: &str) -> Option<String> {
    let who = ["You: ", "Claude: ", "AI: "].into_iter().find(|w| msg.starts_with(w)).unwrap_or("");
    let mut out: Vec<&str> = vec![];
    for l in msg[who.len()..].lines() {
        let t = l.trim();
        let tool = t.len() > 2 && t.starts_with('[') && t.ends_with(']') && t[1..t.len() - 1].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-');
        if tool || (t.is_empty() && out.last().is_none_or(|x| x.trim().is_empty())) {
            continue;
        }
        out.push(l.trim_end());
    }
    let s = out.join("\n");
    let s = s.trim();
    (!s.is_empty()).then(|| format!("{who}{s}"))
}

/// What you typed, without the notes Claude Code adds to it for the model.
fn typed(text: &str) -> String {
    let between = |s: &str, tag: &str| Some(s.split_once(&format!("<{tag}>"))?.1.split_once(&format!("</{tag}>"))?.0.trim().to_string());
    if let Some(cmd) = between(text, "command-name") {
        return format!("{cmd} {}", between(text, "command-args").unwrap_or_default()).trim().to_string();
    }
    let mut s = text.to_string();
    for tag in ["system-reminder", "task-notification", "local-command-caveat", "local-command-stdout", "local-command-stderr", "command-message", "bash-stdout", "bash-stderr"] {
        while let Some(a) = s.find(&format!("<{tag}>")) {
            let end = format!("</{tag}>");
            let b = s[a..].find(&end).map_or(s.len(), |i| a + i + end.len());
            s.replace_range(a..b, "");
        }
    }
    let t = s.trim();
    if t.starts_with("[Request interrupted by user") || t.starts_with("Caveat: The messages below") {
        return String::new();
    }
    t.to_string()
}

/// Readable text from one stream-json event (user and assistant text, tool calls).
fn structured_line(line: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let kind = v.get("type")?.as_str()?;
    if kind == "corral_user" {
        return v.get("text")?.as_str().map(|t| format!("You: {t}"));
    }
    if kind != "assistant" && kind != "user" {
        return None;
    }
    // Notes to the model, a subagent's own talk, and the summary Claude writes itself when a chat gets long.
    let set = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    if ["isMeta", "isSidechain", "isCompactSummary", "isVisibleInTranscriptOnly"].into_iter().any(set) || v.get("parent_tool_use_id").is_some_and(|p| p.is_string()) {
        return None;
    }
    let user = kind == "user";
    let content = v.get("message")?.get("content")?;
    let say = |s: &str| if user { typed(s) } else { s.to_string() };
    let parts: Vec<String> = match content {
        serde_json::Value::String(s) => vec![say(s)],
        serde_json::Value::Array(a) => a
            .iter()
            .filter_map(|b| match b.get("type")?.as_str()? {
                "text" => b.get("text")?.as_str().map(say),
                "tool_use" => Some(format!("[{}]", b.get("name")?.as_str()?)),
                _ => None,
            })
            .filter(|s| !s.trim().is_empty())
            .collect(),
        _ => vec![],
    };
    let s = parts.join("\n");
    (!s.trim().is_empty()).then(|| format!("{}: {}", if user { "You" } else { "Claude" }, s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_check() {
        let t = new_token();
        assert_eq!(t.len(), 64);
        assert_ne!(t, new_token());
        assert!(ct_eq(&t, &t.clone()));
        assert!(!ct_eq(&t, &new_token()));
        assert!(!ct_eq(&t, &t[..63]));
        assert!(!ct_eq("", ""), "empty never matches");
    }

    #[test]
    fn phone_drops_tools() {
        assert_eq!(phone_text("Claude: [Bash]"), None);
        assert_eq!(phone_text("Claude: [Bash]\nDone."), Some("Claude: Done.".into()), "still says who");
        assert_eq!(phone_text("Claude: Done.\n[Read]\n\n\n\nAll good."), Some("Claude: Done.\n\nAll good.".into()));
    }

    /// Counts what's left in a real log, without showing it: LOG=file cargo test -p corral-core real_log -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_log() {
        let Ok(f) = std::env::var("LOG") else { return };
        let t = std::time::Instant::now();
        let out = log_messages(std::path::Path::new(&f)).unwrap();
        let msgs: Vec<&str> = out.split("\n\n").collect();
        println!("{} blocks, {} chars, {:?}", msgs.len(), out.len(), t.elapsed());
        println!("back to back repeats: {}", msgs.windows(2).filter(|w| w[0] == w[1]).count());
        for k in ["<system-reminder>", "<task-notification>", "<command-name>", "<local-command", "[Request interrupted", "This session is being continued", "Caveat: The messages"] {
            println!("{k}: {}", out.matches(k).count());
        }
    }

    #[test]
    fn phone_messages() {
        let log = [
            r#"{"type":"user","message":{"content":"Fix it<system-reminder>secret note</system-reminder>"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Found it."}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Found it."}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"subagent"}]}}"#,
            r#"{"type":"user","isCompactSummary":true,"message":{"content":"This session is being continued"}}"#,
            r#"{"type":"user","message":{"content":"<task-notification>done</task-notification>"}}"#,
            r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
            r#"{"type":"user","message":{"content":"<command-message>model</command-message><command-name>/model</command-name><command-args>opus</command-args>"}}"#,
            r#"{"type":"corral_user","text":"Thanks"}"#,
        ];
        assert_eq!(messages(log.into_iter()), "You: Fix it\n\nClaude: Found it.\n\nYou: /model opus\n\nYou: Thanks");
        assert_eq!(typed("a <system-reminder>never closed"), "a");
    }

    #[test]
    fn rate_limit() {
        let mut l = Limiter::default();
        for _ in 0..MAX_FAILS {
            assert!(!l.blocked("1.2.3.4", 1000));
            l.fail("1.2.3.4", 1000);
        }
        assert!(l.blocked("1.2.3.4", 2000));
        assert!(!l.blocked("5.6.7.8", 2000), "other clients unaffected");
        assert!(!l.blocked("1.2.3.4", 1000 + WINDOW_MS), "window expires");
    }

    #[test]
    fn binds_and_hosts() {
        for b in ["0.0.0.0", "::", "nope", "192.168.1.20", "10.0.0.2", "100.10.0.1", "fe80::1", "fd00::1"] {
            assert!(!valid_bind(b), "{b}");
        }
        for b in ["127.0.0.1", "::1", "100.101.102.103", "fd7a:115c:a1e0::1"] {
            assert!(valid_bind(b), "{b}");
        }
        assert!(host_ok("127.0.0.1:7428", "127.0.0.1", 7428) && host_ok("localhost:7428", "127.0.0.1", 7428));
        assert!(!host_ok("evil.example:7428", "127.0.0.1", 7428), "DNS rebinding host refused");
        assert!(!host_ok("100.1.2.3:7428", "127.0.0.1", 7428));
    }

    /// The server is one global: tests that start it take turns.
    pub(crate) fn serial() -> std::sync::MutexGuard<'static, ()> {
        static L: Mutex<()> = Mutex::new(());
        lock(&L)
    }

    #[test]
    fn the_phone_link_comes_back_by_itself() {
        use std::io::Write;
        let _s = serial();
        let dir = std::env::temp_dir().join(format!("corral-remote-back-{}", std::process::id()));
        let core = Arc::new(Core::open(dir.clone()).unwrap());
        let up = |want: bool| {
            for _ in 0..100 {
                if lock(global()).up() == want {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            false
        };
        // Something else has the address, like Tailscale not being up yet.
        let taken = std::net::TcpListener::bind("127.0.0.1:47441").unwrap();
        assert!(configure(&core, true, "127.0.0.1", 47_441).is_err());
        assert!(!lock(global()).up());
        drop(taken);
        assert!(up(true), "tried again");
        assert!(lock(global()).error.is_none());
        // The server thread ended under it.
        if let Some(r) = &lock(global()).running {
            r.stop.store(true, Ordering::Relaxed);
        }
        assert!(up(false) || up(true));
        std::thread::sleep(std::time::Duration::from_millis(800));
        assert!(up(true), "started again");

        // Two phones vanish halfway through sending: pairing's two places are given up in the end.
        let half = || {
            let mut s = std::net::TcpStream::connect("127.0.0.1:47441").unwrap();
            s.write_all(b"POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1:47441\r\nX-Corral: 1\r\nContent-Type: application/json\r\nContent-Length: 5000\r\n\r\n{").unwrap();
            s
        };
        let _gone = (half(), half());
        std::thread::sleep(std::time::Duration::from_millis(400));
        let code = load(&dir).code;
        let pair = || match ureq::post("http://127.0.0.1:47441/api/pair").set("X-Corral", "1").send_json(serde_json::json!({ "code": code })) {
            Ok(r) => r,
            Err(e) => e.into_response().unwrap(),
        };
        assert_eq!(pair().status(), 503);
        std::thread::sleep(std::time::Duration::from_millis(2600));
        let cookie = pair().header("Set-Cookie").unwrap().to_string();
        // Every look renews the phone's 30 days.
        let state = ureq::get("http://127.0.0.1:47441/api/state").set("Cookie", cookie.split(';').next().unwrap()).call().unwrap();
        assert_eq!(state.header("Set-Cookie"), Some(cookie.as_str()));
        // Turned off stays off.
        configure(&core, false, "127.0.0.1", 47_441).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(700));
        assert!(!lock(global()).up());
        stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pairing_over_http() {
        let _s = serial();
        let dir = std::env::temp_dir().join(format!("corral-remote-{}", std::process::id()));
        let core = Arc::new(Core::open(dir.clone()).unwrap());
        configure(&core, true, "127.0.0.1", 47_428).unwrap();
        let code = load(&dir).code;
        let base = "http://127.0.0.1:47428";
        assert_eq!(ureq::get(&format!("{base}/api/state")).call().unwrap_err().into_response().unwrap().status(), 401);
        let bad = ureq::post(&format!("{base}/api/pair")).set("X-Corral", "1").send_json(serde_json::json!({ "code": "nope" }));
        assert_eq!(bad.unwrap_err().into_response().unwrap().status(), 401);
        let ok = ureq::post(&format!("{base}/api/pair")).set("X-Corral", "1").send_json(serde_json::json!({ "code": code })).unwrap();
        let set = ok.header("Set-Cookie").unwrap().to_string();
        assert!(set.contains("HttpOnly"));
        let cookie = set.split(';').next().unwrap().to_string();
        assert_ne!(load(&dir).code, code, "code is single use");
        let st: serde_json::Value = ureq::get(&format!("{base}/api/state")).set("Cookie", &cookie).call().unwrap().into_json().unwrap();
        assert!(st.get("chats").is_some());
        let status = core.remote_status();
        assert_eq!(status.devices.len(), 1);
        assert!(!serde_json::to_string(&status).unwrap().contains(&cookie[COOKIE.len() + 1..]), "secret never leaves");
        stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Manual check: serves the phone page with a demo chat for two minutes.
    ///   cargo test -p corral-core phone_page_demo -- --ignored --nocapture
    #[test]
    #[ignore]
    fn phone_page_demo() {
        let dir = std::env::temp_dir().join(format!("corral-phone-demo-{}", std::process::id()));
        let core = Arc::new(Core::open(dir.clone()).unwrap());
        let p = core.snapshot().profiles[0].clone();
        let _ = core.create_chat(&p.id, dir.to_str().unwrap(), false, None);
        configure(&core, true, "127.0.0.1", 47_429).unwrap();
        println!("PAIR http://127.0.0.1:47429/#pair={}", load(&dir).code);
        std::thread::sleep(std::time::Duration::from_secs(120));
    }
}
