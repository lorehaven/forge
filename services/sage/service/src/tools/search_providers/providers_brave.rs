use super::SearchProvider;
use quench_core::async_trait;
use quench_serde::Deserialize;

const MAX_RESULTS: usize = 5;

#[derive(Debug)]
pub struct BraveProvider {
    client: quench_client::transport::Client,
    api_key: String,
}

#[derive(Deserialize, Debug)]
struct BraveResponse {
    web: Option<BraveWebResults>,
}

#[derive(Deserialize, Debug)]
struct BraveWebResults {
    results: Option<Vec<BraveResult>>,
}

#[derive(Deserialize, Debug)]
struct BraveResult {
    title: String,
    url: String,
    description: Option<String>,
}

impl BraveProvider {
    #[must_use]
    pub fn new(api_key: String) -> Self {
        Self {
            client: quench_client::transport::Client::new(),
            api_key,
        }
    }

    pub fn from_env() -> Result<Self, String> {
        let api_key = std::env::var("BRAVE_SEARCH_API_KEY")
            .map_err(|_| "BRAVE_SEARCH_API_KEY environment variable not set".to_string())?;
        Ok(Self::new(api_key))
    }
}

#[async_trait]
impl SearchProvider for BraveProvider {
    fn name(&self) -> &'static str {
        "brave"
    }

    fn requires_api_key(&self) -> bool {
        true
    }

    async fn search(&self, query: &str) -> Result<String, String> {
        let url = format!(
            "https://api.search.brave.com/res/v1/web/search?q={}",
            quench_serde::urlencoded::percent_encode(query)
        );

        quench_log::info!("Brave Search: searching for '{}' at {}", query, url);

        let response = self
            .client
            .get(&url)
            .header("X-Subscription-Token", self.api_key.as_str())
            .header("Accept", "application/json")
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .map_err(|e| {
                let err_msg = format!("Request failed: {e}");
                quench_log::warn!("Brave Search request failed: {}", e);
                err_msg
            })?;

        let status = response.status();
        quench_log::info!("Brave Search response status: {}", status);

        if status == 401 || status == 403 || status == 422 {
            return Err("Brave Search: Invalid API key".to_string());
        }

        let body = response.text().await.map_err(|e| {
            quench_log::warn!("Failed to read response: {}", e);
            format!("Failed to read response: {e}")
        })?;

        quench_log::info!("Brave Search response length: {} bytes", body.len());

        let data: BraveResponse = quench_serde::json::from_str(&body).map_err(|e| {
            quench_log::warn!("Failed to parse JSON: {}", e);
            format!("Invalid JSON: {e}")
        })?;

        let mut results = Vec::new();
        if let Some(web) = data.web
            && let Some(search_results) = web.results
        {
            for result in search_results.iter().take(MAX_RESULTS) {
                let snippet = result
                    .description
                    .as_deref()
                    .unwrap_or(&result.title)
                    .trim();

                let formatted = format!("{}\nSource: {}", snippet, result.url);
                results.push(formatted);
            }
        }

        if results.is_empty() {
            quench_log::warn!("Brave Search: No results found for '{}'", query);

            return Err(format!(
                "Web search for '{query}' could not find results at this time."
            ));
        }

        let result_count = results.len();
        quench_log::info!(
            "Brave Search: Found {} results for '{}'",
            result_count,
            query
        );
        Ok(format!(
            "Search results for '{}' (via Brave Search)\n\n{}",
            query,
            results.join("\n---\n")
        ))
    }
}
