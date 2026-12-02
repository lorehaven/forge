use artificer::config::Config;
use artificer::llm::{Client, Message};
use artificer::{eval, memory, models, plan, project, replay, repo, run, tui};
use quench_args::{Parser, Subcommand};
use quench_core::error::Result;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "From prompt to a tested Rust project: a planner model and a worker model plan, write tests, code and validate, on local llama.cpp servers"
)]
struct Cli {
    /// The configuration (default: `$ARTIFICER_CONFIG`, else `artificer.toml` in the current directory, else
    /// `~/.config/artificer/artificer.toml`).
    #[arg(long)]
    config: Option<PathBuf>,
    /// Without a command: the directory to chat in (default: the current one).
    #[arg(short = 'C', long = "dir")]
    dir: Option<PathBuf>,
    #[command(flatten)]
    start: StartFlags,
    /// Without a command, `artificer` starts a chat in the current directory.
    #[command(subcommand)]
    command: Option<Command>,
}

/// How a chat begins: a new conversation, unless one of these asks for an old one.
#[derive(quench_args::Args, Clone)]
struct StartFlags {
    /// Take up the conversation ID of this directory again; without an ID, pick one from a list. With nothing to resume,
    /// a new conversation starts.
    #[arg(long, value_name = "ID", num_args = 0..=1, default_missing_value = "", conflicts_with = "continue_last")]
    resume: Option<String>,
    /// Take up the newest conversation of this directory again (a new one when there is none).
    #[arg(long = "continue", short = 'c')]
    continue_last: bool,
}

impl StartFlags {
    fn start(&self) -> artificer::chat_ui::Start {
        use artificer::chat_ui::Start;
        match (&self.resume, self.continue_last) {
            // `--resume` alone is the empty name: pick from a list
            (Some(id), _) => Start::Resume((!id.is_empty()).then(|| id.clone())),
            (None, true) => Start::Continue,
            (None, false) => Start::New,
        }
    }
}

/// The configuration file to use: the one named, else the first that exists of `$ARTIFICER_CONFIG`, `artificer.toml` here
/// and `artificer.toml` in the global directory. When there is none, the global one is written with the default settings
/// (and the person told), so that the first run works without a setup step.
fn config_path(named: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(p) = named {
        return Ok(p);
    }
    let global = artificer::session::global_dir();
    let candidates = [
        std::env::var_os("ARTIFICER_CONFIG")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from),
        Some(PathBuf::from("artificer.toml")),
        global.as_ref().map(|d| d.join("artificer.toml")),
    ];
    if let Some(found) = candidates.into_iter().flatten().find(|p| p.exists()) {
        return Ok(found);
    }
    match global {
        Some(dir) => {
            let written = artificer::config::create_default_in(&dir)?;
            if let Some(path) = &written {
                eprintln!(
                    "artificer: no configuration found; wrote the default settings to {}\n(it expects a model server at http://127.0.0.1:8101/v1; edit it to point at yours)",
                    path.display()
                );
            }
            Ok(dir.join("artificer.toml"))
        }
        None => Ok(PathBuf::from("artificer.toml")),
    }
}

#[derive(Subcommand)]
enum Command {
    /// Check that both model endpoints answer.
    Ping,
    /// Print the planner's plan for a task against a project directory, without running it.
    Plan {
        #[arg(long)]
        repo: PathBuf,
        task: String,
    },
    /// Start a new Cargo project in DIR (no git) and implement the task in it.
    New {
        dir: PathBuf,
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        /// `bin` (a library plus a thin src/main.rs), `lib`, or `auto` to let the planner decide.
        #[arg(long, default_value = "auto")]
        kind: String,
        task: String,
    },
    /// Add a feature to, or fix, an existing Cargo project in place (no git needed). Each step is reverted if it fails, but
    /// the directory itself is edited: keep a copy or a commit of anything you care about.
    Feature {
        dir: PathBuf,
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        task: String,
    },
    /// Talk to the agent: describe what to build or change, ask questions, answer its confirmations. Works in DIR (default:
    /// the current directory), never uses git, and asks before anything risky.
    Chat {
        #[arg(default_value = ".")]
        dir: PathBuf,
        #[command(flatten)]
        start: StartFlags,
    },
    /// Watch a run in a terminal UI: `tui new`/`tui run` start one, `tui watch` follows a log file.
    Tui {
        #[command(subcommand)]
        action: TuiCmd,
    },
    /// Manage the local model servers: list GGUFs, check what fits, start and stop servers.
    Models {
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        #[command(subcommand)]
        action: ModelsCmd,
    },
    /// Lessons remembered across runs of a project.
    Memory {
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        /// The project (crate) name the notes belong to; `_global` for lessons shared by all projects.
        #[arg(long)]
        project: String,
        #[command(subcommand)]
        action: MemoryCmd,
    },
    /// Run the eval set: every task is built from scratch and judged by a hidden acceptance check.
    Eval {
        #[arg(long, default_value = "evals/tasks")]
        tasks: PathBuf,
        #[arg(long, default_value = "run/eval")]
        out: PathBuf,
        /// Names this run's output directory (default: a timestamp).
        #[arg(long)]
        label: Option<String>,
        /// Only these task ids (comma separated).
        #[arg(long)]
        only: Option<String>,
        /// Wall-clock limit per task.
        #[arg(long, default_value_t = 1500)]
        timeout_secs: u64,
        /// Keep memory in this directory during the eval (off by default, so runs are comparable).
        #[arg(long)]
        memory_dir: Option<PathBuf>,
    },
    /// Run only the edge probe of a finished library, on a copy of it: nothing in DIR is changed.
    Probe {
        dir: PathBuf,
        /// The library's specification, as the task stated it.
        #[arg(long)]
        task: String,
        /// The project as it was before that task: crashes in lines it already had are listed apart.
        #[arg(long)]
        before: Option<PathBuf>,
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
    },
    /// Run only the tests that mix a finished library's features, on a copy of it: nothing in DIR is changed
    Mix {
        dir: PathBuf,
        /// The library's specification, as the task stated it.
        #[arg(long)]
        task: String,
        /// The project as it was before that task: its code is shown as behaviour that stays.
        #[arg(long)]
        before: Option<PathBuf>,
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
    },
    /// Measure the judge of changed test expectations on rulings whose right answer is known.
    JudgeEval {
        #[arg(long, default_value = "evals/judge/cases.json")]
        cases: PathBuf,
        #[arg(long, default_value_t = 1)]
        rounds: u32,
        /// Write every ruling to this file.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Plan and implement a task in a fresh worktree and branch of the repository.
    Run {
        #[arg(long)]
        repo: PathBuf,
        /// Where worktrees and run logs go.
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        task: String,
    },
}

#[derive(Subcommand)]
enum TuiCmd {
    /// Like `artificer new`, with the live view.
    New {
        dir: PathBuf,
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        #[arg(long, default_value = "auto")]
        kind: String,
        task: String,
    },
    /// Like `artificer feature`, with the live view.
    Feature {
        dir: PathBuf,
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        task: String,
    },
    /// Like `artificer run`, with the live view.
    Run {
        #[arg(long)]
        repo: PathBuf,
        #[arg(long, default_value = "run")]
        run_dir: PathBuf,
        task: String,
    },
    /// Follow a run's log.jsonl.
    Watch { log: PathBuf },
}

/// Run the pipeline in the background and show it; print the summary after the view is closed.
async fn run_with_tui(
    cfg: Config,
    source: run::Source,
    task: String,
    run_dir: PathBuf,
) -> Result<()> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let slot: std::sync::Arc<std::sync::Mutex<Option<Result<run::Report, String>>>> =
        std::sync::Arc::default();
    let result_slot = slot.clone();
    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
    let handle = tokio::spawn(async move {
        let options = run::Options {
            source,
            task,
            memory_dir: Some(run_dir.join("memory")),
            run_dir,
            events: Some(tx),
            cancel: Some(cancel_rx),
            approve: None,
        };
        let outcome = run::run(&cfg, options).await.map_err(|e| format!("{e:#}"));
        if let Ok(mut guard) = result_slot.lock() {
            *guard = Some(outcome);
        }
    });
    tui::show(rx, handle, cancel_tx).await?;
    let outcome = slot.lock().ok().and_then(|mut g| g.take());
    match outcome {
        Some(Ok(report)) => finish(report),
        Some(Err(e)) => quench_core::bail!("the run failed: {e}"),
        None => println!("closed before the run finished (it was stopped)"),
    }
    Ok(())
}

#[derive(Subcommand)]
enum ModelsCmd {
    /// GGUF files under `model_roots`, with size, architecture and whether a server uses them.
    List,
    /// What is running, on which port, and how much VRAM is left.
    Status,
    /// Estimate whether a GGUF fits in the free VRAM.
    Fit {
        gguf: PathBuf,
        /// Context tokens in total (all slots).
        #[arg(long, default_value_t = 16384)]
        context: u64,
        #[arg(long, default_value = "q8_0")]
        cache_type: String,
    },
    /// Measure prompt and generation speed of the configured model endpoints (`[models.*]`).
    Bench,
    /// Start the named servers (all configured ones when none are named), one after the other.
    Up {
        names: Vec<String>,
        /// Start even if the estimate says it will not fit.
        #[arg(long)]
        force: bool,
    },
    /// Stop the named servers (all when none are named).
    Down { names: Vec<String> },
}

#[derive(Subcommand)]
enum MemoryCmd {
    List,
    /// Add a note by hand.
    Add {
        text: String,
    },
    /// Remove the entry with this number (see `list`).
    Forget {
        number: usize,
    },
}

fn model_names(cfg: &Config, names: &[String]) -> Result<Vec<String>> {
    if names.is_empty() {
        return Ok(cfg.servers.keys().cloned().collect());
    }
    for n in names {
        quench_core::ensure!(
            cfg.servers.contains_key(n),
            "no server named `{n}` (configured: {})",
            cfg.servers.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    Ok(names.to_vec())
}

async fn bench_command(cfg: &Config) -> Result<()> {
    for (role, model) in [
        ("planner", &cfg.models.planner),
        ("worker", &cfg.models.worker),
    ] {
        match models::bench(&model.url, &model.model).await {
            Ok(b) => println!(
                "{role:<8} prompt {:>5} tokens at {:>6.0} tok/s · generation {:>4} tokens at {:>5.1} tok/s",
                b.prompt_tokens, b.prompt_per_second, b.generated_tokens, b.generation_per_second
            ),
            Err(e) => println!("{role:<8} {e:#}"),
        }
    }
    Ok(())
}

#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn models_command(cfg: &Config, run_dir: &std::path::Path, action: ModelsCmd) -> Result<()> {
    match action {
        ModelsCmd::List => {
            let roots: Vec<PathBuf> = cfg.model_roots.iter().map(PathBuf::from).collect();
            for path in models::find_ggufs(&roots) {
                let used: Vec<&String> = cfg
                    .servers
                    .iter()
                    .filter(|(_, s)| std::path::Path::new(&s.gguf) == path)
                    .map(|(n, _)| n)
                    .collect();
                let line = match models::read_gguf(&path) {
                    Ok(i) => format!(
                        "{:6.1} GiB  {:<10} {:>3} blocks  ctx {:>7}",
                        i.file_bytes as f64 / 1_073_741_824.0,
                        i.arch,
                        i.blocks,
                        i.context_length
                    ),
                    Err(e) => format!("unreadable: {e}"),
                };
                println!(
                    "{line}  {}{}",
                    path.display(),
                    if used.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "  [server: {}]",
                            used.iter()
                                .map(|s| s.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    }
                );
            }
        }
        ModelsCmd::Status => {
            for (name, server) in &cfg.servers {
                let up = models::healthy(server.port);
                let pid = models::read_pid(run_dir, name).map_or_else(
                    || "not started by artificer".to_string(),
                    |p| format!("pid {p}"),
                );
                let est = server
                    .estimate()
                    .map_or_else(|_| "?".into(), |e| format!("~{:.1} GiB", e.total_gib()));
                println!(
                    "{name:<10} :{} {:<5} {est:>9}  {}  ({pid})",
                    server.port,
                    if up { "up" } else { "down" },
                    std::path::Path::new(&server.gguf)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                );
            }
            if let Ok(v) = models::vram() {
                println!(
                    "VRAM: {:.1} GiB used of {:.1} GiB, {:.1} GiB free",
                    v.used_gib,
                    v.total_gib,
                    v.free_gib()
                );
            }
        }
        ModelsCmd::Fit {
            gguf,
            context,
            cache_type,
        } => {
            let info = models::read_gguf(&gguf)?;
            let e = models::estimate(&info, context, &cache_type);
            println!(
                "{}: {} blocks, {} KV heads x {} dims{}\nweights {:.1} GiB + KV cache {:.2} GiB ({cache_type}, {context} tokens) + overhead {:.1} GiB = {:.1} GiB",
                gguf.display(),
                info.blocks,
                info.kv_heads,
                info.head_dim,
                if info.attention_interval > 1 {
                    format!(", attention every {}th block", info.attention_interval)
                } else {
                    String::new()
                },
                e.weights_gib,
                e.kv_gib,
                e.overhead_gib,
                e.total_gib()
            );
            if let Ok(v) = models::vram() {
                println!(
                    "free VRAM now: {:.1} GiB -> {}",
                    v.free_gib(),
                    if e.total_gib() <= v.free_gib() {
                        "fits"
                    } else {
                        "does NOT fit (stop a server first)"
                    }
                );
            }
        }
        ModelsCmd::Bench => unreachable!("handled before this function"),
        ModelsCmd::Up { names, force } => {
            for name in model_names(cfg, &names)? {
                println!(
                    "{}",
                    models::start(run_dir, &name, &cfg.servers[&name], force)?
                );
            }
        }
        ModelsCmd::Down { names } => {
            for name in model_names(cfg, &names)?.iter().rev() {
                println!("{}", models::stop(run_dir, name)?);
            }
        }
    }
    Ok(())
}

#[tokio::main]
#[allow(clippy::too_many_lines)]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = Config::load(&config_path(cli.config)?)?;
    let command = cli.command.unwrap_or_else(|| Command::Chat {
        dir: cli.dir.unwrap_or_else(|| PathBuf::from(".")),
        start: cli.start,
    });
    match command {
        Command::Chat { dir, start } => {
            let root = std::fs::canonicalize(&dir)?;
            artificer::chat_ui::run_chat(cfg, root, start.start()).await?;
        }
        Command::Tui { action } => match action {
            TuiCmd::New {
                dir,
                run_dir,
                kind,
                task,
            } => {
                let kind = if kind == "auto" {
                    project::choose_kind(&Client::new(cfg.models.planner.clone())?, &task).await
                } else {
                    kind
                };
                project::scaffold(&dir, &kind)?;
                run_with_tui(cfg, run::Source::Plain(dir), task, run_dir).await?;
            }
            TuiCmd::Feature { dir, run_dir, task } => {
                quench_core::ensure!(
                    dir.join("Cargo.toml").exists(),
                    "{} has no Cargo.toml; use `artificer tui new` for a fresh project",
                    dir.display()
                );
                run_with_tui(cfg, run::Source::Plain(dir), task, run_dir).await?;
            }
            TuiCmd::Run {
                repo: path,
                run_dir,
                task,
            } => run_with_tui(cfg, run::Source::Git(path), task, run_dir).await?,
            TuiCmd::Watch { log } => tui::watch(log).await?,
        },
        Command::Models {
            action: ModelsCmd::Bench,
            ..
        } => bench_command(&cfg).await?,
        Command::Models { run_dir, action } => models_command(&cfg, &run_dir, action)?,
        Command::Memory {
            run_dir,
            project,
            action,
        } => {
            let store = memory::Store::open(&run_dir.join("memory"), &project);
            match action {
                MemoryCmd::List => {
                    for (i, e) in store.entries().iter().enumerate() {
                        println!(
                            "{i:>3}  [{}] {}{}",
                            e.kind,
                            e.text,
                            if e.tags.is_empty() {
                                String::new()
                            } else {
                                format!("  ({})", e.tags.join(", "))
                            }
                        );
                    }
                }
                MemoryCmd::Add { text } => println!(
                    "{}",
                    if store.add("note", &text, memory::error_codes(&text))? {
                        "added"
                    } else {
                        "already known"
                    }
                ),
                MemoryCmd::Forget { number } => match store.remove(number)? {
                    Some(e) => println!("forgot: {}", e.text),
                    None => println!("no entry {number}"),
                },
            }
        }
        Command::Ping => {
            for (role, model) in [
                ("planner", &cfg.models.planner),
                ("worker", &cfg.models.worker),
            ] {
                let client = Client::new(model.clone())?;
                let started = std::time::Instant::now();
                let reply = client
                    .chat(&[Message::user("Reply with the single word: ready")], None)
                    .await?;
                println!(
                    "{role} ({}): {:?} in {:.1}s",
                    client.name(),
                    reply.text.trim(),
                    started.elapsed().as_secs_f32()
                );
            }
        }
        Command::Plan { repo: path, task } => {
            let planner = Client::new(cfg.models.planner.clone())?;
            let context = repo::repo_context(&path, 24_000).await?;
            let requirements = artificer::finalize::requirements(&planner, &task)
                .await
                .unwrap_or_default();
            let (plan, _) = plan::make_plan(
                &planner,
                plan::PlanInput {
                    task: &task,
                    repo_context: &context,
                    progress: None,
                    notes: &[],
                    requirements: &requirements,
                    revise: None,
                },
                &cfg.limits,
            )
            .await?;
            println!("{}", quench_serde::json::to_string_pretty(&plan));
        }
        Command::Feature { dir, run_dir, task } => {
            quench_core::ensure!(
                dir.join("Cargo.toml").exists(),
                "{} has no Cargo.toml; use `artificer new` for a fresh project",
                dir.display()
            );
            finish(
                run::run(
                    &cfg,
                    run::Options {
                        source: run::Source::Plain(dir),
                        task,
                        memory_dir: Some(run_dir.join("memory")),
                        run_dir,
                        events: None,
                        cancel: None,
                        approve: None,
                    },
                )
                .await?,
            );
        }
        Command::New {
            dir,
            run_dir,
            kind,
            task,
        } => {
            let kind = if kind == "auto" {
                project::choose_kind(&Client::new(cfg.models.planner.clone())?, &task).await
            } else {
                kind
            };
            eprintln!("project kind: {kind}");
            project::scaffold(&dir, &kind)?;
            finish(
                run::run(
                    &cfg,
                    run::Options {
                        source: run::Source::Plain(dir),
                        task,
                        memory_dir: Some(run_dir.join("memory")),
                        run_dir,
                        events: None,
                        cancel: None,
                        approve: None,
                    },
                )
                .await?,
            );
        }
        Command::Probe {
            dir,
            task,
            before,
            run_dir,
        } => {
            let (probe, log) =
                run::probe_only(&cfg, &dir, &task, before.as_deref(), &run_dir).await?;
            for found in &probe.found {
                // a crash or a call that never ended: the text says which
                println!("at the edges the library {found}");
            }
            for crash in &probe.older {
                println!("older code: {crash}");
            }
            if let Some(why) = &probe.unchecked {
                println!("not checked: {why}");
            } else if probe.found.is_empty() && probe.older.is_empty() {
                println!("no crash at the edges");
            }
            println!("log: {}", log.display());
        }
        Command::Mix {
            dir,
            task,
            before,
            run_dir,
        } => {
            let (mixed, log) =
                run::mixed_only(&cfg, &dir, &task, before.as_deref(), &run_dir).await?;
            for failed in &mixed.failed {
                println!("fails: {failed}");
            }
            if let Some(why) = &mixed.unchecked {
                println!("not checked: {why}");
            } else if mixed.failed.is_empty() {
                println!("no failure that holds up");
            }
            println!("log: {}", log.display());
        }
        Command::JudgeEval { cases, rounds, out } => {
            replay::run(&cfg, replay::Options { cases, rounds, out }).await?;
        }
        Command::Eval {
            tasks,
            out,
            label,
            only,
            timeout_secs,
            memory_dir,
        } => {
            let label = label.unwrap_or_else(|| {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                format!("e{secs}")
            });
            let outcomes = eval::run_eval(
                &cfg,
                eval::Options {
                    tasks,
                    out: out.clone(),
                    label: label.clone(),
                    only: only
                        .map(|list| list.split(',').map(str::to_string).collect())
                        .unwrap_or_default(),
                    task_timeout: std::time::Duration::from_secs(timeout_secs),
                    memory_dir,
                },
            )
            .await?;
            println!("{}", eval::table(&outcomes));
            for o in outcomes.iter().filter(|o| !o.accepted) {
                println!("{}: {}", o.id, o.detail.lines().next().unwrap_or(""));
            }
            println!(
                "results: {}",
                out.join(&label).join("results.json").display()
            );
        }
        Command::Run {
            repo: path,
            run_dir,
            task,
        } => {
            finish(
                run::run(
                    &cfg,
                    run::Options {
                        source: run::Source::Git(path),
                        task,
                        memory_dir: Some(run_dir.join("memory")),
                        run_dir,
                        events: None,
                        cancel: None,
                        approve: None,
                    },
                )
                .await?,
            );
        }
    }
    Ok(())
}

#[allow(clippy::needless_pass_by_value)] // the report is the end of the run; nothing uses it after
fn finish(report: run::Report) {
    println!(
        "{} · {} tests pass · {}m{:02}s{}",
        report.verdict(),
        report.tests_passed,
        report.seconds / 60,
        report.seconds % 60,
        if report.branch.starts_with('(') {
            String::new()
        } else {
            format!(" · branch {}", report.branch)
        }
    );
    for step in &report.steps {
        println!(
            "  [{}] {} ({} attempt{})",
            if step.ok { "ok" } else { "x" },
            step.title,
            step.attempts,
            if step.attempts == 1 { "" } else { "s" }
        );
        if !step.ok {
            println!("      {}", step.note.lines().next().unwrap_or(""));
        }
    }
    for gap in &report.gaps {
        println!("  open: {gap}");
    }
    for warning in &report.warnings {
        println!("  check: {warning}");
    }
    for change in &report.approved {
        println!("  test changed (judge approved): {change}");
    }
    for failed in &report.mixed {
        println!("  fails with features together: {failed}");
    }
    for crash in &report.older_crashes {
        println!("  older code: {crash}");
    }
    for skipped in &report.unchecked {
        println!("  not checked: {skipped}");
    }
    println!(
        "project  {}{}\nreport   {}\nlog      {}",
        report.worktree.display(),
        if report.readme {
            " (README.md written)"
        } else {
            ""
        },
        report.report_file.display(),
        report.log.display()
    );
    if !report.ok {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use artificer::chat_ui::Start;
    use quench_args::CommandFactory;

    fn parse(args: &[&str]) -> Result<Cli, quench_args::Error> {
        Cli::try_parse_from(std::iter::once("artificer").chain(args.iter().copied()))
    }

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_bare_command_chats_here_and_the_flags_choose_how_it_begins() {
        let none = parse(&[]).unwrap();
        assert!(none.command.is_none() && none.dir.is_none());
        assert_eq!(none.start.start(), Start::New);
        assert_eq!(
            parse(&["--continue"]).unwrap().start.start(),
            Start::Continue
        );
        assert_eq!(parse(&["-c"]).unwrap().start.start(), Start::Continue);
        assert_eq!(
            parse(&["--resume"]).unwrap().start.start(),
            Start::Resume(None)
        );
        assert_eq!(
            parse(&["--resume", "2026"]).unwrap().start.start(),
            Start::Resume(Some("2026".into()))
        );
        assert_eq!(
            parse(&["-C", "/work/x"]).unwrap().dir,
            Some(PathBuf::from("/work/x"))
        );
        assert!(
            parse(&["--resume", "a", "--continue"]).is_err(),
            "they exclude each other"
        );
    }

    #[test]
    fn the_chat_command_takes_the_same_flags_and_the_other_commands_still_work() {
        let cli = parse(&["chat", "somewhere", "--resume", "abc"]).unwrap();
        match cli.command {
            Some(Command::Chat { dir, start }) => {
                assert_eq!(dir, PathBuf::from("somewhere"));
                assert_eq!(start.start(), Start::Resume(Some("abc".into())));
            }
            _ => panic!("expected the chat command"),
        }
        assert!(matches!(
            parse(&["ping"]).unwrap().command,
            Some(Command::Ping)
        ));
        assert!(matches!(
            parse(&["feature", "d", "do it"]).unwrap().command,
            Some(Command::Feature { .. })
        ));
    }
}
