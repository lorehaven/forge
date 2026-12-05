//! Model management: find GGUF files, estimate whether one fits in the GPU's free memory, and start and stop the
//! model servers configured under `[servers.*]` (llama.cpp's `llama-server` or `bellows serve`).

use crate::config::{Engine, Server};
use quench_core::bail;
use quench_core::error::{Context, Result};
use quench_serde::Value;
use std::collections::BTreeMap;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// What the estimate needs from a GGUF header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GgufInfo {
    pub arch: String,
    pub file_bytes: u64,
    pub blocks: u64,
    pub embedding: u64,
    pub heads: u64,
    pub kv_heads: u64,
    pub head_dim: u64,
    pub context_length: u64,
    /// Hybrid models (gated delta net) have full attention only in every Nth block.
    pub attention_interval: u64,
}

#[derive(Debug, Clone)]
enum Val {
    Num(u64),
    Text(String),
    Other,
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(r: &mut R) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

#[allow(clippy::cast_possible_truncation)]
fn read_string<R: Read>(r: &mut R) -> Result<String> {
    let len = read_u64(r)?;
    quench_core::ensure!(
        len < 1 << 24,
        "implausible string length {len} in the GGUF header"
    );
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

const fn scalar_size(kind: u32) -> Option<u64> {
    match kind {
        0 | 1 | 7 => Some(1),
        2 | 3 => Some(2),
        4..=6 => Some(4),
        10..=12 => Some(8),
        _ => None,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn read_scalar<R: Read>(r: &mut R, kind: u32) -> Result<Val> {
    let size = scalar_size(kind).context("not a scalar type")?;
    let mut b = [0u8; 8];
    r.read_exact(&mut b[..size as usize])?;
    // Integers (and bools) are kept; floats are not needed.
    Ok(if matches!(kind, 6 | 12) {
        Val::Other
    } else {
        Val::Num(u64::from_le_bytes(b))
    })
}

#[allow(clippy::cast_possible_wrap)]
fn read_value<R: Read + Seek>(r: &mut R, kind: u32) -> Result<Val> {
    match kind {
        8 => Ok(Val::Text(read_string(r)?)),
        9 => {
            let inner = read_u32(r)?;
            let len = read_u64(r)?;
            if let Some(size) = scalar_size(inner) {
                // Per-layer arrays (head counts) are small and numeric: keep the largest entry.
                if len <= 4096 && matches!(inner, 4 | 5 | 10 | 11) {
                    let mut best = 0;
                    for _ in 0..len {
                        if let Val::Num(n) = read_scalar(r, inner)? {
                            best = best.max(n);
                        }
                    }
                    return Ok(Val::Num(best));
                }
                r.seek(SeekFrom::Current((size * len) as i64))?;
            } else if inner == 8 {
                for _ in 0..len {
                    let l = read_u64(r)?;
                    r.seek(SeekFrom::Current(l as i64))?;
                }
            } else {
                bail!("unsupported array element type {inner}");
            }
            Ok(Val::Other)
        }
        k => read_scalar(r, k),
    }
}

/// Read the metadata of a GGUF file (version 2 or 3) without touching the tensors.
pub fn read_gguf(path: &Path) -> Result<GgufInfo> {
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let file_bytes = file.metadata()?.len();
    let mut r = BufReader::new(file);
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    quench_core::ensure!(&magic == b"GGUF", "{} is not a GGUF file", path.display());
    let version = read_u32(&mut r)?;
    quench_core::ensure!(
        version == 2 || version == 3,
        "unsupported GGUF version {version}"
    );
    let _tensors = read_u64(&mut r)?;
    let count = read_u64(&mut r)?;
    let mut kv: BTreeMap<String, Val> = BTreeMap::new();
    for _ in 0..count {
        let key = read_string(&mut r)?;
        let kind = read_u32(&mut r)?;
        kv.insert(key, read_value(&mut r, kind)?);
    }
    let arch = match kv.get("general.architecture") {
        Some(Val::Text(t)) => t.clone(),
        _ => "unknown".into(),
    };
    let num = |suffix: &str| -> Option<u64> {
        let exact = format!("{arch}.{suffix}");
        kv.get(&exact)
            .or_else(|| {
                kv.iter()
                    .find(|(k, _)| k.ends_with(&format!(".{suffix}")))
                    .map(|(_, v)| v)
            })
            .and_then(|v| match v {
                Val::Num(n) => Some(*n),
                _ => None,
            })
    };
    let blocks = num("block_count").context("the GGUF has no block_count")?;
    let embedding = num("embedding_length").unwrap_or(4096);
    let heads = num("attention.head_count").unwrap_or(32).max(1);
    let kv_heads = num("attention.head_count_kv").unwrap_or(heads).max(1);
    let head_dim = num("attention.key_length")
        .unwrap_or(embedding / heads)
        .max(1);
    Ok(GgufInfo {
        arch: arch.clone(),
        file_bytes,
        blocks,
        embedding,
        heads,
        kv_heads,
        head_dim,
        context_length: num("context_length").unwrap_or(0),
        attention_interval: num("full_attention_interval").unwrap_or(1).max(1),
    })
}

/// Bytes per element of a KV-cache type.
#[must_use]
pub fn cache_bytes(cache_type: &str) -> f64 {
    match cache_type {
        "f32" => 4.0,
        "q8_0" => 34.0 / 32.0,
        "q5_0" | "q5_1" => 22.0 / 32.0,
        "q4_0" | "q4_1" => 18.0 / 32.0,
        _ => 2.0,
    }
}

/// What a drafting model added on the 7900 XTX: the whole card held 19.3 GiB with the 27B model's MTP drafter and
/// 17.8 GiB without, at 128k context.
const DRAFTER_GIB: f64 = 1.5;

#[derive(Debug, Clone)]
pub struct Estimate {
    pub weights_gib: f64,
    pub kv_gib: f64,
    pub overhead_gib: f64,
}

impl Estimate {
    #[must_use]
    pub fn total_gib(&self) -> f64 {
        self.weights_gib + self.kv_gib + self.overhead_gib
    }
}

/// VRAM needed to run `info` fully offloaded with `ctx_total` tokens of KV cache.
///
/// The overhead (compute buffers,
/// recurrent state, the runtime's own context) is calibrated on the byteshape Qwen3.8-27B/3.5-9B runs on the 7900 XTX.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn estimate(info: &GgufInfo, ctx_total: u64, cache_type: &str) -> Estimate {
    let attention_blocks = (info.blocks / info.attention_interval).max(1) as f64;
    let kv_bytes = 2.0
        * attention_blocks
        * info.kv_heads as f64
        * info.head_dim as f64
        * ctx_total as f64
        * cache_bytes(cache_type);
    Estimate {
        weights_gib: info.file_bytes as f64 / GIB,
        kv_gib: kv_bytes / GIB,
        overhead_gib: 1.2,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Vram {
    pub total_gib: f64,
    pub used_gib: f64,
}

impl Vram {
    #[must_use]
    pub fn free_gib(&self) -> f64 {
        self.total_gib - self.used_gib
    }
}

/// The largest GPU's memory, from `rocm-smi`.
pub fn vram() -> Result<Vram> {
    let out = std::process::Command::new("rocm-smi")
        .args(["--showmeminfo", "vram", "--json"])
        .output()
        .context("running rocm-smi")?;
    let v: Value =
        quench_serde::json::from_slice(&out.stdout).context("reading rocm-smi output")?;
    let mut best: Option<Vram> = None;
    for (_, card) in v.as_object().context("unexpected rocm-smi output")? {
        let get = |k: &str| card[k].as_str().and_then(|s| s.parse::<f64>().ok());
        if let (Some(total), Some(used)) = (
            get("VRAM Total Memory (B)"),
            get("VRAM Total Used Memory (B)"),
        ) && best.is_none_or(|b| total > b.total_gib * GIB)
        {
            best = Some(Vram {
                total_gib: total / GIB,
                used_gib: used / GIB,
            });
        }
    }
    best.context("no GPU found in rocm-smi output")
}

/// `.gguf` files under `roots`, first shards only, without multimodal projectors.
#[must_use]
pub fn find_ggufs(roots: &[PathBuf]) -> Vec<PathBuf> {
    fn is_later_shard(name: &str) -> bool {
        // name-00002-of-00004.gguf
        name.split("-of-")
            .next()
            .and_then(|a| a.rsplit('-').next())
            .and_then(|n| n.parse::<u32>().ok())
            .is_some_and(|n| n > 1)
            && name.contains("-of-")
    }
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > 6 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                walk(&path, depth + 1, out);
            } else if std::path::Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
                && !name.contains("mmproj")
                && !name.starts_with("imatrix")
                && !is_later_shard(&name)
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    for root in roots {
        walk(root, 0, &mut out);
    }
    out.sort();
    out
}

impl Server {
    /// The program to start.
    #[must_use]
    pub fn program(&self) -> String {
        self.binary
            .clone()
            .unwrap_or_else(|| self.engine.program().to_string())
    }

    /// The command line for this server, without the program.
    #[must_use]
    pub fn args(&self, alias: &str) -> Vec<String> {
        match self.engine {
            Engine::Llama => self.llama_args(alias),
            Engine::Bellows => self.bellows_args(alias),
        }
    }

    /// `bellows serve`: the same settings in vLLM's flags. A quantized KV-cache type becomes bellows' FP8 cache (one
    /// byte, as `q8_0`); `<think>` blocks are split off as llama-server does.
    #[must_use]
    pub fn bellows_args(&self, alias: &str) -> Vec<String> {
        let kv = if matches!(self.cache_type.as_str(), "f16" | "f32" | "bf16") {
            "auto"
        } else {
            "fp8"
        };
        let mut a: Vec<String> = vec![
            "serve".into(),
            self.gguf.clone(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            self.port.to_string(),
            "--served-model-name".into(),
            self.alias.clone().unwrap_or_else(|| alias.to_string()),
            "--max-model-len".into(),
            self.context.to_string(),
            "--max-num-seqs".into(),
            self.slots.to_string(),
            "--kv-cache-dtype".into(),
            kv.into(),
            "--reasoning-parser".into(),
            "qwen3".into(),
        ];
        if let Some(u) = self.gpu_memory_utilization {
            a.extend(["--gpu-memory-utilization".into(), u.to_string()]);
        }
        if self.mtp {
            a.extend(["--speculative-config".into(), r#"{"method":"mtp"}"#.into()]);
        }
        self.push_budget(&mut a);
        a.extend(self.extra.iter().cloned());
        a
    }

    fn push_budget(&self, a: &mut Vec<String>) {
        if let Some(n) = self.reasoning_budget {
            a.extend(["--reasoning-budget".into(), n.to_string()]);
            if let Some(m) = &self.reasoning_budget_message {
                a.extend(["--reasoning-budget-message".into(), m.clone()]);
            }
        }
    }

    /// llama-server's command line.
    #[must_use]
    pub fn llama_args(&self, alias: &str) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "-m".into(),
            self.gguf.clone(),
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            self.port.to_string(),
            "-ngl".into(),
            "99".into(),
            "-c".into(),
            (self.context * u64::from(self.slots)).to_string(),
            "-np".into(),
            self.slots.to_string(),
            "-ctk".into(),
            self.cache_type.clone(),
            "-ctv".into(),
            self.cache_type.clone(),
            "--flash-attn".into(),
            "on".into(),
            "--jinja".into(),
            "--alias".into(),
            self.alias.clone().unwrap_or_else(|| alias.to_string()),
        ];
        if self.mtp {
            a.extend([
                "--spec-type".into(),
                "draft-mtp".into(),
                "--spec-draft-n-max".into(),
                "3".into(),
            ]);
        }
        self.push_budget(&mut a);
        a.extend(self.extra.iter().cloned());
        a
    }

    pub fn estimate(&self) -> Result<Estimate> {
        let info = read_gguf(Path::new(&self.gguf))?;
        let mut estimate = estimate(
            &info,
            self.context * u64::from(self.slots),
            &self.cache_type,
        );
        if self.drafts_with_a_model() {
            estimate.overhead_gib += DRAFTER_GIB;
        }
        Ok(estimate)
    }

    /// Whether llama-server runs a drafting model beside the main one (`mtp`, or `--spec-type draft-...` in `extra`),
    /// which takes memory the file size does not show. bellows' MTP head is one more layer of the same model: no
    /// separate context.
    #[must_use]
    pub fn drafts_with_a_model(&self) -> bool {
        self.engine == Engine::Llama
            && (self.mtp
                || self
                    .extra
                    .windows(2)
                    .any(|w| w[0] == "--spec-type" && w[1].starts_with("draft")))
    }
}

/// Does something answer `GET /health` with 200 on this port? A plain TCP probe, so `status` needs no async runtime.
#[must_use]
pub fn healthy(port: u16) -> bool {
    use std::io::Write;
    use std::net::{SocketAddr, TcpStream};
    let probe = || -> std::io::Result<bool> {
        let addr: SocketAddr = ([127, 0, 0, 1], port).into();
        let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(400))?;
        s.set_read_timeout(Some(Duration::from_millis(800)))?;
        s.write_all(b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
        let mut buf = String::new();
        let _ = s.read_to_string(&mut buf);
        Ok(buf.starts_with("HTTP/1.0 200") || buf.starts_with("HTTP/1.1 200"))
    };
    probe().unwrap_or(false)
}

/// Measured speed of one server for a fixed coding prompt.
#[derive(Debug, Clone)]
pub struct Bench {
    pub prompt_tokens: u64,
    pub prompt_per_second: f64,
    pub generated_tokens: u64,
    pub generation_per_second: f64,
}

const BENCH_PROMPT: &str = "Write a Rust function `fn merge_sorted(a: &[i32], b: &[i32]) -> Vec<i32>` that merges two sorted slices into \
one sorted vector in linear time, then a #[cfg(test)] module with four unit tests (empty inputs, duplicates, unequal \
lengths, negative numbers). Explain nothing; code only.";

/// One completion of the benchmark prompt, streamed; `tag` makes the prompt unique so no cached prefix is reused.
async fn bench_once(
    url: &str,
    model: &str,
    tag: &str,
    max_tokens: u32,
) -> Result<(Value, Duration)> {
    let body = quench_serde::json!({
        "model": model,
        "messages": [{ "role": "user", "content": format!("{tag}{BENCH_PROMPT}") }],
        "max_tokens": max_tokens,
        "temperature": 0.2,
        "stream": true,
        "stream_options": { "include_usage": true },
        "chat_template_kwargs": { "enable_thinking": false },
        "cache_prompt": false,
    });
    let endpoint = format!("{}/chat/completions", url.trim_end_matches('/'));
    let started = std::time::Instant::now();
    // streamed: the head arrives at once, so the client's 30 seconds for it cannot end a slow benchmark
    let response = quench_client::transport::Client::new()
        .post(&endpoint)
        .json(&body)
        .send_streaming()
        .await
        .map_err(quench_core::error::Error::from)
        .with_context(|| format!("calling {endpoint}"))?;
    let reply = crate::llm::whole_reply(response, Duration::from_secs(300))
        .await
        .with_context(|| format!("reading the answer of {endpoint}"))?;
    Ok((reply, started.elapsed()))
}

/// Time one completion against `url` (the base URL including /v1).
///
/// llama-server's own timing figures are used when it sends them; for other servers (bellows) the prompt is timed
/// alone (one token) and then with the whole answer, each with a fresh prefix, and generation is the difference.
#[allow(clippy::cast_precision_loss)]
pub async fn bench(url: &str, model: &str) -> Result<Bench> {
    let (reply, _) = bench_once(url, model, "", 400).await?;
    let t = &reply["timings"];
    if t.is_object() {
        return Ok(Bench {
            prompt_tokens: t["prompt_n"].as_u64().unwrap_or(0),
            prompt_per_second: t["prompt_per_second"].as_f64().unwrap_or(0.0),
            generated_tokens: t["predicted_n"].as_u64().unwrap_or(0),
            generation_per_second: t["predicted_per_second"].as_f64().unwrap_or(0.0),
        });
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let (first, prefill) = bench_once(url, model, &format!("[{nonce}a] "), 1).await?;
    let (whole, total) = bench_once(url, model, &format!("[{nonce}b] "), 400).await?;
    let prompt_tokens = first["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
    let generated = whole["usage"]["completion_tokens"].as_u64().unwrap_or(0);
    quench_core::ensure!(
        prompt_tokens > 0 && generated > 1,
        "{url} returned no token counts (usage) to time the answer with: {whole}"
    );
    let generating = total.saturating_sub(prefill).as_secs_f64().max(1e-3);
    Ok(Bench {
        prompt_tokens,
        prompt_per_second: prompt_tokens as f64 / prefill.as_secs_f64().max(1e-3),
        generated_tokens: generated,
        generation_per_second: (generated - 1) as f64 / generating,
    })
}

#[must_use]
pub fn pid_file(run_dir: &Path, name: &str) -> PathBuf {
    run_dir.join("models").join(format!("{name}.pid"))
}

#[must_use]
pub fn read_pid(run_dir: &Path, name: &str) -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(pid_file(run_dir, name))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Path::new(&format!("/proc/{pid}")).exists().then_some(pid)
}

/// Start one server and wait until it answers `/health`. Refuses when the estimate exceeds the free memory.
pub fn start(run_dir: &Path, name: &str, server: &Server, force: bool) -> Result<String> {
    use std::os::unix::process::CommandExt;
    if healthy(server.port) {
        return Ok(format!("{name}: already answering on :{}", server.port));
    }
    let estimate = server.estimate()?;
    let free = vram()?.free_gib();
    if estimate.total_gib() > free && !force {
        bail!(
            "{name} needs about {:.1} GiB but only {:.1} GiB of VRAM is free (use --force to try anyway)",
            estimate.total_gib(),
            free
        );
    }
    let dir = run_dir.join("models");
    std::fs::create_dir_all(&dir)?;
    let log = std::fs::File::create(dir.join(format!("{name}.log")))?;
    let before = vram()?.used_gib;
    let program = server.program();
    let child = std::process::Command::new(&program)
        .args(server.args(name))
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0)
        .spawn()
        .with_context(|| format!("starting {program} (is it installed and on PATH?)"))?;
    std::fs::write(pid_file(run_dir, name), child.id().to_string())?;
    for _ in 0..360 {
        std::thread::sleep(Duration::from_millis(500));
        if healthy(server.port) {
            let used = vram().map_or(0.0, |v| v.used_gib - before);
            return Ok(format!(
                "{name}: up on :{} (estimated {:.1} GiB, measured {used:.1} GiB)",
                server.port,
                estimate.total_gib()
            ));
        }
        if read_pid(run_dir, name).is_none() {
            bail!(
                "{name} exited while loading; see {}",
                dir.join(format!("{name}.log")).display()
            );
        }
    }
    bail!(
        "{name} did not become healthy in 3 minutes; see {}",
        dir.join(format!("{name}.log")).display()
    )
}

/// Stop one server (SIGTERM, then SIGKILL after 20 s).
pub fn stop(run_dir: &Path, name: &str) -> Result<String> {
    let Some(pid) = read_pid(run_dir, name) else {
        return Ok(format!("{name}: not running (no live pid file)"));
    };
    let kill = |sig: &str| {
        std::process::Command::new("kill")
            .args([sig, &pid.to_string()])
            .status()
    };
    kill("-TERM")?;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(500));
        if !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = std::fs::remove_file(pid_file(run_dir, name));
            return Ok(format!("{name}: stopped"));
        }
    }
    kill("-KILL")?;
    let _ = std::fs::remove_file(pid_file(run_dir, name));
    Ok(format!("{name}: killed"))
}
