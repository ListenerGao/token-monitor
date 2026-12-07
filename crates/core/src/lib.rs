//! Core domain models, pluggable quota providers, SQLite storage, aggregation, and scheduler.

pub mod aggregator;
pub mod model;
pub mod provider;
pub mod providers;
pub mod scheduler;
pub mod storage;

pub use aggregator::{AlertEvent, AlertTracker, aggregate_dashboard};
pub use model::{
    AggregationMode, AppConfig, DailyUsageRow, DashboardSummary, DataSourceKind,
    ManualCalibration, ProjectUsageRow, ProviderQuota, QuotaBottleneck, QuotaSeverity, QuotaWindow,
    UsageEvent, format_countdown, format_tokens, mask_account_label,
};
pub use provider::{ProviderContext, ProviderOutput, ProviderRegistry, QuotaProvider};
pub use scheduler::{DashboardController, RefreshReason};
pub use storage::{CredentialStore, QuotaStore, StorageError, default_app_data_dir};
