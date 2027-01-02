use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Agent id from the registry (`agents::AGENTS`), or "shell" / "chat".
pub type Agent = String;

/// One account / sign-in. Unlimited per agent, any group.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub group: String,
    pub agent: Agent,
    pub color: String,
    /// None = the agent's default login, shared with your terminal.
    pub config_dir: Option<String>,
    /// Empty = anywhere not claimed by another group's account.
    pub allowed_folders: Vec<String>,
    pub created_at: u64,
    /// Model chats: "openrouter" | "ollama". Web chats: a site id from agents::SITES.
    #[serde(default)]
    pub provider: Option<String>,
    /// Web chats: the page to open (preset site URL, or your own https URL).
    #[serde(default)]
    pub url: Option<String>,
    /// SSH accounts: `user@host` (or an alias from ~/.ssh/config).
    #[serde(default)]
    pub host: Option<String>,
    /// SSH accounts: what to run in the remote folder (default `claude`).
    #[serde(default)]
    pub remote_command: Option<String>,
    /// Manual order within its section (drag to reorder).
    #[serde(default)]
    pub order: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProfile {
    pub name: String,
    pub group: String,
    pub agent: Agent,
    pub color: String,
    pub isolated: bool,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    pub profile_id: String,
    pub title: String,
    pub cwd: String,
    pub created_at: u64,
    pub last_active: u64,
    pub archived: bool,
    pub started_once: bool,
    /// Set when the chat works in its own git worktree: the repo it came from.
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    /// Claude session UUID this chat owns, so resume never picks another chat's.
    #[serde(default)]
    pub agent_session: Option<String>,
    /// True once a prompt was sent (from hooks); only then is there anything to resume.
    #[serde(default)]
    pub has_conversation: bool,
    /// Worktree chats: the branch it started from.
    #[serde(default)]
    pub base: Option<String>,
    /// Claude chats shown as structured messages (stream-json) instead of a terminal.
    #[serde(default)]
    pub structured: bool,
    /// Structured chats: Claude permission mode (manual | acceptEdits | plan | auto).
    #[serde(default)]
    pub mode: Option<String>,
    /// Manual order within its account (drag to reorder).
    #[serde(default)]
    pub order: i64,
    /// Model chats only: the model id.
    #[serde(default)]
    pub model: Option<String>,
    /// Agent chats: the model to start Claude Code with (opus, sonnet, haiku…). None = account default.
    #[serde(default, rename = "agentModel", skip_serializing_if = "Option::is_none")]
    pub agent_model: Option<String>,
    /// What Corral does on its own between turns (queue, continue at reset, task run).
    #[serde(default)]
    pub auto: Auto,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Auto {
    /// Prompts sent one by one, each when the previous turn ends.
    #[serde(default)]
    pub queue: Vec<String>,
    /// Send "continue" at this time (ms): the account's limit reset.
    #[serde(default)]
    pub resume_at: Option<u64>,
    #[serde(default)]
    pub run: Option<TaskRun>,
    /// Send `prompt` every day at `at` (local "HH:MM").
    #[serde(default)]
    pub daily: Option<Daily>,
    /// Cron times, new commits, changed files → a prompt (automation.rs).
    #[serde(default)]
    pub schedules: Vec<crate::automation::Schedule>,
    /// Block this worktree chat's commits until its changes are reviewed.
    #[serde(default)]
    pub review_gate: bool,
    /// Lean mode override, MCP picks and budget for this chat (lean.rs).
    #[serde(default)]
    pub lean: crate::lean::ChatLean,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Daily {
    pub at: String,
    pub prompt: String,
    /// Local date (YYYY-MM-DD) it last ran.
    #[serde(default)]
    pub last_day: Option<String>,
}

/// Keep sending `prompt` after each turn until Claude says it's done, at most `max` turns.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRun {
    pub prompt: String,
    pub max: u32,
    pub done: u32,
    /// Stop when this shell command exits 0 (instead of "TASK COMPLETE").
    #[serde(default)]
    pub check: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Db {
    pub profiles: Vec<Profile>,
    pub chats: Vec<Chat>,
    /// Agents already given an automatic account, so deleting one sticks.
    #[serde(default)]
    pub seen_agents: Vec<String>,
    /// Completed turns per day per agent (counts only, no content), last 60 days.
    #[serde(default)]
    pub turns: Vec<DayTurns>,
    #[serde(default)]
    pub mcp: Vec<McpServer>,
    #[serde(default)]
    pub claude: ClaudePrefs,
    /// Chats running right now; only a crash leaves this non-empty at launch.
    #[serde(default)]
    pub was_running: Vec<String>,
    #[serde(default)]
    pub tasks: crate::tasks::Board,
    #[serde(default)]
    pub templates: Vec<crate::templates::Template>,
    /// Custom / commands (commands.rs).
    #[serde(default)]
    pub commands: crate::commands::Commands,
    /// Every time a saved agent ran (newest last; trimmed to 200).
    #[serde(default)]
    pub agent_runs: Vec<crate::templates::AgentRun>,
    /// Folders added to Settings › Storage, beside those of your chats.
    #[serde(default)]
    pub storage_folders: Vec<String>,
}

/// One choice for every Claude account and project.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudePrefs {
    /// Skip Claude's "Do you trust this folder?" for folders you open in Corral.
    pub trust_folders: bool,
    /// default | acceptEdits | auto | bypassPermissions
    pub permission_mode: String,
    /// When a chat hits its account's limit, move it to the account with the most room.
    #[serde(default)]
    pub auto_switch: bool,
    /// ntfy.sh topic for phone notifications (limit hit, run done, approvals). Off when empty.
    #[serde(default)]
    pub ntfy_topic: Option<String>,
    /// ntfy server for phone notifications (self-hosted or the public one).
    #[serde(default = "default_ntfy_server")]
    pub ntfy_server: Option<String>,
    /// Desktop notification when a chat asks for permission.
    #[serde(default = "yes")]
    pub notify_approvals: bool,
    /// Desktop notification when a chat finishes its turn.
    #[serde(default = "yes")]
    pub notify_finished: bool,
    /// Desktop notification when Autopilot acts on its own.
    #[serde(default = "yes")]
    pub notify_autopilot: bool,
    /// Quiet hours, "HH:MM" local time; no desktop notifications in between.
    #[serde(default)]
    pub quiet_from: Option<String>,
    #[serde(default)]
    pub quiet_to: Option<String>,
    /// Schedules, review gate, second opinion, routine models, spending plans.
    #[serde(default)]
    pub automation: crate::automation::AutomationPrefs,
    /// Lean mode per account id (lean.rs).
    #[serde(default)]
    pub lean: HashMap<String, crate::lean::LeanSettings>,
}

fn yes() -> bool {
    true
}

fn default_ntfy_server() -> Option<String> {
    Some("https://ntfy.sh".into())
}

impl Default for ClaudePrefs {
    fn default() -> Self {
        Self {
            trust_folders: true,
            permission_mode: "acceptEdits".into(),
            auto_switch: false,
            ntfy_topic: None,
            ntfy_server: default_ntfy_server(),
            notify_approvals: true,
            notify_finished: true,
            notify_autopilot: true,
            quiet_from: None,
            quiet_to: None,
            automation: Default::default(),
            lean: Default::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    pub path: String,
    pub name: String,
    pub parent: String,
    pub git: bool,
    pub recent: bool,
    /// Newest chat activity here on this account (ms), 0 if never.
    pub last_used: u64,
    /// Chats this account has had in this folder.
    pub chats: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub email: Option<String>,
    pub organization: Option<String>,
    pub plan: Option<String>,
    /// Stable short hash of the account, to spot two logins that are the same account.
    pub account: Option<String>,
}

/// An MCP server Corral hands to agents at launch. Secret env values live in
/// the Keychain (only their names are stored here).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    pub id: String,
    pub name: String,
    /// Local server: command + args. Remote server: url.
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub env_keys: Vec<String>,
    /// Account ids this server is turned on for. Off everywhere by default.
    #[serde(default)]
    pub profiles: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DayTurns {
    /// Days since the Unix epoch, UTC.
    pub day: u32,
    pub agent: String,
    pub n: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub profiles: Vec<Profile>,
    pub chats: Vec<Chat>,
    pub running: Vec<String>,
    pub home: String,
    pub agents_found: HashMap<String, bool>,
    /// Latest status-line JSON per account (Claude), as the agent wrote it.
    pub usage: HashMap<String, String>,
    pub agents: Vec<crate::agents::AgentInfo>,
    pub sites: Vec<crate::agents::SiteInfo>,
    /// Model chats currently streaming a reply.
    pub streaming: Vec<String>,
    pub turns: Vec<DayTurns>,
    pub mcp: Vec<McpServer>,
    /// Claude accounts: who each login is signed in as (from Claude's own config).
    pub identities: HashMap<String, Identity>,
    pub claude: ClaudePrefs,
    /// Chats that were running when Corral last stopped unexpectedly.
    pub restorable: Vec<String>,
    /// Today, as days since the epoch (UTC), to read `turns` against.
    pub today: u32,
}
