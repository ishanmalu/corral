//! Usage smarts: which account has the most headroom, when each one runs out
//! at its current pace, and handoff notes for a chat that moves or starts fresh.
//!
//! The scoring and forecasting are pure functions (tested below); the `Core`
//! methods only gather each account's limits and usage history.
use crate::autopilot::{Limits, Sample, Win};
use crate::{now, safe_id, Chat, Core};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

pub const SESSION_MS: u64 = 5 * 3_600_000;
pub const WEEK_MS: u64 = 7 * 24 * 3_600_000;
/// Forecasts use the readings from this far back (inside the current window).
const LOOKBACK_MS: u64 = 3_600_000;

// ---- forecasting ------------------------------------------------------------------

/// When a window reaches 100% at the pace of the recent readings (ms), or None
/// when it lasts until its reset, isn't being used, or there's too little data.
/// `pts` are (time ms, % used). Fits a least-squares line through the readings
/// from the last hour of the current window.
pub fn runs_out(pts: &[(u64, f64)], w: Option<Win>, period_ms: u64, now: u64) -> Option<u64> {
    let w = w?;
    if w.used >= 99.5 {
        return None;
    }
    let start = w.resets_at.map(|r| r.saturating_sub(period_ms)).unwrap_or(0);
    let from = start.max(now.saturating_sub(LOOKBACK_MS));
    let pts: Vec<(f64, f64)> = pts.iter().filter(|p| p.0 >= from && p.0 <= now).map(|p| ((p.0 - from) as f64, p.1)).collect();
    if pts.len() < 2 || pts.last()?.0 - pts[0].0 < 5.0 * 60_000.0 {
        return None;
    }
    let n = pts.len() as f64;
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let per_ms = sxy / sxx;
    if per_ms <= 0.0 {
        return None;
    }
    let at = now + ((100.0 - w.used) / per_ms) as u64;
    match w.resets_at {
        Some(r) if at >= r => None,
        _ => Some(at),
    }
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    /// When the 5-hour / weekly window runs out at this pace (ms).
    pub session: Option<u64>,
    pub weekly: Option<u64>,
    /// The earlier of the two.
    pub first: Option<u64>,
    /// Same-kind account to switch to before then: (id, name).
    pub switch_to: Option<(String, String)>,
}

pub fn forecast(hist: &[Sample], l: &Limits, now: u64) -> Forecast {
    let s: Vec<(u64, f64)> = hist.iter().filter_map(|x| x.s.map(|v| (x.at, v))).collect();
    let w: Vec<(u64, f64)> = hist.iter().filter_map(|x| x.w.map(|v| (x.at, v))).collect();
    let session = runs_out(&s, l.session, SESSION_MS, now);
    let weekly = runs_out(&w, l.weekly, WEEK_MS, now);
    let first = [session, weekly].into_iter().flatten().min();
    Forecast { session, weekly, first, switch_to: None }
}

// ---- headroom scoring ----------------------------------------------------------------

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Headroom {
    pub id: String,
    pub name: String,
    /// 0–100: the usable room, after reset times and pace are counted.
    pub score: f64,
    /// % left on the tightest window that applies (None: nothing reported yet).
    pub left: Option<u32>,
    pub runs_out: Option<u64>,
    /// Short reason, shown next to the suggestion.
    pub why: String,
}

/// Does a model-only weekly cap apply to this model? Haiku has none; unknown
/// models (the account default) are treated as if it does.
fn model_cap_applies(model: Option<&str>) -> bool {
    !model.map(|m| m.to_ascii_lowercase().contains("haiku")).unwrap_or(false)
}

/// Room a window really offers: % left, plus some of what's used when it resets
/// soon (a 5h window resetting in 20 minutes is nearly fresh).
fn effective_left(w: Win, horizon_ms: u64, now: u64) -> f64 {
    let left = 100.0 - w.used;
    let soon = match w.resets_at {
        Some(r) if r > now => 1.0 - ((r - now) as f64 / horizon_ms as f64).min(1.0),
        Some(_) => 1.0,
        None => 0.0,
    };
    left + w.used * soon
}

/// Headroom for one account from its limits and forecast: (score, % left, why).
/// Unknown limits score a little under full, so a known good reading wins.
pub fn score(l: &Limits, model: Option<&str>, runs_out_at: Option<u64>, now: u64) -> (f64, Option<u32>, String) {
    let capped = l.model_weekly.filter(|_| model_cap_applies(model));
    let mut parts: Vec<(f64, &str)> = vec![];
    if let Some(w) = l.session {
        parts.push((effective_left(w, 2 * 3_600_000, now), "5h"));
    }
    if let Some(w) = l.weekly {
        parts.push((effective_left(w, 24 * 3_600_000, now), "week"));
    }
    if let Some(w) = capped {
        parts.push((effective_left(w, 24 * 3_600_000, now), "model week"));
    }
    let raw_left = [l.session, l.weekly, capped].into_iter().flatten().map(|w| 100.0 - w.used).reduce(f64::min);
    let Some((mut s, tight)) = parts.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)) else {
        return (90.0, None, "no reading yet".into());
    };
    let mut why = format!("{}% left ({tight})", raw_left.unwrap_or(s).round());
    if let Some(at) = runs_out_at {
        // Running out within the hour at this pace: a strong hint to go elsewhere.
        let mins = at.saturating_sub(now) / 60_000;
        if mins < 60 {
            s *= 0.4;
            why = format!("{why}, runs out in ~{mins}m");
        } else if mins < 180 {
            s *= 0.8;
        }
    }
    (s.clamp(0.0, 100.0), raw_left.map(|x| x.round() as u32), why)
}

/// Accounts, best first.
pub fn rank(mut rows: Vec<Headroom>) -> Vec<Headroom> {
    rows.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
    rows
}

// ---- handoff notes ---------------------------------------------------------------------

fn text_of(content: &serde_json::Value) -> String {
    match content {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => a.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        return s.to_string();
    }
    format!("{}…", s.chars().take(n).collect::<String>().trim_end())
}

/// A short summary of a Claude conversation log for a new chat to pick up
/// from: the first request, the latest requests, files touched and where the
/// last reply left off. Built from the log itself, so it costs no tokens.
pub fn handoff_from_log(log: &Path, chat: &Chat) -> String {
    use std::io::{BufRead, BufReader};
    let mut asks: Vec<String> = vec![];
    let mut files: Vec<String> = vec![];
    let mut last_reply = String::new();
    if let Ok(f) = std::fs::File::open(log) {
        for line in BufReader::new(f).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            if v["isMeta"] == true || v["isSidechain"] == true {
                continue;
            }
            let m = &v["message"];
            match v["type"].as_str() {
                Some("user") => {
                    let t = text_of(&m["content"]);
                    let t = t.trim();
                    // Skip tool results, command echoes and Corral's own continue nudges.
                    if !t.is_empty() && !t.starts_with('<') && !t.eq_ignore_ascii_case("continue") && !t.starts_with("[Request interrupted") {
                        asks.push(clip(t, 400));
                    }
                }
                Some("assistant") => {
                    let t = text_of(&m["content"]);
                    if !t.trim().is_empty() {
                        last_reply = t;
                    }
                    for b in m["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use") {
                        if let Some(p) = b["input"]["file_path"].as_str().or(b["input"]["notebook_path"].as_str()) {
                            let p = p.strip_prefix(&format!("{}/", chat.cwd)).unwrap_or(p).to_string();
                            if !files.contains(&p) {
                                files.push(p);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    handoff_text(chat, &asks, &files, &last_reply)
}

pub fn handoff_text(chat: &Chat, asks: &[String], files: &[String], last_reply: &str) -> String {
    let mut out = format!("Handoff from an earlier chat (\"{}\") in this folder. Pick up where it left off; don't redo finished work.\n", chat.title);
    if let Some(b) = &chat.branch {
        out += &format!("Branch: {b}\n");
    }
    if let Some(first) = asks.first() {
        out += &format!("\nOriginal request:\n{first}\n");
    }
    let later: &[String] = if asks.len() > 1 { &asks[asks.len().saturating_sub(4).max(1)..] } else { &[] };
    if !later.is_empty() {
        out += "\nLater requests:\n";
        for a in later {
            out += &format!("- {}\n", clip(a, 240));
        }
    }
    if !files.is_empty() {
        let from = files.len().saturating_sub(15);
        out += &format!("\nFiles touched: {}\n", files[from..].join(", "));
    }
    if !last_reply.trim().is_empty() {
        out += &format!("\nWhere it stopped (last reply):\n{}\n", clip(last_reply, 1200));
    }
    if asks.is_empty() && last_reply.trim().is_empty() {
        out += "\n(The earlier chat had no conversation yet.)\n";
    }
    out += "\nStart by checking the current state (git status, the files above), then continue.";
    out
}

// ---- Core ---------------------------------------------------------------------------------

fn flag_path(core: &Core) -> std::path::PathBuf {
    core.hooks.usage.join("smart-routing.on")
}

impl Core {
    /// Opt-in: new chats and board tasks go to the account with the most headroom.
    pub fn smart_routing(&self) -> bool {
        flag_path(self).is_file()
    }

    pub fn set_smart_routing(&self, on: bool) -> Result<(), String> {
        let p = flag_path(self);
        if on {
            crate::store::write_private(&p, "1").map_err(|e| e.to_string())
        } else {
            match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            }
        }
    }

    fn forecast_for(&self, profile: &str, hist: &HashMap<String, Vec<Sample>>) -> Forecast {
        forecast(hist.get(profile).map(Vec::as_slice).unwrap_or(&[]), &self.account_limits(profile), now())
    }

    fn rank_accounts(&self, ids: Vec<(String, String)>, model: Option<&str>, hist: &HashMap<String, Vec<Sample>>) -> Vec<Headroom> {
        let t = now();
        rank(
            ids.into_iter()
                .filter(|(id, _)| !self.over_plan(id))
                .map(|(id, name)| {
                    let f = self.forecast_for(&id, hist);
                    let (score, left, why) = score(&self.account_limits(&id), model, f.first, t);
                    Headroom { id, name, score, left, runs_out: f.first, why }
                })
                .collect(),
        )
    }

    /// Accounts of `agent` (that may open `folder`, when given), best first.
    pub fn route(&self, agent: &str, folder: Option<&str>, model: Option<&str>) -> Vec<Headroom> {
        let ids: Vec<(String, String)> = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            db.profiles.iter().filter(|p| p.agent == agent && folder.map(|f| crate::guard::check(&db, p, f).is_ok()).unwrap_or(true)).map(|p| (p.id.clone(), p.name.clone())).collect()
        };
        self.rank_accounts(ids, model, &self.usage_history())
    }

    /// The account a new chat should use: `profile` itself, unless smart routing
    /// is on and another account of the same kind has clearly more room.
    pub fn routed_profile(&self, profile: &str, folder: &str, model: Option<&str>) -> String {
        if !self.smart_routing() {
            return profile.into();
        }
        let agent = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().find(|p| p.id == profile).map(|p| p.agent.clone());
        let Some(agent) = agent else { return profile.into() };
        pick(&self.route(&agent, Some(folder), model), profile)
    }

    /// Run-out forecast per account, with an account to switch to before then.
    pub fn forecasts(&self) -> HashMap<String, Forecast> {
        let profiles: Vec<(String, String, String)> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().map(|p| (p.id.clone(), p.name.clone(), p.agent.clone())).collect();
        let hist = self.usage_history();
        let mut out = HashMap::new();
        for (id, _, agent) in &profiles {
            let mut f = self.forecast_for(id, &hist);
            if f.first.is_some() {
                let same: Vec<(String, String)> = profiles.iter().filter(|p| &p.2 == agent && &p.0 != id).map(|p| (p.0.clone(), p.1.clone())).collect();
                f.switch_to = self.rank_accounts(same, None, &hist).into_iter().find(|h| h.score >= 30.0 && h.runs_out.is_none()).map(|h| (h.id, h.name));
            }
            if f != Forecast::default() {
                out.insert(id.clone(), f);
            }
        }
        out
    }

    /// A handoff summary of a chat's conversation so far.
    pub fn handoff_summary(&self, id: &str) -> Result<String, String> {
        safe_id(id)?;
        let (chat, prof) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter().find(|c| c.id == id).cloned().ok_or("Chat not found.")?;
            let p = db.profiles.iter().find(|p| p.id == c.profile_id).cloned().ok_or("Account not found.")?;
            (c, p)
        };
        let log = chat.agent_session.as_ref().filter(|_| chat.has_conversation && prof.agent == "claude").and_then(|s| crate::autopilot::session_log(&prof, s));
        Ok(match log {
            Some(l) => handoff_from_log(&l, &chat),
            None => handoff_text(&chat, &[], &[], ""),
        })
    }

    /// Starts a fresh chat (on `to`, or the same account) in the same folder,
    /// seeded with a handoff summary of this one. Returns the new chat.
    pub fn handoff_chat(&self, id: &str, to: Option<&str>) -> Result<Chat, String> {
        let summary = self.handoff_summary(id)?;
        let (profile, folder, model) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let c = db.chats.iter().find(|c| c.id == id).ok_or("Chat not found.")?;
            // Same folder, so the new chat sees the work so far. A worktree chat is made on its repo
            // (folder rules are about that), then given the worktree and its branch.
            (to.map(str::to_string).unwrap_or(c.profile_id.clone()), c.origin.clone().unwrap_or(c.cwd.clone()), c.model.clone())
        };
        let mut chat = self.create_chat(&profile, &folder, false, model.as_deref())?;
        {
            let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let old = db.chats.iter().find(|c| c.id == id).cloned().ok_or("Chat not found.")?;
            if let (Some(_), Some(c)) = (&old.origin, db.chats.iter_mut().find(|c| c.id == chat.id)) {
                (c.cwd, c.origin, c.branch, c.base) = (old.cwd, old.origin, old.branch, old.base);
                chat = c.clone();
                self.store.save(&db)?;
            }
        }
        self.send_prompt(&chat.id, &summary)?;
        Ok(chat)
    }
}

/// The routing choice: switch only on a clear margin, so chats don't flip
/// between near-equal accounts.
pub fn pick(ranked: &[Headroom], current: &str) -> String {
    let mine = ranked.iter().find(|h| h.id == current).map(|h| h.score).unwrap_or(0.0);
    match ranked.first() {
        Some(best) if best.id != current && best.score > mine + 10.0 => best.id.clone(),
        _ => current.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: u64 = 60_000;
    const T0: u64 = 1_800_000_000_000;

    fn w(used: f64, resets_in: Option<u64>) -> Win {
        Win { used, resets_at: resets_in.map(|d| T0 + d) }
    }

    fn h(id: &str, s: f64) -> Headroom {
        Headroom { id: id.into(), name: id.into(), score: s, left: None, runs_out: None, why: String::new() }
    }

    #[test]
    fn forecast_linear_burn() {
        // 10% per 30 minutes, 60% used now, reset in 4h: 40% left lasts 2h.
        let pts = [(T0 - 30 * M, 50.0), (T0 - 15 * M, 55.0), (T0, 60.0)];
        let at = runs_out(&pts, Some(w(60.0, Some(240 * M))), SESSION_MS, T0).unwrap();
        assert!(((at - T0) / M).abs_diff(120) <= 1, "{}", (at - T0) / M);
    }

    #[test]
    fn forecast_none_when_reset_comes_first() {
        let pts = [(T0 - 30 * M, 50.0), (T0, 60.0)];
        assert_eq!(runs_out(&pts, Some(w(60.0, Some(60 * M))), SESSION_MS, T0), None);
    }

    #[test]
    fn forecast_needs_rising_usage_and_enough_span() {
        let flat = [(T0 - 30 * M, 60.0), (T0, 60.0)];
        assert_eq!(runs_out(&flat, Some(w(60.0, None)), SESSION_MS, T0), None);
        let short = [(T0 - 2 * M, 50.0), (T0, 60.0)];
        assert_eq!(runs_out(&short, Some(w(60.0, None)), SESSION_MS, T0), None);
        assert_eq!(runs_out(&[(T0, 60.0)], Some(w(60.0, None)), SESSION_MS, T0), None);
        assert_eq!(runs_out(&flat, None, SESSION_MS, T0), None);
        assert_eq!(runs_out(&flat, Some(w(100.0, None)), SESSION_MS, T0), None);
    }

    #[test]
    fn forecast_ignores_readings_from_before_the_window() {
        // The window began 30 min ago (reset in 4.5h); a 90% reading from the
        // previous window must not make it look like usage fell.
        let pts = [(T0 - 50 * M, 90.0), (T0 - 20 * M, 10.0), (T0, 20.0)];
        let at = runs_out(&pts, Some(w(20.0, Some(270 * M))), SESSION_MS, T0).unwrap();
        // 10% per 20 min, 80% left: 160 min.
        assert!(((at - T0) / M).abs_diff(160) <= 1, "{}", (at - T0) / M);
    }

    #[test]
    fn forecast_from_samples_picks_earliest() {
        let hist = vec![Sample { at: T0 - 30 * M, s: Some(40.0), w: Some(90.0) }, Sample { at: T0, s: Some(50.0), w: Some(95.0) }];
        let l = Limits { session: Some(w(50.0, Some(260 * M))), weekly: Some(w(95.0, Some(3 * 24 * 60 * M))), model_weekly: None };
        let f = forecast(&hist, &l, T0);
        assert!(f.session.is_some() && f.weekly.is_some());
        // 5% left at 5%/30 min goes before 50% left at 10%/30 min.
        assert_eq!(f.first, f.weekly);
    }

    #[test]
    fn score_prefers_more_room() {
        let roomy = Limits { session: Some(w(20.0, Some(200 * M))), weekly: Some(w(30.0, None)), model_weekly: None };
        let tight = Limits { session: Some(w(85.0, Some(200 * M))), weekly: Some(w(30.0, None)), model_weekly: None };
        assert!(score(&roomy, None, None, T0).0 > score(&tight, None, None, T0).0);
        assert_eq!(score(&tight, None, None, T0).1, Some(15));
    }

    #[test]
    fn score_counts_a_soon_reset_as_room() {
        // 95% used but resets in 6 minutes: nearly a fresh window.
        let resetting = Limits { session: Some(w(95.0, Some(6 * M))), weekly: None, model_weekly: None };
        let half = Limits { session: Some(w(50.0, Some(200 * M))), weekly: None, model_weekly: None };
        assert!(score(&resetting, None, None, T0).0 > score(&half, None, None, T0).0);
    }

    #[test]
    fn score_weekly_cap_binds() {
        let l = Limits { session: Some(w(10.0, Some(200 * M))), weekly: Some(w(92.0, Some(4 * 24 * 60 * M))), model_weekly: None };
        let (s, left, why) = score(&l, None, None, T0);
        assert!(s < 15.0);
        assert_eq!(left, Some(8));
        assert!(why.contains("week"), "{why}");
    }

    #[test]
    fn score_model_cap_only_for_capped_models() {
        let l = Limits { session: Some(w(10.0, None)), weekly: Some(w(10.0, None)), model_weekly: Some(w(97.0, None)) };
        assert!(score(&l, Some("claude-opus-5-5"), None, T0).0 < 5.0);
        assert!(score(&l, Some("claude-haiku-5-5"), None, T0).0 > 80.0);
    }

    #[test]
    fn score_penalises_imminent_run_out_and_unknown() {
        let l = Limits { session: Some(w(40.0, Some(240 * M))), weekly: None, model_weekly: None };
        let calm = score(&l, None, None, T0).0;
        let burning = score(&l, None, Some(T0 + 30 * M), T0);
        assert!(burning.0 < calm * 0.5);
        assert!(burning.2.contains("runs out"));
        let unknown = score(&Limits::default(), None, None, T0);
        assert_eq!(unknown.1, None);
        assert!(unknown.0 < 100.0 && unknown.0 > calm);
    }

    #[test]
    fn rank_and_pick() {
        let r = rank(vec![h("a", 20.0), h("b", 80.0), h("c", 50.0)]);
        assert_eq!(r.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
        assert_eq!(pick(&r, "a"), "b");
        // No clear margin: stay.
        assert_eq!(pick(&rank(vec![h("a", 75.0), h("b", 80.0)]), "a"), "a");
        assert_eq!(pick(&r, "b"), "b");
        assert_eq!(pick(&[], "a"), "a");
    }

    fn chat() -> Chat {
        serde_json::from_value(serde_json::json!({
            "id": "c1", "profileId": "p", "title": "Dark mode", "cwd": "/w", "createdAt": 0,
            "lastActive": 0, "archived": false, "startedOnce": true, "branch": "feat/dark"
        }))
        .unwrap()
    }

    #[test]
    fn handoff_from_a_log() {
        let dir = std::env::temp_dir().join(format!("corral-handoff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("s.jsonl");
        let lines = [
            r#"{"type":"user","message":{"role":"user","content":"Add a dark mode toggle"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"/w/src/App.tsx"}},{"type":"text","text":"Added the toggle."}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"user","message":{"content":"continue"}}"#,
            r#"{"type":"user","isMeta":true,"message":{"content":"meta noise"}}"#,
            r#"{"type":"user","message":{"content":"Now persist it"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Saved in localStorage; tests still to run."}]}}"#,
        ];
        std::fs::write(&log, lines.join("\n")).unwrap();
        let s = handoff_from_log(&log, &chat());
        assert!(s.contains("Original request:\nAdd a dark mode toggle"), "{s}");
        assert!(s.contains("- Now persist it"), "{s}");
        assert!(!s.contains("- continue") && !s.contains("meta noise"), "{s}");
        assert!(s.contains("Files touched: src/App.tsx"), "{s}");
        assert!(s.contains("tests still to run"));
        assert!(s.contains("Branch: feat/dark"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handoff_without_conversation() {
        let s = handoff_text(&chat(), &[], &[], "");
        assert!(s.contains("no conversation yet"));
        let many: Vec<String> = (0..10).map(|i| format!("ask {i}")).collect();
        let s = handoff_text(&chat(), &many, &[], "");
        assert!(s.contains("Original request:\nask 0"));
        assert!(s.contains("- ask 9") && s.contains("- ask 6") && !s.contains("- ask 5"), "{s}");
    }
}
