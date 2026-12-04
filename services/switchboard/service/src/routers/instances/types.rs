use quench_core::time::Time;
use quench_serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Instance {
    pub id: String,
    pub namespace: String,
    pub model: String,
    pub host: String,
    pub port: u16,
    pub quantization: Option<String>,
    /// vLLM weight/activation dtype the instance was launched with (passed as
    /// `--dtype`, e.g. "float16"); None = vLLM default ("auto", usually bfloat16).
    #[serde(default)]
    pub dtype: Option<String>,
    /// Multimodal limit (`--limit-mm-per-prompt`); None = vLLM default (1/modality).
    #[serde(default)]
    pub limit_mm_per_prompt: Option<String>,
    pub max_model_len: Option<u32>,
    pub gpu_memory_utilization: Option<f32>,
    pub enable_prefix_caching: bool,
    pub enable_tool_calling: bool,
    /// vLLM task the instance was launched with (e.g. "embed"); None = generate.
    #[serde(default)]
    pub task: Option<String>,
    /// Execution device (`--device`); None/"gpu"/"auto" = vLLM's GPU default.
    #[serde(default)]
    pub device: Option<String>,
    /// The inference engine serving it (`bellows` or `vllm`); None when unknown (a process or
    /// pod from before engines were chosen, which is vLLM).
    #[serde(default)]
    pub engine: Option<String>,

    pub started_at: Time,

    pub status: String,
    pub log_path: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LaunchRequest {
    pub model: String,
    pub host: String,
    pub port: u16,
    pub namespace: Option<String>,
    pub quantization: Option<String>,
    /// vLLM dtype to launch with (passed as `--dtype`, e.g. "float16" for GPUs
    /// or models that misbehave with the default bfloat16). None = vLLM "auto".
    #[serde(default)]
    pub dtype: Option<String>,
    /// Multimodal limit (`--limit-mm-per-prompt`, e.g. `{"image": 4}`);
    /// None = vLLM default (1/modality).
    #[serde(default)]
    pub limit_mm_per_prompt: Option<String>,
    /// Cap on concurrent sequences (`--max-num-seqs`). Hybrid/Mamba models (Qwen3.5) reserve a
    /// state block per sequence, so the default of 256 can exceed what a small GPU share holds;
    /// None = vLLM default.
    #[serde(default)]
    pub max_num_seqs: Option<u32>,
    pub max_model_len: Option<u32>,
    pub gpu_memory_utilization: Option<f32>,
    pub enable_prefix_caching: bool,
    #[serde(default)]
    pub enable_tool_calling: bool,
    /// vLLM task (e.g. "embed"); see [`task_launch_args`] for the CLI mapping.
    #[serde(default)]
    pub task: Option<String>,
    /// Execution device; None keeps GPU auto-select, `"cpu"` skips
    /// `--gpu-memory-utilization` - see [`device_launch_args`].
    #[serde(default)]
    pub device: Option<String>,
    /// `bellows` or `vllm`; None = [`default_engine`]. See [`Engine::for_launch`].
    #[serde(default)]
    pub engine: Option<String>,
}

/// The inference engine an instance runs. Both serve the same OpenAI-compatible API and take
/// `vllm serve`'s arguments; they differ in how they are started (image, devices, binary).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// bellows: one Rust binary on Vulkan (`/dev/dri` only, no `ROCm`).
    Bellows,
    /// vLLM: Python on `ROCm`/CUDA, or its CPU image.
    Vllm,
}

impl Engine {
    /// The name the API and the pod annotation use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bellows => "bellows",
            Self::Vllm => "vllm",
        }
    }

    /// An engine by name (case-insensitive); None for any other name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_lowercase().as_str() {
            "bellows" => Some(Self::Bellows),
            "vllm" => Some(Self::Vllm),
            _ => None,
        }
    }

    /// The engine a launch runs on: the one it names, else [`default_engine`].
    ///
    /// # Errors
    /// An engine name that is neither, or bellows asked to run on the CPU (it needs a GPU).
    pub fn for_launch(req: &LaunchRequest) -> Result<Self, String> {
        let engine = match req
            .engine
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
        {
            None => default_engine(),
            Some(name) => Self::parse(name)
                .ok_or_else(|| format!("unknown engine {name:?}: expected bellows or vllm"))?,
        };
        if engine == Self::Bellows {
            if is_cpu_device(req.device.as_deref()) {
                return Err(
                    "bellows needs a GPU (Vulkan): launch CPU instances with vLLM".to_string(),
                );
            }
            // bellows reads the format from the checkpoint; these are the flags it agrees with.
            if let Some(q) = req
                .quantization
                .as_deref()
                .map(str::trim)
                .filter(|q| !q.is_empty())
                && !BELLOWS_QUANTIZATIONS.contains(&q)
            {
                return Err(format!(
                    "bellows does not run --quantization {q}: it loads bf16, FP8, compressed-tensors int4, AWQ and GGUF checkpoints as they are (leave the quantization on auto, or launch with vLLM)"
                ));
            }
        }
        Ok(engine)
    }
}

/// The `--quantization` values bellows accepts (it reads the format from the checkpoint).
pub const BELLOWS_QUANTIZATIONS: [&str; 4] = ["fp8", "compressed-tensors", "awq", "awq_marlin"];

/// The engine of a launch that names none: `SWITCHBOARD_DEFAULT_ENGINE` (`bellows` or `vllm`),
/// default bellows. An unreadable value falls back to bellows.
#[must_use]
pub fn default_engine() -> Engine {
    std::env::var("SWITCHBOARD_DEFAULT_ENGINE")
        .ok()
        .and_then(|e| Engine::parse(&e))
        .unwrap_or(Engine::Bellows)
}

/// Whether `device` selects CPU execution (case-insensitive `"cpu"`).
#[must_use]
pub fn is_cpu_device(device: Option<&str>) -> bool {
    matches!(device, Some(d) if d.trim().eq_ignore_ascii_case("cpu"))
}

/// CPU is selected by the runtime, not a flag - vLLM's `--device` rejects
/// `"cpu"`, so only a real accelerator name is passed through.
#[must_use]
pub fn device_launch_args(device: &str) -> Vec<String> {
    match device.trim().to_lowercase().as_str() {
        "" | "gpu" | "auto" | "default" | "cpu" => vec![],
        other => vec!["--device".to_string(), other.to_string()],
    }
}

/// Recover a `device` value from a running instance's CLI args, the inverse of
/// [`device_launch_args`]. `None` when no `--device` flag is present.
#[must_use]
pub fn device_from_args(parts: &[String]) -> Option<String> {
    parts
        .iter()
        .position(|p| p == "--device")
        .and_then(|i| parts.get(i + 1))
        .cloned()
}

/// GiB the CPU backend reserves for KV cache - `VLLM_CPU_KVCACHE_SPACE` is
/// the CPU equivalent of `--gpu-memory-utilization`.
#[must_use]
pub fn cpu_kvcache_space_gib() -> String {
    std::env::var("VLLM_CPU_KVCACHE_SPACE").unwrap_or_else(|_| "4".to_string())
}

/// CPU launch image - ships its own vLLM/entrypoint, so it needs no venv,
/// `ROCm`, or device mounts unlike the GPU path.
#[must_use]
pub fn cpu_image() -> String {
    std::env::var("VLLM_CPU_IMAGE")
        .unwrap_or_else(|_| "vllm/vllm-openai-cpu:latest-x86_64".to_string())
}

/// Translate a task value into vLLM CLI flags - `--task` is gone in current
/// vLLM, replaced by `--runner`/`--convert` (e.g. embed = pooling+embed).
#[must_use]
pub fn task_launch_args(task: &str) -> Vec<String> {
    match task {
        "embed" | "embedding" => vec![
            "--runner".to_string(),
            "pooling".to_string(),
            "--convert".to_string(),
            "embed".to_string(),
        ],
        "classify" => vec![
            "--runner".to_string(),
            "pooling".to_string(),
            "--convert".to_string(),
            "classify".to_string(),
        ],
        "generate" => vec!["--runner".to_string(), "generate".to_string()],
        // Pass anything else straight through as a --runner value
        // (e.g. "auto", "draft", "pooling").
        other => vec!["--runner".to_string(), other.to_string()],
    }
}

/// Recover a task value from CLI args, the inverse of [`task_launch_args`].
#[must_use]
pub fn task_from_args(parts: &[String]) -> Option<String> {
    let flag_value = |flag: &str| {
        parts
            .iter()
            .position(|p| p == flag)
            .and_then(|i| parts.get(i + 1))
            .cloned()
    };
    // Prefer --convert (embed/classify), then fall back to --runner, then the
    // legacy --task flag for instances launched by older switchboard builds.
    match flag_value("--convert").as_deref() {
        Some("embed") => return Some("embed".to_string()),
        Some("classify") => return Some("classify".to_string()),
        _ => {}
    }
    match flag_value("--runner").as_deref() {
        Some("pooling") => return Some("embed".to_string()),
        Some("generate") => return Some("generate".to_string()),
        _ => {}
    }
    flag_value("--task")
}

/// An env setting by its name, else by the name it had before the rename (`VLLM_...`), so a
/// deployment configured for an older switchboard keeps working. Unset and empty are absent.
#[must_use]
pub fn setting(name: &str, legacy: &str) -> Option<String> {
    [name, legacy]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.trim().is_empty()))
}
