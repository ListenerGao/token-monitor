use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::model::{AppConfig, DashboardSummary, ProviderQuota, QuotaSeverity};

/// Aggregates per-provider quota snapshots into the headline dashboard summary.
///
/// `headline_percent` always tracks the lowest remaining percentage across enabled providers
/// so a full quota on one provider never masks a throttled or warning provider on another.
pub fn aggregate_dashboard(
    providers: Vec<ProviderQuota>,
    config: &AppConfig,
    refreshed_at: DateTime<Utc>,
) -> DashboardSummary {
    let headline_percent = providers
        .iter()
        .filter_map(|p| p.primary_remaining_percent)
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, 100.0))
        .reduce(f64::min);

    let severity = classify_severity(headline_percent, config);

    DashboardSummary {
        headline_percent,
        aggregation_mode: config.aggregation_mode,
        severity,
        providers,
        refreshed_at,
    }
}

pub fn classify_severity(remaining_percent: Option<f64>, config: &AppConfig) -> QuotaSeverity {
    let Some(pct) = remaining_percent else {
        return QuotaSeverity::Unknown;
    };
    if pct <= config.notify_critical_threshold {
        QuotaSeverity::Critical
    } else if pct <= config.notify_warning_threshold {
        QuotaSeverity::Warning
    } else {
        QuotaSeverity::Normal
    }
}

/// Notification event emitted when a provider crosses into warning or critical territory.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertEvent {
    pub provider_id: String,
    pub display_name: String,
    pub severity: QuotaSeverity,
    pub remaining_percent: f64,
}

/// Edge-triggered alert tracker so low-quota notifications fire once per threshold crossing.
#[derive(Debug, Default)]
pub struct AlertTracker {
    last_severity: HashMap<String, QuotaSeverity>,
}

impl AlertTracker {
    pub fn evaluate(&mut self, summary: &DashboardSummary, config: &AppConfig) -> Vec<AlertEvent> {
        if !config.notifications_enabled {
            return Vec::new();
        }
        let mut events = Vec::new();
        for provider in &summary.providers {
            let current = classify_severity(provider.primary_remaining_percent, config);
            let prev = self
                .last_severity
                .insert(provider.provider_id.clone(), current)
                .unwrap_or(QuotaSeverity::Normal);

            let escalated = matches!(
                (prev, current),
                (QuotaSeverity::Normal | QuotaSeverity::Unknown, QuotaSeverity::Warning)
                    | (
                        QuotaSeverity::Normal | QuotaSeverity::Warning | QuotaSeverity::Unknown,
                        QuotaSeverity::Critical
                    )
            );
            if escalated && let Some(pct) = provider.primary_remaining_percent {
                events.push(AlertEvent {
                    provider_id: provider.provider_id.clone(),
                    display_name: provider.display_name.clone(),
                    severity: current,
                    remaining_percent: pct,
                });
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;
    use crate::model::{AggregationMode, DataSourceKind, QuotaWindow};

    fn mock_provider(id: &str, pct: Option<f64>, tokens: u64, now: DateTime<Utc>) -> ProviderQuota {
        let windows = pct
            .map(|rem| {
                vec![QuotaWindow {
                    id: format!("{id}:5h"),
                    label: "5 小时窗口".to_string(),
                    window_minutes: Some(300),
                    remaining_percent: rem,
                    used_percent: (100.0 - rem).clamp(0.0, 100.0),
                    resets_at: Some(now + Duration::minutes(90)),
                    reset_elapsed: false,
                    detail: None,
                }]
            })
            .unwrap_or_default();
        ProviderQuota {
            provider_id: id.to_string(),
            display_name: id.to_string(),
            account_label: None,
            plan_label: None,
            source_kind: DataSourceKind::LiveLocalLog,
            primary_remaining_percent: pct,
            windows,
            active_models: Vec::new(),
            today_tokens: tokens,
            today_requests: if tokens > 0 { 12 } else { 0 },
            updated_at: now,
            status_note: None,
            error: None,
        }
    }

    #[test]
    fn bottleneck_headline_and_menu_bar_modes_match_contract() {
        let now = Utc::now();
        let mut codex = mock_provider("codex", Some(18.0), 1_500_000, now);
        codex.display_name = "Codex".to_string();
        codex.windows[0].resets_at = Some(now + Duration::minutes(80));
        let mut agy = mock_provider("antigravity", Some(82.0), 500_000, now);
        agy.display_name = "Antigravity".to_string();
        agy.windows[0].resets_at = Some(now + Duration::minutes(210));
        let providers = vec![codex, agy, mock_provider("offline", None, 0, now)];

        let token_cfg = AppConfig {
            aggregation_mode: AggregationMode::TodayTokens,
            ..Default::default()
        };
        let token_summary = aggregate_dashboard(providers.clone(), &token_cfg, now);
        assert_eq!(token_summary.headline_percent, Some(18.0));
        assert_eq!(token_summary.severity, QuotaSeverity::Warning);
        assert_eq!(token_summary.menu_bar_title(), "2.00M");
        assert_eq!(token_summary.total_today_requests(), 24);
        assert_eq!(
            token_summary.soonest_reset_at(now),
            Some(now + Duration::minutes(80))
        );
        let bn = token_summary.bottleneck().expect("bottleneck");
        assert_eq!(bn.subject_label(), "Codex 5h");
        assert_eq!(bn.remaining_percent, 18.0);
        assert_eq!(
            token_summary.menu_bar_tooltip(),
            "Token Monitor · 今日 2.00M · 最低 Codex 5h 18%"
        );

        let min_cfg = AppConfig {
            aggregation_mode: AggregationMode::Minimum,
            ..Default::default()
        };
        let min_summary = aggregate_dashboard(providers, &min_cfg, now);
        assert_eq!(min_summary.headline_percent, Some(18.0));
        assert_eq!(min_summary.menu_bar_title(), "18%");
    }

    #[test]
    fn legacy_average_config_deserializes_to_today_tokens() {
        let parsed: AppConfig =
            serde_json::from_str(r#"{"aggregation_mode":"average"}"#).expect("legacy json");
        assert_eq!(parsed.aggregation_mode, AggregationMode::TodayTokens);
    }

    #[test]
    fn alert_tracker_fires_once_on_escalation() {
        let now = Utc::now();
        let cfg = AppConfig::default();
        let mut tracker = AlertTracker::default();

        let s1 = aggregate_dashboard(vec![mock_provider("codex", Some(50.0), 0, now)], &cfg, now);
        assert!(tracker.evaluate(&s1, &cfg).is_empty());

        let s2 = aggregate_dashboard(vec![mock_provider("codex", Some(18.0), 0, now)], &cfg, now);
        let alerts = tracker.evaluate(&s2, &cfg);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, QuotaSeverity::Warning);

        // Staying in Warning does not re-fire.
        let s3 = aggregate_dashboard(vec![mock_provider("codex", Some(15.0), 0, now)], &cfg, now);
        assert!(tracker.evaluate(&s3, &cfg).is_empty());

        // Escalating to Critical fires once.
        let s4 = aggregate_dashboard(vec![mock_provider("codex", Some(4.0), 0, now)], &cfg, now);
        let alerts = tracker.evaluate(&s4, &cfg);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, QuotaSeverity::Critical);
    }
}
