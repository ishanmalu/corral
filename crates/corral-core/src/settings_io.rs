//! Shared settings: export accounts (names, groups, agent, folder rules, colours),
//! MCP server definitions, Claude prefs and Autopilot settings to JSON, and merge
//! them back in after a preview. Never exports logins, keys, secret values or the
//! phone-notification topic.
use crate::{Core, McpServer, NewProfile};
use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "corral-settings";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedAccount {
    pub name: String,
    pub group: String,
    pub agent: String,
    pub color: String,
    /// Had its own login folder (you sign in again after import).
    #[serde(default)]
    pub isolated: bool,
    #[serde(default)]
    pub allowed_folders: Vec<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub remote_command: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SharedMcp {
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// Names only; values stay in your Keychain.
    #[serde(default)]
    pub env_keys: Vec<String>,
    /// Account names it's on for.
    #[serde(default)]
    pub accounts: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedSettings {
    pub format: String,
    pub version: u32,
    pub accounts: Vec<SharedAccount>,
    pub mcp: Vec<SharedMcp>,
    /// Claude prefs incl. Autopilot (auto switch) and notifications; no ntfy topic.
    pub claude: serde_json::Value,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub add_accounts: Vec<String>,
    pub change_accounts: Vec<String>,
    pub add_mcp: Vec<String>,
    pub change_mcp: Vec<String>,
    /// Pref keys that would change.
    pub change_prefs: Vec<String>,
    /// What will run, spelled out: MCP commands and SSH remote commands. Read before applying.
    #[serde(default)]
    pub commands: Vec<String>,
    pub applied: bool,
}

impl ImportPreview {
    pub fn is_empty(&self) -> bool {
        self.add_accounts.is_empty() && self.change_accounts.is_empty() && self.add_mcp.is_empty() && self.change_mcp.is_empty() && self.change_prefs.is_empty()
    }
}

fn key(name: &str, agent: &str) -> String {
    format!("{}\u{0}{}", name.trim().to_lowercase(), agent)
}

impl Core {
    /// The settings worth sharing, as pretty JSON.
    pub fn export_settings(&self) -> Result<String, String> {
        let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let name_of = |id: &str| db.profiles.iter().find(|p| p.id == id).map(|p| p.name.clone());
        let accounts = db
            .profiles
            .iter()
            .map(|p| SharedAccount {
                name: p.name.clone(),
                group: p.group.clone(),
                agent: p.agent.clone(),
                color: p.color.clone(),
                isolated: p.config_dir.is_some(),
                allowed_folders: p.allowed_folders.clone(),
                provider: p.provider.clone(),
                url: p.url.clone(),
                host: p.host.clone(),
                remote_command: p.remote_command.clone(),
            })
            .collect();
        let mcp = db
            .mcp
            .iter()
            .map(|m| SharedMcp { name: m.name.clone(), command: m.command.clone(), args: m.args.clone(), url: m.url.clone(), env_keys: m.env_keys.clone(), accounts: m.profiles.iter().filter_map(|id| name_of(id)).collect() })
            .collect();
        let mut claude = serde_json::to_value(&db.claude).map_err(|e| e.to_string())?;
        if let Some(o) = claude.as_object_mut() {
            o.remove("ntfyTopic");
            // Kept per account id, so it means nothing elsewhere, and its plug-ins can hold tokens.
            o.remove("lean");
        }
        let out = SharedSettings { format: FORMAT.into(), version: 1, accounts, mcp, claude };
        serde_json::to_string_pretty(&out).map_err(|e| e.to_string())
    }

    /// Merges exported settings in. `preview` only reports what would be added or changed.
    /// Matching: accounts by name + agent, MCP servers by name. Nothing is removed.
    pub fn import_settings(&self, json: &str, preview: bool) -> Result<ImportPreview, String> {
        let s: SharedSettings = serde_json::from_str(json).map_err(|e| format!("Not a Corral settings file: {e}"))?;
        if s.format != FORMAT {
            return Err("Not a Corral settings file.".into());
        }
        let mut pv = ImportPreview::default();
        let (profiles, mcp, prefs) = {
            let db = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (db.profiles.clone(), db.mcp.clone(), db.claude.clone())
        };
        let mut add = vec![];
        let mut change = vec![];
        for a in &s.accounts {
            match profiles.iter().find(|p| key(&p.name, &p.agent) == key(&a.name, &a.agent)) {
                None => add.push(a.clone()),
                // Existing accounts keep their own folder rules: an import never widens access.
                Some(p) if p.group != a.group || p.color != a.color => {
                    let mut p = p.clone();
                    p.group = a.group.clone();
                    p.color = a.color.clone();
                    change.push(p);
                }
                _ => {}
            }
        }
        pv.add_accounts = add.iter().map(|a| a.name.clone()).collect();
        pv.change_accounts = change.iter().map(|p| p.name.clone()).collect();
        let mut add_m = vec![];
        let mut change_m = vec![];
        for m in &s.mcp {
            match mcp.iter().find(|x| x.name == m.name) {
                None => add_m.push(m.clone()),
                Some(x) if x.command != m.command || x.args != m.args || x.url != m.url || x.env_keys != m.env_keys => change_m.push((x.clone(), m.clone())),
                _ => {}
            }
        }
        pv.add_mcp = add_m.iter().map(|m| m.name.clone()).collect();
        let show = |m: &SharedMcp| match &m.url {
            Some(u) => format!("MCP {}: connects to {u}", m.name),
            None => format!("MCP {}: runs {} {}", m.name, m.command, m.args.join(" ")),
        };
        pv.commands.extend(add_m.iter().map(&show));
        pv.commands.extend(change_m.iter().map(|(_, m)| show(m)));
        for a in &add {
            if let (Some(h), Some(c)) = (&a.host, &a.remote_command) {
                pv.commands.push(format!("SSH {}: runs `{c}` on {h}", a.name));
            }
        }
        pv.change_mcp = change_m.iter().map(|(x, _)| x.name.clone()).collect();
        // Prefs: overlay the file's keys on yours (your ntfy topic is kept).
        let mut merged = serde_json::to_value(&prefs).map_err(|e| e.to_string())?;
        if let (Some(dst), Some(src)) = (merged.as_object_mut(), s.claude.as_object()) {
            for (k, v) in src {
                // Never from a file: where alerts go, and how much agents may do unasked.
                if matches!(k.as_str(), "ntfyTopic" | "ntfyServer" | "permissionMode" | "trustFolders" | "lean") {
                    continue;
                }
                if dst.get(k) != Some(v) && dst.contains_key(k) {
                    pv.change_prefs.push(k.clone());
                    dst.insert(k.clone(), v.clone());
                }
            }
        }
        let new_prefs: crate::ClaudePrefs = serde_json::from_value(merged).map_err(|e| format!("Bad Claude settings in the file: {e}"))?;
        if preview || pv.is_empty() {
            return Ok(pv);
        }
        for a in add {
            self.add_profile(NewProfile { name: a.name, group: a.group, agent: a.agent, color: a.color, isolated: a.isolated, allowed_folders: a.allowed_folders, provider: a.provider, url: a.url, host: a.host, remote_command: a.remote_command })?;
        }
        for p in change {
            self.update_profile(p)?;
        }
        let ids: Vec<(String, String)> = self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profiles.iter().map(|p| (p.name.clone(), p.id.clone())).collect();
        let to_ids = |names: &[String]| -> Vec<String> { names.iter().filter_map(|n| ids.iter().find(|(x, _)| x == n).map(|(_, id)| id.clone())).collect() };
        for m in add_m {
            // Added switched off everywhere: turn it on per account once you trust it.
            let _ = &to_ids;
            self.mcp_save(McpServer { id: String::new(), name: m.name, command: m.command, args: m.args, url: m.url, env_keys: m.env_keys, profiles: vec![] }, Default::default())?;
        }
        for (mut x, m) in change_m {
            // A different program or address must not inherit the old one's keys or stay on.
            if x.command != m.command || x.args != m.args || x.url != m.url {
                for k in &x.env_keys {
                    let _ = crate::models::key_delete(&format!("mcp:{}:{k}", x.id));
                }
                x.profiles = vec![];
            }
            x.command = m.command;
            x.args = m.args;
            x.url = m.url;
            x.env_keys = m.env_keys;
            self.mcp_save(x, Default::default())?;
        }
        if !pv.change_prefs.is_empty() {
            self.set_claude_prefs(new_prefs)?;
        }
        pv.applied = true;
        Ok(pv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(core: &Core, name: &str, color: &str) -> crate::Profile {
        core.add_profile(NewProfile { name: name.into(), group: "Work".into(), agent: "shell".into(), color: color.into(), isolated: false, allowed_folders: vec!["~/work".into()], provider: None, url: None, host: None, remote_command: None }).unwrap()
    }

    #[test]
    fn export_import_round_trip() {
        let base = std::env::temp_dir().join(format!("corral-share-{}", std::process::id()));
        let a = Core::open(base.join("a")).unwrap();
        let p = acct(&a, "Acme", "#ff0000");
        let s = a.mcp_save(McpServer { name: "files".into(), command: "npx".into(), args: vec!["srv".into()], env_keys: vec!["TOKEN".into()], ..Default::default() }, Default::default()).unwrap();
        a.mcp_toggle(&s.id, &p.id, true).unwrap();
        let mut prefs = a.snapshot().claude;
        prefs.auto_switch = true;
        prefs.ntfy_topic = Some("secret-topic".into());
        prefs.lean.insert(p.id.clone(), Default::default());
        a.set_claude_prefs(prefs).unwrap();

        let json = a.export_settings().unwrap();
        assert!(!json.contains("secret-topic"), "ntfy topic stays private");
        assert!(!json.contains("\"lean\""), "its plug-ins can hold tokens");
        assert!(json.contains("TOKEN") && json.contains("\"accounts\""));

        let b = Core::open(base.join("b")).unwrap();
        let before = b.snapshot().profiles.len();
        let pv = b.import_settings(&json, true).unwrap();
        assert!(!pv.applied);
        assert!(pv.add_accounts.contains(&"Acme".to_string()));
        assert_eq!(pv.add_mcp, vec!["files".to_string()]);
        assert!(pv.change_prefs.contains(&"autoSwitch".to_string()));
        assert!(!pv.change_prefs.contains(&"permissionMode".to_string()), "never imported");
        assert_eq!(b.snapshot().profiles.len(), before, "preview changes nothing");

        assert!(b.import_settings(&json, false).unwrap().applied);
        let snap = b.snapshot();
        let acme = snap.profiles.iter().find(|p| p.name == "Acme").unwrap();
        assert_eq!(acme.color, "#ff0000");
        assert_eq!(acme.allowed_folders, vec!["~/work".to_string()]);
        assert!(snap.claude.auto_switch);
        assert_eq!(snap.claude.ntfy_topic, None);
        let m = snap.mcp.iter().find(|m| m.name == "files").unwrap();
        assert!(m.profiles.is_empty(), "imported MCP servers start switched off");
        assert!(pv.commands.iter().any(|c| c.contains("runs npx srv")), "preview spells out the command");
        assert!(b.import_settings(&json, true).unwrap().is_empty(), "second import is a no-op");

        // A change on the source shows up as a change, not an addition.
        let mut p2 = a.snapshot().profiles.into_iter().find(|x| x.name == "Acme").unwrap();
        p2.color = "#00ff00".into();
        a.update_profile(p2).unwrap();
        let pv = b.import_settings(&a.export_settings().unwrap(), true).unwrap();
        assert_eq!(pv.change_accounts, vec!["Acme".to_string()]);
        assert!(pv.add_accounts.is_empty());
        assert!(b.import_settings("{\"format\":\"x\"}", true).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
