//! The channel's settings (`project.toml`, ADR-0011 §1) and role routing.
//!
//! **Owns:** the shape of `project.toml`, its defaults, and which provider and model answers each
//! role (drafter, reviewer, verifier).
//! **Never:** names a provider inside a step (steps ask for a role), stores a secret, or reads
//! the file itself (the caller passes the text).
//! **Invariant:** a missing or empty file is valid: local drafter, no reviewer, hand-off verifier.

use serde::{Deserialize, Serialize};
use takeforge_providers::Usage;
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
    /// Most a run may cost, in millionths of a US dollar; `None` = no cost limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost_cap_micro_usd: Option<u64>,
}

/// What one model costs, as the user entered it from the provider's price page (ADR-0011 never
/// guesses a price). Amounts are millionths of a US dollar per million tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Price {
    /// Provider id, as in [`Route::provider`].
    pub provider: String,
    /// Model id, as in [`Route::model`].
    pub model: String,
    /// Per million input tokens.
    pub input: u64,
    /// Per million output tokens.
    pub output: u64,
}

impl Price {
    /// What a call with `usage` cost, in millionths of a US dollar, rounded up.
    // shortcut: cached and cache-write input tokens are charged at the plain input price (cached is
    // cheaper, cache writes dearer at Anthropic); add their own prices if users ask.
    pub fn cost(&self, usage: &Usage) -> u64 {
        let input = u128::from(usage.input_tokens)
            + u128::from(usage.cached_input_tokens)
            + u128::from(usage.cache_write_tokens);
        let total = input * u128::from(self.input)
            + u128::from(usage.output_tokens) * u128::from(self.output);
        u64::try_from(total.div_ceil(1_000_000)).unwrap_or(u64::MAX)
    }
}

/// The money side of a run: the limit and the prices the user entered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pricing {
    /// Most a run may cost, in millionths of a US dollar; `None` = no cost limit.
    pub cap: Option<u64>,
    /// Known prices; a model without one has an unknown cost and is not held to the limit.
    pub prices: Vec<Price>,
}

impl Pricing {
    /// The price of `model` at `provider`, if the user entered one.
    pub fn price(&self, provider: &str, model: &str) -> Option<&Price> {
        self.prices
            .iter()
            .find(|p| p.provider == provider && p.model == model)
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            tokens_per_run: default_tokens(),
            cost_cap_micro_usd: None,
        }
    }
}

fn default_tokens() -> u64 {
    200_000
}

/// One channel's settings.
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
    /// Prices the user entered, one per provider and model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    prices: Vec<Price>,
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
            prices: Vec::new(),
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

    /// The cost limit of one run and the known prices.
    pub fn pricing(&self) -> Pricing {
        Pricing {
            cap: self.budget.cost_cap_micro_usd,
            prices: self.prices.clone(),
        }
    }

    /// Set the cost limit (`None` = none) and the prices; a later price for the same provider and
    /// model replaces an earlier one.
    pub fn set_pricing(&mut self, pricing: Pricing) {
        self.budget.cost_cap_micro_usd = pricing.cap;
        let mut prices: Vec<Price> = Vec::new();
        for price in pricing.prices {
            prices.retain(|p| !(p.provider == price.provider && p.model == price.model));
            prices.push(price);
        }
        self.prices = prices;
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
    fn prices_and_the_cost_limit_survive_the_file_and_cost_is_rounded_up() {
        let mut p = Project::default();
        let price = |input, output| Price {
            provider: "anthropic".into(),
            model: "m".into(),
            input,
            output,
        };
        p.set_pricing(Pricing {
            cap: Some(500_000),
            prices: vec![price(1, 1), price(3_000_000, 15_000_000)],
        });
        let back = Project::from_toml(&p.to_toml().unwrap()).unwrap();
        assert_eq!(back, p);
        let pricing = back.pricing();
        assert_eq!(pricing.cap, Some(500_000));
        let known = pricing.price("anthropic", "m").unwrap();
        assert_eq!(known.input, 3_000_000);
        assert!(pricing.price("anthropic", "other").is_none());
        // 1,000 input at $3/M + 100 output at $15/M = $0.0045 = 4,500 millionths.
        let usage = Usage {
            input_tokens: 600,
            cached_input_tokens: 400,
            output_tokens: 100,
            ..Usage::default()
        };
        assert_eq!(known.cost(&usage), 4_500);
        // A part of a millionth is rounded up, never down to free.
        let tiny = Usage {
            input_tokens: 1,
            ..Usage::default()
        };
        assert_eq!(known.cost(&tiny), 3);
        assert_eq!(price(1, 1).cost(&tiny), 1);
        // No limit and no prices: nothing written to the file.
        assert!(!Project::default().to_toml().unwrap().contains("price"));
    }

    #[test]
    fn a_broken_file_is_a_plain_error() {
        assert!(Project::from_toml("review_policy = \"sometimes\"").is_err());
    }
}
