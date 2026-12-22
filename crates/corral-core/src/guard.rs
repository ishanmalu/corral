//! Folder allow-lists: an account with folders listed may only open those; an
//! account without a list may open anything not claimed by another group's account.
use crate::{Db, Profile};
use std::path::{Path, PathBuf};

pub fn expand(p: &str) -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    if p == "~" {
        home
    } else if let Some(r) = p.strip_prefix("~/") {
        // "~/Users/me/x" is a full path with a stray "~/" in front (a pasted
        // absolute path): treat it as /Users/me/x, not ~/Users/me/x.
        let home_rel = home.to_string_lossy().trim_start_matches('/').to_string();
        if !home_rel.is_empty() && (r == home_rel || r.starts_with(&format!("{home_rel}/"))) {
            PathBuf::from(format!("/{r}"))
        } else {
            home.join(r)
        }
    } else {
        PathBuf::from(p)
    }
}

pub fn tilde(p: &Path) -> String {
    match dirs::home_dir() {
        Some(h) if p.starts_with(&h) => {
            let rest = p.strip_prefix(&h).unwrap().to_string_lossy();
            if rest.is_empty() { "~".into() } else { format!("~/{rest}") }
        }
        _ => p.to_string_lossy().into_owned(),
    }
}

fn under(dir: &Path, list: &[String]) -> bool {
    list.iter().filter_map(|f| expand(f).canonicalize().ok()).any(|f| dir.starts_with(&f))
}

pub fn check(db: &Db, profile: &Profile, cwd: &str) -> Result<PathBuf, String> {
    let dir = expand(cwd.trim())
        .canonicalize()
        .map_err(|_| format!("Folder not found: {cwd}"))?;
    if !dir.is_dir() {
        return Err(format!("Not a folder: {cwd}"));
    }
    if !profile.allowed_folders.is_empty() {
        if !under(&dir, &profile.allowed_folders) {
            return Err(format!(
                "{} can only open: {}",
                profile.name,
                profile.allowed_folders.join(", ")
            ));
        }
        return Ok(dir);
    }
    // Your own shell isn't an account: the walls are there to keep AI accounts apart.
    if profile.agent == crate::agents::SHELL {
        return Ok(dir);
    }
    for other in &db.profiles {
        if other.id != profile.id
            && other.group != profile.group
            && !other.allowed_folders.is_empty()
            && under(&dir, &other.allowed_folders)
        {
            return Err(format!(
                "That folder belongs to {} · {}. {} can't open it.",
                other.group, other.name, profile.name
            ));
        }
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prof(id: &str, group: &str, folders: &[&str]) -> Profile {
        Profile {
            id: id.into(),
            name: id.into(),
            group: group.into(),
            agent: "claude".into(),
            provider: None,
            url: None,
            host: None,
            remote_command: None,
            order: 0,
            color: String::new(),
            config_dir: None,
            allowed_folders: folders.iter().map(|s| s.to_string()).collect(),
            created_at: 0,
        }
    }

    #[test]
    fn walls_between_groups() {
        let tmp = std::env::temp_dir().join("corral-guard-test");
        let work = tmp.join("work/acme");
        let mine = tmp.join("personal/app");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&mine).unwrap();
        let w = prof("acme", "Work", &[tmp.join("work/acme").to_str().unwrap()]);
        let p = prof("me", "Personal", &[]);
        let p2 = prof("me2", "Personal", &[]);
        let db = Db { profiles: vec![w.clone(), p.clone(), p2.clone()], chats: vec![], seen_agents: vec![], turns: vec![], mcp: vec![], claude: Default::default(), was_running: vec![], ..Default::default() };
        assert!(check(&db, &w, work.to_str().unwrap()).is_ok());
        assert!(check(&db, &w, mine.to_str().unwrap()).is_err());
        assert!(check(&db, &p, work.to_str().unwrap()).is_err());
        assert!(check(&db, &p, mine.to_str().unwrap()).is_ok());
        assert!(check(&db, &p2, mine.to_str().unwrap()).is_ok());
        let shell = Profile { agent: crate::agents::SHELL.into(), ..prof("term", "Tools", &[]) };
        assert!(check(&db, &shell, work.to_str().unwrap()).is_ok(), "a terminal opens in any folder");
    }
}

#[cfg(test)]
mod expand_tests {
    use super::expand;

    #[test]
    fn stray_tilde_before_full_path() {
        let home = dirs::home_dir().unwrap();
        let full = format!("~{}/Northwind", home.display());
        assert_eq!(expand(&full), home.join("Northwind"));
        assert_eq!(expand("~/Northwind"), home.join("Northwind"));
        assert_eq!(expand("~"), home);
    }
}
