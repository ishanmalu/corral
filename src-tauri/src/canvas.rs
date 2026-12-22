//! Design studio's Canvas: your running site or an HTML file, embedded beside the studio's
//! panel with a picker drawn over it. The page can run no Corral command (`only_ours` in lib.rs).
//! It can only report what's selected, and nothing it reports reaches an agent until you press Send.
use base64::Engine;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl};

const LABEL: &str = "canvas";
pub const SCHEME: &str = "corral-page";
/// How the picker reports: a navigation to this scheme, which is always refused.
const REPORT: &str = "corral-canvas";
const PICKER: &str = include_str!("../../src/picker.js");

/// The folder of the open HTML file. Only the canvas can read it, and only web files in it.
static ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

fn root() -> std::sync::MutexGuard<'static, Option<PathBuf>> {
    ROOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn mime(p: &Path) -> Option<&'static str> {
    Some(match p.extension()?.to_str()?.to_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => return None,
    })
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A file inside `root` for this path: web files only, no hidden files, no way out through .. or links.
fn resolve(root: &Path, path: &str) -> Option<(PathBuf, &'static str)> {
    let rel = unescape(path);
    let rel = rel.trim_start_matches('/');
    let rel = if rel.is_empty() || rel.ends_with('/') { format!("{rel}index.html") } else { rel.to_string() };
    if rel.split('/').any(|p| p.starts_with('.')) {
        return None;
    }
    let f = root.join(rel).canonicalize().ok()?;
    (f.starts_with(root.canonicalize().ok()?) && f.is_file()).then_some(())?;
    let m = mime(&f)?;
    Some((f, m))
}

/// A page file may come from anyone, and it can read the web files beside it. So it can show itself
/// but send nothing out: other sites are limited to the usual font and script hosts.
const PAGE_POLICY: &str = "default-src 'self' 'unsafe-inline' 'unsafe-eval' data: blob: https://fonts.googleapis.com https://fonts.gstatic.com https://cdn.jsdelivr.net https://cdnjs.cloudflare.com https://unpkg.com https://cdn.tailwindcss.com; connect-src 'self' data: blob:; form-action 'self'; base-uri 'self'";
/// A design a model wrote: looks only.
const MADE_POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'";

const ALONE: &str = "alone";
const ALONE_PAGE: &str = "<!doctype html><meta name=viewport content='width=device-width'><style>body{margin:0;min-height:100vh;display:grid;place-items:center}svg{max-width:100%;max-height:100vh}</style>";

fn policy(body: &[u8]) -> &'static str {
    let made = corral_core::design::MADE.as_bytes();
    if body.trim_ascii_end().ends_with(made) { MADE_POLICY } else { PAGE_POLICY }
}

pub fn serve(ctx: tauri::UriSchemeContext<'_, tauri::Wry>, req: tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let reply = |code: u16, mime: &str, body: Vec<u8>| tauri::http::Response::builder().status(code).header("Content-Type", mime).header("Cache-Control", "no-store").header("X-Content-Type-Options", "nosniff").header("Content-Security-Policy", policy(&body)).body(body).unwrap_or_default();
    let found = (ctx.webview_label() == LABEL).then(|| root().clone()).flatten().and_then(|r| resolve(&r, req.uri().path()));
    match found.and_then(|(f, m)| Some((std::fs::read(f).ok()?, m))) {
        // A picture opened by itself: in a page, so its parts can be picked.
        Some((b, "image/svg+xml")) if req.uri().query() == Some(ALONE) => reply(200, "text/html; charset=utf-8", [ALONE_PAGE.as_bytes(), &b].concat()),
        Some((b, m)) => reply(200, m, b),
        None => reply(404, "text/plain", b"Not found".to_vec()),
    }
}

/// `target` is a web address or a path to an HTML file.
#[tauri::command]
pub fn canvas_open(app: AppHandle, target: String, x: f64, y: f64, w: f64, h: f64, zoom: f64) -> Result<String, String> {
    let t = target.trim();
    let web = t.starts_with("http://") || t.starts_with("https://");
    let (url, src) = if web {
        let u: tauri::Url = t.parse().map_err(|_| "That isn't a web address".to_string())?;
        (u.clone(), WebviewUrl::External(u))
    } else {
        let f = Path::new(t).canonicalize().map_err(|_| "That file isn't there".to_string())?;
        if !f.is_file() || !mime(&f).is_some_and(|m| m.starts_with("text/html") || m == "image/svg+xml") {
            return Err("Open a web address, a page file or a picture".into());
        }
        let mut u: tauri::Url = format!("{SCHEME}://localhost/").parse().map_err(|_| "Bad address".to_string())?;
        u.set_path(&f.file_name().unwrap_or_default().to_string_lossy());
        if mime(&f) == Some("image/svg+xml") {
            u.set_query(Some(ALONE));
        }
        *root() = f.parent().map(Path::to_path_buf);
        (u.clone(), WebviewUrl::CustomProtocol(u))
    };
    if web {
        *root() = None;
    }
    if let Some(wv) = app.get_webview(LABEL) {
        wv.navigate(url.clone()).map_err(|e| e.to_string())?;
        canvas_place(app, x, y, w, h, zoom)?;
        return Ok(url.to_string());
    }
    let window = app.get_window("main").ok_or("Main window missing")?;
    let nonce = corral_core::new_id();
    let script = format!(
        "(() => {{ if (window.top !== window) return;\n{}\n const start = () => {{ if (window.__corralPicker) return; const p = corralPicker(window, (m) => {{ const s = new TextEncoder().encode(JSON.stringify(m)); let b = ''; for (let i = 0; i < s.length; i += 8192) b += String.fromCharCode(...s.subarray(i, i + 8192)); location.href = '{REPORT}:{nonce},' + btoa(b); }}); Object.defineProperty(window, '__corralPicker', {{ value: p }}); p.ready(); }}; if (document.readyState === 'complete') start(); else window.addEventListener('load', start); }})();",
        PICKER.replace("export function", "function")
    );
    let sender = app.clone();
    let builder = WebviewBuilder::new(LABEL, src)
        .data_store_identifier(super::store_id("canvas"))
        .initialization_script(script)
        .on_navigation(move |u| {
            if u.scheme() == REPORT {
                let data = u.path().strip_prefix(nonce.as_str()).and_then(|p| p.strip_prefix(',')).filter(|d| d.len() < 900_000);
                let msg = data.and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
                if let Some(m) = msg {
                    let _ = sender.emit_to("main", "canvas", m);
                }
                return false;
            }
            // From a page file there's no way out to the web (an address can carry what it read).
            match u.scheme() {
                "http" | "https" => root().is_none(),
                s => matches!(s, "about" | "blob" | "data" | SCHEME),
            }
        })
        .on_new_window(|url, _| {
            if root().is_none() {
                let _ = super::open_external(url.to_string());
            }
            NewWindowResponse::Deny
        });
    let wv = window.add_child(builder, LogicalPosition::new(x, y), LogicalSize::new(w.max(1.0), h.max(1.0))).map_err(|e| e.to_string())?;
    wv.set_zoom(scale(zoom)).map_err(|e| e.to_string())?;
    Ok(url.to_string())
}

/// How much smaller than life the page is drawn, so a whole desktop screen fits the canvas.
fn scale(zoom: f64) -> f64 {
    if zoom.is_finite() { zoom.clamp(0.1, 2.0) } else { 1.0 }
}

#[tauri::command]
pub fn canvas_place(app: AppHandle, x: f64, y: f64, w: f64, h: f64, zoom: f64) -> Result<(), String> {
    let Some(wv) = app.get_webview(LABEL) else { return Ok(()) };
    wv.set_position(LogicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    wv.set_size(LogicalSize::new(w.max(1.0), h.max(1.0))).map_err(|e| e.to_string())?;
    let z = scale(zoom);
    wv.set_zoom(z).map_err(|e| e.to_string())?;
    let _ = wv.eval(format!("window.__corralPicker && window.__corralPicker.drawnAt({z})"));
    wv.show().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn canvas_hide(app: AppHandle) {
    if let Some(wv) = app.get_webview(LABEL) {
        let _ = wv.hide();
    }
}

#[tauri::command]
pub fn canvas_close(app: AppHandle) {
    if let Some(wv) = app.get_webview(LABEL) {
        let _ = wv.close();
    }
    *root() = None;
}

/// Fixed actions only; `n` is which selection.
#[tauri::command]
pub fn canvas_do(app: AppHandle, action: String, n: Option<u32>) -> Result<(), String> {
    let wv = app.get_webview(LABEL).ok_or("Open a page first")?;
    let n = n.unwrap_or(0);
    let js = match action.as_str() {
        "select" => "mode(true)".into(),
        "browse" => "mode(false)".into(),
        "clear" => "clear()".into(),
        "remove" => format!("remove({n})"),
        "show" => format!("show({n})"),
        "audit" => "audit()".into(),
        "reload" => return wv.reload().map_err(|e| e.to_string()),
        _ => return Err("Unknown action".into()),
    };
    wv.eval(format!("window.__corralPicker && window.__corralPicker.{js}")).map_err(|e| e.to_string())
}

/// Selects these elements (after a reload, or from the issue list).
#[tauri::command]
pub fn canvas_restore(app: AppHandle, selectors: Vec<String>) -> Result<(), String> {
    let wv = app.get_webview(LABEL).ok_or("Open a page first")?;
    let list = serde_json::to_string(&selectors.iter().take(40).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
    wv.eval(format!("window.__corralPicker && window.__corralPicker.restore({list})")).map_err(|e| e.to_string())
}

/// A picture of the page: all that shows, or one part. `top` scrolls there first, so an old and a
/// new picture line up.
#[derive(serde::Serialize)]
pub struct Shot {
    image: String,
    w: f64,
    h: f64,
    top: f64,
}

#[derive(serde::Deserialize)]
struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    top: f64,
    /// The page's own width, to turn its measures into the view's when it's drawn smaller.
    vw: f64,
}

#[tauri::command]
pub async fn canvas_snapshot(app: AppHandle, selector: Option<String>, top: Option<f64>) -> Result<Shot, String> {
    let wv = app.get_webview(LABEL).ok_or("Open a page first")?;
    let arg = serde_json::to_string(&selector).map_err(|e| e.to_string())?;
    let top = top.filter(|t| t.is_finite()).map(|t| t.to_string()).unwrap_or("null".into());
    let (tx, rx) = std::sync::mpsc::channel();
    wv.eval_with_callback(format!("window.__corralPicker ? window.__corralPicker.still({arg}, {top}) : null"), move |s| {
        let _ = tx.send(s);
    })
    .map_err(|e| e.to_string())?;
    let shot = tauri::async_runtime::spawn_blocking(move || {
        let wait = std::time::Duration::from_secs(6);
        let f: Frame = rx.recv_timeout(wait).ok().and_then(|s| serde_json::from_str(&s).ok()).ok_or("The page hasn't finished loading.")?;
        if !(f.w >= 1.0 && f.h >= 1.0) {
            return Err("That part isn't on screen.".to_string());
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        let (tx, rx) = std::sync::mpsc::channel();
        let (x, y, w, h) = (f.x, f.y, f.w, f.h);
        let vw = f.vw;
        wv.with_webview(move |p| snapshot(p, [x, y, w, h], vw, tx)).map_err(|e| e.to_string())?;
        let png = rx.recv_timeout(wait).ok().flatten().ok_or("Couldn't take a picture of the page.")?;
        let _ = wv.eval("window.__corralPicker && window.__corralPicker.loud()");
        Ok(Shot { image: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)), w, h, top: f.top })
    });
    shot.await.map_err(|e| e.to_string())?
}

#[cfg(target_os = "macos")]
fn snapshot(p: tauri::webview::PlatformWebview, r: [f64; 4], vw: f64, tx: std::sync::mpsc::Sender<Option<Vec<u8>>>) {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError, NSPoint, NSRect, NSSize};
    use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    // SAFETY: Tauri runs this on the main thread and `inner` is this webview's live WKWebView.
    unsafe {
        let view = &*(p.inner() as *const WKWebView);
        let k = if vw >= 1.0 { view.bounds().size.width / vw } else { 1.0 };
        let r = r.map(|v| v * k);
        let cfg = WKSnapshotConfiguration::new(mtm);
        cfg.setRect(NSRect::new(NSPoint::new(r[0], r[1]), NSSize::new(r[2], r[3])));
        let done = block2::RcBlock::new(move |img: *mut NSImage, _: *mut NSError| {
            let png = img.as_ref().and_then(|i| i.TIFFRepresentation()).and_then(|t| NSBitmapImageRep::imageRepWithData(&t)).and_then(|b| b.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()));
            let _ = tx.send(png.map(|d| d.to_vec()));
        });
        view.takeSnapshotWithConfiguration_completionHandler(Some(&cfg), &done);
    }
}

/// Any picture file (PNG, JPEG, HEIC, WebP, PDF, Photoshop…) as something the studio can show.
fn picture(path: &Path) -> Result<String, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !["png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "avif", "tif", "tiff", "bmp", "psd", "pdf", "icns"].contains(&ext.as_str()) || !path.is_file() {
        return Err("That isn't a picture Corral can open".into());
    }
    let out = std::env::temp_dir().join(format!("corral-pic-{}.jpg", corral_core::new_id()));
    let run = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "jpeg", "-s", "formatOptions", "90", "-Z", "2600"]).arg(path).arg("--out").arg(&out).output();
    let bytes = std::fs::read(&out);
    let _ = std::fs::remove_file(&out);
    run.map_err(|e| e.to_string())?;
    let b = bytes.map_err(|_| "That picture can't be read".to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
}

#[tauri::command]
pub async fn canvas_picture(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || picture(Path::new(&path))).await.map_err(|e| e.to_string())?
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    safe fn CGPreflightScreenCaptureAccess() -> bool;
    safe fn CGRequestScreenCaptureAccess() -> bool;
}

/// You click a window of any app, macOS takes the picture. `None` when you press Esc.
#[tauri::command]
pub async fn canvas_window() -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    if !CGPreflightScreenCaptureAccess() && !CGRequestScreenCaptureAccess() {
        return Err("Corral needs Screen Recording to take a picture of another app. Turn it on in System Settings › Privacy & Security, then reopen Corral.".into());
    }
    let f = std::env::temp_dir().join(format!("corral-win-{}.png", corral_core::new_id()));
    let g = f.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("/usr/sbin/screencapture").args(["-i", "-W", "-o", "-x", "-t", "png"]).arg(&g).status().map_err(|e| e.to_string())?;
        if g.is_file() { picture(&g).map(Some) } else { Ok(None) }
    })
    .await
    .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&f);
    r
}

/// Dev servers running on this Mac right now, as addresses.
#[tauri::command]
pub async fn canvas_servers() -> Vec<String> {
    let out = tauri::async_runtime::spawn_blocking(|| std::process::Command::new("/usr/sbin/lsof").args(["-nP", "-iTCP", "-sTCP:LISTEN", "-Fcn"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()).await.unwrap_or_default();
    servers(&out)
}

fn servers(lsof: &str) -> Vec<String> {
    const DEV: [&str; 12] = ["node", "bun", "deno", "python", "ruby", "php", "next", "vite", "hugo", "caddy", "webpack", "astro"];
    let mut dev = false;
    let mut ports: Vec<u16> = vec![];
    for l in lsof.lines() {
        if let Some(c) = l.strip_prefix('c') {
            let c = c.to_lowercase();
            dev = DEV.iter().any(|d| c.starts_with(d));
        } else if let Some(p) = l.strip_prefix('n').filter(|_| dev).and_then(|n| n.rsplit(':').next()).and_then(|p| p.parse().ok()) {
            if (1024..49152).contains(&p) && !ports.contains(&p) {
                ports.push(p);
            }
        }
    }
    ports.sort_unstable();
    ports.into_iter().take(12).map(|p| format!("http://localhost:{p}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_web_files_in_the_folder() {
        let d = std::env::temp_dir().join(format!("corral-canvas-{}", corral_core::new_id()));
        std::fs::create_dir_all(d.join("site/.git")).unwrap();
        for f in ["site/index.html", "site/a b.css", "site/.env.html", "site/.git/x.html", "site/notes.txt", "secret.html"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::os::unix::fs::symlink(d.join("secret.html"), d.join("site/link.html")).unwrap();
        let r = d.join("site");
        assert!(resolve(&r, "/").is_some() && resolve(&r, "/index.html").is_some());
        assert_eq!(resolve(&r, "/a%20b.css").unwrap().1, "text/css; charset=utf-8");
        for p in ["/../secret.html", "/%2e%2e/secret.html", "/link.html", "/.env.html", "/.git/x.html", "/notes.txt", "/nope.html"] {
            assert!(resolve(&r, p).is_none(), "{p}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn page_files_cant_send_anything_out() {
        assert_eq!(policy(b"<p>x</p>"), PAGE_POLICY);
        assert_eq!(policy(format!("<script>x</script>\n{}\n", corral_core::design::MADE).as_bytes()), MADE_POLICY);
        assert!(PAGE_POLICY.contains("connect-src 'self'") && !PAGE_POLICY.contains("https:;") && !MADE_POLICY.contains("script-src"));
    }

    #[test]
    fn opens_pictures_and_nothing_else() {
        assert!(picture(Path::new("icons/icon.png")).unwrap().starts_with("data:image/jpeg;base64,"));
        assert!(picture(Path::new("Cargo.toml")).is_err() && picture(Path::new("icons/none.png")).is_err());
    }

    #[test]
    fn finds_dev_servers() {
        assert_eq!(servers("p1\ncnode\nn*:5173\nn[::1]:5173\np2\ncControlCe\nn*:7000\np3\ncPython\nn127.0.0.1:8000\nn127.0.0.1:55000"), ["http://localhost:5173", "http://localhost:8000"]);
    }
}
