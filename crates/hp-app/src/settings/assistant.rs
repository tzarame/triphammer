use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssistantProgram {
    #[default]
    ClaudeCode,
    Codex,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssistantSettings {
    pub program: AssistantProgram,
    /// Empty: the subscription or key the program is signed in with. Else a local model server, only for Claude Code.
    pub local_url: String,
    pub model: String,
}
