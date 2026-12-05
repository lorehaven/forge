//! `artificer.toml`.

use quench_core::error::{Context, Result};
use quench_serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModelConfig {
    /// Base URL including `/v1`.
    pub url: String,
    /// Model name sent in requests (llama-server's `--alias`).
    pub model: String,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    /// Let the model emit a thinking block (`enable_thinking` chat-template flag).
    #[serde(default)]
    pub thinking: bool,
    #[serde(default = "default_model_timeout")]
    pub timeout_secs: u64,
}

const fn default_temperature() -> f32 {
    0.2
}
const fn default_max_tokens() -> u32 {
    4096
}
const fn default_model_timeout() -> u64 {
    600
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    pub planner: ModelConfig,
    pub worker: ModelConfig,
    /// A model of its own for judging changed test expectations (default: the planner).
    #[serde(default)]
    pub judge: Option<ModelConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    pub commands: Vec<Vec<String>>,
    #[serde(default = "default_gate_timeout")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub target_dir: Option<String>,
    /// Memory each process that builds or runs generated code may allocate, in MiB (0: no limit).
    #[serde(default = "default_gate_memory")]
    pub memory_mb: u64,
    /// Whether generated code runs in a sandbox (see `sandbox.rs`).
    #[serde(default)]
    pub sandbox: Sandbox,
    /// Memory everything a sandboxed command starts may use together, in MiB (0: no limit).
    #[serde(default = "default_tree_memory")]
    pub tree_memory_mb: u64,
    /// Further paths sandboxed code may read (it sees the system, the toolchain, the project and its path dependencies).
    #[serde(default)]
    pub sandbox_read: Vec<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sandbox {
    /// Sandboxed where bubblewrap works; elsewhere not, and the run says so.
    #[default]
    Auto,
    /// Sandboxed or not at all.
    On,
    Off,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
            timeout_secs: default_gate_timeout(),
            target_dir: None,
            memory_mb: default_gate_memory(),
            sandbox: Sandbox::default(),
            tree_memory_mb: default_tree_memory(),
            sandbox_read: Vec::new(),
        }
    }
}

const fn default_tree_memory() -> u64 {
    32_768
}

const fn default_gate_memory() -> u64 {
    16_384
}

const fn default_gate_timeout() -> u64 {
    900
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    #[serde(default = "default_retries")]
    pub retries_per_step: u32,
    /// Replans allowed in a row without a step passing in between; passing a step refills it.
    #[serde(default = "default_replans")]
    pub replans: u32,
    /// Replans allowed in the whole run.
    #[serde(default = "default_max_replans")]
    pub max_replans: u32,
    /// Wall-clock budget of one run in seconds (0: none). When it runs out the step in progress is reverted and the run
    /// ends with the finished steps kept. `artificer chat` applies 1800 when this is 0.
    #[serde(default)]
    pub max_run_secs: u64,
    /// After this many failed attempts by the worker, the planner model takes the step itself.
    #[serde(default = "default_escalate_after")]
    pub escalate_after: u32,
    #[serde(default = "default_max_steps")]
    pub max_steps: usize,
    #[serde(default = "default_context_bytes")]
    pub context_bytes: usize,
    /// A plan step estimated above this many new lines is sent back to be split.
    #[serde(default = "default_max_step_lines")]
    pub max_step_lines: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            retries_per_step: default_retries(),
            replans: default_replans(),
            max_replans: default_max_replans(),
            max_run_secs: 0,
            escalate_after: default_escalate_after(),
            max_steps: default_max_steps(),
            context_bytes: default_context_bytes(),
            max_step_lines: default_max_step_lines(),
        }
    }
}

const fn default_retries() -> u32 {
    2
}
const fn default_replans() -> u32 {
    1
}
const fn default_max_replans() -> u32 {
    4
}
const fn default_escalate_after() -> u32 {
    1
}
const fn default_max_steps() -> usize {
    8
}
const fn default_context_bytes() -> usize {
    40_000
}
const fn default_max_step_lines() -> u32 {
    120
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Reviewer {
    /// Deterministic checks only (placeholders, removed tests).
    None,
    /// Also ask the worker model to compare the diff with the step. Noisy with small models.
    Model,
}

/// Which stages of the pipeline run.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct Pipeline {
    /// The planner writes the acceptance tests of a step before the worker starts on it.
    #[serde(default = "yes")]
    pub tdd: bool,
    /// The coder owns the step's tests: it may edit them (to fix a wrong expectation, never to weaken them), and fixing a
    /// test is simply part of coding. Off: the tests are read-only and a wrong one goes through a dispute with the planner.
    #[serde(default = "yes")]
    pub coder_owns_tests: bool,
    /// Times per step the planner may be asked whether a failing planner-written test is itself wrong (when the worker
    /// is out of ideas, when the coder reports a test bug, and when the attempts run out).
    #[serde(default = "two")]
    pub disputes: u32,
    #[serde(default = "default_reviewer")]
    pub reviewer: Reviewer,
    /// After the last step the planner checks the product against the task and may add steps.
    /// Extract the task's requirements as a checklist, hold the plan to covering them, and check them one by one at the end.
    #[serde(default = "yes")]
    pub requirements: bool,
    /// After planning, check that every requirement has a step, and have the plan rewritten once if some have none.
    #[serde(default = "yes")]
    pub plan_coverage: bool,
    /// For a change to existing code, the planner names the steps that cannot compile apart and they become one step.
    #[serde(default = "yes")]
    pub plan_coupling: bool,
    /// A coder's change to what a test expects is judged from the specification before it is accepted (see `arbiter`).
    #[serde(default = "yes")]
    pub verify_test_changes: bool,
    /// Apply the compiler's `MachineApplicable` suggestions without spending an attempt (missing imports always are).
    #[serde(default = "yes")]
    pub compiler_suggestions: bool,
    /// For a project that already has code: before changing it, write tests of what it does today and keep those that
    /// pass on the unchanged code.
    #[serde(default = "yes")]
    pub characterize: bool,
    /// Have the expected values of freshly written tests worked out a second time, blind, and decide differences.
    #[serde(default)]
    pub verify_tests: bool,
    /// After the last step, call a finished library at its edges and report crashes in its own code.
    #[serde(default = "yes")]
    pub probe_library: bool,
    /// After the last step, have tests written that mix a finished library's features, and report those that fail and
    /// are judged right a second time. They change nothing in the project; a listed failure makes the verdict `done, check these`. About a minute per library.
    #[serde(default = "yes")]
    pub mixed_tests: bool,
    /// Write the next step's tests while the current step is coded. Off when one server with one slot does both: the
    /// requests would only queue behind each other.
    #[serde(default = "yes")]
    pub prefetch_tests: bool,
    /// Tasks that ask for an equivalent of a real command (`wc`, `sort`...) use that command as the specification.
    #[serde(default = "yes")]
    pub reference: bool,
    #[serde(default = "yes")]
    pub final_review: bool,
    #[serde(default = "one")]
    pub finish_rounds: u32,
    /// Run `cargo fmt` after every edit, before the gate.
    #[serde(default = "yes")]
    pub format: bool,
    /// Generate README.md for a finished project.
    #[serde(default = "yes")]
    pub readme: bool,
    /// When the planner model takes over a failing step, let it think first (slower, reasons better).
    #[serde(default = "yes")]
    pub think_on_escalation: bool,
    /// Before a changed test expectation is refused, judge the refused assertions again with thinking switched on. On
    /// the 23 fixed cases this was right in 57 of 69 rulings against 44 without, refusing far fewer right changes and
    /// letting somewhat more wrong ones through.
    #[serde(default = "yes")]
    pub think_on_refusal: bool,
    /// How many rulings the judge makes on a change; with more than one, each assertion goes with the majority.
    #[serde(default = "one")]
    pub judge_votes: u32,
    /// Show the judge the parts of the test file and the earlier code that the assertions refer to, instead of the
    /// first 6000 characters of each.
    #[serde(default)]
    pub judge_excerpts: bool,
    /// Remember lessons from steps that needed retries, and show relevant ones to the planner and to retries.
    #[serde(default = "yes")]
    pub memory: bool,
}

impl Default for Pipeline {
    fn default() -> Self {
        Self {
            tdd: true,
            characterize: true,
            probe_library: true,
            mixed_tests: true,
            verify_tests: false,
            coder_owns_tests: true,
            disputes: 2,
            reviewer: Reviewer::None,
            requirements: true,
            plan_coverage: true,
            plan_coupling: true,
            reference: true,
            prefetch_tests: true,
            verify_test_changes: true,
            compiler_suggestions: true,
            final_review: true,
            finish_rounds: 1,
            format: true,
            readme: true,
            memory: true,
            think_on_escalation: true,
            think_on_refusal: true,
            judge_votes: 1,
            judge_excerpts: false,
        }
    }
}

const fn yes() -> bool {
    true
}
const fn one() -> u32 {
    1
}
const fn two() -> u32 {
    2
}
const fn default_reviewer() -> Reviewer {
    Reviewer::None
}

/// The program that serves a model (`engine` of a `[servers.*]` entry).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    /// llama.cpp's `llama-server`.
    Llama,
    /// forge's own `bellows serve` (Vulkan), the default since bellows 0.3.0 (MTP drafting).
    #[default]
    Bellows,
}

impl Engine {
    /// The program started when `binary` is not set.
    #[must_use]
    pub const fn program(self) -> &'static str {
        match self {
            Self::Llama => "llama-server",
            Self::Bellows => "bellows",
        }
    }
}

/// A model server that `artificer models up` can start.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    /// Which program serves the model.
    #[serde(default)]
    pub engine: Engine,
    /// The program to start; default `llama-server` or `bellows` (found on PATH).
    #[serde(default)]
    pub binary: Option<String>,
    pub gguf: String,
    pub port: u16,
    /// Context tokens per slot.
    #[serde(default = "default_context")]
    pub context: u64,
    #[serde(default = "one_slot")]
    pub slots: u32,
    /// KV-cache type for K and V (`f16`, `q8_0`, `q4_0`).
    #[serde(default = "default_cache")]
    pub cache_type: String,
    #[serde(default)]
    pub alias: Option<String>,
    /// Tokens the model may think before its reasoning is closed for it (both engines' `--reasoning-budget`).
    #[serde(default)]
    pub reasoning_budget: Option<u32>,
    /// Written before the reasoning is closed at the budget.
    #[serde(default)]
    pub reasoning_budget_message: Option<String>,
    /// bellows: the share of the GPU's memory it may take (weights, state and KV cache together).
    #[serde(default)]
    pub gpu_memory_utilization: Option<f64>,
    /// Draft tokens with the multi-token-prediction head inside the model file (Qwen3.5/3.8), verified by the model:
    /// llama-server's `--spec-type draft-mtp --spec-draft-n-max 3`, bellows' `--speculative-config {"method":"mtp"}`
    /// (3 head drafts after prompt lookup). The same output, generated about twice as fast.
    #[serde(default)]
    pub mtp: bool,
    /// Extra flags for the engine's program, as they are.
    #[serde(default)]
    pub extra: Vec<String>,
}

fn default_roots() -> Vec<String> {
    vec!["/mnt/dev/quantized".to_string()]
}
const fn default_context() -> u64 {
    16_384
}
const fn one_slot() -> u32 {
    1
}
fn default_cache() -> String {
    "q8_0".to_string()
}

/// What the chat assistant may spend on one message (`[assistant]`).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assistant {
    /// Steps (tool calls) one message may take before the assistant has to answer with what it has.
    #[serde(default = "default_assistant_steps")]
    pub max_steps: usize,
    /// What one tool result may add to the conversation, in characters; a longer file is read in parts.
    #[serde(default = "default_assistant_result")]
    pub result_chars: usize,
    /// What the messages of one request may hold together, in characters, before the oldest tool results are dropped from
    /// it. 0: two characters for every token of the model server's context (`[servers.*] context`, the smallest), and
    /// 100000 when no server is configured.
    #[serde(default)]
    pub budget_chars: usize,
    /// How many looking steps (list, read, search) in a row it may take before it has to act: after them a look is
    /// answered with the order to change something or to hand the job to `build`. 0: no limit.
    #[serde(default = "default_assistant_explore")]
    pub explore_steps: usize,
}

impl Default for Assistant {
    fn default() -> Self {
        Self {
            max_steps: default_assistant_steps(),
            result_chars: default_assistant_result(),
            budget_chars: 0,
            explore_steps: default_assistant_explore(),
        }
    }
}

const fn default_assistant_explore() -> usize {
    16
}
const fn default_assistant_steps() -> usize {
    64
}
const fn default_assistant_result() -> usize {
    24_000
}

/// What a request may hold when `[assistant] budget_chars` is 0 and no server says how much context there is.
const FALLBACK_BUDGET_CHARS: usize = 100_000;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub models: Models,
    /// Servers for `artificer models up|down|status`, by name (the names match `[models.*]` aliases).
    #[serde(default)]
    pub servers: std::collections::BTreeMap<String, Server>,
    /// Where `models list` looks for GGUF files.
    #[serde(default = "default_roots")]
    pub model_roots: Vec<String>,
    pub gate: Gate,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default)]
    pub pipeline: Pipeline,
    #[serde(default)]
    pub assistant: Assistant,
}

/// The configuration written on the first run, when no file is found anywhere.
pub const DEFAULT_CONFIG: &str = include_str!("../artificer.default.toml");

/// Write [`DEFAULT_CONFIG`] to `dir/artificer.toml` unless that file exists. Returns the path when it was written.
pub fn create_default_in(dir: &Path) -> Result<Option<std::path::PathBuf>> {
    let path = dir.join("artificer.toml");
    if path.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    std::fs::write(&path, DEFAULT_CONFIG).with_context(|| format!("writing {}", path.display()))?;
    Ok(Some(path))
}

impl Config {
    /// The assistant's limits with the request budget worked out: the configured one, else two characters for every token of
    /// the smallest context among the servers, else a fixed fallback.
    #[must_use]
    pub fn assistant_limits(&self) -> Assistant {
        let mut limits = self.assistant.clone();
        if limits.budget_chars == 0 {
            limits.budget_chars = self
                .servers
                .values()
                .map(|s| {
                    usize::try_from(s.context)
                        .unwrap_or(usize::MAX)
                        .saturating_mul(2)
                })
                .min()
                .filter(|chars| *chars > 0)
                .unwrap_or(FALLBACK_BUDGET_CHARS);
        }
        limits
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut config: Self = quench_serde::toml::from_str(&text)
            .with_context(|| format!("parsing {}", path.display()))?;
        quench_core::ensure!(
            config.gate.commands.iter().all(|c| !c.is_empty()),
            "a gate command is empty"
        );
        // cargo reads a relative path from the project's directory, this process from its own: make them agree
        if let Some(target) = &config.gate.target_dir
            && Path::new(target).is_relative()
        {
            let here = std::env::current_dir().context("finding the current directory")?;
            config.gate.target_dir = Some(here.join(target).display().to_string());
        }
        Ok(config)
    }
}
