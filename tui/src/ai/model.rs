use serde::{Deserialize, Serialize};

/// Subscription sign-in used by DJAI. Old model choices migrate to Claude.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiProvider {
    Gpt,
    #[default]
    #[serde(alias = "flash", alias = "flash_lite", alias = "latest", other)]
    Claude,
}

impl AiProvider {
    pub const CYCLE: [Self; 2] = [Self::Claude, Self::Gpt];

    pub fn api_id(self) -> &'static str {
        match self {
            Self::Claude => "sonnet",
            Self::Gpt => "openai/gpt-6-sol",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude (Claude Code)",
            Self::Gpt => "ChatGPT (OpenCode)",
        }
    }

    pub fn auth_command(self) -> [&'static str; 3] {
        match self {
            Self::Claude => ["claude", "auth", "login"],
            Self::Gpt => ["opencode", "auth", "login"],
        }
    }

    pub fn sign_in(self) -> &'static str {
        match self {
            Self::Claude => "Open Settings → DJAI → Sign in, or run `claude auth login` in a terminal.",
            Self::Gpt => "Open Settings → DJAI → Sign in, then choose OpenAI → ChatGPT.",
        }
    }

    pub fn cycled(self, _forward: bool) -> Self {
        match self {
            Self::Claude => Self::Gpt,
            Self::Gpt => Self::Claude,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AiProvider;

    #[test]
    fn legacy_provider_choices_migrate_to_claude() {
        for old in ["flash", "flash_lite", "latest"] {
            let field = serde_json::to_string(old).unwrap();
            assert_eq!(serde_json::from_str::<AiProvider>(&field).unwrap(), AiProvider::Claude);
        }
    }

    #[test]
    fn provider_choices_switch_between_the_two_subscription_logins() {
        assert_eq!(AiProvider::Claude.cycled(true).auth_command(), ["opencode", "auth", "login"]);
        assert_eq!(AiProvider::Gpt.cycled(false).auth_command(), ["claude", "auth", "login"]);
    }
}
