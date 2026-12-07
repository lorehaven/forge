use super::SearchProvider;
use quench_core::async_trait;
use quench_serde::Deserialize;

const MAX_RESULTS: usize = 5;

/// Tavily: a search API made for AI agents, with a recurring free plan. A `site:domain` in the query becomes its
/// `include_domains` filter, which keeps the results on that site.
#[derive(Debug)]
pub struct TavilyProvider {
    client: quench_client::transport::Client,
    api_key: String,
}

#[derive(Deserialize, Debug)]
struct TavilyResponse {
    results: Option<Vec<TavilyResult>>,
}

#[derive(Deserialize, Debug)]
struct TavilyResult {
    title: String,
    url: String,
    content: Option<String>,
}

/// The query without its `site:` words, and the domains those named.
#[must_use]
pub fn split_sites(query: &str) -> (String, Vec<String>) {
    let mut words = Vec::new();
    let mut sites = Vec::new();
    for word in query.split_whitespace() {
        match word.strip_prefix("site:") {
            Some(site) if !site.is_empty() => sites.push(site.to_lowercase()),
            _ => words.push(word),
        }
    }
    (words.join(" "), sites)
}

impl TavilyProvider {
    #[must_use]
    pub fn new(api_key: String) -> Self {
        Self {
            client: quench_client::transport::Client::new(),
            api_key,
        }
    }

    /// Reads `TAVILY_API_KEY`; an empty value counts as not set.
    pub fn from_env() -> Result<Self, String> {
        match std::env::var("TAVILY_API_KEY") {
            Ok(key) if !key.trim().is_empty() => Ok(Self::new(key.trim().to_string())),
            _ => Err("TAVILY_API_KEY environment variable not set".to_string()),
        }
    }
}

#[async_trait]
impl SearchProvider for TavilyProvider {
    fn name(&self) -> &'static str {
        "tavily"
    }

    fn requires_api_key(&self) -> bool {
        true
    }

    async fn search(&self, query: &str) -> Result<String, String> {
        let (text, sites) = split_sites(query);
        let mut body = quench_serde::json!({
            "query": if text.is_empty() { query.to_string() } else { text },
            "max_results": MAX_RESULTS,
            "search_depth": "basic",
        });
        if !sites.is_empty() {
            body["include_domains"] = quench_serde::json!(sites);
        }
        quench_log::info!("Tavily: searching for '{}'", query);

        let response = self
            .client
            .post("https://api.tavily.com/search")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&body)
            .timeout(std::time::Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| format!("Request failed: {e}"))?;
        let status = response.status();
        quench_log::info!("Tavily response status: {}", status);
        if status == 401 || status == 403 {
            return Err("Tavily: invalid API key".to_string());
        }
        if status == 429 || status == 432 || status == 433 {
            return Err("Tavily: quota or rate limit reached".to_string());
        }
        let raw = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response: {e}"))?;
        let data: TavilyResponse =
            quench_serde::json::from_str(&raw).map_err(|e| format!("Invalid JSON: {e}"))?;

        let results: Vec<String> = data
            .results
            .unwrap_or_default()
            .iter()
            .take(MAX_RESULTS)
            .map(|r| {
                let snippet = r.content.as_deref().map_or(r.title.as_str(), str::trim);
                format!("{snippet}\nSource: {}", r.url)
            })
            .collect();
        if results.is_empty() {
            return Err(format!("Web search for '{query}' found no results."));
        }
        Ok(format!(
            "Search results for '{query}' (via Tavily)\n\n{}",
            results.join("\n---\n")
        ))
    }
}
