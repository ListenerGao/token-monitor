use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::model::{
    AggregationMode, AppConfig, DashboardSummary, ProviderQuota, QuotaSeverity,
};

/// Aggregates per-provider quota snapshots into the headline dashboard summary.
pub fn aggregate_dashboard(
    providers: Vec<ProviderQuota>,
    config: &AppConfig,
    refreshed_at: DateTime<Utc>,
) -> DashboardSummary {
    let values: Vec<f64> = providers
        .iter()
        .filter_map(|p| p.primary_remaining_percent)
        .map(|v| v.clamp(0.0, 100.0))
        .collect();

    let headline_percent = if values.is_empty() {
        None
    } else {
        match config.aggregation_mode {
            AggregationMode::Average => {
                let sum: f64 = values.iter().sum();
                Some(sum / values.len() as f64)
            }
            AggregationMode::Minimum => values.into_iter().reduce(f64::min),
        }
    };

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
    use super::*;
    use crate::model::DataSourceKind;

    fn mock_provider(id: &str, pct: Option<f64>, now: DateTime<Utc>) -> ProviderQuota {
        ProviderQuota {
            provider_id: id.to_string(),
            display_name: id.to_string(),
            account_label: None,
            plan_label: None,
            source_kind: DataSourceKind::LiveLocalLog,
            primary_remaining_percent: pct,
            windows: Vec::new(),
            active_models: Vec::new(),
            today_tokens: 0,
            today_requests: 0,
            updated_at: now,
            status_note: None,
            error: None,
        }
    }

    #[test]
    fn average_and_minimum_aggregation_match_contract() {
        let now = Utc::now();
        let providers = vec![
            mock_provider("codex", Some(70.0), now),
            mock_provider("antigravity", Some(30.0), now),
            mock_provider("offline", None, now),
        ];

        let avg_cfg = AppConfig {
            aggregation_mode: AggregationMode::Average,
            ..Default::default()
        };
        let avg_summary = aggregate_dashboard(providers.clone(), &avg_cfg, now);
        assert_eq!(avg_summary.headline_percent, Some(50.0));
        assert_eq!(avg_summary.menu_bar_title(), "50%");
        assert_eq!(avg_summary.severity, QuotaSeverity::Normal);

        let min_cfg = AppConfig {
            aggregation_mode: AggregationMode::Minimum,
            ..Default::default()
        };
        let min_summary = aggregate_dashboard(providers, &min_cfg, now);
        assert_eq!(min_summary.headline_percent, Some(30.0));
        assert_eq!(min_summary.menu_bar_title(), "30%");
    }

    #[test]
    fn alert_tracker_fires_once_on_escalation() {
        let now = Utc::now();
        let cfg = AppConfig::default();
        let mut tracker = AlertTracker::default();

        let s1 = aggregate_dashboard(vec![mock_provider("codex", Some(50.0), now)], &cfg, now);
        assert!(tracker.evaluate(&s1, &cfg).is_empty());

        let s2 = aggregate_dashboard(vec![mock_provider("codex", Some(18.0), now)], &cfg, now);
        let alerts = tracker.evaluate(&s2, &cfg);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, QuotaSeverity::Warning);

        // Staying in Warning does not re-fire.
        let s3 = aggregate_dashboard(vec![mock_provider("codex", Some(15.0), now)], &cfg, now);
        assert!(tracker.evaluate(&s3, &cfg).is_empty());

        // Escalating to Critical fires once.
        let s4 = aggregate_dashboard(vec![mock_provider("codex", Some(4.0), now)], &cfg, now);
        let alerts = tracker.evaluate(&s4, &cfg);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].severity, QuotaSeverity::Critical);
    }
}
