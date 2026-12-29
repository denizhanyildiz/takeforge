//! Settings → Models (TF-00065): who does which job when a Short is written, the review policy,
//! the token and cost limits, the model prices the user entered (TF-00148), and the channel's look.
//!
//! **Owns:** the commands that read and save `project.toml`, list the routes a role can use, and
//! test one route.
//! **Invariants:** a key is read from the keychain only to call its provider and never leaves this
//! module; listing models and testing are asked for by the screen, never on a timer; a route can
//! be saved even when it is not available now (a stopped local server), the screen only warns;
//! `project.toml` is written atomically so a crash never leaves a half file.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use takeforge_core::{Price, Pricing, Project, ReviewPolicy, Role, Route};
use takeforge_packs::Pack;
use takeforge_providers::{anthropic, gemini, local, openai, ProviderError};
use tauri::Manager;

const KEY_PROVIDERS: [(&str, &str); 3] = [
    ("anthropic", "Anthropic"),
    ("openai", "OpenAI"),
    ("gemini", "Google Gemini"),
];

/// How long listing one provider's models may take before the page shows it as unreachable.
const LIST_DEADLINE: Duration = Duration::from_secs(10);

/// Smallest and largest token limit per run the screen may save.
const TOKENS_MIN: u64 = 1_000;
const TOKENS_MAX: u64 = 50_000_000;

/// Cost limit per run, in millionths of a US dollar: from one cent to $1,000.
const COST_CAP_MIN: u64 = 10_000;
const COST_CAP_MAX: u64 = 1_000_000_000;

/// Highest price per million tokens the screen may save ($10,000), and most prices kept.
const PRICE_MAX: u64 = 10_000_000_000;
const PRICES_MAX: usize = 100;

/// Longest hands or location text.
const TEXT_MAX: usize = 2_000;

/// A provider and model, as the screen sees them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteDto {
    provider: String,
    model: String,
}

/// The editable settings. Language and channel name are kept as they are in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    voice: String,
    hands: String,
    set: String,
    /// `always`, `when-lint-fails` or `never`.
    review_policy: String,
    drafter: RouteDto,
    reviewer: Option<RouteDto>,
    verifier: RouteDto,
    tokens_per_run: u64,
    /// Most a run may cost, in millionths of a US dollar; `None` = no cost limit.
    cost_cap_micro_usd: Option<u64>,
    /// Prices the user entered, in millionths of a US dollar per million tokens.
    prices: Vec<PriceDto>,
}

/// One model's price, as the screen sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceDto {
    provider: String,
    model: String,
    input: u64,
    output: u64,
}

/// One thing a role can be set to.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RouteOption {
    provider: String,
    model: String,
    label: String,
    available: bool,
    /// Why it is not available, in plain words.
    note: Option<String>,
}

/// Everything the page needs when it opens.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsView {
    project: ProjectView,
    options: Vec<RouteOption>,
    default_hands: String,
    default_set: String,
}

/// Result of "Test".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct TestResult {
    /// `ok`, `info` or `warning`.
    kind: &'static str,
    message: String,
}

fn route_dto(r: &Route) -> RouteDto {
    RouteDto {
        provider: r.provider.clone(),
        model: r.model.clone(),
    }
}

fn to_route(r: &RouteDto) -> Route {
    Route {
        provider: r.provider.clone(),
        model: r.model.clone(),
    }
}

fn view_of(p: &Project) -> ProjectView {
    let policy = match p.review_policy {
        ReviewPolicy::Always => "always",
        ReviewPolicy::WhenLintFails => "when-lint-fails",
        ReviewPolicy::Never => "never",
    };
    // A project always has a writer and a fact checker; the fallbacks only keep this total.
    let route = |role| p.route(role).map(route_dto);
    ProjectView {
        voice: p.voice.clone(),
        hands: p.hands.clone(),
        set: p.set.clone(),
        review_policy: policy.into(),
        drafter: route(Role::Drafter).unwrap_or(RouteDto {
            provider: String::new(),
            model: String::new(),
        }),
        reviewer: route(Role::Reviewer),
        verifier: route(Role::Verifier).unwrap_or(RouteDto {
            provider: String::new(),
            model: String::new(),
        }),
        tokens_per_run: p.tokens_per_run(),
        cost_cap_micro_usd: p.pricing().cap,
        prices: p
            .pricing()
            .prices
            .into_iter()
            .map(|x| PriceDto {
                provider: x.provider,
                model: x.model,
                input: x.input,
                output: x.output,
            })
            .collect(),
    }
}

/// A provider id the app knows: a key provider, a local server, or the manual hand-off.
fn known_provider(id: &str) -> bool {
    id == "manual"
        || ["cli:claude", "cli:codex", "cli:agy"].contains(&id)
        || KEY_PROVIDERS.iter().any(|(p, _)| *p == id)
        || id
            .strip_prefix("local:")
            .is_some_and(|n| !n.is_empty() && n.len() <= 40)
}

fn check_route(r: &RouteDto, what: &str) -> Result<(), String> {
    if !known_provider(&r.provider) {
        return Err(format!(
            "The {what} uses a provider this version does not know."
        ));
    }
    if r.model.len() > 200 {
        return Err(format!("The model name for the {what} is too long."));
    }
    Ok(())
}

/// Apply the screen's values to `base`, or say in plain words what is wrong.
fn apply(base: &Project, v: &ProjectView) -> Result<Project, String> {
    let policy = match v.review_policy.as_str() {
        "always" => ReviewPolicy::Always,
        "when-lint-fails" => ReviewPolicy::WhenLintFails,
        "never" => ReviewPolicy::Never,
        _ => return Err("Choose when the reviewer runs.".into()),
    };
    check_route(&v.drafter, "writer")?;
    check_route(&v.verifier, "fact checker")?;
    if let Some(r) = &v.reviewer {
        check_route(r, "reviewer")?;
    }
    if !(TOKENS_MIN..=TOKENS_MAX).contains(&v.tokens_per_run) {
        return Err(format!(
            "The limit per Short must be between {TOKENS_MIN} and {TOKENS_MAX} tokens."
        ));
    }
    if v.cost_cap_micro_usd
        .is_some_and(|c| !(COST_CAP_MIN..=COST_CAP_MAX).contains(&c))
    {
        return Err("The cost limit per Short must be between $0.01 and $1,000.".into());
    }
    if v.prices.len() > PRICES_MAX {
        return Err("Too many model prices.".into());
    }
    for x in &v.prices {
        if !KEY_PROVIDERS.iter().any(|(p, _)| *p == x.provider) || x.model.len() > 200 {
            return Err("A price names a model this version does not know.".into());
        }
        if x.input > PRICE_MAX || x.output > PRICE_MAX {
            return Err(format!(
                "The price for {} is too high; enter dollars per million tokens.",
                x.model
            ));
        }
    }
    if v.hands.len() > TEXT_MAX || v.set.len() > TEXT_MAX || v.voice.len() > 100 {
        return Err("One of the channel texts is too long.".into());
    }
    let mut p = base.clone();
    p.review_policy = policy;
    p.voice = v.voice.trim().to_owned();
    p.hands = v.hands.trim().to_owned();
    p.set = v.set.trim().to_owned();
    p.set_tokens_per_run(v.tokens_per_run);
    p.set_pricing(Pricing {
        cap: v.cost_cap_micro_usd,
        prices: v
            .prices
            .iter()
            .map(|x| Price {
                provider: x.provider.clone(),
                model: x.model.clone(),
                input: x.input,
                output: x.output,
            })
            .collect(),
    });
    p.set_route(Role::Drafter, Some(to_route(&v.drafter)));
    p.set_route(Role::Verifier, Some(to_route(&v.verifier)));
    p.set_route(Role::Reviewer, v.reviewer.as_ref().map(to_route));
    Ok(p)
}

pub(crate) fn project_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|d| d.join("project.toml"))
        .map_err(|e| format!("Could not find the settings folder: {e}"))
}

pub(crate) fn load_project(path: &Path) -> Result<Project, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Project::from_toml(&text).map_err(|e| {
            format!("Your channel settings file could not be read ({e}). Fix or remove project.toml in the settings folder.")
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Project::default()),
        Err(e) => Err(format!("Could not read the channel settings: {e}")),
    }
}

/// Write `text` to `path` through a temp file, so a crash never leaves a half file.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(tmp, path)
}

/// The pack folder, set once at start-up from the app's resources (TF-00119).
static PACK_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub(crate) fn set_pack_dir(dir: PathBuf) {
    let _ = PACK_DIR.set(dir);
}

/// The pack's folder: the bundled copy in an installed app, the repository's otherwise (tests).
pub(crate) fn pack_dir() -> PathBuf {
    PACK_DIR.get().cloned().unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../packs/youtube-short-howto")
    })
}

/// Model ids a cloud provider offers for this key; also the cheapest test of the key.
async fn list_cloud(provider: &str, key: String) -> Result<Vec<String>, ProviderError> {
    match provider {
        "anthropic" => {
            anthropic::Anthropic::new(anthropic::Config::new(key))?
                .list_models()
                .await
        }
        "openai" => {
            openai::OpenAiCompat::new(openai::Config::openai(key))?
                .list_models()
                .await
        }
        "gemini" => {
            gemini::Gemini::new(gemini::Config::new(key))?
                .list_models()
                .await
        }
        _ => Err(ProviderError::Unsupported("provider")),
    }
}

async fn list_cloud_with_deadline(provider: &str, key: String) -> Result<Vec<String>, String> {
    match tokio::time::timeout(LIST_DEADLINE, list_cloud(provider, key)).await {
        Ok(Ok(models)) => Ok(models),
        Ok(Err(ProviderError::Auth { .. })) => {
            Err("the key was refused; check it under API keys".into())
        }
        Ok(Err(e)) => Err(format!("could not list the models ({e})")),
        Err(_) => Err("no answer in time".into()),
    }
}

/// The user's own signed-in tools (personal builds). Listed only when "Use my own plan" is on and
/// the tool is installed. Whether it is signed in is checked by "Test", not on every page open,
/// except for a tool that lists its account's models (Antigravity).
#[cfg(feature = "personal-cli")]
async fn cli_options(app: &tauri::AppHandle) -> Vec<RouteOption> {
    use takeforge_providers::cli::{CliTool, SignIn};
    let chat = app.state::<crate::chat::ChatState>();
    let on = chat.enabled();
    let mut out = Vec::new();
    for tool in [CliTool::Claude, CliTool::Codex, CliTool::Antigravity] {
        let id = format!("cli:{}", tool.program());
        let name = match tool {
            CliTool::Claude => "Claude (your plan)",
            CliTool::Codex => "Codex (your plan)",
            _ => "Gemini via Antigravity (your plan)",
        };
        if !on {
            out.push(unavailable(
                &id,
                name.into(),
                "switch on \"Use my own plan\" in the chat first".into(),
            ));
        } else if let Some(program) = crate::chat::find_program(tool) {
            let mut listed = Vec::new();
            if let (Some(_), Ok(cwd)) = (tool.models_args(), chat.workspace()) {
                if crate::chat::sign_in_of(tool, &program, &cwd).await == SignIn::SignedIn {
                    listed = crate::chat::listed_models(tool, &program, &cwd).await;
                }
            }
            let fixed = tool.models().iter();
            let fixed = fixed.map(|&(model, label, _)| (model.to_owned(), label.to_owned()));
            out.extend(fixed.chain(listed).map(|(model, label)| RouteOption {
                provider: id.clone(),
                model,
                label: format!("{name} · {label}"),
                available: true,
                note: None,
            }));
        } else {
            out.push(unavailable(
                &id,
                name.into(),
                "not installed on this computer".into(),
            ));
        }
    }
    out
}

#[cfg(not(feature = "personal-cli"))]
async fn cli_options(_app: &tauri::AppHandle) -> Vec<RouteOption> {
    Vec::new()
}

/// Ask the tool whether it is signed in (free: no model call, nothing of its output is kept).
#[cfg(feature = "personal-cli")]
async fn test_cli(app: &tauri::AppHandle, provider: &str) -> TestResult {
    use takeforge_providers::cli::SignIn;
    let warn = |message: &str| TestResult {
        kind: "warning",
        message: message.into(),
    };
    let Some(tool) = crate::cli_provider::tool_of(provider) else {
        return warn("Unknown tool.");
    };
    let chat = app.state::<crate::chat::ChatState>();
    if !chat.enabled() {
        return warn("Switch on \"Use my own plan\" in the chat first.");
    }
    let Some(program) = crate::chat::find_program(tool) else {
        return warn("This tool is not installed on this computer.");
    };
    let Ok(cwd) = chat.workspace() else {
        return warn("Could not prepare the working folder.");
    };
    let args: Vec<String> = tool.status_args().iter().map(|a| (*a).to_owned()).collect();
    let never = tokio::sync::Notify::new();
    let ran = crate::chat::run_to_end(
        crate::chat::command(&program, &args, &cwd),
        &never,
        Duration::from_secs(10),
    )
    .await;
    match ran {
        Ok(Some((ok, out, err))) => match tool.parse_status(ok, &out, &err) {
            SignIn::SignedIn => TestResult {
                kind: "ok",
                message: "Signed in. Steps use your own plan.".into(),
            },
            SignIn::SignedOut => warn("Not signed in. Sign in from the chat screen first."),
            SignIn::Unknown => warn("Could not tell whether it is signed in."),
        },
        _ => warn("The tool did not answer in time."),
    }
}

fn unavailable(provider: &str, label: String, note: String) -> RouteOption {
    RouteOption {
        provider: provider.into(),
        model: String::new(),
        label,
        available: false,
        note: Some(note),
    }
}

async fn route_options(app: &tauri::AppHandle) -> Vec<RouteOption> {
    let (mut out, servers) = tokio::join!(cli_options(app), local::detect());
    if servers.is_empty() {
        out.push(unavailable(
            "local:Ollama",
            "On this computer".into(),
            "no local server is running; start Ollama or LM Studio".into(),
        ));
    }
    for s in &servers {
        for m in &s.models {
            out.push(RouteOption {
                provider: format!("local:{}", s.name),
                model: m.clone(),
                label: format!("On this computer · {} · {m}", s.name),
                available: true,
                note: None,
            });
        }
    }
    for (id, name) in KEY_PROVIDERS {
        match crate::keys::read_key(id).await {
            Ok(Some(key)) => match list_cloud_with_deadline(id, key).await {
                Ok(mut models) => {
                    models.sort();
                    for m in models {
                        out.push(RouteOption {
                            provider: id.into(),
                            label: format!("{name} · {m}"),
                            model: m,
                            available: true,
                            note: None,
                        });
                    }
                }
                Err(why) => out.push(unavailable(id, name.into(), why)),
            },
            Ok(None) => out.push(unavailable(
                id,
                name.into(),
                "no key saved; add one under API keys".into(),
            )),
            Err(why) => out.push(unavailable(id, name.into(), why)),
        }
    }
    out.push(RouteOption {
        provider: "manual".into(),
        model: String::new(),
        label: "Copy and paste · your own chat app".into(),
        available: true,
        note: None,
    });
    out
}

/// The channel's presenter hands: the project's own description, or the pack's default.
pub(crate) fn channel_hands(app: &tauri::AppHandle, pack: &Pack) -> Result<String, String> {
    let project = load_project(&project_path(app)?)?;
    Ok(if project.hands.is_empty() {
        pack.casting.default_hands.clone()
    } else {
        project.hands
    })
}

/// The channel's own place and light, or empty when the user wrote none.
pub(crate) fn channel_set(app: &tauri::AppHandle) -> Result<String, String> {
    Ok(load_project(&project_path(app)?)?.set)
}

/// The saved settings, the routes a role can use now, and the pack's defaults.
#[tauri::command]
pub async fn models_get(app: tauri::AppHandle) -> Result<ModelsView, String> {
    let path = project_path(&app)?;
    let project = load_project(&path)?;
    let pack = tauri::async_runtime::spawn_blocking(|| Pack::load(&pack_dir()))
        .await
        .map_err(|e| format!("The pack could not be loaded: {e}"))?
        .map_err(|e| format!("The pack could not be loaded: {e}"))?;
    Ok(ModelsView {
        project: view_of(&project),
        options: route_options(&app).await,
        default_hands: pack.casting.default_hands.clone(),
        default_set: pack.casting.default_set.clone(),
    })
}

/// Save the screen's values. Takes effect on the next run; nothing restarts.
#[tauri::command]
pub async fn models_save(
    app: tauri::AppHandle,
    project: ProjectView,
) -> Result<ProjectView, String> {
    let path = project_path(&app)?;
    let base = load_project(&path)?;
    let mut updated = apply(&base, &project)?;
    // Both go into the clip prompts, which are English. Without a model that translates, the
    // user's own words are better than none.
    for (own, before) in [
        (&mut updated.hands, &base.hands),
        (&mut updated.set, &base.set),
    ] {
        let count = crate::english::For {
            run: "call:channel".into(),
            job: None,
        };
        if own != before {
            if let Ok(english) = crate::english::to_english(&app, own, &count).await {
                *own = english;
            }
        }
    }
    let text = updated
        .to_toml()
        .map_err(|e| format!("Could not write the channel settings: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || write_atomic(&path, &text))
        .await
        .map_err(|e| format!("The save task failed: {e}"))?
        .map_err(|e| format!("Could not save the channel settings: {e}"))?;
    Ok(view_of(&updated))
}

/// The narrator voices the screens offer (`src/lib/voices.ts`).
const VOICES: [&str; 7] = [
    "af_bella",
    "af_heart",
    "bf_emma",
    "am_michael",
    "am_fenrir",
    "am_puck",
    "bm_george",
];

/// Save another narrator, chosen in the conversation.
#[cfg(feature = "personal-cli")]
pub(crate) fn set_voice(app: &tauri::AppHandle, voice: &str) -> Result<(), String> {
    if !VOICES.contains(&voice) {
        return Err(format!(
            "Choose one of these voices: {}.",
            VOICES.join(", ")
        ));
    }
    let path = project_path(app)?;
    let mut project = load_project(&path)?;
    project.voice = voice.to_owned();
    project
        .to_toml()
        .map_err(|e| e.to_string())
        .and_then(|text| write_atomic(&path, &text).map_err(|e| e.to_string()))
        .map_err(|e| format!("Could not save the channel settings: {e}"))
}

/// Test one route with the cheapest real request: listing the provider's models.
#[tauri::command]
pub async fn models_test(
    app: tauri::AppHandle,
    provider: String,
    model: String,
) -> Result<TestResult, String> {
    if !known_provider(&provider) {
        return Err("Unknown provider.".into());
    }
    if provider == "manual" {
        return Ok(TestResult {
            kind: "info",
            message: "Takeforge will show a copy-and-paste window when this is used.".into(),
        });
    }
    #[cfg(feature = "personal-cli")]
    if provider.starts_with("cli:") {
        return Ok(test_cli(&app, &provider).await);
    }
    #[cfg(not(feature = "personal-cli"))]
    if provider.starts_with("cli:") {
        let _ = &app;
        return Err("This build does not include the personal-plan route.".into());
    }
    let models = if let Some(name) = provider.strip_prefix("local:") {
        let found = local::detect().await;
        match found.into_iter().find(|s| s.name == name) {
            Some(s) => s.models,
            None => {
                return Ok(TestResult {
                    kind: "warning",
                    message: format!("{name} is not running. Start it and test again."),
                })
            }
        }
    } else {
        let Some(key) = crate::keys::read_key(&provider).await? else {
            return Ok(TestResult {
                kind: "warning",
                message: "No key is saved for this provider. Add one under API keys.".into(),
            });
        };
        match list_cloud_with_deadline(&provider, key).await {
            Ok(m) => m,
            Err(why) => {
                return Ok(TestResult {
                    kind: "warning",
                    message: format!("Not working: {why}."),
                })
            }
        }
    };
    if !model.is_empty() && !models.contains(&model) {
        return Ok(TestResult {
            kind: "warning",
            message: format!("It answered, but it does not offer the model \"{model}\"."),
        });
    }
    let local = provider.starts_with("local:");
    Ok(TestResult {
        kind: "ok",
        message: if local {
            "Answered. Nothing leaves this computer.".into()
        } else {
            "The key works.".into()
        },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn view() -> ProjectView {
        view_of(&Project::default())
    }

    #[test]
    fn the_default_project_round_trips_through_the_view() {
        let v = view();
        assert_eq!(v.review_policy, "when-lint-fails");
        assert!(v.reviewer.is_none());
        assert_eq!(apply(&Project::default(), &v).unwrap(), Project::default());
    }

    #[test]
    fn a_saved_choice_reaches_the_project_and_the_file() {
        let mut v = view();
        v.review_policy = "always".into();
        v.reviewer = Some(RouteDto {
            provider: "anthropic".into(),
            model: "claude-haiku-5-5".into(),
        });
        v.hands = "  gloved hands ".into();
        v.tokens_per_run = 50_000;
        v.cost_cap_micro_usd = Some(500_000);
        v.prices = vec![PriceDto {
            provider: "anthropic".into(),
            model: "claude-haiku-5-5".into(),
            input: 1_000_000,
            output: 5_000_000,
        }];
        let p = apply(&Project::default(), &v).unwrap();
        assert_eq!(p.pricing().cap, Some(500_000));
        assert_eq!(
            p.pricing()
                .price("anthropic", "claude-haiku-5-5")
                .unwrap()
                .output,
            5_000_000
        );
        assert_eq!(p.review_policy, ReviewPolicy::Always);
        assert_eq!(p.hands, "gloved hands");
        assert_eq!(p.route(Role::Reviewer).unwrap().model, "claude-haiku-5-5");
        let back = Project::from_toml(&p.to_toml().unwrap()).unwrap();
        assert_eq!(view_of(&back), view_of(&p));
        // Removing the reviewer again leaves no reviewer in the file.
        v.reviewer = None;
        assert!(apply(&p, &v).unwrap().route(Role::Reviewer).is_none());
    }

    #[test]
    fn bad_values_are_refused_in_plain_words() {
        let ok = view();
        let mut v = ok.clone();
        v.tokens_per_run = 10;
        assert!(apply(&Project::default(), &v)
            .unwrap_err()
            .contains("between"));
        let mut v = ok.clone();
        v.review_policy = "sometimes".into();
        assert!(apply(&Project::default(), &v).is_err());
        let mut v = ok.clone();
        v.drafter.provider = "../etc".into();
        assert!(apply(&Project::default(), &v)
            .unwrap_err()
            .contains("does not know"));
        let mut v = ok.clone();
        v.cost_cap_micro_usd = Some(1);
        assert!(apply(&Project::default(), &v)
            .unwrap_err()
            .contains("$0.01"));
        let price = |provider: &str, input| PriceDto {
            provider: provider.into(),
            model: "m".into(),
            input,
            output: 0,
        };
        let mut v = ok.clone();
        v.prices = vec![price("cli:claude", 1)];
        assert!(apply(&Project::default(), &v)
            .unwrap_err()
            .contains("does not know"));
        v.prices = vec![price("openai", PRICE_MAX + 1)];
        assert!(apply(&Project::default(), &v)
            .unwrap_err()
            .contains("too high"));
        let mut v = ok;
        v.hands = "x".repeat(TEXT_MAX + 1);
        assert!(apply(&Project::default(), &v)
            .unwrap_err()
            .contains("too long"));
    }

    #[test]
    fn only_known_providers_are_accepted() {
        for id in [
            "manual",
            "anthropic",
            "openai",
            "gemini",
            "local:Ollama",
            "cli:claude",
            "cli:agy",
        ] {
            assert!(known_provider(id), "{id}");
        }
        for id in ["", "local:", "claude", "local", "cli:", "cli:bash"] {
            assert!(!known_provider(id), "{id}");
        }
    }

    #[test]
    fn a_missing_file_is_the_default_project_and_a_broken_one_says_so() {
        let dir = std::env::temp_dir().join(format!("tf-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("project.toml");
        assert_eq!(load_project(&path).unwrap(), Project::default());
        write_atomic(&path, "review_policy = \"sometimes\"").unwrap();
        assert!(load_project(&path).unwrap_err().contains("project.toml"));
        write_atomic(&path, "name = \"Kitchen\"").unwrap();
        assert_eq!(load_project(&path).unwrap().name, "Kitchen");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
