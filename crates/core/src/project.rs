//! The channel's settings (`project.toml`, ADR-0011 §1) and role routing.
//!
//! **Owns:** the shape of `project.toml`, its defaults, and which provider and model answers each
//! role (drafter, reviewer, verifier).
//! **Never:** names a provider inside a step (steps ask for a role), stores a secret, or reads
//! the file itself (the caller passes the text).
//! **Invariant:** a missing or empty file is valid: local drafter, no reviewer, hand-off verifier.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What a model step is for. Steps ask for a role; the project says who plays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Writes the scenario.
    Drafter,
    /// Fixes wording the lint flagged.
    Reviewer,
    /// Checks the method is right.
    Verifier,
}

/// When the reviewer runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReviewPolicy {
    /// Every run.
    Always,
    /// Only when the lint found something that blocks.
    #[default]
    WhenLintFails,
    /// Never.
    Never,
}

/// Who plays a role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// Provider id as in `LlmProvider::id`, e.g. `anthropic`, `local:ollama`, `manual`.
    pub provider: String,
    /// Model id for that provider (empty = the provider's own default).
    #[serde(default)]
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Roles {
    #[serde(default = "local_drafter")]
    drafter: Route,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reviewer: Option<Route>,
    #[serde(default = "manual_verifier")]
    verifier: Route,
}

impl Default for Roles {
    fn default() -> Self {
        Self {
            drafter: local_drafter(),
            reviewer: None,
            verifier: manual_verifier(),
        }
    }
}

fn local_drafter() -> Route {
    Route {
        provider: "local:Ollama".into(),
        model: String::new(),
    }
}

fn manual_verifier() -> Route {
    Route {
        provider: "manual".into(),
        model: String::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Budget {
    #[serde(default = "default_tokens")]
    tokens_per_run: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            tokens_per_run: default_tokens(),
        }
    }
}

fn default_tokens() -> u64 {
    200_000
}

/// One channel's settings.
// shortcut: no cost cap per run yet (ADR-0011 §1 lists one); tokens are the only budget until the
// price table exists. Add `cost_cap_usd` with the ledger's cost column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// Channel name shown in the app.
    #[serde(default = "default_name")]
    pub name: String,
    /// Language of the narration.
    #[serde(default = "default_language")]
    pub language: String,
    /// Narration voice (used by the voice steps, M3).
    #[serde(default)]
    pub voice: String,
    /// Presenter hands; empty = the pack's default.
    #[serde(default)]
    pub hands: String,
    /// Default location and light; empty = the pack's default.
    #[serde(default)]
    pub set: String,
    /// When the reviewer runs.
    #[serde(default)]
    pub review_policy: ReviewPolicy,
    #[serde(default)]
    roles: Roles,
    #[serde(default)]
    budget: Budget,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            name: default_name(),
            language: default_language(),
            voice: String::new(),
            hands: String::new(),
            set: String::new(),
            review_policy: ReviewPolicy::default(),
            roles: Roles::default(),
            budget: Budget::default(),
        }
    }
}

fn default_name() -> String {
    "default".into()
}

fn default_language() -> String {
    "en".into()
}

/// `project.toml` could not be read.
#[derive(Debug, Error)]
#[error("project.toml is not valid: {0}")]
pub struct ProjectError(#[from] toml::de::Error);

impl Project {
    /// Parse the text of `project.toml`; empty text gives the defaults.
    pub fn from_toml(text: &str) -> Result<Self, ProjectError> {
        Ok(toml::from_str(text)?)
    }

    /// Who plays `role`; `None` for a reviewer that is not configured.
    pub fn route(&self, role: Role) -> Option<&Route> {
        match role {
            Role::Drafter => Some(&self.roles.drafter),
            Role::Reviewer => self.roles.reviewer.as_ref(),
            Role::Verifier => Some(&self.roles.verifier),
        }
    }

    /// Choose who plays `role`. A reviewer can be removed (`None`); the other two cannot, so
    /// `None` for them is ignored.
    pub fn set_route(&mut self, role: Role, route: Option<Route>) {
        match (role, route) {
            (Role::Reviewer, r) => self.roles.reviewer = r,
            (Role::Drafter, Some(r)) => self.roles.drafter = r,
            (Role::Verifier, Some(r)) => self.roles.verifier = r,
            _ => {}
        }
    }

    /// Set the token budget of one run.
    pub fn set_tokens_per_run(&mut self, tokens: u64) {
        self.budget.tokens_per_run = tokens;
    }

    /// The text of `project.toml`.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Token budget of one run.
    pub fn tokens_per_run(&self) -> u64 {
        self.budget.tokens_per_run
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn empty_file_is_the_default_project() {
        let p = Project::from_toml("").unwrap();
        assert_eq!(p.route(Role::Drafter).unwrap().provider, "local:Ollama");
        assert!(p.route(Role::Reviewer).is_none());
        assert_eq!(p.route(Role::Verifier).unwrap().provider, "manual");
        assert_eq!(p.review_policy, ReviewPolicy::WhenLintFails);
        assert_eq!(p.tokens_per_run(), 200_000);
    }

    #[test]
    fn roles_and_policy_are_read_from_the_file() {
        let p = Project::from_toml(
            r#"
            name = "Kitchen"
            review_policy = "always"
            [roles.reviewer]
            provider = "anthropic"
            model = "claude-haiku-5-5"
            [budget]
            tokens_per_run = 50000
            "#,
        )
        .unwrap();
        assert_eq!(p.name, "Kitchen");
        assert_eq!(p.review_policy, ReviewPolicy::Always);
        assert_eq!(p.route(Role::Reviewer).unwrap().model, "claude-haiku-5-5");
        // A role that is not mentioned keeps its default.
        assert_eq!(p.route(Role::Drafter).unwrap().provider, "local:Ollama");
        assert_eq!(p.tokens_per_run(), 50_000);
    }

    #[test]
    fn a_project_survives_a_round_trip_through_its_file() {
        let mut p = Project::default();
        p.set_route(
            Role::Reviewer,
            Some(Route {
                provider: "anthropic".into(),
                model: "m".into(),
            }),
        );
        p.set_route(
            Role::Drafter,
            Some(Route {
                provider: "gemini".into(),
                model: "g".into(),
            }),
        );
        p.set_tokens_per_run(1234);
        p.hands = "gloved hands".into();
        p.review_policy = ReviewPolicy::Never;
        assert_eq!(Project::from_toml(&p.to_toml().unwrap()).unwrap(), p);
        p.set_route(Role::Reviewer, None);
        assert!(!p.to_toml().unwrap().contains("reviewer"));
        assert_eq!(Project::from_toml(&p.to_toml().unwrap()).unwrap(), p);
    }

    #[test]
    fn a_broken_file_is_a_plain_error() {
        assert!(Project::from_toml("review_policy = \"sometimes\"").is_err());
    }
}
