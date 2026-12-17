//! Every coding-agent CLI Corral knows how to run. Adding one is one entry here.
//! Corral only launches the vendor's own CLI with your existing sign-in; it never
//! reads or copies any agent's credentials.
use serde::Serialize;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hooks {
    /// `--settings` with Corral's hooks + status line; own session id per chat.
    Claude,
    /// `-c notify=[hook, "stop"]` for turn-complete events.
    CodexNotify,
    /// No event channel; status comes from terminal activity.
    None,
}

pub struct AgentDef {
    pub id: &'static str,
    pub label: &'static str,
    pub bin: &'static str,
    /// Env var that points the CLI at a separate config/login folder.
    pub config_env: Option<&'static str>,
    /// Extra args that reopen the last conversation in the folder.
    pub resume: &'static [&'static str],
    pub install: &'static str,
    pub hooks: Hooks,
}

const fn def(
    id: &'static str,
    label: &'static str,
    bin: &'static str,
    config_env: Option<&'static str>,
    resume: &'static [&'static str],
    install: &'static str,
    hooks: Hooks,
) -> AgentDef {
    AgentDef { id, label, bin, config_env, resume, install, hooks }
}

pub const AGENTS: &[AgentDef] = &[
    def("claude", "Claude Code", "claude", Some("CLAUDE_CONFIG_DIR"), &[], "curl -fsSL https://claude.ai/install.sh | bash", Hooks::Claude),
    def("codex", "Codex", "codex", Some("CODEX_HOME"), &["resume", "--last"], "npm i -g @openai/codex", Hooks::CodexNotify),
    def("cursor", "Cursor Agent", "cursor-agent", None, &[], "curl https://cursor.com/install -fsS | bash", Hooks::None),
    def("grok", "Grok Build", "grok", None, &[], "See x.ai for the Grok Build CLI", Hooks::None),
    def("opencode", "OpenCode", "opencode", None, &["--continue"], "brew install opencode", Hooks::None),
    def("gemini", "Gemini CLI", "gemini", None, &[], "npm i -g @google/gemini-cli", Hooks::None),
    def("qwen", "Qwen Code", "qwen", None, &[], "npm i -g @qwen-code/qwen-code", Hooks::None),
    def("kimi", "Kimi CLI", "kimi", None, &[], "uv tool install kimi-cli", Hooks::None),
    def("amp", "Amp", "amp", None, &[], "npm i -g @sourcegraph/amp", Hooks::None),
    def("copilot", "GitHub Copilot CLI", "copilot", None, &[], "npm i -g @github/copilot", Hooks::None),
    def("droid", "Factory Droid", "droid", None, &[], "curl -fsSL https://app.factory.ai/cli | sh", Hooks::None),
    def("goose", "Goose", "goose", None, &[], "brew install block-goose-cli", Hooks::None),
    def("crush", "Crush", "crush", None, &[], "brew install charmbracelet/tap/crush", Hooks::None),
    def("aider", "Aider", "aider", None, &[], "pipx install aider-chat", Hooks::None),
];

/// Not CLIs: a plain login shell, in-app model chat, and a provider's own website.
pub const SHELL: &str = "shell";
pub const CHAT: &str = "chat";
pub const WEB: &str = "web";
pub const SSH: &str = "ssh";

/// Web chats: the provider's own site in a Corral tab, signed in with your account,
/// using whatever free or paid usage that account has. No keys, no token handling.
pub const SITES: &[(&str, &str, &str)] = &[
    ("kimi", "Kimi", "https://www.kimi.com/"),
    ("chatgpt", "ChatGPT", "https://chatgpt.com/"),
    ("gemini", "Gemini", "https://gemini.google.com/app"),
    ("claude", "Claude", "https://claude.ai/new"),
    ("grok", "Grok", "https://grok.com/"),
    ("deepseek", "DeepSeek", "https://chat.deepseek.com/"),
    ("perplexity", "Perplexity", "https://www.perplexity.ai/"),
    ("mistral", "Le Chat", "https://chat.mistral.ai/"),
    ("qwen", "Qwen", "https://chat.qwen.ai/"),
];

pub fn site_url(id: &str) -> Option<&'static str> {
    SITES.iter().find(|s| s.0 == id).map(|s| s.2)
}

#[derive(Serialize, Clone)]
pub struct SiteInfo {
    pub id: String,
    pub label: String,
    pub url: String,
}

pub fn sites() -> Vec<SiteInfo> {
    SITES.iter().map(|(id, label, url)| SiteInfo { id: (*id).into(), label: (*label).into(), url: (*url).into() }).collect()
}

pub fn find(id: &str) -> Option<&'static AgentDef> {
    AGENTS.iter().find(|a| a.id == id)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub label: String,
    pub installed: bool,
    pub install: String,
    pub resumable: bool,
    pub separate_login: bool,
    pub exact_status: bool,
}

pub fn all() -> Vec<AgentInfo> {
    let mut out: Vec<AgentInfo> = AGENTS
        .iter()
        .map(|a| AgentInfo {
            id: a.id.into(),
            label: a.label.into(),
            installed: crate::env::which(a.bin).is_some(),
            install: a.install.into(),
            resumable: a.hooks == Hooks::Claude || !a.resume.is_empty(),
            separate_login: a.config_env.is_some(),
            exact_status: a.hooks != Hooks::None,
        })
        .collect();
    for (id, label) in [(CHAT, "Model chat"), (WEB, "Web chat"), (SSH, "Remote (SSH)"), (SHELL, "Terminal")] {
        out.push(AgentInfo {
            id: id.into(),
            label: label.into(),
            installed: true,
            install: String::new(),
            resumable: id == CHAT,
            separate_login: false,
            exact_status: id == CHAT,
        });
    }
    out
}
