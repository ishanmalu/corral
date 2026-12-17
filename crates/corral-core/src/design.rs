//! Design studio: one brief, several models or tries in parallel, SVG variants side by side.
use crate::models::{self, Msg};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub provider: String,
    pub model: String,
    /// Clean SVG, or empty when it failed.
    pub svg: String,
    pub error: Option<String>,
}

fn kind_hint(kind: &str) -> &'static str {
    match kind {
        "icon" => "an app icon: a 1024×1024 rounded square, one bold symbol, works at 32px",
        "hero" => "a landing-page hero mockup: 1440×900, headline, short subline, one button, a product visual",
        "card" => "a social or business card: 1200×630, the name large, one line of text, simple shapes",
        _ => "a logo: a mark plus the wordmark, on a 800×400 canvas, works in one colour",
    }
}

/// The prompt every variant gets; `n` = which try, so the same model still varies.
pub fn prompt(brief: &str, kind: &str, n: usize, more_like: Option<&str>) -> String {
    let base = format!(
        "Design {} for: {}\n\nReply with ONLY one complete <svg> element (with a viewBox), no prose, no markdown fences. \
         Use flat shapes and text, real fonts only via font-family stacks (system-ui, Georgia, monospace). \
         No <script>, no <foreignObject>, no external images or links. This is variation #{} — take a distinct direction.",
        kind_hint(kind), brief.trim(), n + 1
    );
    match more_like {
        Some(svg) => format!("{base}\n\nStay close to this one the user liked, but push it further:\n{svg}"),
        None => base,
    }
}

/// Pulls the <svg>…</svg> out of a reply and drops anything that could run or load:
/// scripts, foreignObject, event handlers, external hrefs. Rendered only as an <img> too.
pub fn clean_svg(reply: &str) -> Option<String> {
    let lower = reply.to_lowercase();
    let start = lower.find("<svg")?;
    let end = lower.rfind("</svg>")? + "</svg>".len();
    if end <= start {
        return None;
    }
    let svg = &reply[start..end];
    let l = svg.to_lowercase();
    let bad = ["<script", "<foreignobject", "javascript:", "<iframe", "<embed", "<object", "data:text/html"];
    if bad.iter().any(|b| l.contains(b)) {
        return None;
    }
    if has_handler(&l) || external_href(&l) {
        return None;
    }
    Some(svg.to_string())
}

/// Any on…= attribute (onload, onclick…).
fn has_handler(l: &str) -> bool {
    let b = l.as_bytes();
    (0..b.len().saturating_sub(3)).any(|i| {
        // Any non-name character can separate attributes in HTML parsing: space, / or a quote.
        let sep = !(b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b'_' | b':' | b'.'));
        if !(sep && b[i + 1] == b'o' && b[i + 2] == b'n') {
            return false;
        }
        let mut j = i + 3;
        while j < b.len() && b[j].is_ascii_alphabetic() {
            j += 1;
        }
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        j > i + 3 && j < b.len() && b[j] == b'='
    })
}

/// href or xlink:href pointing anywhere but inside the file (http, //, data:…).
fn external_href(l: &str) -> bool {
    let c: String = l.chars().filter(|ch| !ch.is_whitespace()).collect();
    c.match_indices("href=").any(|(i, _)| {
        let v = c[i + 5..].trim_start_matches(['"', '\'', '`']);
        !(v.starts_with('#') || v.is_empty())
    })
}

/// Runs each (provider, model) pick in its own thread; returns in the same order.
pub fn generate(picks: &[(String, String)], brief: &str, kind: &str, more_like: Option<&str>, brand: Option<&str>) -> Vec<Variant> {
    let handles: Vec<_> = picks
        .iter()
        .enumerate()
        .map(|(i, (p, m))| {
            let (p, m) = (p.clone(), m.clone());
            let mut msg = prompt(brief, kind, i, more_like);
            if let Some(b) = brand {
                msg.push_str("\n\n");
                msg.push_str(b);
            }
            std::thread::spawn(move || {
                let cancel = AtomicBool::new(false);
                let r = models::stream(&p, &m, &[Msg { role: "user".into(), content: msg, images: vec![] }], &cancel, &mut |_| {});
                match r {
                    Ok(text) => match clean_svg(&text) {
                        Some(svg) => Variant { provider: p, model: m, svg, error: None },
                        None => Variant { provider: p, model: m, svg: String::new(), error: Some("No usable SVG in the reply.".into()) },
                    },
                    Err(e) => Variant { provider: p, model: m, svg: String::new(), error: Some(e) },
                }
            })
        })
        .collect();
    handles.into_iter().map(|h| h.join().unwrap_or(Variant { provider: String::new(), model: String::new(), svg: String::new(), error: Some("Crashed.".into()) })).collect()
}

/// Saves a picked variant as design/<name>.svg inside the project folder.
pub fn save(folder: &str, name: &str, svg: &str) -> Result<String, String> {
    let _ = design_dir(folder)?;
    let svg = clean_svg(svg).ok_or("That isn't a clean SVG.")?;
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '-' }).collect();
    let safe = safe.trim_matches('-');
    let safe = if safe.is_empty() { "design" } else { safe };
    let dir = design_dir(folder)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut path = dir.join(format!("{safe}.svg"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{safe}-{n}.svg"));
        n += 1;
    }
    std::fs::write(&path, svg).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

// ---- brand kit: design/brand.json in the project ----------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Brand {
    pub name: String,
    /// "#1f6feb" style hex colours, main first.
    pub colors: Vec<String>,
    /// Font stacks, headings first.
    pub fonts: Vec<String>,
    /// One line on the feel: "calm, warm, modern".
    pub voice: String,
    /// The chosen logo: a path inside design/.
    pub logo: Option<String>,
}

fn design_dir(folder: &str) -> Result<std::path::PathBuf, String> {
    let dir = std::path::Path::new(folder).canonicalize().map_err(|_| "That folder isn't there.".to_string())?.join("design");
    // A planted design -> elsewhere symlink would send writes outside the project.
    if std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("The project's design folder is a link to somewhere else, so Corral won't write through it.".into());
    }
    Ok(dir)
}

pub fn brand_get(folder: &str) -> Brand {
    design_dir(folder).ok().and_then(|d| std::fs::read(d.join("brand.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn brand_set(folder: &str, mut b: Brand) -> Result<Brand, String> {
    b.colors.retain(|c| c.len() <= 9 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit()));
    b.colors.truncate(8);
    b.fonts.truncate(4);
    b.name = b.name.chars().take(80).collect();
    b.voice = b.voice.chars().take(200).collect();
    if let Some(l) = &b.logo {
        if l.contains("..") || l.starts_with('/') {
            b.logo = None;
        }
    }
    let d = design_dir(folder)?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::write(d.join("brand.json"), serde_json::to_vec_pretty(&b).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(b)
}

/// The brand as a line for the model.
pub fn brand_hint(b: &Brand) -> Option<String> {
    if b.name.is_empty() && b.colors.is_empty() && b.fonts.is_empty() && b.voice.is_empty() {
        return None;
    }
    Some(format!(
        "Stay on brand. Name: {}. Colours: {}. Fonts: {}. Feel: {}.",
        if b.name.is_empty() { "—" } else { &b.name },
        if b.colors.is_empty() { "free".into() } else { b.colors.join(", ") },
        if b.fonts.is_empty() { "free".into() } else { b.fonts.join("; ") },
        if b.voice.is_empty() { "—" } else { &b.voice }
    ))
}

/// Favicons and app/social sizes from an SVG in design/, rendered with macOS Quick Look.
pub fn export_icons(folder: &str, svg_rel: &str) -> Result<Vec<String>, String> {
    if svg_rel.contains("..") || svg_rel.starts_with('/') || !svg_rel.ends_with(".svg") {
        return Err("Pick an SVG inside design/.".into());
    }
    let d = design_dir(folder)?;
    let src = d.join(svg_rel);
    if !src.exists() {
        return Err("That design isn't there.".into());
    }
    let out = d.join("icons");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let tmp = std::env::temp_dir().join(format!("corral-ql-{}", crate::new_id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let ok = std::process::Command::new("/usr/bin/qlmanage").args(["-t", "-s", "1024", "-o"]).arg(&tmp).arg(&src).output().map(|o| o.status.success()).unwrap_or(false);
    let big = std::fs::read_dir(&tmp).ok().and_then(|mut r| r.find_map(|e| e.ok().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png"))));
    let Some(big) = big.filter(|_| ok) else {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err("Couldn't render that SVG.".into());
    };
    let mut made = vec![];
    for (name, size) in [("favicon-16.png", 16), ("favicon-32.png", 32), ("apple-touch-icon.png", 180), ("icon-192.png", 192), ("icon-512.png", 512), ("icon-1024.png", 1024)] {
        let dest = out.join(name);
        let ok = std::process::Command::new("/usr/bin/sips").args(["-z", &size.to_string(), &size.to_string()]).arg(&big).arg("--out").arg(&dest).output().map(|o| o.status.success()).unwrap_or(false);
        if ok {
            made.push(dest.display().to_string());
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    if made.is_empty() {
        return Err("Couldn't resize the icon.".into());
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleans_and_rejects() {
        assert_eq!(clean_svg("here:\n```svg\n<svg viewBox=\"0 0 1 1\"><rect/></svg>\n```").unwrap(), "<svg viewBox=\"0 0 1 1\"><rect/></svg>");
        assert!(clean_svg("<svg><script>alert(1)</script></svg>").is_none());
        assert!(clean_svg("<svg><foreignObject/></svg>").is_none());
        assert!(clean_svg("<svg onload=\"x()\"><rect/></svg>").is_none());
        assert!(clean_svg("<svg><a href=\"https://evil\"><rect/></a></svg>").is_none());
        assert!(clean_svg("<svg xmlns=\"http://www.w3.org/2000/svg\"><text font-family=\"system-ui\">one</text></svg>").is_some());
        assert!(clean_svg("no svg here").is_none());
        assert!(clean_svg("<svg/onload=alert(1)></svg>").is_none());
        assert!(clean_svg("<svg xmlns=\"x\"onload=alert(1)></svg>").is_none());
        assert!(clean_svg("<svg><use xlink:href = '//evil/x.svg#a'/></svg>").is_none());
        assert!(clean_svg("<svg><image href=data:image/svg+xml;base64,AA/></svg>").is_none());
        assert!(clean_svg("<svg><defs><path id=\"p\"/></defs><use href=\"#p\"/><polygon points=\"0,0 1,1\"/></svg>").is_some());
    }
}
