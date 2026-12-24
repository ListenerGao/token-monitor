use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration as StdDuration, Instant, SystemTime};

use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

use crate::model::{
    AppConfig, DataSourceKind, ProviderQuota, QuotaWindow, UsageEvent, format_tokens,
    is_displayable_model_id, rank_active_models,
};
use crate::provider::{ProviderContext, ProviderOutput, QuotaProvider};

const MAX_CONVERSATIONS: usize = 60;
const LOOKBACK_DAYS: i64 = 14;
/// Minimum interval between automatic `agy` CLI probes to avoid excess overhead.
const CLI_CACHE_TTL_SECS: i64 = 180;
/// Upper bound for a single non-interactive `agy usage --json` subprocess probe.
const CLI_PROBE_TIMEOUT_SECS: u64 = 25;

#[cfg(windows)]
const NULL_LOG_PATH: &str = "NUL";
#[cfg(not(windows))]
const NULL_LOG_PATH: &str = "/dev/null";

#[derive(Debug, Clone)]
struct CachedCliUsage {
    fetched_at: DateTime<Utc>,
    windows: Vec<QuotaWindow>,
}

/// Subscription quota adapter for Antigravity:
/// 1. Primary source: official `agy --log-file /dev/null usage --json` non-interactive subcommand
///    (avoids PTY sessions, CLI log spam, and interactive OAuth browser popups during network drops).
/// 2. Local transcript tracking: `~/.gemini/antigravity-cli/brain/*/.system_generated/logs/transcript.jsonl`
/// 3. Fallback when CLI is unavailable: manual calibration + local session tracking.
pub struct AntigravityProvider {
    cli_cache: Mutex<Option<CachedCliUsage>>,
}

impl AntigravityProvider {
    pub fn new() -> Self {
        Self {
            cli_cache: Mutex::new(None),
        }
    }

    pub fn resolve_brain_dirs(config: &AppConfig) -> Vec<PathBuf> {
        if !config.antigravity_brain_dirs.is_empty() {
            return config.antigravity_brain_dirs.clone();
        }
        let Ok(home) = std::env::var("HOME") else {
            return Vec::new();
        };
        let base = PathBuf::from(home).join(".gemini");
        vec![
            base.join("antigravity-cli").join("brain"),
            base.join("antigravity").join("brain"),
        ]
    }

    /// Resolves the `agy` binary even when launched as a macOS `.app` bundle with minimal `PATH`.
    pub fn resolve_agy_binary(config: &AppConfig) -> Option<PathBuf> {
        if let Some(p) = &config.agy_binary_path
            && p.is_file()
        {
            return Some(p.clone());
        }
        let mut candidates = Vec::new();
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join(".local/bin/agy"));
            candidates.push(h.join("bin/agy"));
        }
        candidates.push(PathBuf::from("/opt/homebrew/bin/agy"));
        candidates.push(PathBuf::from("/usr/local/bin/agy"));

        for path in candidates {
            if path.is_file() {
                return Some(path);
            }
        }
        // Fallback to PATH lookup.
        Some(PathBuf::from("agy"))
    }

    fn fetch_or_use_cached_cli(
        &self,
        ctx: &ProviderContext<'_>,
    ) -> Result<Option<CachedCliUsage>, String> {
        if ctx.config.disable_agy_cli {
            return Ok(None);
        }

        // Check existing cache first.
        let cached = self
            .cli_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        let cache_fresh = cached
            .as_ref()
            .is_some_and(|c| (ctx.now - c.fetched_at).num_seconds() < CLI_CACHE_TTL_SECS);

        if !ctx.allow_cli_probe || (!ctx.force_cli_probe && cache_fresh) {
            return Ok(cached.map(|mut c| {
                c.windows = recompute_windows_for_now(&c.windows, ctx.now);
                c
            }));
        }

        let Some(agy_bin) = Self::resolve_agy_binary(ctx.config) else {
            return Ok(cached.map(|mut c| {
                c.windows = recompute_windows_for_now(&c.windows, ctx.now);
                c
            }));
        };

        match invoke_agy_usage_cli(&agy_bin, ctx.now) {
            Ok(windows) if !windows.is_empty() => {
                let entry = CachedCliUsage {
                    fetched_at: ctx.now,
                    windows,
                };
                *self.cli_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry.clone());
                Ok(Some(entry))
            }
            Ok(_) => Ok(cached.map(|mut c| {
                c.windows = recompute_windows_for_now(&c.windows, ctx.now);
                c
            })),
            Err(err) => {
                if let Some(mut c) = cached {
                    c.windows = recompute_windows_for_now(&c.windows, ctx.now);
                    Ok(Some(c))
                } else {
                    Err(err)
                }
            }
        }
    }
}

impl Default for AntigravityProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl QuotaProvider for AntigravityProvider {
    fn id(&self) -> &'static str {
        "antigravity"
    }

    fn display_name(&self) -> &'static str {
        "Antigravity"
    }

    fn watch_paths(&self, config: &AppConfig) -> Vec<PathBuf> {
        Self::resolve_brain_dirs(config)
            .into_iter()
            .filter(|p| p.is_dir())
            .collect()
    }

    fn collect(&self, ctx: &ProviderContext<'_>) -> ProviderOutput {
        let brain_dirs = Self::resolve_brain_dirs(ctx.config);
        let transcript_files = collect_recent_transcripts(&brain_dirs, MAX_CONVERSATIONS);

        let mut model_stats: BTreeMap<String, (u64, DateTime<Utc>)> = BTreeMap::new();
        let mut usage_events: Vec<UsageEvent> = Vec::new();
        let mut today_tokens: u64 = 0;
        let mut today_requests: u64 = 0;
        let today_date = ctx.now.date_naive();
        let lookback_cutoff = ctx.now - Duration::days(LOOKBACK_DAYS);

        for (conv_id, path, mtime) in transcript_files {
            if mtime < lookback_cutoff {
                continue;
            }
            parse_antigravity_transcript(
                &conv_id,
                &path,
                today_date,
                &mut model_stats,
                &mut usage_events,
                &mut today_tokens,
                &mut today_requests,
            );
        }

        // 1. Prefer live official `agy` CLI output whenever available.
        let cli_error = match self.fetch_or_use_cached_cli(ctx) {
            Ok(Some(live)) => {
                let primary_remaining_percent = live
                    .windows
                    .iter()
                    .map(|w| w.remaining_percent)
                    .reduce(f64::min);
                let status_note = Some(format!(
                    "来自 agy CLI · 同步于 {} · 今日 {} 次 ({} tokens)",
                    live.fetched_at.format("%H:%M UTC"),
                    today_requests,
                    format_tokens(today_tokens)
                ));
                return ProviderOutput {
                    quota: ProviderQuota {
                        provider_id: self.id().to_string(),
                        display_name: self.display_name().to_string(),
                        account_label: None,
                        plan_label: Some("订阅套餐".to_string()),
                        source_kind: DataSourceKind::LiveCli,
                        primary_remaining_percent,
                        windows: live.windows,
                        active_models: rank_active_models(&model_stats),
                        today_tokens,
                        today_requests,
                        updated_at: ctx.now,
                        status_note,
                        error: None,
                    },
                    usage_events,
                };
            }
            Ok(None) => None,
            Err(err) => Some(err),
        };

        // 2. Fallback to manual calibration + local session tracking if configured.
        let Some(cal) = ctx.config.calibration_for(self.id()) else {
            let note = if let Some(err) = &cli_error {
                format!("agy usage 暂不可用（{err}），可点击「校准」手动设置")
            } else if !ctx.allow_cli_probe {
                format!(
                    "正在通过 agy usage 获取实时额度...（今日已追踪 {} 次 · {} tokens）",
                    today_requests,
                    format_tokens(today_tokens)
                )
            } else if today_requests > 0 {
                format!(
                    "已追踪今日 {} 次对话 ({} tokens)，请先校准剩余额度",
                    today_requests,
                    format_tokens(today_tokens)
                )
            } else {
                "点击「刷新」同步 agy usage，或点「校准」手动设置".to_string()
            };
            return ProviderOutput {
                quota: ProviderQuota {
                    provider_id: self.id().to_string(),
                    display_name: self.display_name().to_string(),
                    account_label: None,
                    plan_label: Some("订阅套餐".to_string()),
                    source_kind: DataSourceKind::Offline,
                    primary_remaining_percent: None,
                    windows: Vec::new(),
                    active_models: rank_active_models(&model_stats),
                    today_tokens,
                    today_requests,
                    updated_at: ctx.now,
                    status_note: Some(note),
                    error: cli_error,
                },
                usage_events,
            };
        };

        let (effective_reset, rolled_over) = cal.effective_reset(ctx.now);
        let cycle_duration = Duration::minutes(i64::from(cal.cycle_minutes.max(15)));
        let burn_since = if rolled_over {
            effective_reset - cycle_duration
        } else {
            cal.calibrated_at
        };
        let baseline_remaining = if rolled_over {
            100.0
        } else {
            cal.remaining_percent.clamp(0.0, 100.0)
        };

        let mut post_cal_tokens: u64 = 0;
        let mut post_cal_requests: u64 = 0;
        for ev in &usage_events {
            if ev.timestamp >= burn_since {
                post_cal_tokens = post_cal_tokens
                    .saturating_add(ev.input_tokens)
                    .saturating_add(ev.output_tokens);
                post_cal_requests = post_cal_requests.saturating_add(1);
            }
        }

        let estimated_drop = match cal.token_budget_hint {
            Some(budget) if budget > 0 => (post_cal_tokens as f64 / budget as f64) * 100.0,
            _ => 0.0,
        };
        let remaining_percent = (baseline_remaining - estimated_drop).clamp(0.0, 100.0);
        let used_percent = (100.0 - remaining_percent).clamp(0.0, 100.0);

        let detail = if rolled_over {
            format!(
                "已自动进入新周期 · 本周期 {} 次 ({} tokens)",
                post_cal_requests,
                format_tokens(post_cal_tokens)
            )
        } else if post_cal_requests > 0 {
            format!(
                "校准后已追踪 {} 次 ({} tokens)",
                post_cal_requests,
                format_tokens(post_cal_tokens)
            )
        } else {
            format!(
                "基准校准于 {}",
                cal.calibrated_at.format("%m-%d %H:%M UTC")
            )
        };

        let window = QuotaWindow {
            id: "antigravity:cycle".to_string(),
            label: cal.window_label.clone(),
            window_minutes: Some(cal.cycle_minutes),
            remaining_percent,
            used_percent,
            resets_at: Some(effective_reset),
            reset_elapsed: false,
            detail: Some(detail),
        };

        let status_note = Some(format!(
            "手动校准 + 本地会话追踪 · 今日 {} 次 ({} tokens)",
            today_requests,
            format_tokens(today_tokens)
        ));

        ProviderOutput {
            quota: ProviderQuota {
                provider_id: self.id().to_string(),
                display_name: self.display_name().to_string(),
                account_label: None,
                plan_label: Some("订阅套餐".to_string()),
                source_kind: DataSourceKind::CalibratedTracked,
                primary_remaining_percent: Some(remaining_percent),
                windows: vec![window],
                active_models: rank_active_models(&model_stats),
                today_tokens,
                today_requests,
                updated_at: ctx.now,
                status_note,
                error: cli_error,
            },
            usage_events,
        }
    }
}

fn build_agy_quota_window(
    bucket_id: &str,
    label: String,
    window_minutes: Option<u32>,
    remaining_frac: f64,
    raw_reset: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> QuotaWindow {
    let remaining_pct = (remaining_frac * 100.0).clamp(0.0, 100.0);
    // Antigravity omits `reset_time` or returns Unix epoch `1970-01-01T00:00:00Z` when a bucket is untouched.
    let is_unused_epoch = raw_reset.is_some_and(|dt| dt.timestamp() <= 0);
    let is_unused_bucket = is_unused_epoch || (raw_reset.is_none() && remaining_pct >= 100.0);
    let resets_at = if is_unused_epoch { None } else { raw_reset };
    let reset_elapsed = resets_at.is_some_and(|dt| dt <= now);

    let (eff_remaining, eff_used) = if reset_elapsed {
        (100.0, 0.0)
    } else {
        (remaining_pct, (100.0 - remaining_pct).clamp(0.0, 100.0))
    };

    let detail = if is_unused_bucket {
        Some("本周期未使用 · 满额".to_string())
    } else if reset_elapsed {
        Some("窗口已重置，待下次同步".to_string())
    } else {
        None
    };

    QuotaWindow {
        id: format!("antigravity:{bucket_id}"),
        label,
        window_minutes,
        remaining_percent: eff_remaining,
        used_percent: eff_used,
        resets_at,
        reset_elapsed,
        detail,
    }
}

fn invoke_agy_usage_cli(agy_bin: &Path, now: DateTime<Utc>) -> Result<Vec<QuotaWindow>, String> {
    invoke_agy_usage_cli_with_timeout(
        agy_bin,
        now,
        StdDuration::from_secs(CLI_PROBE_TIMEOUT_SECS),
    )
}

fn invoke_agy_usage_cli_with_timeout(
    agy_bin: &Path,
    now: DateTime<Utc>,
    timeout: StdDuration,
) -> Result<Vec<QuotaWindow>, String> {
    let mut child = Command::new(agy_bin)
        .args(["--log-file", NULL_LOG_PATH, "usage", "--json"])
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("无法执行 agy: {e}"))?;

    let stdout_handle = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!("agy usage 查询超时（{}s）", timeout.as_secs()));
                }
                std::thread::sleep(StdDuration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("等待 agy 退出失败: {e}"));
            }
        }
    }?;

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success() {
        let stderr_preview = String::from_utf8_lossy(&stderr_bytes);
        let trimmed = stderr_preview.trim();
        if trimmed.is_empty() {
            return Err(format!("agy 退出码 {:?}", status.code()));
        }
        return Err(format!("agy 退出码 {:?}: {trimmed}", status.code()));
    }

    let stdout = String::from_utf8_lossy(&stdout_bytes);
    parse_agy_usage_json(&stdout, now)
}

/// Parses structured JSON output from `agy usage --json`.
pub fn parse_agy_usage_json(raw: &str, now: DateTime<Utc>) -> Result<Vec<QuotaWindow>, String> {
    // Handle any leading diagnostic lines before the JSON object.
    let json_slice = raw
        .find('{')
        .map(|i| &raw[i..])
        .ok_or_else(|| "agy 输出中未找到 JSON".to_string())?;
    let val: Value =
        serde_json::from_str(json_slice).map_err(|e| format!("JSON 解析失败: {e}"))?;

    let groups = val
        .get("command")
        .and_then(|c| c.get("data"))
        .and_then(|d| d.get("groups"))
        .and_then(Value::as_array)
        .ok_or_else(|| "agy /usage JSON 缺少 command.data.groups".to_string())?;

    let mut windows = Vec::new();
    for group in groups {
        let group_name = group
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Antigravity");
        let short_group = shorten_agy_group_name(group_name);
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };

        // Sort 5h before weekly within each group so the more urgent window appears first.
        let mut group_windows: Vec<(u8, QuotaWindow)> = Vec::new();
        for bucket in buckets {
            let id = bucket
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("bucket")
                .to_string();
            let window_key = bucket.get("window").and_then(Value::as_str).unwrap_or("");
            let Some(remaining_frac) = bucket.get("remaining_fraction").and_then(Value::as_f64)
            else {
                continue;
            };
            let (window_label, window_minutes, sort_rank) = match window_key {
                "5h" => ("5 小时窗口", Some(300_u32), 0_u8),
                "weekly" => ("周额度", Some(10_080_u32), 1_u8),
                "daily" => ("日额度", Some(1_440_u32), 0_u8),
                other if !other.is_empty() => (other, None, 2_u8),
                _ => ("周期额度", None, 2_u8),
            };
            let raw_reset = bucket
                .get("reset_time")
                .and_then(Value::as_str)
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.with_timezone(&Utc));

            let win = build_agy_quota_window(
                &id,
                format!("{short_group} · {window_label}"),
                window_minutes,
                remaining_frac,
                raw_reset,
                now,
            );
            group_windows.push((sort_rank, win));
        }

        group_windows.sort_by_key(|(rank, _)| *rank);
        windows.extend(group_windows.into_iter().map(|(_, w)| w));
    }

    Ok(windows)
}

fn recompute_windows_for_now(windows: &[QuotaWindow], now: DateTime<Utc>) -> Vec<QuotaWindow> {
    windows
        .iter()
        .cloned()
        .map(|mut w| {
            if let Some(resets_at) = w.resets_at
                && resets_at <= now
            {
                w.reset_elapsed = true;
                w.remaining_percent = 100.0;
                w.used_percent = 0.0;
                w.detail = Some("窗口已重置，待下次同步".to_string());
            }
            w
        })
        .collect()
}

fn shorten_agy_group_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("gemini") {
        "Gemini".to_string()
    } else if lower.contains("claude") && lower.contains("gpt") {
        "Claude / GPT".to_string()
    } else {
        name.to_string()
    }
}

fn collect_recent_transcripts(
    brain_dirs: &[PathBuf],
    limit: usize,
) -> Vec<(String, PathBuf, DateTime<Utc>)> {
    let mut found = Vec::new();
    for brain_dir in brain_dirs {
        let Ok(entries) = fs::read_dir(brain_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let conv_dir = entry.path();
            if !conv_dir.is_dir() {
                continue;
            }
            let conv_id = entry.file_name().to_string_lossy().to_string();
            let transcript = conv_dir
                .join(".system_generated")
                .join("logs")
                .join("transcript.jsonl");
            if let Ok(meta) = fs::metadata(&transcript) {
                let mtime = meta
                    .modified()
                    .ok()
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(|| DateTime::<Utc>::from(SystemTime::UNIX_EPOCH));
                found.push((conv_id, transcript, mtime));
            }
        }
    }
    found.sort_by(|a, b| b.2.cmp(&a.2));
    found.truncate(limit);
    found
}

fn parse_antigravity_transcript(
    conv_id: &str,
    path: &Path,
    today_date: chrono::NaiveDate,
    model_stats: &mut BTreeMap<String, (u64, DateTime<Utc>)>,
    usage_events: &mut Vec<UsageEvent>,
    today_tokens: &mut u64,
    today_requests: &mut u64,
) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let reader = BufReader::new(file);
    for (idx, line_res) in reader.lines().enumerate() {
        let Ok(line) = line_res else {
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if val.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE") {
            continue;
        }
        let Some(ts) = val
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.with_timezone(&Utc))
        else {
            continue;
        };
        let model = val
            .get("model")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("antigravity-unknown")
            .to_string();
        if is_displayable_model_id(&model) {
            model_stats
                .entry(model.clone())
                .and_modify(|(count, last_seen)| {
                    *count = count.saturating_add(1);
                    if ts > *last_seen {
                        *last_seen = ts;
                    }
                })
                .or_insert((1, ts));
        }

        let input_tokens = val.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
        let output_tokens = val.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
        let cache_tokens = val
            .get("cache_read_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let step_index = val
            .get("step_index")
            .and_then(Value::as_u64)
            .unwrap_or((idx + 1) as u64);

        if ts.date_naive() == today_date {
            *today_tokens = today_tokens
                .saturating_add(input_tokens)
                .saturating_add(output_tokens);
            *today_requests = today_requests.saturating_add(1);
        }

        usage_events.push(UsageEvent {
            event_uid: format!("antigravity:{conv_id}:{step_index}"),
            timestamp: ts,
            provider_id: "antigravity".to_string(),
            model_id: model,
            project_path: None,
            input_tokens,
            output_tokens,
            cache_tokens,
            estimated_cost_usd: None,
            source: "antigravity_transcript_jsonl".to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ManualCalibration;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn parses_official_agy_usage_json_with_epoch_and_omitted_unused_buckets() {
        let sample = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.8927,"reset_time":"2026-12-08T06:33:22Z"},{"id":"gemini-5h","window":"5h","remaining_fraction":0.6158,"reset_time":"2026-12-01T11:33:22Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":1},{"id":"3p-5h","window":"5h","remaining_fraction":1,"reset_time":"1970-01-01T00:00:00Z"}]}]}}}"#;
        let now = DateTime::parse_from_rfc3339("2026-12-01T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let windows = parse_agy_usage_json(sample, now).unwrap();
        assert_eq!(windows.len(), 4);
        // 5h comes before weekly inside each group.
        assert_eq!(windows[0].label, "Gemini · 5 小时窗口");
        assert!((windows[0].remaining_percent - 61.58).abs() < 0.01);
        assert!(windows[0].resets_at.is_some());

        assert_eq!(windows[1].label, "Gemini · 周额度");
        assert!((windows[1].remaining_percent - 89.27).abs() < 0.01);

        // Both 1970 epoch and omitted reset_time on full buckets are treated as unused.
        assert_eq!(windows[2].label, "Claude / GPT · 5 小时窗口");
        assert_eq!(windows[2].remaining_percent, 100.0);
        assert_eq!(windows[2].resets_at, None);
        assert!(!windows[2].reset_elapsed);
        assert_eq!(windows[2].detail.as_deref(), Some("本周期未使用 · 满额"));

        assert_eq!(windows[3].label, "Claude / GPT · 周额度");
        assert_eq!(windows[3].remaining_percent, 100.0);
        assert_eq!(windows[3].resets_at, None);
        assert!(!windows[3].reset_elapsed);
        assert_eq!(windows[3].detail.as_deref(), Some("本周期未使用 · 满额"));

        assert!(parse_agy_usage_json("not-json", now).is_err());
        assert!(parse_agy_usage_json(r#"{"status":"SUCCESS"}"#, now).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn invoke_agy_usage_cli_passes_non_interactive_flags_and_handles_failures() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        let now = DateTime::parse_from_rfc3339("2026-12-01T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let write_script = |name: &str, body: &str| {
            let path = dir.path().join(name);
            fs::write(&path, body).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };

        // 1. Normal path: verifies exact CLI args (`--log-file /dev/null usage --json`) and env var.
        let ok_script = write_script(
            "agy-ok.sh",
            r#"#!/bin/sh
if [ "$1" != "--log-file" ] || [ "$2" != "/dev/null" ] || [ "$3" != "usage" ] || [ "$4" != "--json" ]; then
  echo "unexpected args: $*" >&2
  exit 2
fi
if [ "$AGY_CLI_DISABLE_AUTO_UPDATE" != "true" ]; then
  echo "missing AGY_CLI_DISABLE_AUTO_UPDATE" >&2
  exit 3
fi
printf '%s\n' '{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.75,"reset_time":"2026-12-01T11:00:00Z"}]}]}}}'
"#,
        );
        let windows =
            invoke_agy_usage_cli_with_timeout(&ok_script, now, StdDuration::from_secs(5)).unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].label, "Gemini · 5 小时窗口");
        assert!((windows[0].remaining_percent - 75.0).abs() < 0.01);

        // 2. Non-zero exit path surfaces stderr reason without panicking.
        let fail_script = write_script(
            "agy-fail.sh",
            "#!/bin/sh\necho 'not authenticated' >&2\nexit 1\n",
        );
        let err =
            invoke_agy_usage_cli_with_timeout(&fail_script, now, StdDuration::from_secs(5))
                .unwrap_err();
        assert!(err.contains("not authenticated"), "unexpected err: {err}");

        // 3. Timeout path terminates stalled subprocess cleanly.
        let hang_script = write_script("agy-hang.sh", "#!/bin/sh\nsleep 5\n");
        let start = Instant::now();
        let err =
            invoke_agy_usage_cli_with_timeout(&hang_script, now, StdDuration::from_millis(200))
                .unwrap_err();
        assert!(err.contains("超时"), "unexpected err: {err}");
        assert!(start.elapsed() < StdDuration::from_secs(2));
    }

    #[test]
    fn tracks_local_transcripts_and_applies_manual_calibration() {
        let dir = TempDir::new().unwrap();
        let logs = dir.path().join("conv-1/.system_generated/logs");
        fs::create_dir_all(&logs).unwrap();
        let mut f = File::create(logs.join("transcript.jsonl")).unwrap();
        writeln!(
            f,
            r#"{{"type":"PLANNER_RESPONSE","created_at":"2026-12-01T08:30:00Z","model":"gemini-4-neon-high","input_tokens":80000,"output_tokens":20000,"cache_read_tokens":5000,"step_index":1}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"PLANNER_RESPONSE","created_at":"2026-12-01T09:15:00Z","model":"gemini-4-neon-high","input_tokens":150000,"output_tokens":50000,"cache_read_tokens":0,"step_index":2}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"PLANNER_RESPONSE","created_at":"2026-12-01T09:20:00Z","model":"MODEL_PLACEHOLDER_M532","input_tokens":2000,"output_tokens":500,"cache_read_tokens":0,"step_index":3}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"PLANNER_RESPONSE","created_at":"2026-12-01T09:25:00Z","model":"","input_tokens":500,"output_tokens":0,"cache_read_tokens":0,"step_index":4}}"#
        )
        .unwrap();

        let cal_time = DateTime::parse_from_rfc3339("2026-12-01T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let now = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let mut cfg = AppConfig {
            antigravity_brain_dirs: vec![dir.path().to_path_buf()],
            disable_agy_cli: true,
            ..Default::default()
        };
        cfg.upsert_calibration(ManualCalibration {
            provider_id: "antigravity".to_string(),
            window_label: "5 小时配额".to_string(),
            remaining_percent: 80.0,
            calibrated_at: cal_time,
            resets_at: cal_time + Duration::hours(5),
            cycle_minutes: 300,
            token_budget_hint: Some(2_000_000),
        });

        let out = AntigravityProvider::new().collect(&ProviderContext {
            now,
            config: &cfg,
            allow_cli_probe: false,
            force_cli_probe: false,
        });
        assert_eq!(out.quota.source_kind, DataSourceKind::CalibratedTracked);
        assert_eq!(out.quota.active_models, vec!["gemini-4-neon-high".to_string()]);
        assert!((out.quota.primary_remaining_percent.unwrap() - 69.85).abs() < 0.01);
        assert_eq!(out.quota.today_tokens, 303_000);
        assert_eq!(out.quota.today_requests, 4);
        assert_eq!(out.usage_events.len(), 4);
    }

    #[test]
    fn uncalibrated_antigravity_prompts_calibration_without_fake_percent() {
        let dir = TempDir::new().unwrap();
        let cfg = AppConfig {
            antigravity_brain_dirs: vec![dir.path().to_path_buf()],
            disable_agy_cli: true,
            ..Default::default()
        };
        let out = AntigravityProvider::new().collect(&ProviderContext {
            now: Utc::now(),
            config: &cfg,
            allow_cli_probe: true,
            force_cli_probe: false,
        });
        assert_eq!(out.quota.source_kind, DataSourceKind::Offline);
        assert_eq!(out.quota.primary_remaining_percent, None);
    }
}
