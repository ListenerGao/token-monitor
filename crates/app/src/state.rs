use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

use chrono::{DateTime, Duration, Utc};
use token_monitor_core::{
    AggregationMode, AppConfig, DashboardSummary, DataSourceKind, ManualCalibration,
    ProviderQuota, QuotaSeverity, QuotaWindow,
};
use rune::{TextEdit, Tray};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Overview,
    Settings,
}

#[derive(Debug, Clone)]
pub enum AppCommand {
    RefreshNow,
    SetAggregationMode(AggregationMode),
    ToggleNotifications,
    SaveAntigravityCalibration(ManualCalibration),
}

pub struct UiState {
    pub summary: DashboardSummary,
    pub now: DateTime<Utc>,
    pub active_tab: ActiveTab,
    pub is_refreshing: bool,
    pub notifications_enabled: bool,
    pub dark_override: Option<bool>,
    pub feedback_banner: Option<String>,
    pub tx: Option<Sender<AppCommand>>,
    pub tray: Arc<OnceLock<Tray>>,
    pub tray_highlighted: Arc<AtomicBool>,

    // Antigravity manual calibration form state.
    pub cal_remaining_input: TextEdit,
    pub cal_reset_hours_input: TextEdit,
    pub cal_cycle_minutes: u32,
    pub cal_budget_hint: Option<u64>,
}

impl UiState {
    pub fn new(config: &AppConfig, tx: Option<Sender<AppCommand>>) -> Self {
        let now = Utc::now();
        let existing_cal = config.calibration_for("antigravity");
        let rem_str = existing_cal
            .map(|c| format!("{:.0}", c.remaining_percent.clamp(0.0, 100.0)))
            .unwrap_or_else(|| "85".to_string());
        let reset_hours = existing_cal
            .map(|c| {
                let (eff, _) = c.effective_reset(now);
                (eff - now).num_minutes().max(15) as f64 / 60.0
            })
            .unwrap_or(5.0);
        let reset_str = if (reset_hours - reset_hours.round()).abs() < 0.05 {
            format!("{:.0}", reset_hours.round())
        } else {
            format!("{reset_hours:.1}")
        };

        Self {
            summary: DashboardSummary {
                headline_percent: None,
                aggregation_mode: config.aggregation_mode,
                severity: QuotaSeverity::Unknown,
                providers: Vec::new(),
                refreshed_at: now,
            },
            now,
            active_tab: ActiveTab::Overview,
            is_refreshing: false,
            notifications_enabled: config.notifications_enabled,
            dark_override: None,
            feedback_banner: None,
            tx,
            tray: Arc::new(OnceLock::new()),
            tray_highlighted: Arc::new(AtomicBool::new(false)),
            cal_remaining_input: TextEdit::new(&rem_str),
            cal_reset_hours_input: TextEdit::new(&reset_str),
            cal_cycle_minutes: existing_cal.map(|c| c.cycle_minutes).unwrap_or(300),
            cal_budget_hint: existing_cal
                .map(|c| c.token_budget_hint)
                .unwrap_or(Some(2_000_000)),
        }
    }

    pub fn send(&mut self, cmd: AppCommand) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    pub fn set_aggregation_mode(&mut self, mode: AggregationMode) {
        if self.tx.is_some() {
            // The worker publishes the mode together with its recalculated percentage.
            self.send(AppCommand::SetAggregationMode(mode));
        } else {
            // Preview scenes have no worker and aggregate their fixture data locally.
            let config = AppConfig { aggregation_mode: mode, ..AppConfig::default() };
            self.summary = token_monitor_core::aggregate_dashboard(
                std::mem::take(&mut self.summary.providers),
                &config,
                self.summary.refreshed_at,
            );
        }
    }

    pub fn apply_demo_scene(&mut self, dark: bool, warning_mode: bool, open_calibrate: bool) {
        let now = DateTime::parse_from_rfc3339("2026-12-01T07:20:00Z")
            .unwrap()
            .with_timezone(&Utc);
        self.now = now;
        self.dark_override = Some(dark);
        self.active_tab = if open_calibrate {
            ActiveTab::Settings
        } else {
            ActiveTab::Overview
        };
        self.is_refreshing = false;

        let (codex_5h_used, codex_7d_used, agy_rem) = if warning_mode {
            (88.0, 42.0, 14.0)
        } else {
            (30.0, 8.0, 82.0)
        };

        let codex = ProviderQuota {
            provider_id: "codex".to_string(),
            display_name: "Codex".to_string(),
            account_label: Some("de***v@gmail.com".to_string()),
            plan_label: Some("Plus 订阅".to_string()),
            source_kind: DataSourceKind::LiveLocalLog,
            primary_remaining_percent: Some(100.0 - codex_5h_used),
            windows: vec![
                QuotaWindow::from_used_percent(
                    "codex:primary",
                    "Codex 主池 · 5 小时窗口",
                    Some(300),
                    codex_5h_used,
                    Some(now + Duration::minutes(142)),
                    now,
                ),
                QuotaWindow::from_used_percent(
                    "codex:secondary",
                    "Codex 主池 · 周额度",
                    Some(10_080),
                    codex_7d_used,
                    Some(now + Duration::hours(118)),
                    now,
                ),
            ],
            active_models: vec!["gpt-6.2-sol".to_string(), "codex-auto-review".to_string()],
            today_tokens: 524_077,
            today_requests: 19,
            updated_at: now,
            status_note: Some("最近快照 12-01 07:16 UTC".to_string()),
            error: None,
        };

        let antigravity = ProviderQuota {
            provider_id: "antigravity".to_string(),
            display_name: "Antigravity".to_string(),
            account_label: Some("de***v@gmail.com".to_string()),
            plan_label: Some("AI Pro 订阅".to_string()),
            source_kind: DataSourceKind::LiveCli,
            primary_remaining_percent: Some(agy_rem),
            windows: vec![
                QuotaWindow {
                    id: "antigravity:gemini-5h".to_string(),
                    label: "Gemini · 5 小时窗口".to_string(),
                    window_minutes: Some(300),
                    remaining_percent: agy_rem,
                    used_percent: 100.0 - agy_rem,
                    resets_at: Some(now + Duration::minutes(210)),
                    reset_elapsed: false,
                    detail: None,
                },
                QuotaWindow {
                    id: "antigravity:gemini-weekly".to_string(),
                    label: "Gemini · 周额度".to_string(),
                    window_minutes: Some(10_080),
                    remaining_percent: if warning_mode { 55.0 } else { 89.0 },
                    used_percent: if warning_mode { 45.0 } else { 11.0 },
                    resets_at: Some(now + Duration::hours(166)),
                    reset_elapsed: false,
                    detail: None,
                },
                QuotaWindow {
                    id: "antigravity:3p-5h".to_string(),
                    label: "Claude / GPT · 5 小时窗口".to_string(),
                    window_minutes: Some(300),
                    remaining_percent: 100.0,
                    used_percent: 0.0,
                    resets_at: None,
                    reset_elapsed: false,
                    detail: Some("本周期未使用 · 满额".to_string()),
                },
                QuotaWindow {
                    id: "antigravity:3p-weekly".to_string(),
                    label: "Claude / GPT · 周额度".to_string(),
                    window_minutes: Some(10_080),
                    remaining_percent: 100.0,
                    used_percent: 0.0,
                    resets_at: None,
                    reset_elapsed: false,
                    detail: Some("本周期未使用 · 满额".to_string()),
                },
            ],
            active_models: vec!["gemini-4-neon-high".to_string()],
            today_tokens: 164_820,
            today_requests: 31,
            updated_at: now,
            status_note: Some("来自 agy /usage".to_string()),
            error: None,
        };

        let headline = ((100.0 - codex_5h_used) + agy_rem) / 2.0;
        let severity = if headline <= 5.0 {
            QuotaSeverity::Critical
        } else if headline <= 20.0 {
            QuotaSeverity::Warning
        } else {
            QuotaSeverity::Normal
        };

        self.summary = DashboardSummary {
            headline_percent: Some(headline),
            aggregation_mode: AggregationMode::Average,
            severity,
            providers: vec![codex, antigravity],
            refreshed_at: now,
        };
    }

    pub fn build_calibration_from_form(&self) -> Result<ManualCalibration, String> {
        let rem: f64 = self
            .cal_remaining_input
            .text
            .trim()
            .parse()
            .map_err(|_| "请输入 0--100 的剩余百分比数字".to_string())?;
        if !(0.0..=100.0).contains(&rem) {
            return Err("剩余百分比必须在 0 到 100 之间".to_string());
        }
        let reset_hours: f64 = self
            .cal_reset_hours_input
            .text
            .trim()
            .parse()
            .map_err(|_| "请输入有效的距重置小时数（如 5 或 2.5）".to_string())?;
        if reset_hours <= 0.0 || reset_hours > 24.0 * 31.0 {
            return Err("距重置小时数需在 0.1 到 744 小时之间".to_string());
        }
        let now = Utc::now();
        let reset_secs = (reset_hours * 3600.0).round() as i64;
        Ok(ManualCalibration {
            provider_id: "antigravity".to_string(),
            window_label: format_cycle_label(self.cal_cycle_minutes),
            remaining_percent: rem,
            calibrated_at: now,
            resets_at: now + Duration::seconds(reset_secs),
            cycle_minutes: self.cal_cycle_minutes,
            token_budget_hint: self.cal_budget_hint,
        })
    }
}

fn format_cycle_label(minutes: u32) -> String {
    match minutes {
        300 => "5 小时周期窗口".to_string(),
        1_440 => "24 小时周期窗口".to_string(),
        10_080 => "7 天周期窗口".to_string(),
        m => format!("{m} 分钟周期窗口"),
    }
}
