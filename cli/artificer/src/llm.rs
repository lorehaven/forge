//! Client for an OpenAI-compatible chat endpoint (llama-server, vLLM, ...).

use crate::config::ModelConfig;
use quench_client::transport::{self, Error as TransportError};
use quench_core::bail;
use quench_core::error::{Context, Result};
use quench_core::stream::StreamExt;
use quench_serde::{Serialize, Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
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
            // a server that answers in one piece starts its answer when it is done: it has as long as the whole exchange
            // (quench-client 0.2.21; the streamed answers do not need it, a server that ignores `stream` does)
            .response_head_timeout(Duration::from_secs(config.timeout_secs))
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
            // streamed, so that the server answers at once: the HTTP client gives a server 30 seconds to start its answer, and
            // a long completion starts it only when it is done. A server that ignores this answers in one piece, as before.
            "stream": true,
            "stream_options": { "include_usage": true },
            "chat_template_kwargs": { "enable_thinking": self.config.thinking },
        });
        if let Some((name, schema)) = schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": name, "strict": true, "schema": sorted(schema) },
            });
        }
        STREAMED.store(0, Ordering::Relaxed);
        let url = format!("{}/chat/completions", self.config.url.trim_end_matches('/'));
        // A model server that is starting (503 "loading") or briefly unreachable is retried before the run is given up.
        let mut last = String::new();
        let mut value = Value::Null;
        for (n, pause) in [0u64, 3, 10, 30].into_iter().enumerate() {
            if pause > 0 {
                tokio::time::sleep(Duration::from_secs(pause)).await;
            }
            match self.http.post(&url).json(&body).send_streaming().await {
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
                    let limit = Duration::from_secs(self.config.timeout_secs);
                    let reply: Value = if status.is_success() {
                        match whole_reply(response, limit).await {
                            Ok(reply) => reply,
                            // an answer that began and did not end is not tried again: it was the model's time that ran out
                            Err(e) => {
                                return Err(e)
                                    .with_context(|| format!("{url}: the answer broke off"));
                            }
                        }
                    } else {
                        response.json().await.unwrap_or(Value::Null)
                    };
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
        if !value["error"].is_null() {
            bail!("{url} answered with an error: {}", value["error"]);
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

/// Events (about one token each) received of the answer being streamed now; `chat` sets it to 0 when a request starts.
/// The screen shows it, so that a long answer does not look like a hang.
static STREAMED: AtomicU64 = AtomicU64::new(0);

/// How much of the answer being streamed has arrived, in events (about tokens).
#[must_use]
pub fn streamed_tokens() -> u64 {
    STREAMED.load(Ordering::Relaxed)
}

/// The answer of a chat completion as one value of the shape of a plain answer.
///
/// The server may have sent it as one JSON document or as server-sent events (`data: {...}` lines, the text in
/// `choices[0].delta.content`, the numbers in the last event, `data: [DONE]` at the end). The whole answer has `limit` to
/// arrive.
pub async fn whole_reply(
    response: quench_client::transport::Response,
    limit: Duration,
) -> Result<Value> {
    let streamed = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.contains("text/event-stream"));
    if !streamed {
        return tokio::time::timeout(limit, response.json())
            .await
            .map_err(|_| {
                quench_core::err!("the answer did not arrive in {} seconds", limit.as_secs())
            })?
            .map_err(quench_core::error::Error::from);
    }
    let mut body = response.bytes_stream();
    let mut pending = String::new();
    let mut folded = Folded::default();
    let read = async {
        while let Some(chunk) = body.next().await {
            pending.push_str(&String::from_utf8_lossy(
                &chunk.context("reading the answer")?,
            ));
            while let Some(end) = pending.find('\n') {
                let line = pending[..end].trim_end().to_string();
                pending.drain(..=end);
                if folded.line(&line) {
                    return Ok::<(), quench_core::error::Error>(());
                }
            }
        }
        // a last line without its newline
        folded.line(pending.trim_end());
        Ok(())
    };
    tokio::time::timeout(limit, read).await.map_err(|_| {
        quench_core::err!("the answer did not arrive in {} seconds", limit.as_secs())
    })??;
    Ok(folded.value())
}

/// The events of a streamed answer, put together.
#[derive(Debug, Default)]
struct Folded {
    text: String,
    finish: Option<String>,
    usage: Value,
    /// The server's own timings of the answer (llama.cpp sends them in the last event).
    timings: Value,
    error: Option<Value>,
}

impl Folded {
    /// One line of the stream; true at the end (`[DONE]`).
    fn line(&mut self, line: &str) -> bool {
        let Some(data) = line.strip_prefix("data:") else {
            return false;
        };
        let data = data.trim();
        if data == "[DONE]" {
            return true;
        }
        let Ok(event) = quench_serde::json::from_str::<Value>(data) else {
            return false;
        };
        if !event["error"].is_null() {
            self.error = Some(event["error"].clone());
        }
        let choice = &event["choices"][0];
        if choice["delta"]["content"].is_string()
            || choice["delta"]["reasoning_content"].is_string()
        {
            STREAMED.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(piece) = choice["delta"]["content"].as_str() {
            self.text.push_str(piece);
        }
        if event["timings"].is_object() {
            self.timings = event["timings"].clone();
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish = Some(reason.to_string());
        }
        if event["usage"].is_object() {
            self.usage = event["usage"].clone();
        }
        false
    }

    /// The same value a server that answers in one piece would have sent.
    fn value(self) -> Value {
        if let Some(error) = self.error {
            return json!({ "error": error });
        }
        json!({
            "choices": [{ "message": { "content": self.text }, "finish_reason": self.finish.unwrap_or_default() }],
            "usage": self.usage,
            "timings": self.timings,
        })
    }
}
