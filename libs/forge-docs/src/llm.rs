#![allow(clippy::too_long_first_doc_paragraph)]
//! The models Switchboard runs, as a service uses them: ask Switchboard which instances are up, then talk to one over the
//! OpenAI-style API (`/v1/chat/completions`, `/v1/embeddings`). [`Model`] is what the rest of a service sees, so its tests
//! can put a fake in its place; [`Live`] is the real one.

use std::time::Duration;

use quench_client::ClientCredentialsClient;
use quench_core::async_trait;
use quench_serde::{Deserialize, Serialize, Value, json};

/// What a service asks of the models.
#[async_trait]
pub trait Model: Send + Sync {
    /// One completion whose output is held to `schema`; the raw JSON text.
    async fn json(
        &self,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: Value,
        max_tokens: u32,
    ) -> Result<String, String>;

    /// One completion as free text, from a conversation of `(role, text)` turns after the system message.
    async fn chat(
        &self,
        system: &str,
        turns: &[(String, String)],
        max_tokens: u32,
    ) -> Result<String, String>;

    /// One vector per text, in order.
    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, String>;

    /// What a vision model reads in a picture (a `data:` URI), by `prompt`.
    async fn look(&self, prompt: &str, image: &str, max_tokens: u32) -> Result<String, String>;

    /// The name of the model that answers chat, for the record of what made a material.
    async fn name(&self) -> String;
}

/// An instance Switchboard runs.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Instance {
    pub id: String,
    pub model: String,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub task: Option<String>,
    pub status: String,
}

impl Instance {
    /// Whether it answers chat completions (an embedding instance would answer 404).
    #[must_use]
    pub fn is_chat(&self) -> bool {
        self.status == "running"
            && !matches!(
                self.task.as_deref(),
                Some("embed" | "embedding" | "classify" | "score" | "rerank")
            )
    }

    fn url(&self, path: &str) -> String {
        let host = self
            .host
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        format!("http://{host}:{}{path}", self.port)
    }
}

/// Which models to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The chat model; empty means the first chat instance that is running.
    pub model: String,
    /// The embedding model; empty turns embedding off.
    pub embedding_model: String,
    /// The vision model; empty means the chat model.
    pub vision_model: String,
}

impl Config {
    /// From `<PREFIX>_MODEL`, `<PREFIX>_EMBEDDING_MODEL` and `<PREFIX>_VISION_MODEL`.
    #[must_use]
    pub fn from_env(prefix: &str) -> Self {
        Self {
            model: quench_core::env::get_or(format!("{prefix}_MODEL"), ""),
            embedding_model: quench_core::env::get_or(
                format!("{prefix}_EMBEDDING_MODEL"),
                "Qwen/Qwen3-Embedding-0.6B",
            ),
            vision_model: quench_core::env::get_or(format!("{prefix}_VISION_MODEL"), ""),
        }
    }
}

/// The real models: Switchboard to find them, HTTP to ask them.
#[derive(Clone)]
pub struct Live {
    switchboard: ClientCredentialsClient,
    http: quench_client::transport::Client,
    config: Config,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Live { .. }")
    }
}

impl Live {
    /// Connects to Switchboard (`SWITCHBOARD_URL`) as the Gatehouse client `client_id`, whose secret is in the environment
    /// variable `secret_env`. Gatehouse is `GATEHOUSE_URL`.
    ///
    /// # Errors
    /// When a setting is missing or the client cannot be built.
    pub fn from_env(client_id: &str, secret_env: &str, config: Config) -> Result<Self, String> {
        let base = quench_core::env::get_or("SWITCHBOARD_URL", "http://switchboard-service:8080");
        let gatehouse = quench_core::env::get_or("GATEHOUSE_URL", "");
        let secret = quench_core::env::get_or(secret_env, "");
        if gatehouse.is_empty() || secret.is_empty() {
            return Err(format!("GATEHOUSE_URL and {secret_env} must be set"));
        }
        let tls = quench_core::env::get_or("SWITCHBOARD_TLS_VERIFY", "true")
            .parse::<bool>()
            .unwrap_or(true);
        let switchboard = ClientCredentialsClient::builder(&base)
            .token_url(&format!("{}/api/v1/token", gatehouse.trim_end_matches('/')))
            .client_id(client_id)
            .client_secret(&secret)
            .tls_verify(tls)
            .build()
            .map_err(|e| format!("Switchboard client: {e}"))?;
        // A completion is not streamed: an engine that sends nothing until the answer is written (llama.cpp does) leaves the
        // head of the response waiting as long as the answer takes. The client's own limit for that is 30 s; the one per
        // request (`post`) is the one that counts.
        let http = quench_client::transport::Client::builder()
            .response_head_timeout(REQUEST_SECONDS)
            .danger_accept_invalid_certs(
                !quench_core::env::get_or("VLLM_TLS_VERIFY", "true")
                    .parse::<bool>()
                    .unwrap_or(true),
            )
            .build()
            .map_err(|e| format!("HTTP client: {e}"))?;
        Ok(Self {
            switchboard,
            http,
            config,
        })
    }

    /// The instances Switchboard says exist.
    ///
    /// # Errors
    /// When Switchboard cannot be reached.
    pub async fn instances(&self) -> Result<Vec<Instance>, String> {
        self.switchboard
            .get("/api/v1/inference/instances")
            .await
            .map_err(|e| format!("Switchboard is not answering: {e}"))
    }

    async fn chat_instance(&self, model: &str) -> Result<Instance, String> {
        let all = self.instances().await?;
        let found = if model.is_empty() {
            all.into_iter().find(Instance::is_chat)
        } else {
            all.into_iter().find(|i| i.is_chat() && i.model == model)
        };
        found.ok_or_else(|| {
            if model.is_empty() {
                "No model is running: start one in Switchboard".to_string()
            } else {
                format!("The model {model} is not running: start it in Switchboard")
            }
        })
    }

    async fn post(&self, url: &str, body: &Value, seconds: u64) -> Result<Value, String> {
        let mut last = String::new();
        for attempt in 0..2 {
            let sent = self
                .http
                .post(url)
                .json(body)
                .timeout(Duration::from_secs(seconds))
                .send()
                .await;
            match sent {
                Ok(response) if response.status().is_success() => {
                    return response
                        .json()
                        .await
                        .map_err(|e| format!("The model's answer is unreadable: {e}"));
                }
                Ok(response) => {
                    let status = response.status();
                    let text = response.text().await.unwrap_or_default();
                    // A client error will not mend by asking again.
                    if status.is_client_error() || attempt == 1 {
                        return Err(format!(
                            "The model refused ({status}): {}",
                            clip(&text, 300)
                        ));
                    }
                    last = format!("{status}");
                }
                Err(e) => {
                    last = e.to_string();
                    // The engine may still be writing the answer it was asked for; asking again only doubles its work.
                    if last.contains("timed out") {
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        Err(format!("The model could not be reached: {last}"))
    }

    async fn complete(
        &self,
        instance: &Instance,
        mut request: Value,
        seconds: u64,
    ) -> Result<String, String> {
        let _turn = gate().acquire().await;
        request["model"] = Value::from(instance.model.clone());
        request["stream"] = Value::Bool(false);
        request["chat_template_kwargs"] = json!({ "enable_thinking": false });
        let body = self
            .post(&instance.url("/v1/chat/completions"), &request, seconds)
            .await?;
        let text = body["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| "The model's answer had no text".to_string())?;
        Ok(strip_thinking(text))
    }
}

/// The longest a completion may take, whole: the limit of every request, and of the wait for its first byte.
const REQUEST_SECONDS: Duration = Duration::from_secs(600);

/// How many completions are asked of the engines at once, across everything the process does (`LLM_INFLIGHT`, default 8).
/// More than the engine batches only makes every answer slower, until they time out and are asked again.
fn gate() -> &'static tokio::sync::Semaphore {
    static GATE: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    GATE.get_or_init(|| {
        let n = std::env::var("LLM_INFLIGHT")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map_or(8, |n| n.clamp(1, 64));
        tokio::sync::Semaphore::new(n)
    })
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// A model that thinks aloud puts it between `<think>` tags; what it concluded is after them.
#[must_use]
pub fn strip_thinking(text: &str) -> String {
    text.rfind("</think>")
        .map_or(text, |at| &text[at + "</think>".len()..])
        .trim()
        .to_string()
}

fn messages(system: &str, turns: &[(String, String)]) -> Vec<Value> {
    let mut out = vec![json!({ "role": "system", "content": system })];
    out.extend(
        turns
            .iter()
            .map(|(role, text)| json!({ "role": role, "content": text })),
    );
    out
}

#[async_trait]
impl Model for Live {
    async fn json(
        &self,
        system: &str,
        user: &str,
        schema_name: &str,
        schema: Value,
        max_tokens: u32,
    ) -> Result<String, String> {
        let instance = self.chat_instance(&self.config.model).await?;
        let turns = [("user".to_string(), user.to_string())];
        let guided = json!({
            "messages": messages(system, &turns),
            "temperature": 0.2,
            "max_tokens": max_tokens,
            "response_format": { "type": "json_schema", "json_schema": { "name": schema_name, "schema": schema, "strict": true } },
        });
        match self
            .complete(&instance, guided, REQUEST_SECONDS.as_secs())
            .await
        {
            Err(e) if e.contains("(400") || e.contains("(422") => {
                // An engine that does not know guided decoding: the prompt already says what JSON to write.
                let plain = json!({ "messages": messages(system, &turns), "temperature": 0.2, "max_tokens": max_tokens });
                self.complete(&instance, plain, REQUEST_SECONDS.as_secs())
                    .await
            }
            other => other,
        }
    }

    async fn chat(
        &self,
        system: &str,
        turns: &[(String, String)],
        max_tokens: u32,
    ) -> Result<String, String> {
        let instance = self.chat_instance(&self.config.model).await?;
        let request = json!({ "messages": messages(system, turns), "temperature": 0.3, "max_tokens": max_tokens });
        self.complete(&instance, request, REQUEST_SECONDS.as_secs())
            .await
    }

    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, String> {
        let model = &self.config.embedding_model;
        if model.is_empty() {
            return Err("Embedding is off".to_string());
        }
        let all = self.instances().await?;
        let instance = all
            .into_iter()
            .find(|i| i.status == "running" && &i.model == model)
            .ok_or_else(|| {
                format!("The embedding model {model} is not running: start it in Switchboard")
            })?;
        let mut out = Vec::with_capacity(texts.len());
        for batch in texts.chunks(32) {
            let request = json!({ "model": model, "input": batch });
            let body = self
                .post(&instance.url("/v1/embeddings"), &request, 120)
                .await?;
            let data = body["data"]
                .as_array()
                .ok_or_else(|| "The embedding answer has no data".to_string())?;
            if data.len() != batch.len() {
                return Err(format!("{} vectors for {} texts", data.len(), batch.len()));
            }
            let mut vectors: Vec<(usize, Vec<f32>)> = data
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let at = d["index"]
                        .as_u64()
                        .map_or(i, |n| usize::try_from(n).unwrap_or(i));
                    let v = d["embedding"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_f64)
                                .map(|f| {
                                    #[allow(clippy::cast_possible_truncation)]
                                    let f = f as f32;
                                    f
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    (at, v)
                })
                .collect();
            vectors.sort_by_key(|(i, _)| *i);
            out.extend(vectors.into_iter().map(|(_, v)| v));
        }
        Ok(out)
    }

    async fn look(&self, prompt: &str, image: &str, max_tokens: u32) -> Result<String, String> {
        let model = if self.config.vision_model.is_empty() {
            &self.config.model
        } else {
            &self.config.vision_model
        };
        let instance = self.chat_instance(model).await?;
        let request = json!({
            "messages": [{ "role": "user", "content": [
                { "type": "text", "text": prompt },
                { "type": "image_url", "image_url": { "url": image } },
            ] }],
            "temperature": 0.0,
            "max_tokens": max_tokens,
        });
        self.complete(&instance, request, 300).await
    }

    async fn name(&self) -> String {
        match self.chat_instance(&self.config.model).await {
            Ok(i) => i.model,
            Err(_) => self.config.model.clone(),
        }
    }
}

/// A picture's bytes as a `data:` URI, for [`Model::look`].
#[must_use]
pub fn data_uri(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64(bytes))
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(char::from(ALPHABET[(n >> 18) as usize & 63]));
        out.push(char::from(ALPHABET[(n >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(ALPHABET[(n >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(ALPHABET[n as usize & 63])
        } else {
            '='
        });
    }
    out
}
