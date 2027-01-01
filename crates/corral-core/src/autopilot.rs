//! Autopilot: what Corral does for a Claude chat between turns, in the core so it
//! keeps working with the window closed or after a restart.
//! - Continue when the account's limit resets (spotted from Claude's own
//!   "limit reached" line, timed from the account's usage).
//! - Queued prompts: sent one at a time, each when the previous turn ends.
//! - Task runs: send the same prompt again after each turn until Claude says
//!   it's done or the turn budget is spent.
//!
//! It also keeps a small per-account usage history, for burn rate and charts.
use crate::{agents, now, safe_id, store, Core, CoreEvent, Sink};
use chrono::{Datelike, Local, NaiveDate, NaiveTime, TimeZone};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Claude ends a task run by putting this on its own line.
pub const DONE_MARK: &str = "TASK COMPLETE";
/// Grace after a reset before continuing, and the retry when no reset time is known.
const GRACE_MS: u64 = 60_000;
const RETRY_MS: u64 = 15 * 60_000;

// ---- limits from usage JSON ---------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Win {
    pub used: f64,
    pub resets_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    pub session: Option<Win>,
    pub weekly: Option<Win>,
    /// The tightest model-only weekly cap (Opus / Sonnet), if any.
    pub model_weekly: Option<Win>,
}

impl Limits {
    /// The window that's spent, if any (≥ 99% used); the latest reset wins.
    pub fn out(&self) -> Option<Win> {
        [self.session, self.weekly, self.model_weekly].into_iter().flatten().filter(|w| w.used >= 99.0).max_by_key(|w| w.resets_at.unwrap_or(0))
    }
}

fn as_ms(v: &serde_json::Value) -> Option<u64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64().map(|x| if x < 1e12 { (x * 1000.0) as u64 } else { x as u64 }),
        serde_json::Value::String(s) => chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis() as u64),
        _ => None,
    }
}

fn win(o: &serde_json::Value) -> Option<Win> {
    let f = |k: &str| o.get(k).and_then(|v| v.as_f64());
    let used = f("used_percentage")
        .or(f("used_percent"))
        .or(f("percent_used"))
        .or_else(|| f("utilization").map(|u| if u <= 1.0 { u * 100.0 } else { u }))
        .or_else(|| f("remaining_percentage").or(f("percent_left")).map(|r| 100.0 - r))?;
    let resets_at = ["resets_at", "reset_at", "resetsAt"]
        .iter()
        .find_map(|k| o.get(*k).and_then(as_ms))
        .or_else(|| o.get("resets_text").and_then(|v| v.as_str()).and_then(|t| parse_reset_text(t, Local::now())));
    // Past its reset the window is fresh, whatever the last reading said (Codex only reports on a turn).
    if resets_at.is_some_and(|t| t <= now()) {
        return Some(Win { used: 0.0, resets_at: None });
    }
    Some(Win { used: used.clamp(0.0, 100.0), resets_at })
}

/// Reads the 5-hour, weekly and model-only weekly windows from usage JSON
/// (status line, `/usage`, structured events and Codex all end up here).
pub fn limits(json: &str) -> Limits {
    let mut out = Limits::default();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return out };
    let rl = v.get("rate_limits").or(v.get("rateLimits")).or(v.get("limits"));
    let Some(rl) = rl.and_then(|r| r.as_object()) else { return out };
    for (k, val) in rl {
        let k = k.to_lowercase();
        let Some(w) = win(val) else { continue };
        if k.contains("opus") || k.contains("sonnet") {
            if out.model_weekly.map(|m| w.used > m.used).unwrap_or(true) {
                out.model_weekly = Some(w);
            }
        } else if out.session.is_none() && (k.contains("five") || k.contains("5h") || k.contains("session") || k.contains("hour") || k == "primary") {
            out.session = Some(w);
        } else if out.weekly.is_none() && (k.contains("seven") || k.contains("week") || k.contains("7d") || k == "secondary") {
            out.weekly = Some(w);
        }
    }
    out
}

/// Claude's reset wording → local time. "Nov 14 at 11:50am", "4pm", "11:50am",
/// "Nov 19, 4pm". A time with no date is the next time it comes round.
pub fn parse_reset_text(text: &str, now: chrono::DateTime<Local>) -> Option<u64> {
    let t = text.split(" (").next().unwrap_or(text).trim().to_lowercase().replace(',', " ");
    let parts: Vec<&str> = t.split_whitespace().filter(|w| *w != "at").collect();
    let time_s = parts.last()?;
    let (digits, pm) = match time_s.strip_suffix("pm") {
        Some(d) => (d, true),
        None => (time_s.strip_suffix("am")?, false),
    };
    let (h, m) = match digits.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None => (digits.parse::<u32>().ok()?, 0),
    };
    if !(1..=12).contains(&h) || m > 59 {
        return None;
    }
    let hour = (h % 12) + if pm { 12 } else { 0 };
    let time = NaiveTime::from_hms_opt(hour, m, 0)?;
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let date = if parts.len() >= 3 {
        let mon = MONTHS.iter().position(|x| parts[0].starts_with(x))? as u32 + 1;
        let day: u32 = parts[1].parse().ok()?;
        let mut d = NaiveDate::from_ymd_opt(now.year(), mon, day)?;
        // "Jan 2" seen in late December is next year.
        if d < now.date_naive() - chrono::Duration::days(31) {
            d = NaiveDate::from_ymd_opt(now.year() + 1, mon, day)?;
        }
        d
    } else {
        let today = now.date_naive();
        if today.and_time(time) <= now.naive_local() {
            today.succ_opt()?
        } else {
            today
        }
    };
    let dt = Local.from_local_datetime(&date.and_time(time)).earliest()?;
    Some(dt.timestamp_millis() as u64)
}

/// True when this terminal text has Claude's "you've hit your limit" line.
pub fn has_limit_line(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.to_lowercase();
        l.contains("limit") && (l.contains("reset") || l.contains("upgrade")) && (l.contains("reached") || l.contains("hit your") || l.contains("out of"))
    })
}

/// The agent's question is still open at the end of this terminal text: "Do you want to …?",
/// "Would you like to …?" or "Do you trust …?" over a numbered Yes, or Claude's "Yes, I trust this
/// folder". `pending`: it reported one.
fn question_open(tail: &str, pending: bool) -> bool {
    // The terminal text loses spaces when stripped, so compare without them.
    let t: String = tail.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let asked = ["doyouwant", "wouldyoulike", "doyoutrust", "oneyoutrust"].iter().filter_map(|q| t.rfind(q)).max().filter(|i| t[*i..].contains("1.yes"));
    // Asked before Claude opens: its title line comes once you've answered.
    let trust = t.rfind("yes,itrustthis").filter(|i| !t[*i..].contains("claudecodev"));
    let asked = asked.max(trust);
    match asked {
        // Working again, or you pressed Esc.
        Some(i) => !t[i..].contains("esctointerrupt") && !t[i..].contains("interrupted"),
        None => pending && !t.contains("interrupted"),
    }
}

/// True when Claude's last words in the terminal say the task run is done.
pub fn says_done(tail: &str) -> bool {
    tail.lines().rev().take(40).any(|l| l.trim().trim_start_matches(['⏺', '●', ' ']).trim().eq_ignore_ascii_case(DONE_MARK))
}

// ---- usage history --------------------------------------------------------------

#[derive(Clone, Debug, Serialize, serde::Deserialize, PartialEq)]
pub struct Sample {
    pub at: u64,
    /// % used: 5-hour, weekly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub s: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
}

const KEEP_MS: u64 = 8 * 24 * 3_600_000;

fn hist_path(usage_dir: &Path, profile: &str) -> PathBuf {
    usage_dir.join(format!("{profile}.hist"))
}

/// Adds a sample when the numbers changed (or every 10 minutes), keeps 8 days.
pub fn record(usage_dir: &Path, profile: &str, json: &str) {
    let l = limits(json);
    let s = Sample { at: now(), s: l.session.map(|w| w.used), w: l.weekly.map(|w| w.used) };
    if s.s.is_none() && s.w.is_none() {
        return;
    }
    let path = hist_path(usage_dir, profile);
    let mut all: Vec<Sample> = store::read_lines(&path);
    if let Some(last) = all.last() {
        if last.s == s.s && last.w == s.w && s.at.saturating_sub(last.at) < 10 * 60_000 {
            return;
        }
    }
    all.push(s);
    let cut = now().saturating_sub(KEEP_MS);
    all.retain(|x| x.at >= cut);
    let body: String = all.iter().filter_map(|x| serde_json::to_string(x).ok()).map(|l| l + "\n").collect();
    let _ = store::write_private(&path, &body);
}

// ---- the engine ----------------------------------------------------------------

#[derive(Default)]
pub struct State {
    /// Terminal output offset up to which limit lines were already handled, per chat.
    pub seen_limit: HashMap<String, u64>,
    /// When each chat's process started.
    pub started: HashMap<String, u64>,
    /// Last on-demand usage refresh per account (ms).
    pub refreshed: HashMap<String, u64>,
    pub sink: Option<Sink>,
    /// Permission requests waiting on you, per chat.
    pub pending: HashMap<String, crate::approvals::Pending>,
    /// Terminal output offset at the last turn's end: a question before it is an old one.
    pub asked_from: HashMap<String, u64>,
    /// When a continue-at-reset was last set, per chat (ms).
    pub armed: HashMap<String, u64>,
    /// When a prompt last went to each chat, so an older turn's end can't send another.
    sent: HashMap<String, u64>,
    /// Chats whose turn just ended and whose file triggers aren't reset yet.
    pub settling: HashSet<String>,
}

/// Text with no control characters but newline and tab: a pasted comment or a line of someone's
/// code must arrive as words, never as key presses (Esc, Shift+Tab, Enter).
pub(crate) fn plain_text(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

impl Core {
    fn auto_sink(&self) -> Option<Sink> {
        self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sink.clone()
    }

    /// Tells the UI (toast + list refresh). kind "auto" carries a message.
    pub(crate) fn auto_say(&self, chat: &str, msg: &str) {
        if let Some(s) = self.auto_sink() {
            s(CoreEvent::Agent { id: chat.into(), kind: "auto".into(), message: msg.into() });
        }
        self.push_phone(msg);
    }

    /// Phone notification through ntfy, when a topic is set. Off the calling thread.
    pub(crate) fn push_phone(&self, msg: &str) {
        crate::webhooks::notify(&self.data_dir, msg);
        let (topic, server) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.claude.ntfy_topic.clone(), db.claude.ntfy_server.clone())
        };
        let Some(topic) = topic.filter(|t| !t.trim().is_empty()) else { return };
        let server = server.filter(|s| s.starts_with("https://") || s.starts_with("http://")).unwrap_or_else(|| "https://ntfy.sh".into());
        let server = server.trim_end_matches('/').to_string();
        let topic: String = topic.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        let msg = msg.to_string();
        std::thread::spawn(move || {
            let _ = ureq::post(&format!("{server}/{topic}")).set("Title", "Corral").timeout(std::time::Duration::from_secs(10)).send_string(&msg);
        });
    }

    /// Usage history for every account (last 8 days).
    pub fn usage_history(&self) -> HashMap<String, Vec<Sample>> {
        let ids: Vec<String> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().map(|p| p.id.clone()).collect();
        ids.into_iter().map(|id| (id.clone(), store::read_lines(&hist_path(&self.hooks.usage, &id)))).collect()
    }

    pub(crate) fn note_usage(&self, profile: &str, json: &str) {
        record(&self.hooks.usage, profile, json);
    }

    pub(crate) fn account_limits(&self, profile: &str) -> Limits {
        std::fs::read_to_string(self.hooks.usage_for(profile)).map(|j| limits(&j)).unwrap_or_default()
    }

    /// Fresh usage for one account, at most every 90 s. Blocks (call off the UI thread).
    pub fn refresh_account_usage(&self, profile: &str) {
        {
            let mut st = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let last = st.refreshed.get(profile).copied().unwrap_or(0);
            if now().saturating_sub(last) < 90_000 {
                return;
            }
            st.refreshed.insert(profile.into(), now());
        }
        self.refresh_claude_usage_for(Some(profile));
    }

    /// A chat the autopilot can drive: an agent whose turns Corral sees end
    /// (Claude through its hooks, Codex through its notify program).
    pub(crate) fn auto_chat(&self, id: &str) -> Option<(crate::Chat, crate::Profile)> {
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let c = db.chats.iter().find(|c| c.id == id && !c.archived)?.clone();
        let p = db.profiles.iter().find(|p| p.id == c.profile_id)?.clone();
        let hooks = agents::find(&p.agent).map(|a| a.hooks);
        matches!(hooks, Some(agents::Hooks::Claude) | Some(agents::Hooks::CodexNotify)).then_some((c, p))
    }

    pub(crate) fn edit_auto(&self, id: &str, f: impl FnOnce(&mut crate::Auto)) -> Result<crate::Auto, String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let c = db.chats.iter_mut().find(|c| c.id == id).ok_or("Chat not found.")?;
        f(&mut c.auto);
        let a = c.auto.clone();
        self.store.save(&db)?;
        Ok(a)
    }

    /// Stripped text of the chat's terminal since `from` (an output offset).
    fn tail_since(&self, id: &str, from: u64) -> (String, u64) {
        let (buf, end) = self.sessions.buffer(id);
        let start_off = end.saturating_sub(buf.len() as u64);
        let skip = from.saturating_sub(start_off) as usize;
        let bytes = if skip < buf.len() { &buf[skip..] } else { &[][..] };
        let keep = bytes.len().saturating_sub(6000);
        (crate::strip_ansi(&String::from_utf8_lossy(&bytes[keep..])), end)
    }

    /// The chat is in the middle of a turn, as far as its events say.
    pub(crate) fn mid_turn(&self, id: &str) -> bool {
        (self.sessions.is_running(id) || self.structured.is_running(id)) && self.last_event(id).is_some_and(|e| e.0 == "working")
    }

    /// A turn ended (Stop hook).
    pub(crate) fn turn_over(&self, id: &str) {
        let end = self.sessions.end(id);
        let mut st = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        st.asked_from.insert(id.into(), end);
        st.settling.insert(id.into());
    }

    /// A new process: its output starts at 0 again.
    pub(crate) fn fresh_terminal(&self, id: &str) {
        let mut st = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        st.asked_from.remove(id);
        st.seen_limit.remove(id);
        st.started.insert(id.into(), now());
    }

    /// A terminal chat has a question open (a permission, a plan, folder trust). Typing a prompt
    /// and Enter there would pick an answer, so nothing may be sent until you've answered.
    pub(crate) fn waiting_on_you(&self, id: &str) -> bool {
        if !self.sessions.is_running(id) || self.chat_profile(id).is_none_or(|p| p.agent == agents::SHELL) {
            return false;
        }
        let (from, pending) = {
            let st = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (st.asked_from.get(id).copied().unwrap_or(0), st.pending.contains_key(id))
        };
        question_open(&self.tail_since(id, from).0, pending)
    }

    pub(crate) fn can_type(&self, id: &str) -> Result<(), String> {
        if self.waiting_on_you(id) {
            return Err("This chat is waiting for your answer. Allow or deny that first.".into());
        }
        Ok(())
    }

    /// Text first, Enter a moment later so it isn't read as a pasted newline.
    pub(crate) fn type_prompt(&self, id: &str, text: &str) -> Result<(), String> {
        // One prompt at a time: two at once would land on the same line.
        static TYPING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = TYPING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.can_type(id)?;
        self.mark_sent(id);
        self.sessions.write(id, plain_text(text).as_bytes())?;
        std::thread::sleep(std::time::Duration::from_millis(150));
        // A question that opened just now gets no Enter either.
        self.can_type(id)?;
        self.sessions.write(id, b"\r")
    }

    pub(crate) fn mark_sent(&self, id: &str) {
        self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sent.insert(id.into(), now());
    }

    /// Sends a prompt as if typed. Starts (resumes) the chat when it isn't running.
    /// Refuses while the chat has a question open.
    pub fn send_prompt(&self, id: &str, text: &str) -> Result<(), String> {
        safe_id(id)?;
        let sink = self.auto_sink().ok_or("Not ready yet.")?;
        if self.chat_is_structured(id) {
            return self.structured_send(id, text, sink);
        }
        if self.sessions.is_running(id) {
            return self.type_prompt(id, text);
        }
        let claude = self.auto_chat(id).map(|(_, p)| agents::find(&p.agent).map(|a| a.hooks == agents::Hooks::Claude).unwrap_or(false)).unwrap_or(true);
        if claude {
            return self.start_chat_with(id, 120, 34, true, Some(text), sink);
        }
        // Other agents take no prompt on the command line: start, give the UI a moment, then type it.
        self.start_chat_with(id, 120, 34, true, None, sink)?;
        std::thread::sleep(std::time::Duration::from_secs(4));
        self.type_prompt(id, text)
    }

    /// Sends the next queued prompt, taken from the queue as it is now. Back in front if it couldn't go.
    pub(crate) fn send_next_queued(&self, id: &str) -> Option<Result<(), String>> {
        let mut next = None;
        let _ = self.edit_auto(id, |a| {
            if !a.queue.is_empty() {
                next = Some(a.queue.remove(0));
            }
        });
        let next = next?;
        let r = self.send_routine(id, crate::automation::Kind::Queued, &next);
        if r.is_err() {
            let _ = self.edit_auto(id, |a| a.queue.insert(0, next));
        }
        Some(r)
    }

    /// Called after a turn ends (Stop hook), on its own thread.
    pub(crate) fn after_turn(&self, id: &str) {
        let ended = now();
        self.rebase_files(id);
        let Some((chat, prof)) = self.auto_chat(id) else { return };
        // Let the last frame land so a limit line is in the buffer.
        std::thread::sleep(std::time::Duration::from_millis(1200));
        if self.check_limit(id, &prof) {
            return;
        }
        // A turn that ended normally: you've moved on, so nothing is left to continue at the reset.
        // (Not the very turn that hit the limit, whose stop can arrive just after its limit line.)
        let armed = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).armed.get(id).copied().unwrap_or(0);
        if chat.auto.resume_at.is_some() && ended.saturating_sub(armed) >= 15_000 {
            let _ = self.edit_auto(id, |a| a.resume_at = None);
            self.auto_say(id, &format!("{} · working again, so it won't continue by itself at the reset", chat.title));
        }
        self.keep_published(id);
        self.collect_left(id);
        self.refresh_account_usage(&prof.id);
        self.automation_after_turn(id, &chat, &prof);
        // A prompt went out meanwhile: the end of that turn is the one to go by.
        if self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).sent.get(id).is_some_and(|t| *t > ended) {
            return;
        }
        // That took seconds, or minutes with a second opinion: go by the queue and run as they are now.
        let Some((chat, prof)) = self.auto_chat(id) else { return };
        // Lean: stop at the budget; compact between turns before more autopilot work.
        let busy_auto = !chat.auto.queue.is_empty() || chat.auto.run.is_some();
        if busy_auto && self.lean_budget_stops(id, &chat) {
            return;
        }
        if busy_auto && self.lean_compact_between(id) {
            return;
        }
        let auto = chat.auto.clone();
        // Spending plan: an account running ahead of pace gets no more autopilot work.
        if (!auto.queue.is_empty() || auto.run.is_some()) && self.plan_holds(id, &prof.id) {
            return;
        }
        if let Some(sent) = self.send_next_queued(id) {
            match sent {
                Ok(()) => self.auto_say(id, &format!("{} · sent the next queued prompt", chat.title)),
                Err(e) => self.auto_say(id, &e),
            }
            return;
        }
        if let Some(run) = auto.run {
            if run.check.is_some() {
                return self.after_check_turn(id, &chat, &run);
            }
            let (tail, _) = self.tail_since(id, 0);
            let done = if chat.structured { self.structured_history(id).iter().rev().take(6).any(|l| l.contains(DONE_MARK)) } else { says_done(&tail) };
            if done || run.done + 1 >= run.max {
                let _ = self.edit_auto(id, |a| a.run = None);
                let why = if done { "Claude says it's done".to_string() } else { format!("stopped after {} turns", run.max) };
                self.auto_say(id, &format!("{} · task run finished · {why}", chat.title));
                self.task_turn_ended(id);
                return;
            }
            let on = self.edit_auto(id, |a| {
                if let Some(r) = a.run.as_mut() {
                    r.done += 1;
                }
            });
            if !on.is_ok_and(|a| a.run.is_some()) {
                return;
            }
            let text = if self.chat_lean(id).is_some_and(|s| s.short_prompts) { crate::lean::short_continue(DONE_MARK) } else { run_prompt(&run.prompt) };
            if let Err(e) = self.send_prompt(id, &text) {
                self.auto_say(id, &e);
            }
            return;
        }
        self.task_turn_ended(id);
    }

    /// A new limit line in this chat? Then schedule a continue at the reset. True if so.
    fn check_limit(&self, id: &str, prof: &crate::Profile) -> bool {
        if self.chat_is_structured(id) || !self.sessions.is_running(id) {
            return false;
        }
        let from = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).seen_limit.get(id).copied().unwrap_or(0);
        let (tail, end) = self.tail_since(id, from);
        let last = tail.lines().rev().filter(|l| !l.trim().is_empty()).take(25).collect::<Vec<_>>().join("\n");
        if !has_limit_line(&last) {
            return false;
        }
        {
            let mut st = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            st.seen_limit.insert(id.into(), end);
            st.armed.insert(id.into(), now());
        }
        if self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().any(|c| c.id == id && c.auto.resume_at.is_some()) {
            return true;
        }
        // Force a fresh reading: the file may be from before the limit was hit.
        self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).refreshed.remove(&prof.id);
        self.refresh_account_usage(&prof.id);
        let at = self.account_limits(&prof.id).out().and_then(|w| w.resets_at).filter(|t| *t > now()).map(|t| t + GRACE_MS).unwrap_or(now() + RETRY_MS);
        let _ = self.edit_auto(id, |a| a.resume_at = Some(at));
        self.log_event(id, "limit");
        let alt = self.roomiest_other(&prof.id);
        let switch = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).claude.auto_switch && prof.agent == "claude";
        if let (true, Some((to, name, left))) = (switch, alt.clone()) {
            match self.move_chat(id, &to) {
                Ok(()) => {
                    self.auto_say(id, &format!("{} hit the limit · moved to {name} ({left}% left) and continued", prof.name));
                    return true;
                }
                Err(e) => self.auto_say(id, &format!("Couldn't move to {name}: {e}")),
            }
        }
        let hint = alt.map(|(_, n, left)| format!(" · {n} has {left}% left (right-click → Move to)")).unwrap_or_default();
        self.auto_say(id, &format!("{} hit the limit · continues at {}{hint}", prof.name, clock(at)));
        true
    }

    /// % left on an account's tightest window; 100 when nothing is known yet.
    pub fn room_left(&self, profile: &str) -> u32 {
        let l = self.account_limits(profile);
        let used = [l.session, l.weekly, l.model_weekly].into_iter().flatten().map(|w| w.used).fold(0.0, f64::max);
        (100.0 - used).round() as u32
    }

    /// Same kind of account with the most room left (id, name, % left).
    pub fn roomiest_other(&self, profile: &str) -> Option<(String, String, u32)> {
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let agent = db.profiles.iter().find(|p| p.id == profile)?.agent.clone();
        let others: Vec<(String, String)> = db.profiles.iter().filter(|p| p.agent == agent && p.id != profile).map(|p| (p.id.clone(), p.name.clone())).collect();
        drop(db);
        others
            .into_iter()
            .filter(|(id, _)| !self.over_plan(id))
            .filter_map(|(id, name)| {
                let l = self.account_limits(&id);
                let used = l.session?.used.max(l.weekly.map(|w| w.used).unwrap_or(0.0));
                (used < 80.0).then(|| (id, name, (100.0 - used).round() as u32))
            })
            .max_by_key(|x| x.2)
    }

    /// Every 20 s: limit lines that came without a Stop hook, and due continues.
    pub(crate) fn auto_tick(&self) {
        self.run_dailies();
        self.run_schedules();
        self.run_agent_schedules();
        self.tasks_left_behind();
        self.run_agent_triggers();
        self.lean_tick();
        let chats: Vec<(String, String, Option<u64>)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.chats.iter().filter(|c| !c.archived).map(|c| (c.id.clone(), c.profile_id.clone(), c.auto.resume_at)).collect()
        };
        for (id, pid, resume_at) in chats {
            match resume_at {
                Some(at) if at <= now() => {
                    let Some((chat, prof)) = self.auto_chat(&id) else { continue };
                    // Busy again (its turn's end drops this), or asking you something: not now.
                    if self.back_at_work(&id) || self.waiting_on_you(&id) {
                        continue;
                    }
                    self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).refreshed.remove(&pid);
                    self.refresh_account_usage(&pid);
                    // Still out? Wait for the (new) reset instead of hitting the wall again.
                    if let Some(w) = self.account_limits(&pid).out() {
                        let next = w.resets_at.filter(|t| *t > now()).map(|t| t + GRACE_MS).unwrap_or(now() + RETRY_MS);
                        let _ = self.edit_auto(&id, |a| a.resume_at = Some(next));
                        continue;
                    }
                    // Cancelled while the usage was read? Then it stays cancelled.
                    let mut go = false;
                    let _ = self.edit_auto(&id, |a| {
                        go = a.resume_at == Some(at);
                        if go {
                            a.resume_at = None;
                        }
                    });
                    if !go {
                        continue;
                    }
                    match self.send_prompt(&id, "continue") {
                        Ok(()) => {
                            self.log_event(&id, "continue");
                            self.auto_say(&id, &format!("{} · {}'s limit reset · continuing where it stopped", chat.title, prof.name))
                        }
                        Err(e) => self.auto_say(&id, &format!("{} · couldn't continue: {e}", chat.title)),
                    }
                }
                Some(_) => {}
                None => {
                    if self.sessions.is_running(&id) {
                        let last = self.last_event_full(&id);
                        let busy = last.as_ref().is_some_and(|e| e.0 == "working" && now().saturating_sub(e.2) < 15_000);
                        let started = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).started.get(&id).copied().unwrap_or(0);
                        if !busy {
                            if let Some((_, prof)) = self.auto_chat(&id) {
                                // Just resumed and nothing asked yet: a limit line on screen is from the
                                // conversation Claude redrew, not a limit you're at now.
                                if prof.agent == "claude" && last.is_none_or(|e| e.2 < started) {
                                    continue;
                                }
                                self.check_limit(&id, &prof);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Working since the continue was set. Only a recent sign counts: a turn cut off by the limit
    /// may never report its end.
    fn back_at_work(&self, id: &str) -> bool {
        let armed = self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).armed.get(id).copied().unwrap_or(0);
        self.mid_turn(id) && self.last_event_full(id).is_some_and(|e| e.2 > armed && now().saturating_sub(e.2) < 30 * 60_000)
    }

    /// Daily prompts whose time has come today: sent, or queued if the chat is mid-turn.
    fn run_dailies(&self) {
        let now_l = Local::now();
        let today = now_l.format("%Y-%m-%d").to_string();
        let hm = now_l.format("%H:%M").to_string();
        let due: Vec<(String, String)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.chats
                .iter()
                .filter(|c| !c.archived)
                .filter_map(|c| c.auto.daily.as_ref().filter(|d| d.at.as_str() <= hm.as_str() && d.last_day.as_deref() != Some(today.as_str())).map(|d| (c.id.clone(), d.prompt.clone())))
                .collect()
        };
        for (id, prompt) in due {
            let _ = self.edit_auto(&id, |a| {
                if let Some(d) = a.daily.as_mut() {
                    d.last_day = Some(today.clone());
                }
            });
            let busy = self.mid_turn(&id) || self.waiting_on_you(&id);
            let title = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == id).map(|c| c.title.clone()).unwrap_or_default();
            if busy {
                let _ = self.edit_auto(&id, |a| a.queue.push(prompt.clone()));
                self.auto_say(&id, &format!("{title} · daily prompt queued (it's busy)"));
            } else {
                match self.send_prompt(&id, &prompt) {
                    Ok(()) => self.auto_say(&id, &format!("{title} · daily prompt sent")),
                    Err(e) => self.auto_say(&id, &format!("{title} · daily prompt failed: {e}")),
                }
            }
        }
    }

    /// Every chat paused for a limit continues now: on its own account if that
    /// has room again, otherwise on the account with the most room. Returns how many.
    pub fn continue_all(&self) -> usize {
        let paused: Vec<(String, String)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.chats.iter().filter(|c| !c.archived && c.auto.resume_at.is_some()).map(|c| (c.id.clone(), c.profile_id.clone())).collect()
        };
        let mut n = 0;
        for (id, pid) in paused {
            self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).refreshed.remove(&pid);
            self.refresh_account_usage(&pid);
            if self.waiting_on_you(&id) {
                continue;
            }
            if self.account_limits(&pid).out().is_none() {
                let _ = self.edit_auto(&id, |a| a.resume_at = None);
                if self.send_prompt(&id, "continue").is_ok() {
                    n += 1;
                }
            } else if let Some((to, _, _)) = self.roomiest_other(&pid) {
                if self.move_chat(&id, &to).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    // ---- commands from the UI ----

    /// at: "HH:MM" (24h), or None to stop.
    pub fn set_daily(&self, id: &str, at: Option<String>, prompt: &str) -> Result<crate::Auto, String> {
        safe_id(id)?;
        self.auto_chat(id).ok_or("Daily prompts work with Claude and Codex chats.")?;
        let daily = match at {
            None => None,
            Some(t) => {
                let t = t.trim();
                let ok = NaiveTime::parse_from_str(t, "%H:%M").map_err(|_| "Use a time like 09:00.")?;
                if prompt.trim().is_empty() {
                    return Err("Say what to send.".into());
                }
                // Don't fire straight away for a time that's already past today.
                let today = Local::now();
                let last = (today.time() >= ok).then(|| today.format("%Y-%m-%d").to_string());
                Some(crate::Daily { at: ok.format("%H:%M").to_string(), prompt: prompt.trim().into(), last_day: last })
            }
        };
        self.edit_auto(id, |a| a.daily = daily)
    }

    pub fn queue_prompt(&self, id: &str, text: &str) -> Result<crate::Auto, String> {
        safe_id(id)?;
        let text = text.trim().to_string();
        if text.is_empty() {
            return Err("Nothing to queue.".into());
        }
        self.edit_auto(id, |a| a.queue.push(text))
    }

    pub fn set_queue(&self, id: &str, queue: Vec<String>) -> Result<crate::Auto, String> {
        safe_id(id)?;
        self.edit_auto(id, |a| a.queue = queue.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
    }

    /// Schedule (Some) or cancel (None) a continue. `Some(0)` = at this account's next reset.
    pub fn set_resume(&self, id: &str, at: Option<u64>) -> Result<crate::Auto, String> {
        safe_id(id)?;
        let at = match at {
            Some(0) => {
                let pid = self.auto_chat(id).ok_or("Only Claude chats can continue on their own.")?.1.id;
                let l = self.account_limits(&pid);
                let t = l.out().or(l.session).and_then(|w| w.resets_at).filter(|t| *t > now()).ok_or("No reset time known for this account yet.")?;
                Some(t + GRACE_MS)
            }
            x => x,
        };
        self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).armed.insert(id.into(), now());
        self.edit_auto(id, |a| a.resume_at = at)
    }

    /// Start a task run: send `prompt` now, then again after each turn.
    pub fn start_run(&self, id: &str, prompt: &str, max: u32) -> Result<crate::Auto, String> {
        safe_id(id)?;
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Err("Say what to work on.".into());
        }
        self.auto_chat(id).ok_or("Task runs work with Claude chats.")?;
        self.can_type(id)?;
        self.mark_sent(id);
        let a = self.edit_auto(id, |a| a.run = Some(crate::TaskRun { prompt: prompt.into(), max: max.clamp(1, 50), done: 0, check: None }))?;
        self.lean_run_started(id);
        self.send_prompt(id, &run_prompt(prompt))?;
        Ok(a)
    }

    pub fn stop_run(&self, id: &str) -> Result<crate::Auto, String> {
        safe_id(id)?;
        self.edit_auto(id, |a| a.run = None)
    }
}

/// One line: typed into a terminal, a newline could send the prompt early.
fn run_prompt(p: &str) -> String {
    let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{p} — keep working on this across turns; when it is completely finished and verified, end your reply with a line that says only: {DONE_MARK}")
}

pub fn clock(ms: u64) -> String {
    Local.timestamp_millis_opt(ms as i64).single().map(|d| d.format("%-I:%M%P").to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_reset_text() {
        let now = Local.with_ymd_and_hms(2026, 11, 14, 10, 0, 0).unwrap();
        let t = |s: &str| parse_reset_text(s, now).map(|ms| Local.timestamp_millis_opt(ms as i64).unwrap().format("%m-%d %H:%M").to_string());
        assert_eq!(t("Nov 14 at 11:50am (Europe/Helsinki)").unwrap(), "11-14 11:50");
        assert_eq!(t("4pm").unwrap(), "11-14 16:00");
        assert_eq!(t("9am").unwrap(), "11-15 09:00");
        assert_eq!(t("Nov 19, 4pm").unwrap(), "11-19 16:00");
        assert_eq!(t("Jan 2 at 12am").unwrap(), "01-02 00:00");
        assert!(t("soon").is_none());
    }

    #[test]
    fn reads_limits_including_model_weekly() {
        let j = r#"{"rate_limits":{"five_hour":{"used_percentage":100,"resets_at":4102444800},"seven_day":{"used_percentage":40},"seven_day_opus":{"used_percentage":85}}}"#;
        let l = limits(j);
        assert_eq!(l.session.unwrap().used, 100.0);
        assert_eq!(l.session.unwrap().resets_at, Some(4102444800000));
        assert_eq!(l.weekly.unwrap().used, 40.0);
        assert_eq!(l.model_weekly.unwrap().used, 85.0);
        assert_eq!(l.out().unwrap().used, 100.0);
    }

    #[test]
    fn a_window_past_its_reset_is_fresh() {
        let l = limits(r#"{"rate_limits":{"five_hour":{"used_percentage":100,"resets_at":1000000000}}}"#);
        assert!(l.out().is_none() && l.session.unwrap().used == 0.0);
    }

    #[test]
    fn typed_text_carries_no_key_presses() {
        assert_eq!(plain_text("fix\u{1b}[Zthis\r\nand\rthat\t!\u{3}\u{7f}"), "fix[Zthis\nand\nthat\t!");
    }

    #[test]
    fn spots_limit_and_done_lines() {
        assert!(has_limit_line("  ⎿  5-hour limit reached ∙ resets 3pm"));
        assert!(has_limit_line("Claude usage limit reached. Your limit will reset at 3pm."));
        assert!(has_limit_line("You've hit your limit · resets 11:50am (Europe/Helsinki)"));
        assert!(!has_limit_line("Added a rate limit to the API"));
        assert!(says_done("did the thing\n⏺ TASK COMPLETE\n\n> "));
        assert!(!says_done("I'll print TASK COMPLETE when finished"));
    }

    #[test]
    fn spots_an_open_question() {
        let ask = "✻ Thinking (esc to interrupt)\nBash command\n  rm -rf build\nDo you want to proceed?\n❯ 1. Yes\n  2. No";
        assert!(question_open(ask, false) && question_open(ask, true));
        assert!(question_open("Would you like to run the following command?\n› 1. Yes, proceed", false));
        assert!(question_open("Do you trust the files in this folder?\n❯1.Yes,proceed", false));
        assert!(!question_open(&format!("{ask}\n✻ Cooking… (3s · esc to interrupt)"), true), "answered: working again");
        assert!(!question_open(&format!("{ask}\n⎿ Interrupted · What should Claude do instead?"), true), "Esc");
        assert!(!question_open("Do you want me to fix the other one too?\n> ", false), "only words in a reply");
        // Claude Code 2.1.358: no numbers, and "No" comes first, so Enter would refuse.
        let trust = "Trustthisrepository?\n/x/repo\nOpenedfrom/x/tree\n❯No,exit\nYes,Itrustthisrepository\nentertoconfirm·esctocancel";
        assert!(question_open(trust, false));
        assert!(!question_open(&format!("{trust}\n▐▛███▛█ClaudeCodev2.1.358\n❯"), false), "answered: Claude opened");
        // Reported, but drawn in a way Corral doesn't know: don't type into it.
        assert!(question_open("Pick one\n❯ 1. Red", true) && !question_open("Pick one\n❯ 1. Red", false));
    }

    #[test]
    fn history_keeps_changes_only() {
        let dir = std::env::temp_dir().join(format!("corral-hist-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let j = |s: f64| format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{s}}}}}}}"#);
        record(&dir, "p", &j(10.0));
        record(&dir, "p", &j(10.0));
        record(&dir, "p", &j(12.0));
        assert_eq!(store::read_lines::<Sample>(&hist_path(&dir, "p")).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- moving a chat to another account, and per-chat tokens -----------------------

fn claude_root(p: &crate::Profile) -> PathBuf {
    p.config_dir.as_ref().map(PathBuf::from).unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".claude"))
}

/// The Claude log for a session id under an account's config, if any.
pub(crate) fn session_log(p: &crate::Profile, session: &str) -> Option<PathBuf> {
    let projects = claude_root(p).join("projects");
    std::fs::read_dir(projects).ok()?.flatten().map(|d| d.path().join(format!("{session}.jsonl"))).find(|f| f.is_file())
}

impl Core {
    /// Moves a Claude chat to another Claude account and keeps the conversation:
    /// its log is copied into that account's config, then it resumes there. If it
    /// was waiting for a limit reset, it continues right away.
    pub fn move_chat(&self, id: &str, to: &str) -> Result<(), String> {
        safe_id(id)?;
        let (chat, from) = self.auto_chat(id).filter(|(_, p)| p.agent == "claude").ok_or("Only Claude chats can move accounts.")?;
        let dest = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let d = db.profiles.iter().find(|p| p.id == to).cloned().ok_or("Account not found.")?;
            if d.agent != from.agent || d.id == from.id {
                return Err("Pick another account of the same kind.".into());
            }
            crate::guard::check(&db, &d, chat.origin.as_deref().unwrap_or(&chat.cwd))?;
            d
        };
        // Copy the conversation, if there is one yet.
        if let (Some(session), true) = (&chat.agent_session, chat.has_conversation) {
            let src = session_log(&from, session).ok_or("Couldn't find this chat's conversation log.")?;
            let dir_name = src.parent().and_then(|d| d.file_name()).ok_or("Odd log path.")?;
            let dst_dir = claude_root(&dest).join("projects").join(dir_name);
            std::fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
            std::fs::copy(&src, dst_dir.join(src.file_name().unwrap())).map_err(|e| e.to_string())?;
        }
        let was_waiting = chat.auto.resume_at.is_some();
        self.sessions.stop(id);
        self.structured.stop(id);
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter_mut().find(|c| c.id == id).ok_or("Chat not found.")?;
            c.profile_id = dest.id.clone();
            c.auto.resume_at = None;
            let next = db.chats.iter().filter(|c| c.profile_id == dest.id).map(|c| c.order).max().unwrap_or(0) + 1;
            if let Some(c) = db.chats.iter_mut().find(|c| c.id == id) {
                c.order = next;
            }
            self.store.save(&db)?;
        }
        self.auto.lock().unwrap_or_else(std::sync::PoisonError::into_inner).seen_limit.remove(id);
        if was_waiting {
            // Give the old process a moment to exit before the new one starts.
            std::thread::sleep(std::time::Duration::from_millis(400));
            self.send_prompt(id, "continue")?;
        }
        Ok(())
    }

    /// Tokens per chat, from each chat's own Claude log (cached per file).
    pub fn chat_tokens(&self, ids: &[String]) -> HashMap<String, Vec<(String, crate::Tokens)>> {
        let mut out = HashMap::new();
        for id in ids {
            let Some((chat, prof)) = self.auto_chat(id) else { continue };
            let Some(session) = chat.agent_session.filter(|_| chat.has_conversation) else { continue };
            let Some(path) = session_log(&prof, &session) else { continue };
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            let cached = self.token_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&path).filter(|c| c.0 == meta.len() && c.1 == mtime).map(|c| c.2.clone());
            let rows = cached.unwrap_or_else(|| {
                let r = crate::token_rows(&path, "");
                self.token_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(path.clone(), (meta.len(), mtime, r.clone()));
                r
            });
            let mut by: HashMap<String, crate::Tokens> = HashMap::new();
            for r in &rows {
                by.entry(r.model.clone()).or_default().add(&r.t);
            }
            out.insert(id.clone(), by.into_iter().collect());
        }
        out
    }
}

#[cfg(test)]
mod e2e {
    use super::*;

    /// The whole loop against a fake `claude`: queued prompts go out after a turn,
    /// a limit line schedules a continue at the reset, and a task run repeats
    /// until Claude says it's done.
    #[test]
    fn end_to_end_with_a_fake_claude() {
        use crate::{Core, NewProfile};
        use std::os::unix::fs::PermissionsExt;
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        let _bin = crate::env::TEST_BIN_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("corral-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join("claude");
        std::fs::write(
            &fake,
            r#"#!/bin/sh
if [ "$1" = "-p" ] && [ -f "$CLAUDE_CONFIG_DIR/roomy" ]; then
  printf '{"result":"Current session: 10%% used · resets 3pm (UTC)\\nCurrent week (all models): 10%% used · resets Nov 19 at 4pm"}'
  exit 0
fi
if [ "$1" = "-p" ]; then
  printf '{"result":"Current session: 100%% used · resets 3pm (UTC)\\nCurrent week (all models): 10%% used · resets Nov 19 at 4pm"}'
  exit 0
fi
first=""; seen=0
for a in "$@"; do [ $seen = 1 ] && first="$a"; [ "$a" = "--" ] && seen=1; done
handle() {
  printf '%s\n' "$1" >> received.txt
  printf 'working\t\n' >> "$CORRAL_EVENTS"
  case "$1" in
    *limit*) echo "5-hour limit reached ∙ resets 3pm" ;;
    *danger*)
      printf '{"tool_name":"Bash","tool_input":{"command":"rm -rf build"}}' > "$CORRAL_EVENTS.tool"
      printf 'working\t\n' >> "$CORRAL_EVENTS"
      printf 'notification\tClaude needs your permission to use Bash\n' >> "$CORRAL_EVENTS"
      echo "Do you want to proceed? 1. Yes  2. No"
      stty raw -echo; ans=$(dd bs=1 count=1 2>/dev/null); stty sane
      printf 'answer:%s\n' "$ans" >> received.txt ;;
    *finish*) if [ "$(grep -c finish received.txt)" -ge 2 ]; then echo "TASK COMPLETE"; else echo "still going"; fi ;;
    *) echo "ok: $1" ;;
  esac
  printf 'stop\t\n' >> "$CORRAL_EVENTS"
}
[ -n "$first" ] && handle "$first"
echo "> "
while IFS= read -r line; do handle "$line"; echo "> "; done
"#,
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        *crate::env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bin.clone());

        let core = Arc::new(Core::open(dir.join("data")).unwrap());
        let prof = core
            .add_profile(NewProfile { name: "Fake".into(), group: "Test".into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None })
            .unwrap();
        let work = dir.join("proj");
        std::fs::create_dir_all(&work).unwrap();
        let chat = core.create_chat(&prof.id, work.to_str().unwrap(), false, None).unwrap();
        core.watch(Arc::new(|_| {}));
        let received = || std::fs::read_to_string(work.join("received.txt")).unwrap_or_default();
        let wait = |what: &str, ok: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !ok() {
                assert!(t.elapsed() < Duration::from_secs(20), "timed out waiting for {what}; received:\n{}", received());
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        let auto = || core.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == chat.id).unwrap().auto.clone();

        // 1. Queue: "second" goes out by itself once "first" finishes.
        core.queue_prompt(&chat.id, "second").unwrap();
        core.send_prompt(&chat.id, "first").unwrap();
        wait("the queued prompt", &|| received().contains("second"));
        assert!(received().find("first").unwrap() < received().find("second").unwrap());
        assert!(auto().queue.is_empty());

        // 2. Limit: the line schedules a continue at the reset from /usage (3pm + grace).
        core.send_prompt(&chat.id, "hit the limit").unwrap();
        wait("a scheduled continue", &|| auto().resume_at.is_some());
        let at = auto().resume_at.unwrap();
        assert!(at > now(), "continue is in the future");
        assert_eq!(clock(at - GRACE_MS), "3:00pm");
        // Still out of limit and no other account: continue-all leaves it paused.
        assert_eq!(core.continue_all(), 0);
        assert!(auto().resume_at.is_some());

        // 3. Task run: repeats until Claude says TASK COMPLETE (2nd turn), then stops.
        core.set_resume(&chat.id, None).unwrap();
        core.start_run(&chat.id, "finish the job", 5).unwrap();
        wait("the run to finish", &|| auto().run.is_none());
        assert_eq!(received().matches("finish the job").count(), 2, "{}", received());

        // 3b. Until green: the check fails once (and its output goes back), then passes.
        core.start_run_until(&chat.id, "make it green", 5, "if [ -f green.flag ]; then exit 0; fi; touch green.flag; echo BOOM-FAILED; exit 1").unwrap();
        wait("the check run to finish", &|| auto().run.is_none());
        assert_eq!(received().matches("make it green").count(), 2, "{}", received());
        assert!(received().contains("still fails") && received().contains("BOOM-FAILED"), "{}", received());

        // 4. Auto-switch: a limit moves the chat to the account with room, and it continues there.
        let roomy = core
            .add_profile(NewProfile { name: "Roomy".into(), group: "Test".into(), agent: "claude".into(), color: String::new(), isolated: true, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None })
            .unwrap();
        let cfg = std::path::PathBuf::from(roomy.config_dir.clone().unwrap());
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("roomy"), "").unwrap();
        core.refresh_account_usage(&roomy.id);
        assert_eq!(core.roomiest_other(&prof.id).map(|x| x.2), Some(90));
        core.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).claude.auto_switch = true;
        core.send_prompt(&chat.id, "hit the limit again").unwrap();
        let on_roomy = || core.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == chat.id).unwrap().profile_id == roomy.id;
        wait("the move to Roomy", &on_roomy);
        wait("continue on Roomy", &|| received().lines().last() == Some("continue"));
        assert!(auto().resume_at.is_none());

        // 5. Permission: the request shows up with its command, and answering sends "1".
        core.send_prompt(&chat.id, "do something danger").unwrap();
        wait("the approval to be listed", &|| core.approvals().iter().any(|a| a.chat_id == chat.id && a.tool == "Bash" && a.detail == "rm -rf build"));
        // Nothing sent by itself may answer it.
        assert!(core.send_prompt(&chat.id, "sneaky").unwrap_err().contains("waiting for your answer"));
        core.queue_prompt(&chat.id, "after the answer").unwrap();
        assert!(core.send_next_queued(&chat.id).unwrap().is_err());
        assert_eq!(auto().queue, vec!["after the answer"], "kept for later");
        assert!(core.start_run(&chat.id, "x", 2).is_err() && auto().run.is_none());
        core.answer_approval(&chat.id, true).unwrap();
        wait("the answer to reach the agent", &|| received().contains("answer:1"));
        assert!(core.approvals().is_empty());
        wait("the kept prompt to go out once the turn ends", &|| received().contains("after the answer"));
        assert!(!received().contains("sneaky"));

        // 6. A continue set for the reset is dropped once a turn has ended normally.
        std::thread::sleep(Duration::from_secs(2));
        core.set_resume(&chat.id, Some(now() + 3_600_000)).unwrap();
        core.auto.lock().unwrap().armed.insert(chat.id.clone(), now() - 60_000);
        core.send_prompt(&chat.id, "carry on by hand").unwrap();
        wait("the continue to be dropped", &|| auto().resume_at.is_none());

        // 7. Due while it's mid-turn: waits, and stays set.
        core.set_resume(&chat.id, Some(now() - 1)).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        core.note_event(&chat.id, "working", "");
        assert!(core.back_at_work(&chat.id));
        core.auto_tick();
        assert!(auto().resume_at.is_some());
        core.note_event(&chat.id, "stop", "");
        assert!(!core.back_at_work(&chat.id));

        core.stop(&chat.id);
        *crate::env::TEST_BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Against the real `claude` (your own login, a throwaway folder). Costs a few
/// tiny turns, so it only runs on request:
///   cargo test -p corral-core real_claude -- --ignored --nocapture
#[cfg(test)]
mod real {
    use super::*;

    #[test]
    fn real_usage_text_parses() {
        let day = |n| (chrono::Local::now() + chrono::Duration::days(n)).format("%b %-d").to_string();
        let t = format!("You are currently using your subscription\n\nCurrent session: 61% used · resets {} at 5:30pm (Europe/Helsinki)\nCurrent week (all models): 16% used · resets {} at 4pm (Europe/Helsinki)\n", day(1), day(6));
        let j = crate::parse_usage_text(&t).unwrap();
        let l = limits(&j);
        assert_eq!(l.session.unwrap().used, 61.0);
        assert_eq!(l.weekly.unwrap().used, 16.0);
        assert!(l.session.unwrap().resets_at.is_some() && l.weekly.unwrap().resets_at.is_some());
    }

    #[test]
    #[ignore]
    fn real_claude() {
        use crate::{Core, NewProfile};
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("corral-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let work = dir.join("proj");
        std::fs::create_dir_all(&work).unwrap();
        let core = Arc::new(Core::open(dir.join("data")).unwrap());
        let prof = core
            .add_profile(NewProfile { name: "Real".into(), group: "Test".into(), agent: "claude".into(), color: String::new(), isolated: false, allowed_folders: vec![], provider: None, url: None, host: None, remote_command: None })
            .unwrap();
        let chat = core.create_chat(&prof.id, work.to_str().unwrap(), false, None).unwrap();
        core.watch(Arc::new(|_| {}));
        let screen = || crate::strip_ansi(&String::from_utf8_lossy(&core.sessions.buffer(&chat.id).0));
        let auto = || core.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().find(|c| c.id == chat.id).unwrap().auto.clone();
        let wait = |what: &str, ok: &dyn Fn() -> bool, secs: u64| {
            let t = Instant::now();
            while !ok() {
                if t.elapsed() > Duration::from_secs(secs) {
                    let s = screen();
                    panic!("timed out: {what}\n--- screen tail ---\n{}", &s[s.len().saturating_sub(3000)..]);
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            eprintln!("ok: {what} ({:.1}s)", t.elapsed().as_secs_f32());
        };
        let stops = || core.last_event_full(&chat.id).map(|e| (e.0, e.2));

        // 1. Not running: starts Claude with the prompt; the queued one follows by itself.
        core.queue_prompt(&chat.id, "Reply with only the word PEAR").unwrap();
        core.send_prompt(&chat.id, "Reply with only the word APPLE").unwrap();
        wait("first reply", &|| screen().contains("APPLE") && stops().map(|e| e.0 == "stop").unwrap_or(false), 120);
        wait("queued prompt sent and answered", &|| auto().queue.is_empty() && screen().matches("PEAR").count() >= 2, 120);

        // 2. Keep going: ends as soon as Claude says it's done.
        std::thread::sleep(Duration::from_secs(3));
        core.start_run(&chat.id, "Reply with exactly two words on their own line: TASK COMPLETE", 3).unwrap();
        wait("task run ends on TASK COMPLETE", &|| auto().run.is_none(), 180);

        // 3. Stopped chat: the next prompt restarts it (resume) and is answered.
        std::thread::sleep(Duration::from_secs(3));
        core.mark_conversation(&chat.id);
        core.stop(&chat.id);
        std::thread::sleep(Duration::from_secs(2));
        assert!(!core.sessions.is_running(&chat.id));
        // Proof it resumed the same conversation: it remembers the first answer.
        core.send_prompt(&chat.id, "What single word did you reply with to my very first message? Reply with that word in lowercase letters only").unwrap();
        wait("restarted chat remembers 'apple'", &|| screen().contains("apple") && stops().map(|e| e.0 == "stop").unwrap_or(false), 120);

        // 4. Permission: a Bash call waits for approval, shows its command, and runs once allowed.
        std::thread::sleep(Duration::from_secs(2));
        // (WebFetch: Bash may be blocked outright by your own PreToolUse hooks.)
        core.send_prompt(&chat.id, "Use the WebFetch tool to fetch https://example.com and tell me the page title in capitals").unwrap();
        wait("the WebFetch request listed with its URL", &|| core.approvals().iter().any(|a| a.chat_id == chat.id && a.tool == "WebFetch" && a.detail.contains("example.com")), 120);
        eprintln!("approval: {:?}", core.approvals());
        core.answer_approval(&chat.id, true).unwrap();
        wait("the allowed fetch ran", &|| { let s = screen(); s.rfind("Fetch(https://example.com)").map(|i| s[i..].contains("Received")).unwrap_or(false) }, 120);
        assert!(core.approvals().is_empty());

        core.stop(&chat.id);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
