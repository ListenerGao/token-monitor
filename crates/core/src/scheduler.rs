use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration as StdDuration, UNIX_EPOCH};

use chrono::{DateTime, Utc};

use crate::aggregator::{AlertEvent, AlertTracker, aggregate_dashboard};
use crate::model::{AggregationMode, AppConfig, DashboardSummary, ManualCalibration};
use crate::provider::ProviderRegistry;
use crate::storage::{QuotaStore, StorageError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshReason {
    /// Immediate local-only pass at startup (<20ms) before external CLI probes finish.
    StartupFast,
    Startup,
    Manual,
    Scheduled,
    FileChanged,
    ResetElapsed,
    ConfigUpdated,
}

/// Stateful controller coordinating providers, SQLite storage, config, alerts, and change detection.
pub struct DashboardController {
    store: QuotaStore,
    registry: ProviderRegistry,
    config: AppConfig,
    alerts: AlertTracker,
    last_summary: Option<DashboardSummary>,
    last_fingerprint: u64,
    last_refresh_at: Option<DateTime<Utc>>,
    last_watch_check_at: Option<DateTime<Utc>>,
    last_snapshot_at: Option<DateTime<Utc>>,
}

impl DashboardController {
    pub fn open(app_data_dir: &Path) -> Result<Self, StorageError> {
        let store = QuotaStore::open_in_dir(app_data_dir)?;
        let config = store.load_config()?;
        let registry = ProviderRegistry::with_default_providers();
        Ok(Self {
            store,
            registry,
            config,
            alerts: AlertTracker::default(),
            last_summary: None,
            last_fingerprint: 0,
            last_refresh_at: None,
            last_watch_check_at: None,
            last_snapshot_at: None,
        })
    }

    pub fn with_store_and_registry(
        store: QuotaStore,
        registry: ProviderRegistry,
        config: AppConfig,
    ) -> Self {
        Self {
            store,
            registry,
            config,
            alerts: AlertTracker::default(),
            last_summary: None,
            last_fingerprint: 0,
            last_refresh_at: None,
            last_watch_check_at: None,
            last_snapshot_at: None,
        }
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn store(&self) -> &QuotaStore {
        &self.store
    }

    pub fn last_summary(&self) -> Option<&DashboardSummary> {
        self.last_summary.as_ref()
    }

    pub fn set_aggregation_mode(
        &mut self,
        mode: AggregationMode,
        now: DateTime<Utc>,
    ) -> Result<(DashboardSummary, Vec<AlertEvent>), StorageError> {
        self.config.aggregation_mode = mode;
        self.store.save_config(&self.config)?;
        self.refresh(RefreshReason::ConfigUpdated, now)
    }

    pub fn toggle_notifications(&mut self) -> Result<bool, StorageError> {
        self.config.notifications_enabled = !self.config.notifications_enabled;
        self.store.save_config(&self.config)?;
        Ok(self.config.notifications_enabled)
    }

    pub fn upsert_calibration(
        &mut self,
        calibration: ManualCalibration,
        now: DateTime<Utc>,
    ) -> Result<(DashboardSummary, Vec<AlertEvent>), StorageError> {
        self.config.upsert_calibration(calibration);
        self.store.save_config(&self.config)?;
        self.refresh(RefreshReason::ConfigUpdated, now)
    }

    /// Determines whether an automatic refresh should run now (file change, reset crossing, or interval).
    pub fn should_auto_refresh(&mut self, now: DateTime<Utc>) -> Option<RefreshReason> {
        let Some(last) = self.last_refresh_at else {
            return Some(RefreshReason::Startup);
        };

        // Trigger immediately when any active window crosses its reset timestamp.
        if let Some(summary) = &self.last_summary {
            let any_just_reset = summary.providers.iter().any(|p| {
                p.windows
                    .iter()
                    .any(|w| !w.reset_elapsed && w.resets_at.is_some_and(|r| r <= now))
            });
            if any_just_reset {
                return Some(RefreshReason::ResetElapsed);
            }
        }

        let elapsed = (now - last).num_seconds();
        // Debounce local fs-change scans so recursive directory walks run at most every 3 seconds.
        let since_watch = self
            .last_watch_check_at
            .map(|t| (now - t).num_seconds())
            .unwrap_or(elapsed);
        if elapsed >= 3 && since_watch >= 3 {
            self.last_watch_check_at = Some(now);
            let fp = compute_watch_fingerprint(&self.registry.watch_paths(&self.config));
            if fp != self.last_fingerprint {
                return Some(RefreshReason::FileChanged);
            }
        }

        if elapsed >= self.config.refresh_interval_secs.max(5) as i64 {
            return Some(RefreshReason::Scheduled);
        }

        None
    }

    pub fn refresh(
        &mut self,
        reason: RefreshReason,
        now: DateTime<Utc>,
    ) -> Result<(DashboardSummary, Vec<AlertEvent>), StorageError> {
        let allow_cli_probe = !matches!(
            reason,
            RefreshReason::StartupFast | RefreshReason::ConfigUpdated
        );
        let force_cli_probe = matches!(
            reason,
            RefreshReason::Startup | RefreshReason::Manual | RefreshReason::ResetElapsed
        );
        let outputs =
            self.registry
                .collect_all_with_options(&self.config, now, allow_cli_probe, force_cli_probe);
        let mut providers = Vec::with_capacity(outputs.len());
        let mut all_events = Vec::new();
        for out in outputs {
            providers.push(out.quota);
            all_events.extend(out.usage_events);
        }

        let summary = aggregate_dashboard(providers, &self.config, now);
        self.store.upsert_usage_events(&all_events)?;
        let should_record = should_record_snapshot(
            self.last_summary.as_ref(),
            &summary,
            self.last_snapshot_at,
            now,
        );
        if should_record {
            self.store.record_snapshot(&summary)?;
            self.last_snapshot_at = Some(now);
        }
        let alert_events = self.alerts.evaluate(&summary, &self.config);

        self.last_fingerprint = compute_watch_fingerprint(&self.registry.watch_paths(&self.config));
        self.last_refresh_at = Some(now);
        self.last_watch_check_at = Some(now);
        self.last_summary = Some(summary.clone());

        Ok((summary, alert_events))
    }

    /// Suggested background poll sleep duration.
    pub fn poll_tick_interval() -> StdDuration {
        StdDuration::from_secs(3)
    }
}

const SNAPSHOT_HEARTBEAT_SECS: i64 = 300;

/// Records a snapshot immediately when quota readings or usage totals change, and otherwise
/// caps redundant identical snapshots to once every 5 minutes so `quota.db` stays compact.
fn should_record_snapshot(
    prev: Option<&DashboardSummary>,
    next: &DashboardSummary,
    last_snapshot_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> bool {
    let Some(prev) = prev else {
        return true;
    };
    let Some(last_at) = last_snapshot_at else {
        return true;
    };
    if (now - last_at).num_seconds() >= SNAPSHOT_HEARTBEAT_SECS {
        return true;
    }
    if prev.providers.len() != next.providers.len() {
        return true;
    }
    prev.providers.iter().zip(&next.providers).any(|(a, b)| {
        a.provider_id != b.provider_id
            || a.source_kind != b.source_kind
            || a.primary_remaining_percent != b.primary_remaining_percent
            || a.today_tokens != b.today_tokens
            || a.today_requests != b.today_requests
            || a.windows.len() != b.windows.len()
            || a.windows.iter().zip(&b.windows).any(|(wa, wb)| {
                wa.id != wb.id
                    || wa.remaining_percent != wb.remaining_percent
                    || wa.resets_at != wb.resets_at
            })
    })
}

/// Computes a lightweight FNV-1a fingerprint over recent directory/file modification times and sizes.
fn compute_watch_fingerprint(paths: &[PathBuf]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for path in paths {
        hash_path_recursive(path, 0, &mut hash);
    }
    hash
}

fn hash_path_recursive(path: &Path, depth: usize, hash: &mut u64) {
    if depth > 4 {
        return;
    }
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    let secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    fnv_mix(hash, secs);
    fnv_mix(hash, meta.len());

    if meta.is_dir()
        && let Ok(entries) = fs::read_dir(path)
    {
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        // Keep bounded to most recent 30 subdirectories/files in sorted order (ISO dates sort newest last).
        let start = children.len().saturating_sub(30);
        for child in &children[start..] {
            hash_path_recursive(child, depth + 1, hash);
        }
    }
}

fn fnv_mix(hash: &mut u64, val: u64) {
    for b in val.to_le_bytes() {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DataSourceKind, ProviderQuota, QuotaWindow};
    use crate::provider::{ProviderContext, ProviderOutput, QuotaProvider};
    use chrono::Duration;

    struct StaticProvider {
        resets_at: DateTime<Utc>,
    }

    impl QuotaProvider for StaticProvider {
        fn id(&self) -> &'static str {
            "codex"
        }
        fn display_name(&self) -> &'static str {
            "Codex"
        }
        fn watch_paths(&self, _: &AppConfig) -> Vec<PathBuf> {
            Vec::new()
        }
        fn collect(&self, ctx: &ProviderContext<'_>) -> ProviderOutput {
            let win = QuotaWindow::from_used_percent(
                "codex:primary",
                "5 小时窗口",
                Some(300),
                40.0,
                Some(self.resets_at),
                ctx.now,
            );
            ProviderOutput {
                quota: ProviderQuota {
                    provider_id: "codex".to_string(),
                    display_name: "Codex".to_string(),
                    account_label: None,
                    plan_label: None,
                    source_kind: DataSourceKind::LiveLocalLog,
                    primary_remaining_percent: Some(win.remaining_percent),
                    windows: vec![win],
                    active_models: Vec::new(),
                    today_tokens: 0,
                    today_requests: 0,
                    updated_at: ctx.now,
                    status_note: None,
                    error: None,
                },
                usage_events: Vec::new(),
            }
        }
    }

    #[test]
    fn triggers_refresh_immediately_when_reset_deadline_passes() {
        let start = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let reset_at = start + Duration::seconds(10);

        let store = QuotaStore::open_in_memory().unwrap();
        let mut reg = ProviderRegistry::new();
        reg.register(Box::new(StaticProvider { resets_at: reset_at }));

        let mut controller = DashboardController::with_store_and_registry(
            store,
            reg,
            AppConfig {
                refresh_interval_secs: 60,
                ..Default::default()
            },
        );

        assert_eq!(
            controller.should_auto_refresh(start),
            Some(RefreshReason::Startup)
        );
        let (s1, _) = controller.refresh(RefreshReason::Startup, start).unwrap();
        assert_eq!(s1.headline_percent, Some(60.0));

        // 5 seconds later: still before reset and before 60s interval.
        assert_eq!(
            controller.should_auto_refresh(start + Duration::seconds(5)),
            None
        );

        // 11 seconds later: reset deadline crossed -> triggers ResetElapsed!
        assert_eq!(
            controller.should_auto_refresh(start + Duration::seconds(11)),
            Some(RefreshReason::ResetElapsed)
        );
        let (s2, _) = controller
            .refresh(RefreshReason::ResetElapsed, start + Duration::seconds(11))
            .unwrap();
        assert_eq!(s2.headline_percent, Some(100.0));
    }

    #[test]
    fn snapshot_recording_throttles_identical_reads_and_fires_on_change_or_heartbeat() {
        let start = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let reset_at = start + Duration::hours(2);

        let store = QuotaStore::open_in_memory().unwrap();
        let mut reg = ProviderRegistry::new();
        reg.register(Box::new(StaticProvider { resets_at: reset_at }));

        let mut controller = DashboardController::with_store_and_registry(
            store,
            reg,
            AppConfig::default(),
        );

        let (s1, _) = controller.refresh(RefreshReason::Startup, start).unwrap();
        assert!(should_record_snapshot(None, &s1, None, start));
        // Unchanged readings within 5 minutes skip redundant DB inserts.
        assert!(!should_record_snapshot(
            Some(&s1),
            &s1,
            Some(start),
            start + Duration::seconds(60)
        ));
        // After 5-minute heartbeat, record again.
        assert!(should_record_snapshot(
            Some(&s1),
            &s1,
            Some(start),
            start + Duration::seconds(300)
        ));
        // Any meaningful quota/usage change records immediately.
        let mut s_changed = s1.clone();
        s_changed.providers[0].today_tokens += 100;
        assert!(should_record_snapshot(
            Some(&s1),
            &s_changed,
            Some(start),
            start + Duration::seconds(10)
        ));
    }
}
