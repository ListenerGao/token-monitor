use std::path::PathBuf;

use chrono::{DateTime, Utc};

use crate::model::{AppConfig, ProviderQuota, UsageEvent};

/// Runtime context passed to every `QuotaProvider` during collection.
#[derive(Debug, Clone)]
pub struct ProviderContext<'a> {
    pub now: DateTime<Utc>,
    pub config: &'a AppConfig,
    /// Whether slower external CLI probes (e.g. `agy -p=/usage`) are permitted in this pass.
    pub allow_cli_probe: bool,
    /// Force bypassing provider-level CLI cache TTL (e.g. manual refresh or reset elapsed).
    pub force_cli_probe: bool,
}

/// Output produced by a provider refresh pass.
#[derive(Debug, Clone)]
pub struct ProviderOutput {
    pub quota: ProviderQuota,
    pub usage_events: Vec<UsageEvent>,
}

/// Pluggable adapter contract for any AI model or subscription provider.
///
/// Adding a new provider (e.g. Claude Code, Cursor, DeepSeek, OpenRouter) only requires
/// implementing this trait and registering it in `ProviderRegistry`.
pub trait QuotaProvider: Send + Sync {
    /// Stable lowercase identifier (e.g. `"codex"`, `"antigravity"`, `"openrouter"`).
    fn id(&self) -> &'static str;

    /// Human-readable display name.
    fn display_name(&self) -> &'static str;

    /// Local directories or files whose modification timestamps signal new activity.
    fn watch_paths(&self, config: &AppConfig) -> Vec<PathBuf>;

    /// Collects current quota windows and any newly observed usage events.
    fn collect(&self, ctx: &ProviderContext<'_>) -> ProviderOutput;
}

/// Registry owning all enabled/available quota providers.
pub struct ProviderRegistry {
    providers: Vec<Box<dyn QuotaProvider>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            providers: Vec::new(),
        }
    }

    pub fn with_default_providers() -> Self {
        let mut registry = Self::new();
        registry.register(Box::new(crate::providers::CodexProvider::new()));
        registry.register(Box::new(crate::providers::AntigravityProvider::new()));
        registry
    }

    pub fn register(&mut self, provider: Box<dyn QuotaProvider>) {
        self.providers.push(provider);
    }

    pub fn providers(&self) -> &[Box<dyn QuotaProvider>] {
        &self.providers
    }

    pub fn watch_paths(&self, config: &AppConfig) -> Vec<PathBuf> {
        self.providers
            .iter()
            .filter(|p| config.is_provider_enabled(p.id()))
            .flat_map(|p| p.watch_paths(config))
            .collect()
    }

    pub fn collect_all(&self, config: &AppConfig, now: DateTime<Utc>) -> Vec<ProviderOutput> {
        self.collect_all_with_options(config, now, true, false)
    }

    pub fn collect_all_with_options(
        &self,
        config: &AppConfig,
        now: DateTime<Utc>,
        allow_cli_probe: bool,
        force_cli_probe: bool,
    ) -> Vec<ProviderOutput> {
        let ctx = ProviderContext {
            now,
            config,
            allow_cli_probe,
            force_cli_probe,
        };
        self.providers
            .iter()
            .filter(|p| config.is_provider_enabled(p.id()))
            .map(|p| p.collect(&ctx))
            .collect()
    }
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::with_default_providers()
    }
}
