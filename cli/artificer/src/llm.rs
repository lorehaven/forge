//! Client for an OpenAI-compatible chat endpoint (llama-server, vLLM, ...).

use crate::config::ModelConfig;
use quench_client::transport::{self, Error as TransportError};
use quench_core::bail;
use quench_core::error::{Context, Result};
use quench_serde::{Serialize, Value, json};
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct Message {
    pub role: &'static str,
    pub content: String,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system",
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user",
            content: content.into(),
        }
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant",
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub text: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub finish_reason: String,
}

#[derive(Debug, Clone)]
pub struct Client {
    http: transport::Client,
    config: ModelConfig,
}

impl Client {
    pub fn new(config: ModelConfig) -> Result<Self> {
        let http = transport::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .context("building the HTTP client")?;
        Ok(Self { http, config })
    }

    /// The same endpoint with thinking switched on or off and, optionally, a different output limit (thinking needs room).
    #[must_use]
    pub fn with_thinking(&self, thinking: bool, max_tokens: Option<u32>) -> Self {
        let mut copy = self.clone();
        copy.config.thinking = thinking;
        if let Some(n) = max_tokens {
            copy.config.max_tokens = n;
        }
        copy
    }

    #[must_use]
    pub const fn max_tokens(&self) -> u32 {
        self.config.max_tokens
    }

    /// The same endpoint with at most `max_tokens` of output (a smaller configured limit stays).
    #[must_use]
    pub fn capped(&self, max_tokens: u32) -> Self {
        let mut copy = self.clone();
        copy.config.max_tokens = copy.config.max_tokens.min(max_tokens);
        copy
    }

    /// The same endpoint at a different temperature (retries vary the sampling so they do not repeat a failure).
    #[must_use]
    pub fn with_temperature(&self, temperature: f32) -> Self {
        let mut copy = self.clone();
        copy.config.temperature = temperature;
        copy
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.config.model
    }

    /// One chat completion. With `schema`, the server constrains the output to that JSON schema.
    pub async fn chat(
        &self,
        messages: &[Message],
        schema: Option<(&str, &Value)>,
    ) -> Result<Reply> {
        let mut body = json!({
            "model": self.config.model,
            "messages": messages,
            "temperature": self.config.temperature,
            "max_tokens": self.config.max_tokens,
            "stream": false,
            "chat_template_kwargs": { "enable_thinking": self.config.thinking },
        });
        if let Some((name, schema)) = schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": name, "strict": true, "schema": sorted(schema) },
            });
        }
        let url = format!("{}/chat/completions", self.config.url.trim_end_matches('/'));
        // A model server that is starting (503 "loading") or briefly unreachable is retried before the run is given up.
        let mut last = String::new();
        let mut value = Value::Null;
        for (n, pause) in [0u64, 3, 10, 30].into_iter().enumerate() {
            if pause > 0 {
                tokio::time::sleep(Duration::from_secs(pause)).await;
            }
            match self.http.post(&url).json(&body).send().await {
                Err(e @ (TransportError::Transport(_) | TransportError::Timeout)) => {
                    last = format!(
                        "cannot reach {url}: {e}. Is the model server running? (`artificer models up`)"
                    );
                }
                Err(e) => {
                    return Err(quench_core::error::Error::from(e))
                        .with_context(|| format!("calling {url}"));
                }
                Ok(response) => {
                    let status = response.status();
                    let reply: Value = response.json().await.unwrap_or(Value::Null);
                    if status.as_u16() == 503 || status.as_u16() == 502 {
                        last = format!("{url} answered {status} (still loading?): {reply}");
                    } else if !status.is_success() {
                        bail!("{url} answered {status}: {reply}");
                    } else {
                        value = reply;
                        last.clear();
                        break;
                    }
                }
            }
            if n == 3 {
                bail!("{last}");
            }
        }
        let choice = &value["choices"][0];
        Ok(Reply {
            // Any thinking comes back separately (`reasoning_content`); only the answer is returned.
            text: choice["message"]["content"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            prompt_tokens: value["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
            completion_tokens: value["usage"]["completion_tokens"].as_u64().unwrap_or(0),
            finish_reason: choice["finish_reason"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        })
    }
}

/// `value` with the keys of every object in alphabetical order.
///
/// A schema is sent that way: the server writes the fields
/// in the order of the schema, and the stages name their fields so that this order makes the model give its evidence
/// before its verdict (a `Map` keeps the order it was written in, so the order is made here, once).
pub fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.clone(), sorted(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}
