//! What your Claude chats publish as artifacts, kept as files on this Mac. claude.ai won't let its
//! pages be shown inside another app, and an agent soon writes over the files it published from, so
//! Corral keeps its own copy. Design studio and the phone show that copy: no sign-in, no other tab.
//! Claude Design canvases (`project/canvas.json` and a `.dc.html` per screen) are drawn by
//! `canvas/support.js`.
use crate::{now_ms, Core};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_ALL: u64 = 96 * 1024 * 1024;
const MAX_KEPT: usize = 80;

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

const META: &str = ".corral.json";
const PAGE: &str = "index.html";
const INDEX: &str = "project/canvas.json";
/// The page that shows every screen of a canvas.
pub const ALL: &str = "project/__all";

// ---- reading a chat's log -------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Src {
    File(PathBuf),
    Text(String),
    Edits(Vec<(String, String)>),
    Gone,
}

/// One artifact as the log tells it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Found {
    pub url: String,
    pub title: Option<String>,
    /// What was sent for each of its files, in order, and when.
    sent: Vec<(String, Src, u64)>,
    /// Uploaded pictures and fonts: their id on the page, and the file.
    blobs: Vec<(String, PathBuf)>,
    at: u64,
}

impl Found {
    /// The page file it was made from.
    pub fn page(&self) -> Option<&Path> {
        self.sent.iter().rev().find_map(|(a, s, _)| match s { Src::File(p) if a == PAGE => Some(p.as_path()), _ => None })
    }
}

/// A publish or upload whose answer hasn't come yet.
#[derive(Clone, Debug, Default)]
struct Use {
    title: Option<String>,
    slug: Option<String>,
    files: Vec<(String, Src)>,
    uploads: Vec<PathBuf>,
}

/// Follows one log: each new piece of it adds to what's found.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scan {
    uses: HashMap<String, Use>,
    /// An artifact's slug → its address. The upload tool only names the slug.
    urls: HashMap<String, String>,
    pub found: Vec<Found>,
    /// Stands in for the time in logs that have none: when the log was started, then one more per line.
    line: u64,
}

fn input_use(name: &str, i: &Value) -> Option<Use> {
    let s = |k: &str| i[k].as_str().map(str::to_string);
    let tool = name.rsplit("__").next().unwrap_or(name);
    let act = if name == "Artifact" { i["action"].as_str().unwrap_or("publish") } else if name.contains("rtifact") { tool } else { return None };
    let mut u = Use { title: s("title"), slug: s("slug").or_else(|| artifact_key(i["url"].as_str()?)), ..Default::default() };
    // Files come as a list ({as, path}), or as a map from the page's path to one under `root`.
    let root = PathBuf::from(i["root"].as_str().unwrap_or(""));
    let mut paths: Vec<(String, Option<PathBuf>)> = vec![];
    match &i["files"] {
        Value::Array(a) => paths.extend(a.iter().filter_map(|f| match f {
            Value::String(p) => Some((String::new(), Some(PathBuf::from(p)))),
            _ => Some((f["as"].as_str().unwrap_or("").to_string(), Some(PathBuf::from(f["path"].as_str()?)))),
        })),
        Value::Object(m) => paths.extend(m.iter().filter(|(_, v)| v.is_null() || v.is_string()).map(|(k, v)| (k.clone(), v.as_str().map(|p| root.join(p))))),
        _ => {}
    }
    if act.contains("upload") {
        u.uploads = s("file_path").into_iter().map(PathBuf::from).chain(paths.into_iter().filter_map(|(_, p)| p)).collect();
        return Some(u);
    }
    if !matches!(act, "publish" | "create" | "update" | "publish_files" | "publish_version" | "edit_version" | "create_from_type") {
        return None;
    }
    if let Some(p) = s("file_path").map(PathBuf::from) {
        // With a root, the page's path is the one under it; alone, it's the page itself.
        let under = i["root"].as_str().and_then(|_| p.strip_prefix(&root).ok()).map(|r| r.to_string_lossy().into_owned());
        u.files.push((under.unwrap_or_else(|| PAGE.into()), Src::File(p)));
    }
    u.files.extend(paths.into_iter().filter(|(a, _)| !a.is_empty()).map(|(a, p)| (a, p.map_or(Src::Gone, Src::File))));
    u.files.extend(i["remove"].as_array().into_iter().flatten().filter_map(|r| Some((r.as_str()?.to_string(), Src::Gone))));
    if let Some(t) = s("content").filter(|_| act == "publish_version") {
        u.files.push((PAGE.into(), Src::Text(t)));
    }
    if let Some(e) = i["edits"].as_array() {
        let e = e.iter().filter_map(|x| Some((x["old_text"].as_str()?.to_string(), x["new_text"].as_str()?.to_string()))).collect();
        u.files.push((s("path").unwrap_or_else(|| PAGE.into()), Src::Edits(e)));
    }
    if u.title.is_none() {
        u.title = u.files.iter().find_map(|(a, f)| match f { Src::File(p) if a == PAGE => p.file_stem().map(|n| n.to_string_lossy().into_owned()), _ => None });
    }
    Some(u)
}

impl Scan {
    fn add(&mut self, url: String, title: Option<String>) -> &mut Found {
        // Newest last. Published again: it moves up and keeps what's known.
        let mut f = self.found.iter().position(|f| f.url == url).map(|i| self.found.remove(i)).unwrap_or_default();
        f.url = url;
        f.title = title.or(f.title);
        self.found.push(f);
        self.found.last_mut().expect("just added")
    }

    pub fn feed(&mut self, line: &str) {
        self.line += 1;
        if !line.contains("rtifact") && (self.uses.is_empty() || !line.contains("tool_result")) {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        let assistant = v["type"] == "assistant";
        let at = v["timestamp"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp_millis().max(0) as u64).unwrap_or(self.line);
        for part in v.pointer("/message/content").and_then(|c| c.as_array()).into_iter().flatten() {
            match part["type"].as_str() {
                Some("text") if assistant => {
                    for (u, t) in crate::replay::artifact_links(part["text"].as_str().unwrap_or("")) {
                        self.add(u, t);
                    }
                }
                Some("tool_use") => {
                    if let Some(u) = input_use(part["name"].as_str().unwrap_or(""), &part["input"]) {
                        self.uses.insert(part["id"].as_str().unwrap_or("").to_string(), u);
                    }
                }
                Some("tool_result") => {
                    let Some(u) = self.uses.remove(part["tool_use_id"].as_str().unwrap_or("")) else { continue };
                    if part["is_error"] == true {
                        continue;
                    }
                    let body = match &part["content"] {
                        Value::String(s) => s.clone(),
                        Value::Array(a) => a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
                        _ => continue,
                    };
                    self.answered(u, &body, at);
                }
                _ => {}
            }
        }
    }

    fn answered(&mut self, u: Use, body: &str, at: u64) {
        // The tool answers with an object first, and notes for Claude after it.
        let said = serde_json::Deserializer::from_str(body).into_iter::<Value>().next().and_then(Result::ok).unwrap_or(Value::Null);
        let known = u.slug.as_ref().and_then(|s| self.urls.get(s).cloned());
        let url = said["url"].as_str().and_then(|s| crate::replay::artifact_links(s).into_iter().next()).or_else(|| crate::replay::artifact_links(body).into_iter().next()).map(|(u, _)| u);
        if !u.uploads.is_empty() {
            let Some(url) = known.or(url) else { return };
            let ids: Vec<String> = match said["assets"].as_array() {
                Some(a) => a.iter().filter_map(|x| blob_id(x["url"].as_str()?)).collect(),
                None => blob_id(body).into_iter().collect(),
            };
            // Told apart only by their order, so a count that differs says nothing.
            if ids.len() == u.uploads.len() {
                let f = self.add(url, None);
                f.blobs.extend(ids.into_iter().zip(u.uploads));
            }
            return;
        }
        let Some(url) = url.or(known) else { return };
        for slug in [u.slug, said["slug"].as_str().map(str::to_string)].into_iter().flatten() {
            self.urls.insert(slug, url.clone());
        }
        let f = self.add(url, u.title.or_else(|| said["title"].as_str().map(str::to_string)));
        f.at = at;
        f.sent.extend(u.files.into_iter().map(|(a, s)| (a, s, at)));
    }
}

/// The id in `/_blob/<id>`.
fn blob_id(s: &str) -> Option<String> {
    let id: String = s[s.find("/_blob/")? + 7..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    (id.len() >= 8).then_some(id)
}

/// An artifact's name on disk, from its address.
pub fn artifact_key(url: &str) -> Option<String> {
    let last = url.split(['?', '#']).next()?.trim_end_matches('/').rsplit('/').next()?;
    (safe_key(last)).then(|| last.to_string())
}

fn safe_key(k: &str) -> bool {
    (8..=80).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

type Cache = HashMap<PathBuf, (SystemTime, u64, Scan)>;
static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);

/// The artifacts in a log, oldest first. Only what was added since last time is read.
pub(crate) fn follow(path: &Path) -> Vec<Found> {
    use std::io::{BufRead, Seek, SeekFrom};
    let Ok(m) = std::fs::metadata(path) else { return vec![] };
    let mtime = m.modified().unwrap_or(UNIX_EPOCH);
    let mut cache = lock(&CACHE);
    let e = cache.get_or_insert_with(Default::default).entry(path.to_path_buf()).or_insert((UNIX_EPOCH, 0, Scan::default()));
    if e.0 == mtime && e.1 > 0 {
        return e.2.found.clone();
    }
    // Shorter than before: rewritten, so start over.
    if m.len() < e.1 {
        *e = (UNIX_EPOCH, 0, Scan::default());
    }
    if e.1 == 0 {
        e.2.line = m.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    }
    let Ok(mut f) = std::fs::File::open(path) else { return e.2.found.clone() };
    if f.seek(SeekFrom::Start(e.1)).is_err() {
        return e.2.found.clone();
    }
    let mut r = std::io::BufReader::with_capacity(1 << 20, f);
    let mut line = vec![];
    // A line still being written is read again next time.
    while matches!(r.read_until(b'\n', &mut line), Ok(n) if n > 0) && line.ends_with(b"\n") {
        e.1 += line.len() as u64;
        e.2.feed(&String::from_utf8_lossy(&line));
        line.clear();
    }
    e.0 = mtime;
    e.2.found.clone()
}

// ---- the copies -----------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Meta {
    url: String,
    title: String,
    chat_id: String,
    /// When it last changed here, ms.
    at: u64,
    /// Each file: when it was sent, and the file it came from.
    files: BTreeMap<String, (u64, String)>,
    blobs: BTreeMap<String, String>,
}

/// One screen to look at and choose. No size of its own: it's a page, as wide as you make it.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    pub file: String,
    pub title: String,
    pub w: u32,
    pub h: u32,
    pub page: String,
    /// The chat's own file while it still is this screen, else Corral's copy.
    pub path: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Part {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Note {
    pub page: String,
    pub text: String,
    pub title: bool,
}

/// An artifact Corral can show by itself.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub key: String,
    pub url: String,
    pub title: String,
    pub chat_id: String,
    pub chat: String,
    pub profile_id: String,
    pub account: String,
    pub model: Option<String>,
    pub at: u64,
    /// Several screens on a canvas, not one page.
    pub canvas: bool,
    /// Parts of it only work on claude.ai: saved data, connectors.
    pub live: bool,
    /// Screens whose file was gone before Corral could keep it.
    pub missing: usize,
    pub pages: Vec<Part>,
    pub boards: Vec<Screen>,
    pub notes: Vec<Note>,
}

/// A place inside an artifact's folder: plain names only, and a kind of file a page can use.
fn inside(root: &Path, name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    let plain = !name.is_empty() && name.len() < 300 && !name.contains('\\') && p.components().all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().starts_with('.')));
    (plain && mime(p).is_some()).then(|| root.join(p))
}

fn put(to: &Path, bytes: &[u8]) -> bool {
    let Some(dir) = to.parent() else { return false };
    let tmp = dir.join(format!(".{}.tmp", crate::new_id()));
    let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, to).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

/// Is this a file a page is made of? A log can name any file at all, and what's copied can be read by the
/// page beside it: never keys, settings or what other apps keep. Links are followed before asking.
fn fit(f: &Path) -> bool {
    let parts: Vec<_> = f.components().map(|c| c.as_os_str().to_string_lossy()).collect();
    let next = |i: usize| parts.get(i + 1).map(|s| s.as_ref());
    let private = parts.iter().enumerate().any(|(i, p)| (p.starts_with('.') && !(p == ".claude" && next(i) == Some("worktrees"))) || (p == "Library" && !matches!(next(i), Some("Mobile Documents" | "CloudStorage"))));
    !private && (mime(f).is_some() || f.extension().is_some_and(|e| ["md", "txt", "csv"].iter().any(|x| e.eq_ignore_ascii_case(x))))
}

fn take(from: &Path) -> Option<Vec<u8>> {
    let f = from.is_absolute().then(|| from.canonicalize().ok())??;
    let m = std::fs::metadata(&f).ok()?;
    (fit(&f) && m.is_file() && m.len() <= MAX_FILE).then(|| std::fs::read(f).ok())?
}

fn load(dir: &Path) -> Meta {
    std::fs::read(dir.join(META)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Brings one artifact's copy up to date. `later`: files another artifact was published from since.
fn keep(root: &Path, f: &Found, chat_id: &str, later: &HashMap<&Path, u64>) {
    let Some(key) = artifact_key(&f.url) else { return };
    let dir = root.join(&key);
    let mut m = load(&dir);
    let was = serde_json::to_string(&m).unwrap_or_default();
    let mut size: u64 = m.files.keys().filter_map(|n| std::fs::metadata(dir.join(n)).ok()).map(|x| x.len()).sum();
    let mut changed = false;
    // Only the newest whole file counts, and the edits after it.
    for (name, src, at) in &f.sent {
        if m.files.get(name).is_some_and(|(t, _)| t >= at) {
            continue;
        }
        let Some(to) = inside(&dir, name) else { continue };
        let newer = |s: &Src| f.sent.iter().any(|(n, x, t)| n == name && t > at && !matches!(x, Src::Edits(_)) && std::mem::discriminant(x) == std::mem::discriminant(s));
        let bytes = match src {
            Src::File(_) if newer(src) => continue,
            // Since written over for something else: that isn't this design any more.
            Src::File(p) if later.get(p.as_path()).is_some_and(|t| t > at) => continue,
            Src::File(p) => take(p),
            Src::Text(t) => Some(t.clone().into_bytes()),
            Src::Edits(e) => std::fs::read_to_string(&to).ok().map(|t| e.iter().fold(t, |t, (old, new)| t.replacen(old.as_str(), new, 1)).into_bytes()),
            Src::Gone => {
                let _ = std::fs::remove_file(&to);
                changed |= m.files.remove(name).is_some();
                continue;
            }
        };
        let Some(b) = bytes else { continue };
        size += b.len() as u64;
        if size > MAX_ALL || !put(&to, &b) {
            continue;
        }
        let from = if let Src::File(p) = src { p.to_string_lossy().into_owned() } else { String::new() };
        m.files.insert(name.clone(), (*at, from));
        changed = true;
    }
    for (id, from) in &f.blobs {
        if m.blobs.contains_key(id) {
            continue;
        }
        let name = format!("_blob/{id}.{}", from.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default());
        if let Some(b) = inside(&dir, &name).zip(take(from)).filter(|(to, b)| size + (b.len() as u64) <= MAX_ALL && put(to, b)).map(|(_, b)| b) {
            size += b.len() as u64;
            m.blobs.insert(id.clone(), name);
            changed = true;
        }
    }
    if m.files.is_empty() {
        return;
    }
    m.url = f.url.clone();
    m.chat_id = chat_id.into();
    if let Some(t) = &f.title {
        m.title = t.clone();
    }
    if changed {
        m.at = if f.at > 0 { f.at } else { now_ms() };
    }
    let now = serde_json::to_string(&m).unwrap_or_default();
    if now != was {
        put(&dir.join(META), now.as_bytes());
    }
}

/// When each file was last sent for an artifact other than this one.
fn later<'a>(all: &'a [Found], this: &Found) -> HashMap<&'a Path, u64> {
    let mut out: HashMap<&Path, u64> = HashMap::new();
    for (_, s, at) in all.iter().filter(|o| o.url != this.url).flat_map(|o| &o.sent) {
        if let Src::File(p) = s {
            let t = out.entry(p.as_path()).or_default();
            *t = (*t).max(*at);
        }
    }
    out
}

fn text(v: &Value, max: usize) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect()
}

/// The screens, parts and notes of a canvas.
fn canvas(dir: &Path, m: &Meta) -> (Vec<Part>, Vec<Screen>, Vec<Note>, usize) {
    let v: Value = std::fs::read(dir.join(INDEX)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let mut pages: Vec<Part> = v["pages"].as_array().into_iter().flatten().take(40).filter_map(|p| Some(Part { id: p["id"].as_str()?.into(), name: text(&p["name"], 80) })).collect();
    if pages.is_empty() {
        pages.push(Part { id: String::new(), name: String::new() });
    }
    let page = |x: &Value| x["page"].as_str().filter(|p| pages.iter().any(|q| q.id == *p)).unwrap_or(&pages[0].id).to_string();
    let listed = v["boards"].as_object().cloned().unwrap_or_default();
    // The order they're laid out in reads best: rows, then left to right.
    let mut names: Vec<(&String, &Value)> = listed.iter().collect();
    let place = |x: &Value| (x["y"].as_f64().unwrap_or(0.0) as i64, x["x"].as_f64().unwrap_or(0.0) as i64);
    names.sort_by_key(|(_, b)| place(b));
    let (mut boards, mut missing) = (vec![], 0);
    for (file, b) in names {
        if !inside(dir, &format!("project/{file}")).is_some_and(|p| p.is_file()) {
            missing += 1;
            continue;
        }
        let px = |k: &str, or: f64| b[k].as_f64().unwrap_or(or).clamp(40.0, 8000.0) as u32;
        let title = Some(text(&b["title"], 120)).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| file.trim_end_matches(".dc.html").to_string());
        boards.push(Screen { file: file.clone(), title, w: px("w", 1280.0), h: px("h", 800.0), page: page(b), path: String::new() });
    }
    // The canvas shows screens it doesn't list as well, apart from a design system's own.
    for file in m.files.keys().filter_map(|f| f.strip_prefix("project/")).filter(|f| f.ends_with(".dc.html") && !f.starts_with("ds/") && !listed.contains_key(*f)) {
        boards.push(Screen { file: file.into(), title: file.trim_end_matches(".dc.html").into(), w: 1280, h: 800, page: pages[0].id.clone(), path: String::new() });
    }
    // Counted in the order they're shown: one page after the other.
    boards.sort_by_key(|b: &Screen| pages.iter().position(|p| p.id == b.page));
    let mut said: Vec<&Value> = v["notes"].as_object().into_iter().flat_map(|o| o.values()).filter(|n| n["text"].as_str().is_some_and(|t| !t.trim().is_empty())).collect();
    said.sort_by_key(|n| place(n));
    let notes = said.into_iter().take(60).map(|n| Note { page: page(n), text: text(&n["text"], 2000), title: n["kind"].as_str().is_some_and(|k| k.starts_with("title")) }).collect();
    (pages, boards, notes, missing)
}

fn same(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
    size(a).is_some_and(|n| Some(n) == size(b)) && std::fs::read(a).ok() == std::fs::read(b).ok()
}

fn shown(root: &Path, key: &str) -> Option<(Kept, Meta)> {
    if !safe_key(key) {
        return None;
    }
    let dir = root.join(key);
    let m = load(&dir);
    let is_canvas = m.files.contains_key(INDEX);
    let title = if m.title.trim().is_empty() { "Untitled artifact".to_string() } else { text(&Value::from(m.title.clone()), 160) };
    let (pages, mut boards, notes, missing) = if is_canvas {
        canvas(&dir, &m)
    } else if m.files.contains_key(PAGE) {
        (vec![Part::default()], vec![Screen { file: PAGE.into(), title: title.clone(), ..Default::default() }], vec![], 0)
    } else {
        return None;
    };
    if boards.is_empty() {
        return None;
    }
    for b in &mut boards {
        let name = if is_canvas { format!("project/{}", b.file) } else { b.file.clone() };
        let copy = dir.join(&name);
        let own = m.files.get(&name).map(|(_, p)| PathBuf::from(p)).filter(|p| same(p, &copy));
        b.path = own.unwrap_or(copy).to_string_lossy().into_owned();
    }
    let live = !is_canvas && std::fs::read_to_string(dir.join(PAGE)).is_ok_and(|t| t.contains("claude.use(") || t.contains("window.claude"));
    Some((Kept { key: key.into(), url: m.url.clone(), title, chat_id: m.chat_id.clone(), at: m.at, canvas: is_canvas, live, missing, pages, boards, notes, ..Default::default() }, m))
}

/// One line, nothing invisible: this gets typed into a terminal, and an agent wrote part of it.
fn line(s: &str, max: usize) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || c == '\u{2028}' || c == '\u{2029}' { ' ' } else { c }).filter(|c| !matches!(*c as u32, 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x206f | 0xfeff | 0xe0000..=0xe007f)).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

impl Core {
    pub fn kept_root(&self) -> PathBuf {
        self.data_dir.join("artifacts")
    }

    /// The folder of one kept artifact.
    pub fn kept_dir(&self, key: &str) -> Option<PathBuf> {
        safe_key(key).then(|| self.kept_root().join(key)).filter(|d| d.is_dir())
    }

    /// Copies what this chat has published since last time.
    pub(crate) fn keep_published(&self, chat_id: &str) {
        let Some((chat, prof)) = self.auto_chat(chat_id).filter(|(_, p)| p.agent == "claude") else { return };
        let Some(log) = self.claude_log(&chat, &prof) else { return };
        let found = follow(&log);
        // Two at once would copy the same files.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = lock(&ONE);
        let root = self.kept_root();
        for f in &found {
            keep(&root, f, &chat.id, &later(&found, f));
        }
    }

    /// Every artifact Corral has a copy of, newest first.
    pub fn kept(&self) -> Vec<Kept> {
        let chats: Vec<(crate::Chat, crate::Profile)> = {
            let db = lock(&self.db);
            db.chats.iter().filter_map(|c| Some((c.clone(), db.profiles.iter().find(|p| p.id == c.profile_id)?.clone()))).collect()
        };
        for (c, _) in chats.iter().filter(|(c, p)| !c.archived && p.agent == "claude") {
            self.keep_published(&c.id);
        }
        let root = self.kept_root();
        let mut out: Vec<Kept> = std::fs::read_dir(&root).into_iter().flatten().flatten().filter_map(|e| shown(&root, &e.file_name().to_string_lossy())).map(|(k, _)| k).collect();
        out.sort_by_key(|k| std::cmp::Reverse(k.at));
        // A chat you deleted takes its copies along.
        out.retain(|k| {
            let stays = chats.is_empty() || chats.iter().any(|(c, _)| c.id == k.chat_id);
            if !stays {
                let _ = std::fs::remove_dir_all(root.join(&k.key));
            }
            stays
        });
        out.retain(|k| chats.iter().any(|(c, _)| c.id == k.chat_id && !c.archived));
        out.truncate(MAX_KEPT);
        let mut models: HashMap<String, Option<String>> = HashMap::new();
        for k in &mut out {
            if let Some((c, p)) = chats.iter().find(|(c, _)| c.id == k.chat_id) {
                (k.chat, k.profile_id, k.account) = (c.title.clone(), p.id.clone(), p.name.clone());
                k.model = models.entry(c.id.clone()).or_insert_with(|| self.chat_model_name(&c.id)).clone();
            }
        }
        out
    }

    /// One artifact, with whatever its chat has published since.
    pub fn kept_one(&self, key: &str) -> Result<Kept, String> {
        let gone = "Corral has no copy of that design any more.";
        let root = self.kept_root();
        let chat = shown(&root, key).ok_or(gone)?.0.chat_id;
        self.keep_published(&chat);
        let mut k = shown(&root, key).ok_or(gone)?.0;
        if let Some((c, p)) = self.auto_chat(&chat) {
            (k.chat, k.profile_id, k.account, k.model) = (c.title, p.id, p.name, self.chat_model_name(&chat));
        }
        Ok(k)
    }

    /// The files artifacts were published from.
    pub(crate) fn published_from(&self) -> HashSet<String> {
        std::fs::read_dir(self.kept_root()).into_iter().flatten().flatten().flat_map(|e| load(&e.path()).files.into_values().map(|(_, p)| p)).collect()
    }

    /// What to tell a chat about the screens you chose.
    pub fn kept_message(&self, key: &str, files: &[String], note: &str) -> Result<String, String> {
        let root = self.kept_root();
        let (k, _) = shown(&root, key).ok_or("Corral has no copy of that design any more.")?;
        let picked: Vec<&Screen> = k.boards.iter().filter(|b| files.contains(&b.file)).collect();
        if picked.is_empty() {
            return Err("Choose a design first.".into());
        }
        // Names come from the artifact: short, and with no quotes to end the ones around them.
        let name = |s: &str| line(s, 60).replace(['“', '”', '"'], "'");
        let each: Vec<String> = picked.iter().map(|b| format!("“{}” ({})", name(&b.title), line(&b.path, 400))).collect();
        let what = if picked.len() == 1 { format!("I picked {}", each[0]) } else { format!("I picked these designs: {}", each.join(", ")) };
        let from = if k.canvas || picked[0].title != k.title { format!(" from the artifact “{}”", name(&k.title)) } else { String::new() };
        let note = line(note, 2000);
        let end = if note.is_empty() { String::new() } else { format!(" {note}{}", if note.ends_with(['.', '!', '?', '…']) { "" } else { "." }) };
        Ok(format!("{what}{from}.{end} Build {} in this project: match the look and layout using the project's own components and styles, don't paste it in as is.", if picked.len() == 1 { "it" } else { "them" }))
    }
}

// ---- showing the files ------------------------------------------------------------------

/// A page may come from anyone, and it can read the web files beside it. So it can show itself but
/// send nothing out: other sites are limited to the font and script hosts Claude's artifacts use.
pub const PAGE_POLICY: &str = "default-src 'self' 'unsafe-inline' 'unsafe-eval' data: blob: https://fonts.googleapis.com https://fonts.gstatic.com https://cdn.jsdelivr.net https://cdnjs.cloudflare.com https://unpkg.com https://cdn.tailwindcss.com https://code.jquery.com https://cdn.plot.ly; connect-src 'self' data: blob:; form-action 'self'; base-uri 'self'";

/// Goes into every frame of a page before it runs. See the file.
pub const SEAL: &str = include_str!("canvas/seal.js");

pub fn mime(p: &Path) -> Option<&'static str> {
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
pub fn resolve(root: &Path, path: &str) -> Option<(PathBuf, &'static str)> {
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

/// A file of a kept artifact, or one of the three Corral adds: the page of all screens, what draws a
/// Claude Design screen, and uploads, which pages name without their ending.
pub fn serve(root: &Path, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let rel = path.split(['?', '#']).next()?.trim_start_matches('/');
    if rel == ALL {
        let (k, _) = shown(root.parent()?, root.file_name()?.to_str()?)?;
        // Inside a script tag "<" could end it.
        let data = serde_json::json!({ "pages": k.pages, "boards": k.boards, "notes": k.notes }).to_string().replace('<', "\\u003c");
        return Some((include_str!("canvas/all.html").replacen("__DATA__", &data, 1).into_bytes(), "text/html; charset=utf-8"));
    }
    if let Some((f, m)) = resolve(root, rel) {
        return Some((std::fs::read(f).ok()?, m));
    }
    if rel == "support.js" || rel.ends_with("/support.js") {
        return Some(([include_bytes!("canvas/react.js").as_slice(), b"\n", include_bytes!("canvas/support.js")].concat(), "text/javascript; charset=utf-8"));
    }
    let (f, m) = resolve(root, load(root).blobs.get(rel.strip_prefix("_blob/")?)?)?;
    Some((std::fs::read(f).ok()?, m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_what_pages_are_made_of() {
        for ok in ["/private/tmp/claude-501/x/Main.dc.html", "/Users/me/code/app/logo.PNG", "/Users/me/app/.claude/worktrees/a/index.html", "/Users/me/Library/Mobile Documents/d/a.html", "/x/notes.md"] {
            assert!(fit(Path::new(ok)), "{ok}");
        }
        for no in ["/Users/me/.ssh/id_rsa", "/Users/me/code/.env", "/Users/me/.codex/auth.json", "/Users/me/.claude/settings.json", "/Users/me/Library/Application Support/x/tokens.json", "/Users/me/key.pem", "/etc/passwd"] {
            assert!(!fit(Path::new(no)), "{no}");
        }
        // A link that looks like a picture is what it points at.
        let d = temp();
        std::fs::write(d.join("secret.pem"), "k").unwrap();
        std::os::unix::fs::symlink(d.join("secret.pem"), d.join("a.png")).unwrap();
        assert!(take(&d.join("a.png")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("corral-kept-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }
    fn scan(log: &str) -> Vec<Found> {
        let mut s = Scan::default();
        log.lines().for_each(|l| s.feed(l));
        s.found
    }
    fn uses(id: &str, name: &str, input: Value) -> String {
        serde_json::json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }] } }).to_string()
    }
    fn says(id: &str, text: &str) -> String {
        serde_json::json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": id, "content": [{ "type": "text", "text": text }] }] } }).to_string()
    }

    #[test]
    fn finds_published_and_linked_only() {
        let log = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Artifact","input":{"action":"list"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"- Someone else https://claude.ai/artifact/LISTED12345"}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"b","name":"Artifact","input":{"file_path":"/tmp/sales-report.html"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"Published at https://claude.ai/artifact/PUBLISHED123"}]}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Here: [Launch plan](https://claude.ai/code/artifact/11111111-2222-3333-4444-555555555555). Format: https://claude.ai/artifact/<id>"}]}}
{"type":"user","message":{"content":[{"type":"text","text":"see https://claude.ai/artifact/USERPASTED99"}]}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Updated https://claude.ai/artifact/PUBLISHED123."}]}}"#;
        let got: Vec<_> = scan(log).into_iter().rev().map(|f| (f.url.clone(), f.title.clone().unwrap(), f.page().map(Path::to_path_buf))).collect();
        assert_eq!(got, vec![
            ("https://claude.ai/artifact/PUBLISHED123".to_string(), "sales-report".to_string(), Some(PathBuf::from("/tmp/sales-report.html"))),
            ("https://claude.ai/code/artifact/11111111-2222-3333-4444-555555555555".to_string(), "Launch plan".to_string(), None),
        ]);
    }

    #[test]
    fn keeps_a_canvas_and_draws_it() {
        let d = temp();
        let (w, root) = (d.join("w"), d.join("kept"));
        std::fs::create_dir_all(&w).unwrap();
        let file = |n: &str, t: &str| { std::fs::write(w.join(n), t).unwrap(); w.join(n).to_string_lossy().into_owned() };
        let index = file("canvas.json", r#"{"v":3,"pages":[{"id":"p1","name":"First"},{"id":"p2","name":"Second"}],"boards":{"B.dc.html":{"x":900,"y":0,"w":800,"h":600,"title":"Blue </script>"},"Main.dc.html":{"x":0,"y":0,"w":390,"h":844},"Gone.dc.html":{"x":0,"y":0,"w":10,"h":10},"../../x.dc.html":{"x":0,"y":0,"w":10,"h":10}},"notes":{"n":{"x":0,"y":-9,"text":"Flows","kind":"title1"}}}"#);
        let (main, blue, pic) = (file("Main.dc.html", "<x-dc>one</x-dc>"), file("B.dc.html", "<x-dc>two</x-dc>"), file("logo.png", "png"));
        let url = "https://claude.ai/artifact/aaaaaaaa-1111";
        let log = [
            uses("1", "mcp__claude-artifacts__create_from_type", serde_json::json!({ "slug": "the-type", "title": "Options" })),
            says("1", &format!("{{\"slug\":\"aaaaaaaa-1111\",\"url\":\"{url}\"}}\nNotes for Claude")),
            uses("2", "mcp__claude-artifacts__upload_asset", serde_json::json!({ "slug": "aaaaaaaa-1111", "files": [{ "path": pic }] })),
            says("2", r#"{"assets":[{"opaque_id":"0123456789abcdef","url":"/_blob/0123456789abcdef","content_type":"image/png"}]}"#),
            uses("3", "mcp__claude-artifacts__publish_files", serde_json::json!({ "slug": "aaaaaaaa-1111", "files": [{ "as": "project/canvas.json", "path": index }, { "as": "project/Main.dc.html", "path": main }, { "as": "project/B.dc.html", "path": blue }, { "as": "../out.html", "path": main }, { "as": "project/.x.html", "path": main }] })),
            says("3", &format!("{{\"slug\":\"aaaaaaaa-1111\",\"title\":\"Options\",\"url\":\"{url}\"}}")),
        ].join("\n");
        let found = scan(&log);
        assert_eq!(found.len(), 1);
        keep(&root, &found[0], "c1", &HashMap::new());
        let key = artifact_key(url).unwrap();
        let (k, _) = shown(&root, &key).unwrap();
        assert_eq!((k.title.as_str(), k.canvas, k.missing), ("Options", true, 2));
        assert_eq!(k.boards.iter().map(|b| (b.file.as_str(), b.title.as_str(), b.w, b.page.as_str())).collect::<Vec<_>>(), [("Main.dc.html", "Main", 390, "p1"), ("B.dc.html", "Blue </script>", 800, "p1")]);
        assert_eq!(k.notes, [Note { page: "p1".into(), text: "Flows".into(), title: true }]);
        assert!(!d.join("kept/out.html").exists());
        assert_eq!(k.boards[0].path, main);
        let dir = root.join(&key);
        let get = |p: &str| serve(&dir, p);
        assert_eq!(get("/_blob/0123456789abcdef").unwrap(), (b"png".to_vec(), "image/png"));
        assert_eq!(get("/project/Main.dc.html?x#y").unwrap().0, b"<x-dc>one</x-dc>");
        assert_eq!(get("/project/support.js").unwrap().1, "text/javascript; charset=utf-8");
        let all = String::from_utf8(get(&format!("/{ALL}")).unwrap().0).unwrap();
        assert!(all.contains("Blue \\u003c/script>") && !all.contains("__DATA__"));
        for p in ["/.corral.json", "/_blob/nope", "/project/../../../w/B.dc.html", "/project/Gone.dc.html"] {
            assert!(get(p).is_none(), "{p}");
        }
        // The agent cleans up, or writes over the file for its next design: the copy stays.
        std::fs::write(w.join("B.dc.html"), "something else").unwrap();
        keep(&root, &scan(&log)[0], "c1", &HashMap::new());
        assert_eq!(get("/project/B.dc.html").unwrap().0, b"<x-dc>two</x-dc>");
        assert!(shown(&root, &key).unwrap().0.boards[1].path.starts_with(&*root.to_string_lossy()), "not the file that's something else now");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn skips_a_file_written_over_for_another_artifact() {
        let d = temp();
        let (f, root) = (d.join("index.html"), d.join("kept"));
        std::fs::write(&f, "second").unwrap();
        let publish = |id: &str, slug: &str| [uses(id, "Artifact", serde_json::json!({ "file_path": f })), says(id, &format!("Published https://claude.ai/artifact/{slug}"))].join("\n");
        let found = scan(&[publish("1", "FIRST12345"), publish("2", "SECOND1234")].join("\n"));
        let later = HashMap::from([(f.as_path(), found[1].at)]);
        keep(&root, &found[0], "c", &later);
        keep(&root, &found[1], "c", &HashMap::from([(f.as_path(), found[0].at)]));
        assert!(shown(&root, "FIRST12345").is_none());
        assert_eq!(serve(&root.join("SECOND1234"), "/").unwrap().0, b"second");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn applies_edits_made_to_the_live_page() {
        let d = temp();
        let log = [
            uses("1", "mcp__x-artifacts__publish_version", serde_json::json!({ "title": "Page", "content": "<h1>Old</h1>" })),
            says("1", "https://claude.ai/artifact/EDITED12345"),
            uses("2", "mcp__x-artifacts__edit_version", serde_json::json!({ "slug": "EDITED12345", "edits": [{ "old_text": "Old", "new_text": "New" }] })),
            says("2", "https://claude.ai/artifact/EDITED12345"),
        ].join("\n");
        let f = &scan(&log)[0];
        for _ in 0..2 {
            keep(&d, f, "c", &HashMap::new());
            assert_eq!(serve(&d.join("EDITED12345"), "/index.html").unwrap().0, b"<h1>New</h1>");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Reads a real log, only when asked to: CORRAL_LOG=… CORRAL_OUT=… cargo test real_log -- --ignored
    #[test]
    #[ignore]
    fn real_log() {
        let (log, out) = (std::env::var("CORRAL_LOG").unwrap(), PathBuf::from(std::env::var("CORRAL_OUT").unwrap()));
        let t = std::time::Instant::now();
        let found = follow(Path::new(&log));
        eprintln!("read in {:?}, again in {:?}", t.elapsed(), { let t = std::time::Instant::now(); follow(Path::new(&log)); t.elapsed() });
        let mut list: Vec<Kept> = vec![];
        for f in &found {
            keep(&out, f, "c", &later(&found, f));
            let k = artifact_key(&f.url).and_then(|k| shown(&out, &k));
            // Everything as it's served, to look at in any browser.
            if let Some((k, m)) = &k {
                list.push(k.clone());
                let (dir, to) = (out.join(&k.key), out.join("served").join(&k.key));
                for p in m.files.keys().cloned().chain(m.blobs.keys().map(|b| format!("_blob/{b}"))).chain([ALL.to_string(), "project/support.js".into()]) {
                    if let Some((b, _)) = serve(&dir, &p) {
                        put(&to.join(if p == ALL { "project/__all.html" } else { &p }), &b);
                    }
                }
            }
            eprintln!("{:?} {} files sent, kept: {:?}", f.title, f.sent.len(), k.map(|(k, m)| (k.key, k.boards.len(), k.missing, m.blobs.len())));
        }
        put(&out.join("served/list.json"), &serde_json::to_vec(&list).unwrap());
    }

    #[test]
    fn serves_only_web_files_in_the_folder() {
        let d = std::env::temp_dir().join(format!("corral-canvas-{}", crate::new_id()));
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

}
