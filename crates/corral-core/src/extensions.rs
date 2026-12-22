//! Skills and plugins, switched on or off for chats Corral starts.
//! Your own Claude config is never edited: Corral adds its choices to the settings file
//! it hands each chat (`--settings`), as `enabledPlugins` overrides and `Skill(name)` deny rules.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    /// "skill" or "plugin"
    pub kind: String,
    pub name: String,
    pub description: String,
    /// Accounts (config folders) it was found in.
    pub found_in: Vec<String>,
    pub enabled: bool,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Off {
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub plugins: Vec<String>,
}

fn off_path(data_dir: &Path) -> PathBuf {
    data_dir.join("extensions.json")
}

pub fn load_off(data_dir: &Path) -> Off {
    crate::store::read_json(&off_path(data_dir))
}

/// The `description:` (and `name:`) from a SKILL.md front matter.
pub(crate) fn front(text: &str) -> (Option<String>, String) {
    let mut name = None;
    let mut desc = String::new();
    let mut lines = text.lines().peekable();
    if lines.next().map(str::trim) != Some("---") {
        return (None, desc);
    }
    while let Some(l) = lines.next() {
        if l.trim() == "---" {
            break;
        }
        let Some((key, v)) = l.split_once(':').filter(|(k, _)| matches!(*k, "name" | "description")) else { continue };
        // The value can go on in the indented lines below it, with or without a ">" or "|" first.
        let v = v.trim();
        let block = v.starts_with(['>', '|']) && v[1..].chars().all(|c| matches!(c, '+' | '-' | '1'..='9'));
        let mut parts = vec![if block { "" } else { v }];
        while let Some(more) = lines.next_if(|n| n.starts_with([' ', '\t']) || n.trim().is_empty()) {
            parts.push(more.trim());
        }
        parts.retain(|p| !p.is_empty());
        let v = parts.join(" ").trim_matches('"').to_string();
        if key == "name" { name = Some(v) } else { desc = v }
    }
    (name, desc)
}

/// Skills and plugins found in these Claude config folders (label, folder).
pub fn list(roots: &[(String, PathBuf)], off: &Off) -> Vec<Extension> {
    let mut out: Vec<Extension> = vec![];
    let mut add = |kind: &str, name: String, desc: String, label: &str| {
        if let Some(e) = out.iter_mut().find(|e| e.kind == kind && e.name == name) {
            if !e.found_in.iter().any(|f| f == label) {
                e.found_in.push(label.to_string());
            }
            if e.description.is_empty() {
                e.description = desc;
            }
            return;
        }
        let enabled = if kind == "skill" { !off.skills.contains(&name) } else { !off.plugins.contains(&name) };
        out.push(Extension { kind: kind.into(), name, description: desc, found_in: vec![label.to_string()], enabled });
    };
    for (label, root) in roots {
        if let Ok(rd) = std::fs::read_dir(root.join("skills")) {
            for d in rd.flatten() {
                let f = d.path().join("SKILL.md");
                let Ok(t) = std::fs::read_to_string(&f) else { continue };
                let (name, desc) = front(&t);
                let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| d.file_name().to_string_lossy().into_owned());
                add("skill", name, desc, label);
            }
        }
        let settings = std::fs::read_to_string(root.join("settings.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        if let Some(map) = settings.as_ref().and_then(|v| v.get("enabledPlugins")).and_then(|v| v.as_object()) {
            for (k, v) in map {
                if v.as_bool() == Some(true) {
                    add("plugin", k.clone(), String::new(), label);
                }
            }
        }
    }
    out.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// Names are used inside permission rules, so keep them to plain characters.
pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128 && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ':' | '/'))
}

pub fn set(data_dir: &Path, kind: &str, name: &str, on: bool) -> Result<Off, String> {
    if !valid_name(name) {
        return Err("That name has characters Corral can't pass on".into());
    }
    let mut off = load_off(data_dir);
    let list = match kind {
        "skill" => &mut off.skills,
        "plugin" => &mut off.plugins,
        _ => return Err("Unknown kind".into()),
    };
    list.retain(|n| n != name);
    if !on {
        list.push(name.to_string());
        list.sort();
    }
    let t = serde_json::to_string_pretty(&off).map_err(|e| e.to_string())?;
    crate::store::write_private(&off_path(data_dir), &t)?;
    Ok(off)
}

/// Adds the off-lists to Corral's per-chat Claude settings.
pub fn apply(settings: &mut serde_json::Value, off: &Off) {
    if !off.plugins.is_empty() {
        let m: serde_json::Map<String, serde_json::Value> = off.plugins.iter().filter(|p| valid_name(p)).map(|p| (p.clone(), serde_json::Value::Bool(false))).collect();
        settings["enabledPlugins"] = serde_json::Value::Object(m);
    }
    if !off.skills.is_empty() {
        let deny: Vec<serde_json::Value> = off.skills.iter().filter(|s| valid_name(s)).map(|s| serde_json::Value::String(format!("Skill({s})"))).collect();
        settings["permissions"] = serde_json::json!({ "deny": deny });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_descriptions_over_several_lines() {
        let d = |v: &str| front(&format!("---\nname: pdf\ndescription: {v}\nmodel: x\n---\nbody: no")).1;
        assert_eq!(d(">\n  Read PDFs\n  and forms.\n\n  Also scans."), "Read PDFs and forms. Also scans.");
        assert_eq!(d("|-\n  Read PDFs"), "Read PDFs");
        assert_eq!(d("Read PDFs\n  and forms"), "Read PDFs and forms");
        assert_eq!(d("\"Read: PDFs\""), "Read: PDFs");
        assert_eq!(d("> 5 pages"), "> 5 pages");
        assert_eq!(front("---\ndescription: >\n  A\nname: b\n---"), (Some("b".into()), "A".into()));
    }

    #[test]
    fn lists_and_switches_off() {
        let dir = std::env::temp_dir().join(format!("corral-ext-{}", std::process::id()));
        let root = dir.join("claude");
        std::fs::create_dir_all(root.join("skills/pdf")).unwrap();
        std::fs::write(root.join("skills/pdf/SKILL.md"), "---\nname: pdf\ndescription: Read PDFs\n---\nbody").unwrap();
        std::fs::write(root.join("settings.json"), r#"{"enabledPlugins":{"ecc@ecc":true,"old@x":false}}"#).unwrap();
        let roots = vec![("Max".to_string(), root)];
        let l = list(&roots, &Off::default());
        assert_eq!(l.len(), 2);
        assert_eq!(l[1].description, "Read PDFs");
        let off = set(&dir, "skill", "pdf", false).unwrap();
        let off2 = set(&dir, "plugin", "ecc@ecc", false).unwrap();
        assert_eq!(off.skills, vec!["pdf"]);
        assert!(!list(&roots, &off2).iter().any(|e| e.enabled));
        let mut s = serde_json::json!({"hooks": {}});
        apply(&mut s, &off2);
        assert_eq!(s["enabledPlugins"]["ecc@ecc"], false);
        assert_eq!(s["permissions"]["deny"][0], "Skill(pdf)");
        assert!(set(&dir, "skill", "a b;rm", false).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
