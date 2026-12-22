//! Model news: free sources only, no keys, no accounts.
//!
//! - New models from OpenRouter's public model list (`created` dates), which covers
//!   Anthropic, OpenAI, Google, Meta, Mistral, DeepSeek, Qwen and more within days.
//! - Lab and community feeds (RSS/Atom): OpenAI, Google DeepMind, Hugging Face,
//!   Simon Willison; and Hacker News stories about models with 100+ points.
//!
//! - Posts on X from AI labs and researchers: free from AINews (Latent Space's weekday recap,
//!   which links the posts), or straight from X's own API if you add an X API key.
//!
//! Results are cached in `news.json`; callers refresh at most every 30 minutes.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Item {
    pub title: String,
    pub url: String,
    pub source: String,
    /// Unix seconds.
    pub at: i64,
    /// "model" for a new model, "post" for an article, "x" for a post on X.
    pub kind: String,
    pub summary: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct News {
    pub at: i64,
    pub items: Vec<Item>,
    pub failed: Vec<String>,
    /// An X key is set and the last read worked.
    #[serde(default)]
    pub live: bool,
    #[serde(default)]
    pub x_error: Option<String>,
    /// Newest post read from X, so only newer ones are asked (and paid) for. One for all
    /// queries in older files; `x_sinces` replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_since: Option<String>,
    /// The same per query (x_queries), so one that was skipped or failed picks up where it was.
    #[serde(default)]
    pub x_sinces: Vec<Option<String>>,
    /// Posts read from X on `x_day`, against X_DAILY.
    #[serde(default)]
    pub x_day: i64,
    #[serde(default)]
    pub x_used: usize,
}

/// The biggest AI accounts: labs first, then the people who run and explain them.
const X_ACCOUNTS: [&str; 30] = [
    "OpenAI", "AnthropicAI", "claudeai", "GoogleDeepMind", "GoogleAI", "xai", "AIatMeta", "MistralAI", "deepseek_ai", "Alibaba_Qwen", "Kimi_Moonshot", "huggingface", "nvidia", "perplexity_ai", "cursor_ai",
    "OpenAIDevs", "ClaudeDevs", "GeminiApp", "cohere", "sama", "DarioAmodei", "demishassabis", "karpathy", "ylecun", "sundarpichai", "alexandr_wang", "ArtificialAnlys", "arena", "AndrewYNg", "simonw",
];
/// X bills for each post read, so stop here each day.
const X_DAILY: usize = 100;
const X_DAYS: i64 = 5;
const X_MAX: usize = 300;

const FEEDS: &[(&str, &str)] = &[
    ("OpenAI", "https://openai.com/news/rss.xml"),
    ("Google DeepMind", "https://deepmind.google/blog/rss.xml"),
    ("Hugging Face", "https://huggingface.co/blog/feed.xml"),
    ("Simon Willison", "https://simonwillison.net/atom/everything/"),
];

const MAX_AGE_DAYS: i64 = 21;
const REFRESH_SECS: i64 = 30 * 60;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).user_agent("Corral news reader").build()
}

/// Cached news if fresh enough, else fetched again (and cached).
pub fn get(dir: &Path, force: bool) -> News {
    // One fetch at a time: the Mac and the phone asking together would both pay for the same posts.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let path = dir.join("news.json");
    let read = || std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<News>(&s).ok());
    let asked = now();
    let good = |c: &News| if force { c.at > asked } else { now() - c.at < REFRESH_SECS };
    if let Some(c) = read().filter(good) {
        return c;
    }
    let _g = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // Someone else may have fetched it while this waited.
    let cached = read();
    if let Some(c) = cached.as_ref().filter(|c| good(c)) {
        return c.clone();
    }
    let mut fresh = fetch();
    if let Some(c) = &cached {
        keep_failed(&mut fresh, c);
    }
    live_posts(&mut fresh, cached.as_ref());
    if fresh.items.is_empty() {
        if let Some(c) = cached {
            return c;
        }
    }
    if let Ok(s) = serde_json::to_string(&fresh) {
        let _ = crate::store::write_private(&path, &s);
    }
    fresh
}

/// A source that couldn't be reached keeps what it had, instead of going missing until the next try.
fn keep_failed(n: &mut News, old: &News) {
    let failed = |i: &Item| {
        n.failed.iter().any(|f| match f.as_str() {
            "OpenRouter" => i.kind == "model",
            RECAP => i.kind == "x",
            f => i.kind == "post" && i.source == f,
        })
    };
    let kept: Vec<Item> = old.items.iter().filter(|i| failed(i)).cloned().collect();
    let (mut posts, mut rest): (Vec<Item>, Vec<Item>) = std::mem::take(&mut n.items).into_iter().chain(kept).partition(|i| i.kind == "x");
    tidy_rest(&mut rest);
    rest.append(&mut posts);
    n.items = rest;
    tidy_posts(&mut n.items);
}

/// Everything but posts on X: recent, newest first, each link once.
fn tidy_rest(items: &mut Vec<Item>) {
    let cutoff = now() - MAX_AGE_DAYS * 86_400;
    let mut seen = std::collections::HashSet::new();
    items.retain(|i| i.at >= cutoff && !i.title.is_empty() && seen.insert(i.url.clone()));
    items.sort_by_key(|x| std::cmp::Reverse(x.at));
    items.truncate(150);
}

const RECAP: &str = "AINews (posts on X)";

pub fn fetch() -> News {
    let a = agent();
    let mut items = Vec::new();
    let mut failed = Vec::new();
    let handles: Vec<_> = FEEDS
        .iter()
        .map(|(name, url)| {
            let a = a.clone();
            let (name, url) = (name.to_string(), url.to_string());
            std::thread::spawn(move || {
                let got = a.get(&url).call().ok().and_then(|r| r.into_string().ok()).map(|b| parse_feed(&b, &name));
                (name, got)
            })
        })
        .collect();
    let recap = { let a = a.clone(); std::thread::spawn(move || a.get("https://www.latent.space/feed").call().ok().and_then(|r| r.into_string().ok()).map(|b| recap_posts(&b))) };
    let list = { let a = a.clone(); std::thread::spawn(move || models(&a)) };
    match hacker_news(&a) {
        Some(m) => items.extend(m),
        None => failed.push("Hacker News".into()),
    }
    match list.join().ok().flatten() {
        Some(m) => items.extend(m),
        None => failed.push("OpenRouter".into()),
    }
    for h in handles {
        if let Ok((name, got)) = h.join() {
            match got {
                Some(v) if !v.is_empty() => items.extend(v),
                _ => failed.push(name),
            }
        }
    }
    tidy_rest(&mut items);
    match recap.join().ok().flatten() {
        Some(v) if !v.is_empty() => items.extend(v),
        _ => failed.push(RECAP.into()),
    }
    tidy_posts(&mut items);
    News { at: now(), items, failed, ..Default::default() }
}

/// Newest first, one entry per post on X, recent ones only.
fn tidy_posts(items: &mut Vec<Item>) {
    let cutoff = now() - X_DAYS * 86_400;
    let mut seen = std::collections::HashSet::new();
    let mut n = 0;
    items.sort_by_key(|x| std::cmp::Reverse(x.at));
    items.retain(|i| i.kind != "x" || (i.at >= cutoff && seen.insert(i.url.rsplit('/').next().unwrap_or_default().to_string()) && { n += 1; n <= X_MAX }));
}

fn handle_ok(h: &str) -> bool {
    !h.is_empty() && h.len() <= 15 && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// When a post was made: X puts the time in the top bits of its ID.
fn post_time(id: &str) -> Option<i64> {
    id.parse::<u64>().ok().filter(|i| *i > 1 << 40).map(|i| (((i >> 22) + 1_288_834_974_657) / 1000) as i64)
}

/// Every post on X linked in "https://x.com/<name>/status/<id>" form: (name, id).
fn post_links(html: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for host in ["https://x.com/", "https://twitter.com/"] {
        for (i, _) in html.match_indices(host) {
            let rest = &html[i + host.len()..];
            let Some((name, tail)) = rest.split_once("/status/") else { continue };
            let id: String = tail.chars().take_while(char::is_ascii_digit).collect();
            if handle_ok(name) && post_time(&id).is_some() && !out.iter().any(|(_, x)| *x == id) {
                out.push((name.into(), id));
            }
        }
    }
    out
}

/// Posts from AINews recaps. Each point there is one or two lines with links to the posts behind it:
/// it becomes one entry under its biggest account, plus one for every other big account it links.
pub fn recap_posts(feed: &str) -> Vec<Item> {
    let rank = |h: &str| X_ACCOUNTS.iter().position(|x| x.eq_ignore_ascii_case(h)).unwrap_or(usize::MAX);
    let mut out = vec![];
    for block in feed.split("<item").skip(1) {
        if !tag(block, "title").is_some_and(|t| t.contains("AINews")) {
            continue;
        }
        let html = tag(block, "content:encoded").unwrap_or_default();
        for li in html.split("<li").skip(1) {
            let li = li.split_once('>').map(|x| x.1).unwrap_or_default();
            let li = li.split("</li>").next().unwrap_or_default();
            let mut links = post_links(li);
            links.sort_by_key(|(h, _)| rank(h));
            if links.is_empty() {
                continue;
            }
            // Links read "@name" and mean nothing without the link, so leave them out.
            let mut plain = String::new();
            for (i, part) in li.split("<a ").enumerate() {
                let part = if i == 0 { part } else {
                    let (a, after) = part.split_once("</a>").unwrap_or((part, ""));
                    let label = a.split_once('>').map(|x| x.1).unwrap_or_default();
                    if !label.trim_start().starts_with('@') { plain.push_str(label); }
                    after
                };
                plain.push_str(part);
            }
            let clean = |s: &str| {
                let s = strip_html(&text(s)).replace(" ,", ",").replace(" .", ".");
                let mut s = s.replace(",,", ",").replace(",.", ".").replace("()", "");
                while s.contains(",,") { s = s.replace(",,", ","); }
                s.replace(",.", ".").trim_matches([' ', ',', ':']).to_string()
            };
            let bold = plain.split_once("<b>").or_else(|| plain.split_once("<strong>")).and_then(|(_, r)| r.split_once("</b>").or_else(|| r.split_once("</strong>"))).map(|(b, r)| (clean(b), clean(r)));
            let (title, summary) = match bold {
                Some((b, r)) if !b.is_empty() => (b, r),
                _ => (clean(&plain), String::new()),
            };
            for (i, (name, id)) in links.iter().enumerate() {
                if i > 0 && rank(name) == usize::MAX {
                    break;
                }
                out.push(Item { title: clip(&title, 200), url: format!("https://x.com/{name}/status/{id}"), source: format!("@{name}"), at: post_time(id).unwrap_or(0), kind: "x".into(), summary: clip(&summary, 280) });
            }
        }
    }
    out.retain(|i| !i.title.is_empty());
    out
}

/// Search for new posts by X_ACCOUNTS, without replies and reposts. X limits a query to 512 characters.
fn x_queries() -> Vec<String> {
    X_ACCOUNTS.chunks(15).map(|c| format!("({}) -is:reply -is:retweet", c.iter().map(|h| format!("from:{h}")).collect::<Vec<_>>().join(" OR "))).collect()
}

/// Where each query left off. Files from before had one mark for all of them.
fn sinces(old: Option<&News>, n: usize) -> Vec<Option<String>> {
    match old {
        Some(o) if o.x_sinces.len() == n => o.x_sinces.clone(),
        o => vec![o.and_then(|o| o.x_since.clone()); n],
    }
}

/// The newest post ID of these and the one from before.
fn newest(since: Option<String>, got: &[Item]) -> Option<String> {
    let num = |s: &String| s.parse::<u64>().unwrap_or(0);
    got.iter().filter_map(|i| i.url.rsplit('/').next().map(str::to_string)).chain(since).max_by_key(num)
}

/// Adds posts straight from X when a key is set, and carries over the ones already paid for.
fn live_posts(n: &mut News, old: Option<&News>) {
    let Some(key) = crate::models::key_get("x") else { return };
    let today = now() / 86_400;
    let old_live = old.filter(|o| o.x_since.is_some() || o.x_sinces.iter().any(Option::is_some));
    n.x_day = today;
    n.x_used = old.filter(|o| o.x_day == today).map_or(0, |o| o.x_used);
    n.x_sinces = sinces(old, x_queries().len());
    let kept: Vec<Item> = old_live.map(|o| o.items.iter().filter(|i| i.kind == "x").cloned().collect()).unwrap_or_default();
    let mut mine: Vec<Item> = vec![];
    let a = agent();
    n.live = true;
    for (i, q) in x_queries().into_iter().enumerate() {
        let room = X_DAILY.saturating_sub(n.x_used).min(50);
        if room < 10 {
            break;
        }
        let mut r = a.get("https://api.x.com/2/tweets/search/recent").set("Authorization", &format!("Bearer {key}"))
            .query("query", &q).query("max_results", &room.to_string()).query("tweet.fields", "created_at,author_id").query("expansions", "author_id").query("user.fields", "username");
        // X refuses an ID older than its seven-day window.
        if let Some(s) = n.x_sinces[i].as_deref().filter(|s| post_time(s).is_some_and(|t| t > now() - 6 * 86_400)) {
            r = r.query("since_id", s);
        }
        match r.call() {
            Ok(res) => {
                let Ok(v) = res.into_json::<serde_json::Value>() else { continue };
                let got = x_items(&v);
                n.x_used += got.len();
                n.x_sinces[i] = newest(n.x_sinces[i].take(), &got);
                mine.extend(got);
            }
            Err(e) => {
                n.live = false;
                n.x_error = Some(match e {
                    ureq::Error::Status(401 | 403, _) => "X didn't accept the key.".into(),
                    ureq::Error::Status(402, _) => "Your X developer account is out of credit.".into(),
                    ureq::Error::Status(429, _) => "X is limiting requests. Trying again later.".into(),
                    ureq::Error::Status(c, _) => format!("X answered with error {c}."),
                    _ => "Couldn't reach X.".into(),
                });
                break;
            }
        }
    }
    // Posts in the author's own words win over the recap's wording of the same post.
    mine.extend(kept);
    mine.append(&mut n.items);
    n.items = mine;
    tidy_posts(&mut n.items);
}

pub fn x_items(v: &serde_json::Value) -> Vec<Item> {
    let names: std::collections::HashMap<&str, &str> = v.pointer("/includes/users").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|u| Some((u.get("id")?.as_str()?, u.get("username")?.as_str()?))).collect();
    v.get("data").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|t| {
        let id = t.get("id")?.as_str()?;
        let name = names.get(t.get("author_id")?.as_str()?).filter(|n| handle_ok(n))?;
        Some(Item { title: clip(&text(t.get("text")?.as_str()?), 400), url: format!("https://x.com/{name}/status/{id}"), source: format!("@{name}"), at: post_time(id)?, kind: "x".into(), summary: String::new() })
    }).collect()
}

fn models(a: &ureq::Agent) -> Option<Vec<Item>> {
    let v: serde_json::Value = a.get("https://openrouter.ai/api/v1/models").call().ok()?.into_json().ok()?;
    let list = v.get("data")?.as_array()?;
    Some(
        list.iter()
            .filter_map(|m| {
                let id = m.get("id")?.as_str()?;
                let name = m.get("name").and_then(|x| x.as_str()).unwrap_or(id);
                let at = m.get("created")?.as_i64()?;
                let ctx = m.get("context_length").and_then(|x| x.as_i64()).unwrap_or(0);
                let price = m.pointer("/pricing/prompt").and_then(|x| x.as_str()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                let price = if price <= 0.0 { "free".to_string() } else { format!("${:.2}/M in", price * 1e6) };
                let ctx = if ctx >= 1000 { format!("{}k context", ctx / 1000) } else { String::new() };
                let desc = m.get("description").and_then(|x| x.as_str()).unwrap_or("");
                Some(Item {
                    title: name.to_string(),
                    url: format!("https://openrouter.ai/{id}"),
                    source: id.split('/').next().unwrap_or("model").to_string(),
                    at,
                    kind: "model".into(),
                    summary: [ctx, price, clip(desc, 180)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                })
            })
            .collect(),
    )
}

/// Hacker News stories about models with 100+ points (official Algolia search API).
fn hacker_news(a: &ureq::Agent) -> Option<Vec<Item>> {
    let mut out = Vec::new();
    // All at once: one after the other, a slow day took minutes.
    let ask = |q: &str| {
        // Match the title only: body and URL matches pulled in unrelated stories.
        let url = format!("https://hn.algolia.com/api/v1/search_by_date?query={}&tags=story&numericFilters=points%3E100&hitsPerPage=15&restrictSearchableAttributes=title", q.replace(' ', "+"));
        a.get(&url).call().ok().and_then(|r| r.into_json::<serde_json::Value>().ok())
    };
    const TOPICS: [&str; 11] = ["LLM", "Claude", "GPT", "Gemini", "Anthropic", "OpenAI", "DeepSeek", "Qwen", "Llama", "open weights", "AI model"];
    let answers: Vec<Option<serde_json::Value>> = std::thread::scope(|s| {
        let asked: Vec<_> = TOPICS.iter().map(|q| s.spawn(|| ask(q))).collect();
        asked.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    for v in answers.into_iter().flatten() {
        for h in v.get("hits").and_then(|x| x.as_array()).into_iter().flatten() {
            let title = h.get("title").and_then(|x| x.as_str()).unwrap_or_default();
            if !on_topic(title) {
                continue;
            }
            let id = h.get("objectID").and_then(|x| x.as_str()).unwrap_or_default();
            let discuss = format!("https://news.ycombinator.com/item?id={id}");
            out.push(Item {
                title: h.get("title").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                url: h.get("url").and_then(|x| x.as_str()).filter(|u| !u.is_empty()).map(str::to_string).unwrap_or_else(|| discuss.clone()),
                source: "Hacker News".into(),
                at: h.get("created_at_i").and_then(|x| x.as_i64()).unwrap_or(0),
                kind: "post".into(),
                summary: format!("{} points · {} comments", h.get("points").and_then(|x| x.as_i64()).unwrap_or(0), h.get("num_comments").and_then(|x| x.as_i64()).unwrap_or(0)),
            });
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Whether a story title is about AI models (whole-word match, so "GPT" doesn't hit "GPTed" noise).
pub fn on_topic(title: &str) -> bool {
    const WORDS: [&str; 22] = ["llm", "llms", "claude", "gpt", "chatgpt", "gemini", "anthropic", "openai", "deepseek", "qwen", "llama", "mistral", "model", "models", "ai", "agent", "agents", "codex", "copilot", "weights", "inference", "transformer"];
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| WORDS.contains(&w) || (w.starts_with("gpt") && w.len() <= 6))
}

/// Tiny RSS/Atom reader: enough for these feeds, no XML crate needed.
pub fn parse_feed(body: &str, source: &str) -> Vec<Item> {
    let (open, close) = if body.contains("<entry") { ("<entry", "</entry>") } else { ("<item", "</item>") };
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find(open) {
        let after = &rest[i..];
        let Some(j) = after.find(close) else { break };
        let block = &after[..j];
        rest = &after[j + close.len()..];
        let title = text(tag(block, "title").unwrap_or_default());
        let url = tag(block, "link").filter(|s| !s.trim().is_empty()).map(text).or_else(|| attr_href(block)).unwrap_or_default();
        let date = tag(block, "pubDate").or_else(|| tag(block, "published")).or_else(|| tag(block, "updated")).or_else(|| tag(block, "dc:date")).unwrap_or_default();
        let at = parse_date(&text(date)).unwrap_or(0);
        let summary = clip(&strip_html(&text(tag(block, "description").or_else(|| tag(block, "summary")).unwrap_or_default())), 220);
        out.push(Item { title, url, source: source.into(), at, kind: "post".into(), summary });
    }
    out
}

fn tag<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("<{name}");
    let mut from = 0;
    // match `<name>` or `<name attr…>`, not `<nameOther>`
    let start = loop {
        let i = from + block[from..].find(&pat)?;
        let next = block[i + pat.len()..].chars().next()?;
        if next == '>' || next == ' ' || next == '/' {
            break i;
        }
        from = i + pat.len();
    };
    let s = &block[start..];
    let gt = s.find('>')?;
    if s[..gt].ends_with('/') {
        return None;
    }
    let body = &s[gt + 1..];
    let end = body.find(&format!("</{name}>"))?;
    Some(&body[..end])
}

fn attr_href(block: &str) -> Option<String> {
    let mut rest = block;
    while let Some(i) = rest.find("<link") {
        let s = &rest[i..];
        let end = s.find('>')?;
        let el = &s[..end];
        if !el.contains("rel=") || el.contains("rel=\"alternate\"") {
            let h = el.find("href=\"")? + 6;
            return Some(el[h..h + el[h..].find('"')?].to_string());
        }
        rest = &s[end..];
    }
    None
}

fn text(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")).unwrap_or(s);
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&#x27;", "'").replace("&amp;", "&").trim().to_string()
}

fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= n {
        s
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end())
    }
}

fn parse_date(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc2822(s).or_else(|_| chrono::DateTime::parse_from_rfc3339(s)).map(|d| d.timestamp()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, source: &str, url: &str) -> Item {
        Item { title: "t".into(), url: url.into(), source: source.into(), at: now() - 60, kind: kind.into(), summary: String::new() }
    }

    #[test]
    fn a_failed_source_keeps_its_old_items() {
        let old = News { items: vec![item("post", "OpenAI", "a"), item("post", "Hacker News", "b"), item("model", "qwen", "c"), item("x", "@sama", "https://x.com/sama/status/1")], ..Default::default() };
        let mut n = News { items: vec![item("post", "OpenAI", "new")], failed: vec!["Hacker News".into(), RECAP.into()], ..Default::default() };
        keep_failed(&mut n, &old);
        let mut urls: Vec<&str> = n.items.iter().map(|i| i.url.as_str()).collect();
        urls.sort();
        assert_eq!(urls, ["b", "https://x.com/sama/status/1", "new"]);
    }

    #[test]
    fn each_x_query_keeps_its_own_place() {
        let post = |id: &str| item("x", "@a", &format!("https://x.com/a/status/{id}"));
        // An older file: its one mark counts for every query, then they part ways.
        let old = News { x_since: Some("100".into()), ..Default::default() };
        let mut s = sinces(Some(&old), 2);
        s[0] = newest(s[0].take(), &[post("99"), post("250"), post("180")]);
        assert_eq!(s, vec![Some("250".into()), Some("100".into())]);
        let n = News { x_sinces: s.clone(), ..Default::default() };
        assert_eq!(sinces(Some(&serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap()), 2), s);
        assert_eq!(newest(Some("7".into()), &[]), Some("7".into()));
        assert_eq!(sinces(None, 2), vec![None, None]);
    }

    #[test]
    #[ignore]
    fn live_fetch() {
        let n = fetch();
        eprintln!("{} items, failed: {:?}", n.items.len(), n.failed);
        for i in n.items.iter().take(12) { eprintln!("{} | {} | {}", i.source, i.title, i.at); }
        for i in n.items.iter().filter(|i| i.kind == "x").take(15) { eprintln!("X {} | {} | {}", i.source, i.title, i.summary); }
        eprintln!("{} posts", n.items.iter().filter(|i| i.kind == "x").count());
        assert!(n.items.len() > 10);
    }

    #[test]
    fn posts_from_a_recap() {
        let id = (((now() as u64) * 1000 - 1_288_834_974_657) << 22).to_string();
        let feed = format!(r#"<item><title><![CDATA[[AINews] Big day]]></title><content:encoded><![CDATA[<ul><li><p><b>New model out:</b> It is fast <a href="https://x.com/someone/status/{id}">@someone</a>, <a href="https://x.com/OpenAI/status/{}">@OpenAI</a>. See <a href="https://e.test">the card</a>.</p></li><li><p>No links</p></li></ul>]]></content:encoded></item><item><title>Podcast</title><content:encoded><![CDATA[<li><a href="https://x.com/a/status/{id}">@a</a> hi</li>]]></content:encoded></item>"#, id.parse::<u64>().unwrap() + 1);
        let v = recap_posts(&feed);
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!((v[0].source.as_str(), v[0].title.as_str(), v[0].summary.as_str()), ("@OpenAI", "New model out", "It is fast. See the card."));
        assert!((v[0].at - now()).abs() < 2);
    }

    #[test]
    fn posts_from_x() {
        let v = serde_json::json!({ "data": [{ "id": "2135097431272693850", "author_id": "1", "text": "Hi &amp; hello" }, { "id": "2135097431272693851", "author_id": "9", "text": "no author" }], "includes": { "users": [{ "id": "1", "username": "AnthropicAI" }] } });
        let i = x_items(&v);
        assert_eq!(i.len(), 1);
        assert_eq!((i[0].title.as_str(), i[0].url.as_str()), ("Hi & hello", "https://x.com/AnthropicAI/status/2135097431272693850"));
        assert!(x_queries().iter().all(|q| q.len() <= 512), "{:?}", x_queries().iter().map(String::len).collect::<Vec<_>>());
    }

    #[test]
    fn keeps_model_stories_only() {
        assert!(on_topic("DeepSeek-V4.1-Flash-1214"));
        assert!(on_topic("GPT-6.3 Astra is a beast at video"));
        assert!(!on_topic("GitHub Sponsors is still not paying thousands of dollars"));
        assert!(!on_topic("I'm leaving Canonical and planning to support open source"));
    }

    #[test]
    fn reads_rss_and_atom() {
        let rss = r#"<rss><channel><item><title><![CDATA[New model &amp; more]]></title><link>https://x.test/a</link><pubDate>Tue, 01 Dec 2026 10:00:00 GMT</pubDate><description>&lt;p&gt;Hi there&lt;/p&gt;</description></item></channel></rss>"#;
        let v = parse_feed(rss, "X");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "New model & more");
        assert_eq!(v[0].url, "https://x.test/a");
        assert_eq!(v[0].summary, "Hi there");
        assert!(v[0].at > 0);
        let atom = r#"<feed><entry><title>Post</title><link rel="alternate" href="https://y.test/p"/><updated>2026-12-01T10:00:00Z</updated><summary>S</summary></entry></feed>"#;
        let v = parse_feed(atom, "Y");
        assert_eq!(v[0].url, "https://y.test/p");
        assert!(v[0].at > 0);
    }
}
