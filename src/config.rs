//! `~/.config/weft/config.toml`: where LM Studio is, and which model plays which role.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::hooks::Hook;
use crate::lm::Effort;
use crate::tools::Rules;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub lm_studio: LmStudio,
    pub planner: Planner,
    pub worker: Worker,
    #[serde(default)]
    pub scout: Scout,
    #[serde(default)]
    pub compact: Compact,
    /// Tool calls that run without asking.
    #[serde(default)]
    pub approve: Rules,
    /// Your commands at set moments; see `hooks`.
    #[serde(default)]
    pub hooks: Vec<Hook>,
    #[serde(default)]
    pub vision: Vision,
    /// `/handoff`: the command this session becomes; see `Handoff`.
    #[serde(default)]
    pub handoff: Handoff,
    /// Settings for one folder: `[[project]]`, matched by `path`.
    #[serde(default, rename = "project")]
    pub projects: Vec<Project>,
}

/// `/handoff`: another program takes this session over, in the same
/// terminal. weft compacts, saves and then becomes `command`, the way
/// `/restart` becomes `weft resume <id>`. weft knows nothing of what the
/// command is; `["weft-web", "resume", "{id}"]` puts the session on the phone.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handoff {
    /// The program and its arguments, run without a shell. `{id}` becomes
    /// the session's id and `{config}` this config file's path.
    #[serde(default)]
    pub command: Vec<String>,
}

impl Handoff {
    /// The command with its placeholders filled in; none when unset.
    pub fn argv(&self, id: &str, config: &Path) -> Option<Vec<String>> {
        if self.command.is_empty() {
            return None;
        }
        let config = config.to_string_lossy();
        Some(
            self.command
                .iter()
                .map(|a| a.replace("{id}", id).replace("{config}", &config))
                .collect(),
        )
    }
}

/// What weft knows about one project without anything in its repository.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// The project's folder; `~/` is the home folder.
    pub path: String,
    /// The checks weft runs itself once the worker is done, a shell line:
    /// `npx tsc --noEmit && npx vitest run`. A failure goes back to the worker.
    #[serde(default)]
    pub verify: Option<String>,
    /// Runs some test files, `{files}` standing for them:
    /// `npx vitest run --reporter=verbose {files}`. weft runs the tests a task
    /// added with the code put back as it was, to see that they fail without
    /// the change. Guessed from the project's files when not given.
    #[serde(default)]
    pub test: Option<String>,
    /// Puts the project's changes live, a shell line: `npm run deploy`. The
    /// worker is told to use it rather than stop and start servers itself,
    /// and an answer that says the change is live without it is flagged.
    #[serde(default)]
    pub deploy: Option<String>,
    /// Starts a dev server for the worker to look at, `{port}` standing for
    /// a free port weft picks: `npx vite --port {port} --strictPort`.
    #[serde(default)]
    pub serve: Option<String>,
    /// The running app, for `live` to read from: `http://127.0.0.1:8210`.
    #[serde(default)]
    pub app: Option<String>,
    /// The app's SQLite file, for `live` to query read-only; relative to the
    /// project, or from `~/`.
    #[serde(default)]
    pub database: Option<String>,
    /// Seconds the checks may take before they count as failed.
    #[serde(default = "default_verify_timeout")]
    pub verify_timeout_s: u64,
    /// Standing instructions, shown to every model like a `WEFT.md`.
    #[serde(default)]
    pub notes: Option<String>,
}

fn default_verify_timeout() -> u64 {
    300
}

/// A folder with no `[[project]]` gets this. Written out rather than derived:
/// a derived default sets the timeout to 0, and then the checks and the run of
/// the new tests without the change "time out after 0s" before they start.
impl Default for Project {
    fn default() -> Self {
        Self {
            path: String::new(),
            verify: None,
            test: None,
            deploy: None,
            serve: None,
            app: None,
            database: None,
            verify_timeout_s: default_verify_timeout(),
            notes: None,
        }
    }
}

/// The model that looks at images for `see_image`: a vision model on the
/// chat route. The planner's by default; your models are all vision models.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vision {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "Effort::low")]
    pub effort: Effort,
}

impl Default for Vision {
    fn default() -> Self {
        Self {
            model: None,
            effort: Effort::Low,
        }
    }
}

/// When the worker's conversation is folded into a handover note.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compact {
    /// Compact after a task once the worker's context reaches this many
    /// tokens. 0 never compacts on its own; `/compact` still works.
    #[serde(default = "default_compact_at")]
    pub at: u32,
    /// The worker's context window, in tokens: what the model was loaded
    /// with. Inside a task, old tool results are dropped as the window fills.
    #[serde(default = "default_window")]
    pub window: u32,
}

impl Default for Compact {
    fn default() -> Self {
        Self {
            at: default_compact_at(),
            window: default_window(),
        }
    }
}

fn default_compact_at() -> u32 {
    48_000
}

/// LM Studio's usual load setting here.
pub const DEFAULT_WINDOW: u32 = 65_536;

fn default_window() -> u32 {
    DEFAULT_WINDOW
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LmStudio {
    /// `http://127.0.0.1:1234`, no trailing slash.
    #[serde(default = "default_url")]
    pub url: String,
    /// The API token, or the `LM_API_TOKEN` environment variable when missing.
    #[serde(default)]
    pub api_token: Option<String>,
}

/// The model that plans and reviews: it answers on the OpenAI-style chat route,
/// which lets LM Studio apply its reasoning-effort levels.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planner {
    pub model: String,
    #[serde(default = "Effort::medium")]
    pub plan_effort: Effort,
    /// Low by default: a review is one read of a diff, and at medium the 27B
    /// spent over a minute approving a two-line change.
    #[serde(default = "Effort::low")]
    pub review_effort: Effort,
    /// Plan before every task, never, or let a quick triage decide.
    #[serde(default)]
    pub when: PlanWhen,
    /// How many reviews a task gets. Every `FIX` but the last sends the
    /// worker back, so 2 is one fix pass. 0 turns review off.
    #[serde(default = "default_review_rounds")]
    pub review_rounds: u8,
    /// When the plan waits for your go-ahead before the worker starts.
    #[serde(default)]
    pub confirm: Confirm,
}

/// `asked`: every plan pauses for a word (all-auto answers it at once).
/// `always`: the same. `never`: the worker always starts at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confirm {
    #[default]
    Asked,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanWhen {
    #[default]
    Auto,
    Always,
    Never,
}

fn default_review_rounds() -> u8 {
    2
}

/// The model that runs the tool loop, with its thinking switched off: on the
/// raw completions route by default (for a template with only an on/off
/// switch, which LM Studio does not expose), or on the chat route at effort
/// `none` for a model whose template has effort levels, such as Qwen4.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Worker {
    pub model: String,
    /// Think by default? Off: the plan carries the reasoning.
    #[serde(default)]
    pub thinking: bool,
    /// `raw` (weft renders Qwen 3.5's prompt) or `chat` (LM Studio renders the
    /// model's own and parses its tool calls).
    #[serde(default)]
    pub route: Route,
    /// On the chat route, the effort when the worker thinks (fix rounds, or
    /// `thinking = true`). Thinking off is always `none`.
    #[serde(default = "Effort::high")]
    pub think_effort: Effort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    #[default]
    Raw,
    Chat,
}

/// The model that answers the scout's questions: the worker's by default,
/// thinking off, because finding a file wants speed, not deep thought.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scout {
    /// Default: the worker's model.
    #[serde(default)]
    pub model: Option<String>,
    /// Set this for a model that honours `reasoning_effort` (the chat route).
    /// Left out, the scout runs with thinking off the way the worker does: on
    /// the worker's route when it shares the worker's model, else the raw route.
    #[serde(default)]
    pub effort: Option<Effort>,
}

fn default_url() -> String {
    "http://127.0.0.1:1234".to_string()
}

impl Config {
    /// The `[[project]]` for `root`, if one names it.
    pub fn project_for(&self, root: &Path) -> Option<&Project> {
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let root = real(root);
        self.projects.iter().find(|p| {
            let path = match (p.path.strip_prefix("~/"), std::env::home_dir()) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(&p.path),
            };
            real(&path) == root
        })
    }

    pub fn path() -> Result<PathBuf> {
        let home = std::env::home_dir().context("no home folder")?;
        Ok(home.join(".config/weft/config.toml"))
    }

    pub fn load(file: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        let mut config: Config =
            toml::from_str(&text).with_context(|| format!("parsing {}", file.display()))?;
        // Rust: `Option::or_else` fills a None from a closure; `.ok()` turns the
        // env lookup's Result into an Option so the two fit together.
        config.lm_studio.api_token = config
            .lm_studio
            .api_token
            .or_else(|| std::env::var("LM_API_TOKEN").ok());
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_fills_its_placeholders_and_is_off_by_default() {
        let base = "[lm_studio]\n[planner]\nmodel = \"p\"\n[worker]\nmodel = \"w\"\n";
        let config: Config = toml::from_str(base).unwrap();
        assert!(config.handoff.argv("x", Path::new("/c")).is_none());

        let text = format!(
            "{base}[handoff]\ncommand = [\"weft-web\", \"--config\", \"{{config}}\", \"resume\", \"{{id}}\"]\n"
        );
        let config: Config = toml::from_str(&text).unwrap();
        assert_eq!(
            config
                .handoff
                .argv("20261104-1", Path::new("/c/w.toml"))
                .unwrap(),
            ["weft-web", "--config", "/c/w.toml", "resume", "20261104-1"]
        );
        assert!(toml::from_str::<Config>(&format!("{base}[handoff]\ncmd = []\n")).is_err());
    }

    #[test]
    fn a_worker_on_the_chat_route() {
        let text = r#"
[lm_studio]
[planner]
model = "p"
[worker]
model = "qwen/qwen4-35b-a3b"
route = "chat"
think_effort = "low"
"#;
        let config: Config = toml::from_str(text).unwrap();
        assert_eq!(config.worker.route, Route::Chat);
        assert_eq!(config.worker.think_effort, Effort::Low);
        assert!(toml::from_str::<Config>(&text.replace("\"chat\"", "\"rest\"")).is_err());
    }

    #[test]
    fn a_folder_without_a_project_entry_gets_the_same_timeout() {
        // The bare default, and an entry that names only the path, agree.
        let listed: Config = toml::from_str(
            "[lm_studio]\n[planner]\nmodel = \"p\"\n[worker]\nmodel = \"w\"\n[[project]]\npath = \"/x\"\n",
        )
        .unwrap();
        assert_eq!(listed.projects[0].verify_timeout_s, 300);
        assert_eq!(Project::default().verify_timeout_s, 300);
    }

    #[test]
    fn fills_defaults() {
        let text = r#"
[lm_studio]
[planner]
model = "qwen/qwen3.8-27b"
[worker]
model = "qwen3.5-122b-a10b"
"#;
        let config: Config = toml::from_str(text).unwrap();
        assert_eq!(config.lm_studio.url, "http://127.0.0.1:1234");
        assert_eq!(config.planner.plan_effort, Effort::Medium);
        assert_eq!(config.planner.review_effort, Effort::Low);
        assert_eq!(config.planner.when, PlanWhen::Auto);
        assert_eq!(config.planner.review_rounds, 2);
        assert_eq!(config.planner.confirm, Confirm::Asked);
        assert!(!config.worker.thinking);
        assert_eq!(config.worker.route, Route::Raw);
        assert_eq!(config.worker.think_effort, Effort::High);
        assert_eq!(config.scout.model, None);
        assert_eq!(config.scout.effort, None);
        assert_eq!(config.compact.at, 48_000);
        assert_eq!(config.compact.window, 65_536);
        assert!(config.approve.commands.is_empty());
        assert!(config.hooks.is_empty());
        assert_eq!(config.vision.model, None);
        assert_eq!(config.vision.effort, Effort::Low);
    }

    #[test]
    fn a_project_is_found_by_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let text = format!(
            r#"
[lm_studio]
[planner]
model = "p"
[worker]
model = "w"
[[project]]
path = "{}"
verify = "npm test"
deploy = "npm run deploy"
serve = "npx vite --port {{port}}"
notes = "Commits are one line."
"#,
            dir.path().display()
        );
        let config: Config = toml::from_str(&text).unwrap();
        let p = config.project_for(dir.path()).unwrap();
        assert_eq!(p.verify.as_deref(), Some("npm test"));
        assert_eq!(p.deploy.as_deref(), Some("npm run deploy"));
        assert_eq!(p.serve.as_deref(), Some("npx vite --port {port}"));
        assert_eq!(p.verify_timeout_s, 300);
        assert!(config.project_for(Path::new("/elsewhere")).is_none());
    }

    #[test]
    fn a_misspelt_key_is_an_error_not_a_silent_default() {
        let text = r#"
[lm_studio]
[planner]
model = "p"
review_efort = "low"
[worker]
model = "w"
"#;
        let err = toml::from_str::<Config>(text).unwrap_err().to_string();
        assert!(err.contains("review_efort"), "{err}");
    }
}
