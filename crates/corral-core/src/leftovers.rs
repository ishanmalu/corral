//! What a chat leaves undone goes to the task board by itself: open steps of the agent's plan,
//! and the "Still to do" kind of list in its last reply. Read again each time a turn ends, so a
//! step the agent finished moves to Done and one it dropped goes away.
//!
//! These come from an agent's words, so nothing here ever starts on its own: you press Start.
use crate::tasks::{Board, Task, DONE, RUNNING, TODO};
use crate::{new_id, now, Core};

/// At most this many from one chat.
const MAX: usize = 15;
/// Cards you deleted, so they don't come back at the next turn's end.
const MAX_HIDDEN: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub text: String,
    /// Something only you can do (sign in, decide, test on a device), not the agent.
    pub yours: bool,
}

/// Markdown marks off, spaces tidied: "**Fix** the [bug](url)" → "Fix the bug".
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    // [words](address) → words
    while let Some(open) = rest.find('[') {
        let Some((mid, end)) = rest[open..].find("](").and_then(|m| rest[open + m..].find(')').map(|e| (open + m, open + m + e))) else { break };
        out += &rest[..open];
        out += &rest[open + 1..mid];
        rest = &rest[end + 1..];
    }
    out += rest;
    out.replace("**", "").replace('`', "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How two wordings are compared.
fn key(s: &str) -> String {
    plain(s).to_lowercase().trim_end_matches(['.', ':', ';']).chars().take(200).collect()
}

/// A list line without its mark ("- x", "* x", "• x", "3. x", "3) x"), and whether it's ticked off.
fn item(line: &str) -> Option<(&str, bool)> {
    let l = line.trim_start();
    let rest = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).or_else(|| l.strip_prefix("• ")).or_else(|| {
        let digits = l.chars().take_while(char::is_ascii_digit).count();
        if digits == 0 || digits > 2 {
            return None;
        }
        l[digits..].strip_prefix(". ").or_else(|| l[digits..].strip_prefix(") "))
    })?;
    let rest = rest.trim_start();
    let ticked = ["[x]", "[X]", "✓", "✅", "~~"].iter().any(|m| rest.starts_with(m));
    Some((rest.strip_prefix("[ ]").unwrap_or(rest).trim(), ticked))
}

/// A heading over a list of things not done yet. Some(true): they're for you.
fn heading(line: &str) -> Option<bool> {
    let l = line.trim();
    let bold = l.starts_with("**") && l.trim_end_matches([':', '.']).ends_with("**");
    let marked = l.starts_with('#') || bold || l.ends_with(':');
    if !marked || l.chars().count() > 100 || item(l).is_some() {
        return None;
    }
    let t = key(l.trim_start_matches('#')).replace('’', "'");
    // Left alone on purpose, or simply busy: not work for later.
    if ["on purpose", "as it is", "as is", "as they are", "still working", "still running", "nothing"].iter().any(|w| t.contains(w)) {
        return None;
    }
    let open = [
        "still to do", "left to do", "left to fix", "what's left", "whats left", "what is left", "not done", "not yet done", "still open", "left open", "still pending", "pending work",
        "remaining", "still untested", "not tested", "still missing", "left for", "things left", "still for you", "still needs", "still needed", "still yours", "still waiting on you",
        "still by hand", "to do next", "outstanding",
    ];
    if !open.iter().any(|w| t.contains(w)) {
        return None;
    }
    Some(["for you", "needs you", "yours", "on you", "by hand", "you need", "your decision"].iter().any(|w| t.contains(w)))
}

/// The undone things a reply lists. None: it has no such list, so an earlier one still stands.
pub fn from_reply(text: &str) -> Option<Vec<Left>> {
    let mut found = false;
    let mut out: Vec<Left> = vec![];
    let mut under: Option<bool> = None;
    let mut code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        if code || line.trim().is_empty() {
            continue;
        }
        if let Some(yours) = heading(line) {
            under = Some(yours);
            continue;
        }
        let Some(yours) = under else { continue };
        let nested = line.starts_with("  ") || line.starts_with('\t');
        match item(line) {
            Some((t, ticked)) => {
                found = true;
                let t = plain(t);
                // Points under a point explain it.
                if !nested && !ticked && t.chars().count() > 2 && !out.iter().any(|o| key(&o.text) == key(&t)) {
                    out.push(Left { text: t.chars().take(1000).collect(), yours });
                }
            }
            None if !nested => under = None,
            None => {}
        }
    }
    out.truncate(MAX);
    found.then_some(out)
}

/// A short name for the card: the start of its first sentence.
fn title(text: &str) -> String {
    let first = text.split(". ").next().unwrap_or(text);
    let first = first.split(": ").next().filter(|s| s.chars().count() > 12).unwrap_or(first).trim_end_matches(['.', ':']);
    if first.chars().count() <= 90 {
        return first.to_string();
    }
    format!("{}…", first.chars().take(88).collect::<String>().trim_end())
}

/// What a chat says now. `done`: keys of finished plan steps. `plan` / `reply`: whether there is
/// such a list; without one, what it listed before stands.
struct News {
    done: Vec<String>,
    open: Vec<(&'static str, Left)>,
    plan: bool,
    reply: bool,
}

/// Brings the board in line with what a chat says now.
fn update(b: &mut Board, id: &str, chat_title: &str, folder: &str, agent: &str, n: News) {
    let mine = |t: &Task| t.from.as_deref() == Some(id);
    let open: Vec<String> = n.open.iter().map(|o| key(&o.1.text)).collect();
    for t in b.tasks.iter_mut().filter(|t| mine(t) && (t.status == TODO || t.status == RUNNING)) {
        if t.left.as_ref().is_some_and(|k| n.done.contains(k)) {
            (t.status, t.updated_at) = (DONE.into(), now());
        }
    }
    // Gone from a newer list. One you edited or started is yours now, so it stays.
    b.tasks.retain(|t| {
        let newer = if t.source.as_deref() == Some("plan") { n.plan } else { n.reply };
        let dropped = t.left.as_ref().is_some_and(|k| *k == key(&t.prompt) && !open.contains(k));
        !(mine(t) && t.status == TODO && newer && dropped)
    });
    for (source, l) in n.open {
        let k = key(&l.text);
        let known = b.tasks.iter().any(|t| mine(t) && t.status != DONE && t.left.as_ref() == Some(&k));
        if known || b.hidden.contains(&format!("{id}|{k}")) {
            continue;
        }
        let order = b.tasks.iter().filter(|t| t.status == TODO).map(|t| t.order).max().unwrap_or(0) + 1;
        b.tasks.push(Task {
            id: new_id(),
            title: title(&l.text),
            prompt: l.text,
            folder: folder.into(),
            agent: agent.into(),
            check: None,
            status: TODO.into(),
            chat_id: None,
            check_result: None,
            note: None,
            order,
            created_at: now(),
            updated_at: now(),
            from: Some(id.into()),
            from_title: Some(chat_title.into()),
            left: Some(k),
            source: Some(source.into()),
            yours: l.yours,
        });
    }
}

/// Deleting a collected card hides that step for good.
pub(crate) fn hide(b: &mut Board, id: &str) {
    let Some(k) = b.tasks.iter().find(|t| t.id == id).and_then(|t| Some(format!("{}|{}", t.from.as_ref()?, t.left.as_ref()?))) else { return };
    b.hidden.push(k);
    let extra = b.hidden.len().saturating_sub(MAX_HIDDEN);
    b.hidden.drain(..extra);
}

impl Core {
    /// A chat's turn ended: put what it left undone on the board, tick off what it finished.
    pub(crate) fn collect_left(&self, id: &str) {
        if !self.task_board().collect_left {
            return;
        }
        let Ok((_, chat)) = self.chat_dir(id) else { return };
        let Some(prof) = self.chat_profile(id).filter(|p| p.agent == "claude" || p.agent == "codex") else { return };
        let plan = self.chat_todos(id);
        let reply = self.last_reply(id).and_then(|r| from_reply(&r));
        if plan.is_empty() && reply.is_none() {
            return;
        }
        let mut open: Vec<(&'static str, Left)> = plan.iter().filter(|t| t.status != "completed").map(|t| ("plan", Left { text: plain(&t.content), yours: false })).collect();
        for l in reply.iter().flatten() {
            if !open.iter().any(|o| key(&o.1.text) == key(&l.text)) {
                open.push(("reply", l.clone()));
            }
        }
        open.truncate(MAX);
        let done = plan.iter().filter(|t| t.status == "completed").map(|t| key(&t.content)).collect();
        let news = News { done, open, plan: !plan.is_empty(), reply: reply.is_some() };

        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        update(&mut db.tasks, id, &chat.title, chat.origin.as_deref().unwrap_or(&chat.cwd), &prof.agent, news);
        let _ = self.store.save(&db);
    }

    /// Goes on with what a chat left, in that same chat: it knows the work. One prompt for all of
    /// `ids`; after the current turn when it's busy. None: that chat is gone, so start fresh.
    pub(crate) fn continue_left(&self, chat: &str, ids: &[String]) -> Option<Result<(), String>> {
        let there = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).chats.iter().any(|c| c.id == chat && !c.archived);
        if !there {
            return None;
        }
        let mut texts = vec![];
        for id in ids {
            let took = self.edit_task(id, |t| {
                let free = t.status != RUNNING;
                if free {
                    (t.status, t.chat_id, t.note, t.check_result) = (RUNNING.into(), Some(chat.to_string()), None, None);
                }
                free.then(|| t.prompt.clone())
            });
            if let Ok(Some(t)) = took {
                texts.push((id, t));
            }
        }
        let list = match texts.as_slice() {
            [] => return Some(Ok(())),
            [(_, one)] => one.clone(),
            many => many.iter().enumerate().map(|(i, (_, t))| format!("({}) {t}", i + 1)).collect::<Vec<_>>().join(" "),
        };
        let list = list.split_whitespace().collect::<Vec<_>>().join(" ");
        let say = format!("Go on with this, from what was left to do: {}. When you're done, list anything still not done under \"Still to do:\".", list.trim_end_matches('.'));
        let sent = if self.mid_turn(chat) { self.queue_prompt(chat, &say).map(|_| ()) } else { self.send_prompt(chat, &say) };
        if let Err(e) = &sent {
            for (id, _) in &texts {
                let _ = self.edit_task(id, |t| (t.status, t.chat_id, t.note) = (TODO.into(), None, Some(e.clone())));
            }
        }
        Some(sent)
    }

    /// "Continue all" for what one chat left (not the things only you can do).
    pub fn left_continue(&self, chat: &str) -> Result<usize, String> {
        let mut mine: Vec<Task> = self.task_board().tasks.into_iter().filter(|t| t.from.as_deref() == Some(chat) && t.status == TODO && !t.yours).collect();
        mine.sort_by_key(|t| t.order);
        let ids: Vec<String> = mine.into_iter().map(|t| t.id).collect();
        if ids.is_empty() {
            return Err("Nothing left there for an agent to do.".into());
        }
        self.continue_left(chat, &ids).ok_or("That chat is gone. Start its tasks one by one instead.")??;
        Ok(ids.len())
    }

    pub fn task_set_collect(&self, on: bool) -> Result<Board, String> {
        let mut db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        db.tasks.collect_left = on;
        self.store.save(&db)?;
        Ok(db.tasks.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(s: &str) -> Vec<String> {
        from_reply(s).unwrap_or_default().into_iter().map(|l| l.text).collect()
    }

    #[test]
    fn finds_what_a_reply_says_is_left() {
        let r = "All tests pass.\n\n**What changed**\n- the menu\n\n**Still to do:**\n1. **Login page**: the button. More words.\n   - a detail\n2. Check [the site](https://x.dev) in `dark` mode\n- [x] ticked\n\nThat's all.\n- not this\n\n## Left for you\n\n- Sign in to the shop\n";
        let l = from_reply(r).unwrap();
        assert_eq!(l.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["Login page: the button. More words.", "Check the site in dark mode", "Sign in to the shop"]);
        assert_eq!(l.iter().map(|x| x.yours).collect::<Vec<_>>(), [false, false, true]);
        for h in ["**Not done yet**", "Still open:", "## What’s left", "**Still untested in the real app:**", "**Left to do:**", "**Still pending:**"] {
            assert_eq!(texts(&format!("{h}\n- thing one")), ["thing one"], "{h}");
        }
    }

    #[test]
    fn other_lists_are_left_alone() {
        for r in [
            "**Left as they are on purpose:**\n- a thing",
            "**What changed**\n- a thing",
            "Two are still working:\n- a thing",
            "I have what's left in mind, honestly\n- a thing",
            "Nothing left to do:\n- a thing",
            "```\nStill to do:\n- a thing\n```",
        ] {
            assert!(from_reply(r).is_none(), "{r}");
        }
        assert_eq!(from_reply("Still to do:\n- [x] all of it"), Some(vec![]), "a list with everything ticked is still the newest list");
    }

    #[test]
    fn titles_are_short() {
        assert_eq!(title("Login page button: it does nothing. Fix it."), "Login page button");
        assert!(title(&"word ".repeat(60)).chars().count() < 92);
    }

    #[test]
    fn the_board_follows_the_chat() {
        let mut b = Board::default();
        let l = |s: &str| Left { text: s.into(), yours: false };
        let go = |b: &mut Board, done: &[&str], open: Vec<(&'static str, Left)>, plan, reply| update(b, "c1", "Shop", "/shop", "claude", News { done: done.iter().map(|d| key(d)).collect(), open, plan, reply });
        let at = |b: &Board, t: &str| b.tasks.iter().find(|x| x.prompt == t).map(|x| x.status.clone());

        go(&mut b, &[], vec![("plan", l("Fix login")), ("plan", l("Add tests")), ("reply", l("Check on iPad"))], true, true);
        assert_eq!(b.tasks.len(), 3);
        // The same again changes nothing.
        go(&mut b, &[], vec![("plan", l("Fix login")), ("plan", l("Add tests.")), ("reply", l("Check on iPad"))], true, true);
        assert_eq!(b.tasks.len(), 3);
        // One done, one dropped; the reply had no list this time, so that one stands.
        go(&mut b, &["Fix login"], vec![], true, false);
        assert_eq!((at(&b, "Fix login"), at(&b, "Add tests"), at(&b, "Check on iPad")), (Some(DONE.into()), None, Some(TODO.into())));
        // Deleted: it doesn't come back. Edited: it stays.
        let id = b.tasks.iter().find(|t| t.prompt == "Check on iPad").unwrap().id.clone();
        hide(&mut b, &id);
        b.tasks.retain(|t| t.id != id);
        go(&mut b, &[], vec![("reply", l("Check on iPad")), ("reply", l("Write docs"))], false, true);
        assert_eq!(at(&b, "Check on iPad"), None);
        b.tasks.iter_mut().find(|t| t.prompt == "Write docs").unwrap().prompt = "Write docs, short ones".into();
        go(&mut b, &[], vec![], false, true);
        assert_eq!(at(&b, "Write docs, short ones"), Some(TODO.into()));
        // Another chat's cards are never touched.
        update(&mut b, "c2", "Other", "/o", "codex", News { done: vec![], open: vec![], plan: true, reply: true });
        assert_eq!(at(&b, "Write docs, short ones"), Some(TODO.into()));
    }
}
