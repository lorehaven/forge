use quench_core::async_trait;

pub mod providers_brave;
pub mod providers_duckduckgo;
pub mod providers_searxng;
pub mod providers_serpapi;
pub mod providers_tavily;
pub mod providers_wikipedia;
pub mod quota;

pub use providers_brave::BraveProvider;
pub use providers_duckduckgo::DuckDuckGoProvider;
pub use providers_searxng::SearxngProvider;
pub use providers_serpapi::SerpapiProvider;
pub use providers_tavily::TavilyProvider;
pub use providers_wikipedia::WikipediaProvider;
pub use quota::Metered;

#[async_trait]
pub trait SearchProvider: Send + Sync {
    fn name(&self) -> &str;
    fn requires_api_key(&self) -> bool;
    async fn search(&self, query: &str) -> Result<String, String>;
}

pub struct SearchProviderRegistry {
    providers: std::collections::HashMap<String, Box<dyn SearchProvider>>,
    default_provider: String,
}

impl SearchProviderRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            providers: std::collections::HashMap::new(),
            default_provider: "duckduckgo".to_string(),
        }
    }

    pub fn register(&mut self, name: String, provider: Box<dyn SearchProvider>) {
        self.providers.insert(name, provider);
    }

    pub fn set_default(&mut self, name: String) {
        if self.providers.contains_key(&name) {
            self.default_provider = name;
        }
    }

    #[must_use]
    pub fn get(&self, name: Option<&str>) -> Option<&dyn SearchProvider> {
        let provider_name = name.unwrap_or(&self.default_provider);
        self.providers
            .get(provider_name)
            .map(|p| p.as_ref() as &dyn SearchProvider)
    }

    #[must_use]
    pub fn get_default(&self) -> &dyn SearchProvider {
        self.providers
            .get(&self.default_provider)
            .map(|p| p.as_ref() as &dyn SearchProvider)
            .expect("Default provider not registered")
    }

    #[must_use]
    pub fn list(&self) -> Vec<String> {
        self.providers.keys().cloned().collect()
    }
}

impl Default for SearchProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for SearchProviderRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SearchProviderRegistry { .. }")
    }
}
