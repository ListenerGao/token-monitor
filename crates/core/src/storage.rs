use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, params};
use thiserror::Error;

use crate::model::{
    AppConfig, DailyUsageRow, DashboardSummary, ProjectUsageRow, UsageEvent,
};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("SQLite error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Returns the default macOS application data directory (`~/Library/Application Support/token-monitor`),
/// transparently migrating the legacy `model-quota-dashboard` directory on first launch when present.
pub fn default_app_data_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let base = PathBuf::from(home);
        #[cfg(target_os = "macos")]
        {
            let support = base.join("Library").join("Application Support");
            return resolve_data_dir_with_legacy(
                support.join("token-monitor"),
                support.join("model-quota-dashboard"),
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
            let cfg = base.join(".config");
            return resolve_data_dir_with_legacy(
                cfg.join("token-monitor"),
                cfg.join("model-quota-dashboard"),
            );
        }
    }
    resolve_data_dir_with_legacy(
        PathBuf::from(".token-monitor"),
        PathBuf::from(".model-quota-dashboard"),
    )
}

fn resolve_data_dir_with_legacy(new_dir: PathBuf, legacy_dir: PathBuf) -> PathBuf {
    if !new_dir.exists() && legacy_dir.is_dir() {
        if fs::rename(&legacy_dir, &new_dir).is_ok() {
            return new_dir;
        }
        return legacy_dir;
    }
    new_dir
}

/// Reserved credential store interface for future API-key providers (backed by macOS Keychain).
pub trait CredentialStore: Send + Sync {
    fn get_secret(&self, service: &str, account: &str) -> Result<Option<String>, String>;
    fn set_secret(&self, service: &str, account: &str, secret: &str) -> Result<(), String>;
    fn delete_secret(&self, service: &str, account: &str) -> Result<(), String>;
}

/// Local SQLite + JSON config persistence layer.
pub struct QuotaStore {
    conn: Connection,
    config_path: PathBuf,
}

impl QuotaStore {
    pub fn open_in_dir(dir: &Path) -> Result<Self, StorageError> {
        fs::create_dir_all(dir)?;
        let db_path = dir.join("quota.db");
        let config_path = dir.join("config.json");
        let conn = Connection::open(db_path)?;
        let store = Self { conn, config_path };
        store.migrate()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn,
            config_path: PathBuf::new(),
        };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<(), StorageError> {
        self.conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS schema_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS quota_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                recorded_at TEXT NOT NULL,
                provider_id TEXT NOT NULL,
                source_kind TEXT NOT NULL,
                primary_remaining_percent REAL,
                payload_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_quota_snapshots_provider_time
                ON quota_snapshots (provider_id, recorded_at);

            CREATE TABLE IF NOT EXISTS usage_events (
                event_uid TEXT PRIMARY KEY,
                timestamp TEXT NOT NULL,
                day_utc TEXT NOT NULL,
                provider_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                project_path TEXT,
                input_tokens INTEGER NOT NULL,
                output_tokens INTEGER NOT NULL,
                cache_tokens INTEGER NOT NULL,
                estimated_cost_usd REAL,
                source TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_usage_events_day_provider
                ON usage_events (day_utc, provider_id);
            CREATE INDEX IF NOT EXISTS idx_usage_events_project_time
                ON usage_events (project_path, timestamp);

            INSERT OR REPLACE INTO schema_meta (key, value) VALUES ('schema_version', '1');
            ",
        )?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<AppConfig, StorageError> {
        if self.config_path.as_os_str().is_empty() || !self.config_path.exists() {
            return Ok(AppConfig::default());
        }
        let raw = fs::read_to_string(&self.config_path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), StorageError> {
        if self.config_path.as_os_str().is_empty() {
            return Ok(());
        }
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(config)?;
        let tmp_path = self.config_path.with_extension("json.tmp");
        fs::write(&tmp_path, json)?;
        fs::rename(tmp_path, &self.config_path)?;
        Ok(())
    }

    pub fn record_snapshot(&self, summary: &DashboardSummary) -> Result<(), StorageError> {
        let recorded_at = summary.refreshed_at.to_rfc3339();
        for provider in &summary.providers {
            let source_kind = serde_json::to_string(&provider.source_kind)?;
            let payload_json = serde_json::to_string(provider)?;
            self.conn.execute(
                "INSERT INTO quota_snapshots (recorded_at, provider_id, source_kind, primary_remaining_percent, payload_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    recorded_at,
                    provider.provider_id,
                    source_kind,
                    provider.primary_remaining_percent,
                    payload_json,
                ],
            )?;
        }
        Ok(())
    }

    /// Inserts usage events idempotently via `event_uid` primary key.
    pub fn upsert_usage_events(&mut self, events: &[UsageEvent]) -> Result<usize, StorageError> {
        if events.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR IGNORE INTO usage_events (
                    event_uid, timestamp, day_utc, provider_id, model_id,
                    project_path, input_tokens, output_tokens, cache_tokens,
                    estimated_cost_usd, source
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            for ev in events {
                let ts = ev.timestamp.to_rfc3339();
                let day_utc = ev.timestamp.format("%Y-%m-%d").to_string();
                let changed = stmt.execute(params![
                    ev.event_uid,
                    ts,
                    day_utc,
                    ev.provider_id,
                    ev.model_id,
                    ev.project_path,
                    ev.input_tokens as i64,
                    ev.output_tokens as i64,
                    ev.cache_tokens as i64,
                    ev.estimated_cost_usd,
                    ev.source,
                ])?;
                inserted += changed;
            }
        }
        tx.commit()?;
        Ok(inserted)
    }

    /// Reserved query hook: daily token & estimated cost breakdown over the last `days` days.
    pub fn daily_usage_summary(
        &self,
        now: DateTime<Utc>,
        days: i64,
    ) -> Result<Vec<DailyUsageRow>, StorageError> {
        let cutoff = (now - Duration::days(days.max(1)))
            .format("%Y-%m-%d")
            .to_string();
        let mut stmt = self.conn.prepare(
            "SELECT day_utc, provider_id,
                    SUM(input_tokens), SUM(output_tokens), SUM(cache_tokens),
                    COUNT(*), COALESCE(SUM(estimated_cost_usd), 0.0)
             FROM usage_events
             WHERE day_utc >= ?1
             GROUP BY day_utc, provider_id
             ORDER BY day_utc DESC, provider_id ASC",
        )?;
        let rows = stmt.query_map(params![cutoff], |row| {
            Ok(DailyUsageRow {
                day_utc: row.get(0)?,
                provider_id: row.get(1)?,
                input_tokens: row.get::<_, i64>(2)?.max(0) as u64,
                output_tokens: row.get::<_, i64>(3)?.max(0) as u64,
                cache_tokens: row.get::<_, i64>(4)?.max(0) as u64,
                requests: row.get::<_, i64>(5)?.max(0) as u64,
                estimated_cost_usd: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Reserved query hook: per-project token & estimated cost breakdown over the last `days` days.
    pub fn project_usage_summary(
        &self,
        now: DateTime<Utc>,
        days: i64,
    ) -> Result<Vec<ProjectUsageRow>, StorageError> {
        let cutoff = (now - Duration::days(days.max(1))).to_rfc3339();
        let mut stmt = self.conn.prepare(
            "SELECT COALESCE(project_path, '(未记录目录)'), provider_id,
                    SUM(input_tokens), SUM(output_tokens), SUM(cache_tokens),
                    COUNT(*), COALESCE(SUM(estimated_cost_usd), 0.0)
             FROM usage_events
             WHERE timestamp >= ?1
             GROUP BY COALESCE(project_path, '(未记录目录)'), provider_id
             ORDER BY (SUM(input_tokens) + SUM(output_tokens)) DESC",
        )?;
        let rows = stmt.query_map(params![cutoff], |row| {
            Ok(ProjectUsageRow {
                project_path: row.get(0)?,
                provider_id: row.get(1)?,
                input_tokens: row.get::<_, i64>(2)?.max(0) as u64,
                output_tokens: row.get::<_, i64>(3)?.max(0) as u64,
                cache_tokens: row.get::<_, i64>(4)?.max(0) as u64,
                requests: row.get::<_, i64>(5)?.max(0) as u64,
                estimated_cost_usd: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn snapshot_count(&self) -> Result<i64, StorageError> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM quota_snapshots", [], |r| r.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregator::aggregate_dashboard;
    use crate::model::{DataSourceKind, ProviderQuota};
    use tempfile::TempDir;

    #[test]
    fn sqlite_persists_snapshots_and_deduplicates_usage_events() {
        let dir = TempDir::new().unwrap();
        let mut store = QuotaStore::open_in_dir(dir.path()).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-01T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let cfg = AppConfig::default();
        store.save_config(&cfg).unwrap();
        assert_eq!(store.load_config().unwrap(), cfg);

        let provider = ProviderQuota {
            provider_id: "codex".to_string(),
            display_name: "Codex".to_string(),
            account_label: Some("de***v@example.com".to_string()),
            plan_label: Some("Plus".to_string()),
            source_kind: DataSourceKind::LiveLocalLog,
            primary_remaining_percent: Some(72.0),
            windows: Vec::new(),
            active_models: vec!["gpt-6.2-sol".to_string()],
            today_tokens: 1000,
            today_requests: 2,
            updated_at: now,
            status_note: None,
            error: None,
        };
        let summary = aggregate_dashboard(vec![provider], &cfg, now);
        store.record_snapshot(&summary).unwrap();
        assert_eq!(store.snapshot_count().unwrap(), 1);

        let ev = UsageEvent {
            event_uid: "codex:session1:10".to_string(),
            timestamp: now,
            provider_id: "codex".to_string(),
            model_id: "gpt-6.2-sol".to_string(),
            project_path: Some("/tmp/my-repo".to_string()),
            input_tokens: 800,
            output_tokens: 200,
            cache_tokens: 400,
            estimated_cost_usd: Some(0.02),
            source: "codex_rollout_jsonl".to_string(),
        };
        assert_eq!(store.upsert_usage_events(&[ev.clone()]).unwrap(), 1);
        // Re-inserting the same UID is a no-op.
        assert_eq!(store.upsert_usage_events(&[ev]).unwrap(), 0);

        let daily = store.daily_usage_summary(now, 7).unwrap();
        assert_eq!(daily.len(), 1);
        assert_eq!(daily[0].input_tokens, 800);
        assert_eq!(daily[0].requests, 1);

        let by_proj = store.project_usage_summary(now, 7).unwrap();
        assert_eq!(by_proj.len(), 1);
        assert_eq!(by_proj[0].project_path, "/tmp/my-repo");
    }

    #[test]
    fn migrates_legacy_data_dir_when_new_dir_is_absent() {
        let root = TempDir::new().unwrap();
        let legacy = root.path().join("model-quota-dashboard");
        let current = root.path().join("token-monitor");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("config.json"), "{}").unwrap();

        let resolved = resolve_data_dir_with_legacy(current.clone(), legacy.clone());
        assert_eq!(resolved, current);
        assert!(current.join("config.json").is_file());
        assert!(!legacy.exists());
    }
}
