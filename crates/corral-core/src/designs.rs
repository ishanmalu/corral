//! The design options made in this run of Corral, shared by the Design studio and the phone.
//! Kept in memory only: a design you want to keep is saved into the project.
use crate::{design, now_ms, Core};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const KEEP: usize = 40;
const AT_ONCE: usize = 8;

/// What the screens need to show an option next to what it replaces.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta {
    pub label: String,
    /// Options asked for together share this.
    pub group: String,
    /// How it looks now, as a data: URI.
    pub before: Option<String>,
    /// The page behind a selected part: its colour and font.
    pub backdrop: String,
    pub font: String,
    pub phone: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub id: String,
    #[serde(flatten)]
    pub meta: Meta,
    pub ask: design::UiAskView,
    pub html: String,
    pub error: String,
    pub busy: bool,
    pub at: u64,
}

#[derive(Default)]
pub struct Shelf {
    made: Vec<Made>,
    stops: Vec<(String, Arc<AtomicBool>)>,
}

/// A selected part on its page's own background; whole pages are left as they are.
pub fn frame_doc(m: &Made) -> String {
    let low = m.html.to_lowercase();
    if low.contains("<html") || low.contains("<body") || (m.meta.backdrop.is_empty() && m.meta.font.is_empty()) {
        return m.html.clone();
    }
    let only = |s: &str, extra: &str| s.chars().filter(|c| c.is_ascii_alphanumeric() || extra.contains(*c)).collect::<String>();
    let bg = only(&m.meta.backdrop, "_(),. ");
    format!(
        "<!doctype html><meta charset=\"utf-8\"><body style=\"margin:0;padding:24px;background:{};font-family:{}\">{}",
        if bg.is_empty() { "#fff" } else { &bg },
        only(&m.meta.font, "_ ,'-"),
        m.html
    )
}

impl Core {
    fn shelf(&self) -> std::sync::MutexGuard<'_, Shelf> {
        self.designs.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Puts a busy option on the shelf. `None` when eight are already being made.
    fn design_begin(&self, id: &str, ask: &design::UiAsk, meta: Meta) -> Result<Arc<AtomicBool>, String> {
        crate::safe_id(id)?;
        let mut s = self.shelf();
        if s.stops.len() >= AT_ONCE {
            return Err("Eight designs are already being made.".into());
        }
        if s.made.iter().any(|m| m.id == id) {
            return Err("That design already exists.".into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        s.stops.push((id.into(), flag.clone()));
        s.made.insert(0, Made { id: id.into(), meta, ask: ask.view(), busy: true, at: now_ms(), ..Default::default() });
        // The oldest finished ones go first; what's still being made stays.
        while s.made.len() > KEEP {
            let Some(i) = s.made.iter().rposition(|m| !m.busy) else { break };
            s.made.remove(i);
        }
        Ok(flag)
    }

    /// Runs it, and gives the slot back even if it panics.
    fn design_run(&self, id: &str, ask: &design::UiAsk, stop: &AtomicBool) -> Result<String, String> {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.design_ui(ask, stop))).unwrap_or_else(|_| Err("That one failed. Try again.".into()));
        self.design_end(id, &r);
        r
    }

    fn design_end(&self, id: &str, r: &Result<String, String>) {
        let mut s = self.shelf();
        s.stops.retain(|(i, _)| i != id);
        if let Some(m) = s.made.iter_mut().find(|m| m.id == id) {
            m.busy = false;
            match r {
                Ok(h) => m.html = h.clone(),
                Err(e) => m.error = e.clone(),
            }
        }
    }

    /// Makes one option and waits for it.
    pub fn design_make(&self, id: &str, ask: &design::UiAsk, meta: Meta) -> Result<String, String> {
        let stop = self.design_begin(id, ask, meta)?;
        self.design_run(id, ask, &stop)
    }

    /// Starts one option and returns at once: the phone looks again for the result.
    pub fn design_start(self: &Arc<Self>, ask: design::UiAsk, meta: Meta) -> Result<String, String> {
        let id = crate::new_id();
        let stop = self.design_begin(&id, &ask, meta)?;
        let (core, i) = (self.clone(), id.clone());
        std::thread::spawn(move || {
            let _ = core.design_run(&i, &ask, &stop);
        });
        Ok(id)
    }

    pub fn design_cancel(&self, id: &str) {
        for (_, f) in self.shelf().stops.iter().filter(|(i, _)| i == id) {
            f.store(true, Ordering::Relaxed);
        }
    }

    /// Stops everything being made; how many that was.
    pub fn design_cancel_all(&self) -> usize {
        self.shelf().stops.iter().map(|(_, f)| f.store(true, Ordering::Relaxed)).count()
    }

    pub fn design_remove(&self, id: &str) {
        self.design_cancel(id);
        self.shelf().made.retain(|m| m.id != id);
    }

    /// Every option, newest first, without the heavy parts.
    pub fn designs(&self) -> Vec<serde_json::Value> {
        self.shelf().made.iter().map(|m| serde_json::json!({
            "id": m.id, "label": m.meta.label, "group": m.meta.group, "request": m.ask.request, "width": m.ask.width, "part": m.ask.part,
            "busy": m.busy, "error": m.error, "ready": !m.html.is_empty(), "hasBefore": m.meta.before.is_some(), "phone": m.meta.phone, "at": m.at,
        })).collect()
    }

    pub fn design_get(&self, id: &str) -> Option<Made> {
        self.shelf().made.iter().find(|m| m.id == id).cloned()
    }

    /// Saves an option into the project and says what to tell a chat about it.
    pub fn design_keep(&self, id: &str, folder: &str) -> Result<(String, String), String> {
        let m = self.design_get(id).filter(|m| !m.html.is_empty()).ok_or("That design is gone. Make it again.")?;
        let name: String = m.ask.request.split_whitespace().take(4).collect::<Vec<_>>().join("-").chars().take(40).collect();
        let path = design::save_html(folder, &name, &frame_doc(&m))?;
        let ask: String = m.ask.request.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(2000).collect();
        let end = if ask.ends_with(['.', '!', '?', '…']) { "" } else { "." };
        Ok((path.clone(), format!("{ask}{end} Build the design I picked, saved in {path}: match its look and layout using this project's own components and styles, don't paste it in as is.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core() -> (Arc<Core>, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("corral-designs-{}", crate::new_id()));
        (Arc::new(Core::open(d.clone()).unwrap()), d)
    }

    #[test]
    fn shelf_keeps_running_ones_and_caps_the_rest() {
        let (c, d) = core();
        let ask = design::UiAsk { request: "Calmer page\nplease".into(), width: 390, ..Default::default() };
        c.design_begin("first", &ask, Meta::default()).unwrap();
        for i in 0..KEEP + 5 {
            let id = format!("d{i}");
            c.design_begin(&id, &ask, Meta::default()).unwrap();
            c.design_end(&id, &Ok("<p>x</p>".into()));
        }
        assert_eq!(c.designs().len(), KEEP);
        assert!(c.design_get("first").unwrap().busy);
        for i in 0..AT_ONCE - 1 {
            c.design_begin(&format!("b{i}"), &ask, Meta::default()).unwrap();
        }
        assert!(c.design_begin("more", &ask, Meta::default()).is_err());
        assert!(c.design_begin("../x", &ask, Meta::default()).is_err());
        let p = d.join("proj");
        std::fs::create_dir_all(&p).unwrap();
        let (path, msg) = c.design_keep("d44", p.to_str().unwrap()).unwrap();
        assert!(std::path::Path::new(&path).is_file() && msg.contains(&path) && !msg.contains('\n'));
        assert!(c.design_keep("first", p.to_str().unwrap()).is_err());
        c.design_remove("d44");
        assert!(c.design_get("d44").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn page_values_cannot_break_out_of_the_frame() {
        let m = Made { html: "<b>x</b>".into(), meta: Meta { backdrop: "red\"><script>".into(), font: "Inter".into(), ..Default::default() }, ..Default::default() };
        assert!(!frame_doc(&m).contains("<script>"));
        assert_eq!(frame_doc(&Made { html: "<html><p>x".into(), ..m }), "<html><p>x");
    }
}
