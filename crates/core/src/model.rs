use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// Reliability and provenance tier of a provider's quota reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataSourceKind {
    /// Parsed from official local session/rollout logs (e.g. Codex CLI).
    LiveLocalLog,
    /// Fetched from an official local CLI status command (e.g. `agy -p=/usage`).
    LiveCli,
    /// Fetched directly from an official provider usage API.
    LiveApi,
    /// Manual cycle calibration combined with local session activity tracking.
    CalibratedTracked,
    /// Provider is configured but no data could be found yet.
    Offline,
}

impl DataSourceKind {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::LiveLocalLog => "实时日志",
            Self::LiveCli => "官方 CLI",
            Self::LiveApi => "官方接口",
            Self::CalibratedTracked => "校准+追踪",
            Self::Offline => "待同步",
        }
    }
}

/// What the macOS menu bar text displays alongside the gauge icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggregationMode {
    /// Total tokens consumed today across enabled providers (default; migrates legacy `average`).
    #[serde(alias = "average")]
    TodayTokens,
    /// Lowest remaining percentage across enabled providers (most urgent window).
    Minimum,
}

impl Default for AggregationMode {
    fn default() -> Self {
        Self::TodayTokens
    }
}

impl AggregationMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::TodayTokens => "今日 Token",
            Self::Minimum => "最紧迫剩余",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::TodayTokens => Self::Minimum,
            Self::Minimum => Self::TodayTokens,
        }
    }
}

/// Visual/notification urgency level derived from remaining percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaSeverity {
    Normal,
    Warning,
    Critical,
    Unknown,
}

/// A single rate-limit or subscription quota window (e.g. 5h rolling window or 7d weekly quota).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub id: String,
    pub label: String,
    pub window_minutes: Option<u32>,
    /// Remaining percentage clamped to 0.0..=100.0.
    pub remaining_percent: f64,
    /// Used percentage clamped to 0.0..=100.0.
    pub used_percent: f64,
    pub resets_at: Option<DateTime<Utc>>,
    /// True when `resets_at` has already passed since the last recorded sample.
    pub reset_elapsed: bool,
    pub detail: Option<String>,
}

impl QuotaWindow {
    pub fn from_used_percent(
        id: impl Into<String>,
        label: impl Into<String>,
        window_minutes: Option<u32>,
        used_percent: f64,
        resets_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Self {
        let reset_elapsed = resets_at.is_some_and(|r| r <= now);
        let (effective_used, effective_remaining) = if reset_elapsed {
            (0.0, 100.0)
        } else {
            let clamped = used_percent.clamp(0.0, 100.0);
            (clamped, (100.0 - clamped).clamp(0.0, 100.0))
        };

        Self {
            id: id.into(),
            label: label.into(),
            window_minutes,
            remaining_percent: effective_remaining,
            used_percent: effective_used,
            resets_at,
            reset_elapsed,
            detail: None,
        }
    }
}

/// Normalized quota state for a single AI provider (Codex, Antigravity, future API providers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderQuota {
    pub provider_id: String,
    pub display_name: String,
    #[serde(default)]
    pub account_label: Option<String>,
    pub plan_label: Option<String>,
    pub source_kind: DataSourceKind,
    /// Effective remaining percentage representing this provider in the menu bar headline.
    pub primary_remaining_percent: Option<f64>,
    pub windows: Vec<QuotaWindow>,
    pub active_models: Vec<String>,
    pub today_tokens: u64,
    pub today_requests: u64,
    pub updated_at: DateTime<Utc>,
    pub status_note: Option<String>,
    pub error: Option<String>,
}

impl ProviderQuota {
    /// Returns the soonest non-elapsed reset timestamp among all windows.
    pub fn next_reset_at(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.windows
            .iter()
            .filter_map(|w| w.resets_at)
            .filter(|t| *t > now)
            .min()
    }
}

/// Granular per-turn/per-request usage record persisted to SQLite for future daily & per-project review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageEvent {
    /// Deterministic deduplication key (e.g. `codex:<file>:<line>` or `antigravity:<conv>:<step>`).
    pub event_uid: String,
    pub timestamp: DateTime<Utc>,
    pub provider_id: String,
    pub model_id: String,
    pub project_path: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    pub estimated_cost_usd: Option<f64>,
    pub source: String,
}

impl UsageEvent {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_tokens)
    }
}

/// User-entered calibration for subscription tools without an official public quota endpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManualCalibration {
    pub provider_id: String,
    pub window_label: String,
    /// Remaining percentage recorded at `calibrated_at` (0.0..=100.0).
    pub remaining_percent: f64,
    pub calibrated_at: DateTime<Utc>,
    pub resets_at: DateTime<Utc>,
    /// Cycle duration in minutes for automatic rollover once `resets_at` passes (default 300 = 5h).
    pub cycle_minutes: u32,
    /// Optional estimated token budget per cycle for automatic post-calibration burn estimation.
    pub token_budget_hint: Option<u64>,
}

impl ManualCalibration {
    pub fn default_antigravity(now: DateTime<Utc>) -> Self {
        Self {
            provider_id: "antigravity".to_string(),
            window_label: "订阅周期窗口".to_string(),
            remaining_percent: 100.0,
            calibrated_at: now,
            resets_at: now + Duration::hours(5),
            cycle_minutes: 300,
            token_budget_hint: Some(2_000_000),
        }
    }

    /// Computes effective `(resets_at, rolled_over)` if the calibrated reset deadline has elapsed.
    pub fn effective_reset(&self, now: DateTime<Utc>) -> (DateTime<Utc>, bool) {
        if self.resets_at > now {
            return (self.resets_at, false);
        }
        let cycle = i64::from(self.cycle_minutes.max(15));
        let cycle_secs = cycle * 60;
        let elapsed_secs = (now - self.resets_at).num_seconds().max(0);
        let cycles_passed = (elapsed_secs / cycle_secs) + 1;
        let next_reset = self.resets_at + Duration::seconds(cycles_passed * cycle_secs);
        (next_reset, true)
    }
}

/// Persistent user configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub aggregation_mode: AggregationMode,
    pub refresh_interval_secs: u64,
    pub notify_warning_threshold: f64,
    pub notify_critical_threshold: f64,
    pub notifications_enabled: bool,
    pub enabled_providers: Vec<String>,
    pub calibrations: Vec<ManualCalibration>,
    pub codex_sessions_dir: Option<PathBuf>,
    pub antigravity_brain_dirs: Vec<PathBuf>,
    pub codex_binary_path: Option<PathBuf>,
    pub agy_binary_path: Option<PathBuf>,
    #[serde(skip)]
    pub disable_codex_cli: bool,
    #[serde(skip)]
    pub disable_agy_cli: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            aggregation_mode: AggregationMode::TodayTokens,
            refresh_interval_secs: 30,
            notify_warning_threshold: 20.0,
            notify_critical_threshold: 5.0,
            notifications_enabled: true,
            enabled_providers: vec!["codex".to_string(), "antigravity".to_string()],
            calibrations: Vec::new(),
            codex_sessions_dir: None,
            antigravity_brain_dirs: Vec::new(),
            codex_binary_path: None,
            agy_binary_path: None,
            disable_codex_cli: false,
            disable_agy_cli: false,
        }
    }
}

impl AppConfig {
    pub fn is_provider_enabled(&self, provider_id: &str) -> bool {
        self.enabled_providers.iter().any(|p| p == provider_id)
    }

    pub fn calibration_for(&self, provider_id: &str) -> Option<&ManualCalibration> {
        self.calibrations
            .iter()
            .find(|c| c.provider_id == provider_id)
    }

    pub fn upsert_calibration(&mut self, calibration: ManualCalibration) {
        if let Some(existing) = self
            .calibrations
            .iter_mut()
            .find(|c| c.provider_id == calibration.provider_id)
        {
            *existing = calibration;
        } else {
            self.calibrations.push(calibration);
        }
    }
}

/// The most constrained quota window across enabled providers.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaBottleneck {
    pub provider_id: String,
    pub display_name: String,
    pub window_short_label: Option<String>,
    pub remaining_percent: f64,
}

impl QuotaBottleneck {
    /// Short subject label combining provider and window when available (e.g. `Codex 5h`).
    pub fn subject_label(&self) -> String {
        match self.window_short_label.as_deref() {
            Some(win) if !win.is_empty() => format!("{} {win}", self.display_name),
            _ => self.display_name.clone(),
        }
    }
}

/// Aggregated state rendered in the macOS menu bar and popover.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashboardSummary {
    /// Lowest remaining percentage across enabled providers (drives tray dial and severity).
    pub headline_percent: Option<f64>,
    pub aggregation_mode: AggregationMode,
    pub severity: QuotaSeverity,
    pub providers: Vec<ProviderQuota>,
    pub refreshed_at: DateTime<Utc>,
}

impl DashboardSummary {
    /// Total tokens consumed today across all providers in this snapshot.
    pub fn total_today_tokens(&self) -> u64 {
        self.providers
            .iter()
            .fold(0_u64, |acc, p| acc.saturating_add(p.today_tokens))
    }

    /// Total requests executed today across all providers in this snapshot.
    pub fn total_today_requests(&self) -> u64 {
        self.providers
            .iter()
            .fold(0_u64, |acc, p| acc.saturating_add(p.today_requests))
    }

    /// Soonest future reset timestamp across all providers.
    pub fn soonest_reset_at(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.providers
            .iter()
            .filter_map(|p| p.next_reset_at(now))
            .min()
    }

    /// Identifies the single most constrained provider/window across all providers.
    pub fn bottleneck(&self) -> Option<QuotaBottleneck> {
        let mut best: Option<QuotaBottleneck> = None;
        for provider in &self.providers {
            let Some(pct) = provider
                .primary_remaining_percent
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 100.0))
            else {
                continue;
            };

            let replace = match &best {
                None => true,
                Some(current) => pct < current.remaining_percent,
            };
            if !replace {
                continue;
            }

            let window_short_label = provider
                .windows
                .iter()
                .filter(|w| w.remaining_percent.is_finite())
                .min_by(|a, b| {
                    let da = (a.remaining_percent.clamp(0.0, 100.0) - pct).abs();
                    let db = (b.remaining_percent.clamp(0.0, 100.0) - pct).abs();
                    da.total_cmp(&db).then_with(|| {
                        a.window_minutes
                            .unwrap_or(u32::MAX)
                            .cmp(&b.window_minutes.unwrap_or(u32::MAX))
                    })
                })
                .and_then(short_window_label);

            best = Some(QuotaBottleneck {
                provider_id: provider.provider_id.clone(),
                display_name: provider.display_name.clone(),
                window_short_label,
                remaining_percent: pct,
            });
        }
        best
    }

    /// Short monospaced string displayed beside the macOS menu bar icon.
    pub fn menu_bar_title(&self) -> String {
        match self.aggregation_mode {
            AggregationMode::TodayTokens => {
                if self.providers.is_empty() {
                    "--".to_string()
                } else {
                    format_tokens(self.total_today_tokens())
                }
            }
            AggregationMode::Minimum => match self.headline_percent {
                Some(pct) => format!("{:.0}%", pct.clamp(0.0, 100.0).round()),
                None => "--%".to_string(),
            },
        }
    }

    /// Concise native hover tooltip for the macOS menu bar item.
    pub fn menu_bar_tooltip(&self) -> String {
        if self.providers.is_empty() {
            return "Token Monitor · 等待同步".to_string();
        }
        let tokens = format_tokens(self.total_today_tokens());
        match self.bottleneck() {
            Some(bn) => format!(
                "Token Monitor · 今日 {tokens} · 最低 {} {:.0}%",
                bn.subject_label(),
                bn.remaining_percent.round()
            ),
            None => format!("Token Monitor · 今日 {tokens} · 等待额度同步"),
        }
    }
}

fn short_window_label(window: &QuotaWindow) -> Option<String> {
    if window.window_minutes == Some(300) || window.label.contains("5 小时") {
        return Some("5h".to_string());
    }
    if window.window_minutes == Some(1_440) || window.label.contains("24 小时") {
        return Some("24h".to_string());
    }
    if window.window_minutes == Some(10_080) || window.label.contains("周") {
        return Some("周额度".to_string());
    }
    None
}

/// Aggregated daily usage row (reserved hook for future daily token/cost review UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyUsageRow {
    pub day_utc: String,
    pub provider_id: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    pub requests: u64,
    pub estimated_cost_usd: f64,
}

/// Aggregated per-project usage row (reserved hook for future project token/cost review UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectUsageRow {
    pub project_path: String,
    pub provider_id: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_tokens: u64,
    pub requests: u64,
    pub estimated_cost_usd: f64,
}

/// Formats a human-readable countdown string to `resets_at`.
pub fn format_countdown(resets_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(target) = resets_at else {
        return "未设置".to_string();
    };
    let delta = (target - now).num_seconds();
    if delta <= 0 {
        return "已重置".to_string();
    }
    let days = delta / 86_400;
    let hours = (delta % 86_400) / 3_600;
    let mins = (delta % 3_600) / 60;
    let secs = delta % 60;

    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins:02}m")
    } else if mins > 0 {
        format!("{mins}m {secs:02}s")
    } else {
        format!("{secs}s")
    }
}

/// Formats token counts compactly (e.g. `12.4K`, `1.85M`).
pub fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.2}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

/// Returns whether a raw model identifier from local logs is suitable for display in UI cards.
///
/// Filters out empty names, backend internal placeholder enums (e.g. `MODEL_PLACEHOLDER_M532`),
/// and fallback `*-unknown` placeholders while keeping usage accounting untouched.
pub fn is_displayable_model_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("model_placeholder_") || lower == "unknown" || lower.ends_with("-unknown")
    {
        return false;
    }
    true
}

/// Orders displayable active models by usage count descending, then most recent timestamp
/// descending, then lexicographically for determinism.
pub fn rank_active_models(stats: &BTreeMap<String, (u64, DateTime<Utc>)>) -> Vec<String> {
    let mut items: Vec<(&String, u64, DateTime<Utc>)> = stats
        .iter()
        .filter(|(name, _)| is_displayable_model_id(name))
        .map(|(name, (count, last_seen))| (name, *count, *last_seen))
        .collect();
    items.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.cmp(b.0))
    });
    items.into_iter().map(|(name, _, _)| name.clone()).collect()
}

/// Masks an email or account identifier for safe display and persistence
/// (e.g. `hnthgys@gmail.com` -> `hn***s@gmail.com`).
pub fn mask_account_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some((local, domain)) = trimmed.split_once('@')
        && !local.is_empty()
        && !domain.is_empty()
    {
        return format!("{}@{domain}", mask_segment(local, true));
    }
    mask_segment(trimmed, false)
}

fn mask_segment(seg: &str, keep_single_first: bool) -> String {
    let chars: Vec<char> = seg.chars().collect();
    match chars.len() {
        0 => String::new(),
        1 => {
            if keep_single_first {
                format!("{}***", chars[0])
            } else {
                "*".to_string()
            }
        }
        2 | 3 => format!("{}***", chars[0]),
        len => format!("{}{}***{}", chars[0], chars[1], chars[len - 1]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_formats_all_ranges() {
        let now = DateTime::parse_from_rfc3339("2026-12-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        assert_eq!(format_countdown(None, now), "未设置");
        assert_eq!(
            format_countdown(Some(now - Duration::seconds(10)), now),
            "已重置"
        );
        assert_eq!(
            format_countdown(Some(now + Duration::seconds(45)), now),
            "45s"
        );
        assert_eq!(
            format_countdown(Some(now + Duration::seconds(12 * 60 + 5)), now),
            "12m 05s"
        );
        assert_eq!(
            format_countdown(Some(now + Duration::minutes(135)), now),
            "2h 15m"
        );
        assert_eq!(
            format_countdown(Some(now + Duration::hours(51)), now),
            "2d 3h"
        );
    }

    #[test]
    fn quota_window_resets_when_elapsed() {
        let now = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let past = now - Duration::minutes(5);
        let win = QuotaWindow::from_used_percent("w1", "5 小时窗口", Some(300), 82.0, Some(past), now);
        assert!(win.reset_elapsed);
        assert_eq!(win.remaining_percent, 100.0);
        assert_eq!(win.used_percent, 0.0);
    }

    #[test]
    fn calibration_rolls_over_automatically() {
        let start = DateTime::parse_from_rfc3339("2026-12-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let cal = ManualCalibration {
            provider_id: "antigravity".to_string(),
            window_label: "5h".to_string(),
            remaining_percent: 40.0,
            calibrated_at: start,
            resets_at: start + Duration::hours(5),
            cycle_minutes: 300,
            token_budget_hint: None,
        };
        let later = start + Duration::hours(7);
        let (next_reset, rolled) = cal.effective_reset(later);
        assert!(rolled);
        assert_eq!(next_reset, start + Duration::hours(10));
    }

    #[test]
    fn masks_emails_and_plain_account_labels_safely() {
        assert_eq!(mask_account_label("hnthgys@gmail.com"), "hn***s@gmail.com");
        assert_eq!(mask_account_label("abcd@example.com"), "ab***d@example.com");
        assert_eq!(mask_account_label("abc@example.com"), "a***@example.com");
        assert_eq!(mask_account_label("ab@example.com"), "a***@example.com");
        assert_eq!(mask_account_label("a@example.com"), "a***@example.com");
        assert_eq!(mask_account_label("AcmeTeam"), "Ac***m");
        assert_eq!(mask_account_label("xy"), "x***");
        assert_eq!(mask_account_label("z"), "*");
        assert_eq!(mask_account_label("   "), "");
    }

    #[test]
    fn filters_placeholder_models_and_ranks_by_frequency_then_recency() {
        assert!(!is_displayable_model_id("MODEL_PLACEHOLDER_M532"));
        assert!(!is_displayable_model_id("model_placeholder_test"));
        assert!(!is_displayable_model_id("antigravity-unknown"));
        assert!(!is_displayable_model_id("codex-unknown"));
        assert!(!is_displayable_model_id("unknown"));
        assert!(!is_displayable_model_id("  "));
        assert!(is_displayable_model_id("gemini-4-neon-high"));
        assert!(is_displayable_model_id("gpt-6.2-sol"));

        let t1 = DateTime::parse_from_rfc3339("2026-12-01T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let t2 = t1 + Duration::hours(2);
        let mut stats = BTreeMap::new();
        stats.insert("MODEL_PLACEHOLDER_M532".to_string(), (99, t2));
        stats.insert("antigravity-unknown".to_string(), (50, t2));
        stats.insert("gemini-3.8-flash-medium".to_string(), (10, t2));
        stats.insert("gemini-4-neon-high".to_string(), (100, t1));
        stats.insert("gemini-4-hydrogen-tiered-high".to_string(), (10, t1));

        assert_eq!(
            rank_active_models(&stats),
            vec![
                "gemini-4-neon-high".to_string(),
                "gemini-3.8-flash-medium".to_string(),
                "gemini-4-hydrogen-tiered-high".to_string(),
            ]
        );
    }
}
