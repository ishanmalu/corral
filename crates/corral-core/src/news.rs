//! Model news: free sources only, no keys, no accounts.
//!
//! - New models from OpenRouter's public model list (`created` dates), which covers
//!   Anthropic, OpenAI, Google, Meta, Mistral, DeepSeek, Qwen and more within days.
//! - Lab and community feeds (RSS/Atom): OpenAI, Google DeepMind, Hugging Face,
//!   Simon Willison; and Hacker News stories about models with 100+ points.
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
    /// "model" for a new model, "post" for an article.
    pub kind: String,
    pub summary: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct News {
    pub at: i64,
    pub items: Vec<Item>,
    pub failed: Vec<String>,
}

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
    let path = dir.join("news.json");
    let cached: Option<News> = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok());
    if let Some(c) = &cached {
        if !force && now() - c.at < REFRESH_SECS {
            return c.clone();
        }
    }
    let fresh = fetch();
    if fresh.items.is_empty() {
        if let Some(c) = cached {
            return c;
        }
    }
    if let Ok(s) = serde_json::to_string(&fresh) {
        let _ = std::fs::write(&path, s);
    }
    fresh
}

pub fn fetch() -> News {
    let a = agent();
    let cutoff = now() - MAX_AGE_DAYS * 86_400;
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
    match hacker_news(&a) {
        Some(m) => items.extend(m),
        None => failed.push("Hacker News".into()),
    }
    match models(&a) {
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
    items.retain(|i| i.at >= cutoff && !i.title.is_empty());
    items.sort_by_key(|x| std::cmp::Reverse(x.at));
    items.dedup_by(|a, b| a.url == b.url);
    items.truncate(150);
    News { at: now(), items, failed }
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
    for q in ["LLM", "Claude", "GPT", "Gemini", "Anthropic", "OpenAI", "DeepSeek", "Qwen", "Llama", "open weights", "AI model"] {
        // Match the title only: body and URL matches pulled in unrelated stories.
        let url = format!("https://hn.algolia.com/api/v1/search_by_date?query={}&tags=story&numericFilters=points%3E100&hitsPerPage=15&restrictSearchableAttributes=title", q.replace(' ', "+"));
        let Some(v) = a.get(&url).call().ok().and_then(|r| r.into_json::<serde_json::Value>().ok()) else { continue };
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

    #[test]
    #[ignore]
    fn live_fetch() {
        let n = fetch();
        eprintln!("{} items, failed: {:?}", n.items.len(), n.failed);
        for i in n.items.iter().take(12) { eprintln!("{} | {} | {}", i.source, i.title, i.at); }
        assert!(n.items.len() > 10);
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
