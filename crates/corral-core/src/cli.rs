//! `corral` on the command line: talks to the running app over its socket.
//!
//!   corral list                         chats and what they're doing
//!   corral accounts                     your accounts
//!   corral new <account> [folder] [-m "prompt"] [--worktree] [--model id]
//!   corral send <chat> "text"
//!   corral status <chat>
//!   corral wait <chat> [--timeout secs]   until the agent finishes or needs you
//!   corral queue <chat> "text"          send when the current turn ends
//!   corral continue-all                 continue every chat paused for a limit
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

pub const COMMANDS: &[&str] = &["list", "accounts", "new", "send", "status", "wait", "queue", "continue-all", "help", "--help"];

fn usage() -> i32 {
    eprintln!(
        "corral — drive Corral from scripts and agents\n\n  corral list\n  corral accounts\n  corral new <account> [folder] [-m \"prompt\"] [--worktree] [--model id]\n  corral send <chat> \"text\"\n  corral status <chat>\n  corral wait <chat> [--timeout secs]\n  corral queue <chat> \"text\"\n  corral continue-all\n\nChats and accounts can be named or given by id. Corral must be running."
    );
    2
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
            continue;
        }
        if matches!(a.as_str(), "-m" | "--model" | "--timeout") {
            skip = true;
        } else if !a.starts_with("--") {
            out.push(a.clone());
        }
    }
    out
}

/// Builds the request for `args` (everything after the program name).
pub fn request(args: &[String]) -> Result<Value, String> {
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let rest = &args[1.min(args.len())..];
    let pos = positional(rest);
    Ok(match cmd {
        "list" | "accounts" | "continue-all" => json!({ "cmd": cmd }),
        "queue" => json!({ "cmd": "queue", "chat": pos.first().ok_or("Which chat?")?, "text": pos.get(1).ok_or("What should I queue?")? }),
        "new" => json!({
            "cmd": "new",
            "account": pos.first().ok_or("Which account? e.g. corral new claude ~/code/app")?,
            "folder": pos.get(1),
            "prompt": flag(rest, "-m"),
            "model": flag(rest, "--model"),
            "worktree": rest.iter().any(|a| a == "--worktree"),
        }),
        "send" => json!({ "cmd": "send", "chat": pos.first().ok_or("Which chat?")?, "text": pos.get(1).ok_or("What should I send?")? }),
        "status" => json!({ "cmd": "status", "chat": pos.first().ok_or("Which chat?")? }),
        "wait" => json!({
            "cmd": "wait",
            "chat": pos.first().ok_or("Which chat?")?,
            "timeout": flag(rest, "--timeout").and_then(|t| t.parse::<u64>().ok()),
        }),
        _ => return Err(String::new()),
    })
}

pub fn main(data_dir: std::path::PathBuf, args: Vec<String>) -> i32 {
    let req = match request(&args) {
        Ok(r) => r,
        Err(e) if e.is_empty() => return usage(),
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let path = crate::api::socket_path(&data_dir);
    let mut stream = match UnixStream::connect(&path) {
        Ok(s) => s,
        Err(_) => {
            eprintln!("Corral isn't running. Open it first.");
            return 1;
        }
    };
    if writeln!(stream, "{req}").is_err() {
        eprintln!("Couldn't talk to Corral.");
        return 1;
    }
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() || line.is_empty() {
        eprintln!("No reply from Corral.");
        return 1;
    }
    let v: Value = serde_json::from_str(&line).unwrap_or(json!({ "ok": false, "error": "Bad reply" }));
    if v["ok"] != json!(true) {
        eprintln!("{}", v["error"].as_str().unwrap_or("Failed"));
        return 1;
    }
    match req["cmd"].as_str().unwrap_or("") {
        "list" => {
            for c in v["chats"].as_array().into_iter().flatten() {
                let state = if c["running"] == json!(true) { c["state"].as_str().unwrap_or("running") } else { "stopped" };
                println!(
                    "{:<12}  {:<22}  {:<18}  {}",
                    c["id"].as_str().unwrap_or(""),
                    c["title"].as_str().unwrap_or(""),
                    c["account"].as_str().unwrap_or(""),
                    state
                );
            }
        }
        "accounts" => {
            for a in v["accounts"].as_array().into_iter().flatten() {
                println!("{:<12}  {:<22}  {:<10}  {}", a["id"].as_str().unwrap_or(""), a["name"].as_str().unwrap_or(""), a["agent"].as_str().unwrap_or(""), a["group"].as_str().unwrap_or(""));
            }
        }
        "new" => println!("{}  {}", v["id"].as_str().unwrap_or(""), v["title"].as_str().unwrap_or("")),
        "status" | "wait" => {
            let state = v["state"].as_str().unwrap_or("idle");
            match v["message"].as_str().filter(|m| !m.is_empty()) {
                Some(m) => println!("{state}: {m}"),
                None => println!("{state}"),
            }
            if state == "notification" {
                return 3; // needs you
            }
        }
        _ => {}
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn builds_requests() {
        let r = request(&s(&["new", "claude", "~/app", "-m", "fix the tests", "--worktree"])).unwrap();
        assert_eq!(r["account"], "claude");
        assert_eq!(r["folder"], "~/app");
        assert_eq!(r["prompt"], "fix the tests");
        assert_eq!(r["worktree"], true);
        let r = request(&s(&["wait", "app", "--timeout", "60"])).unwrap();
        assert_eq!(r["timeout"], 60);
        assert!(request(&s(&["send", "app"])).is_err());
        assert!(request(&s(&["nonsense"])).unwrap_err().is_empty());
    }
}
