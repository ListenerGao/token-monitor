use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration as StdDuration, SystemTime};

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::Value;

use crate::model::{
    AppConfig, DataSourceKind, ProviderQuota, QuotaWindow, UsageEvent, is_displayable_model_id,
    mask_account_label, rank_active_models,
};
use crate::provider::{ProviderContext, ProviderOutput, QuotaProvider};

const MAX_SESSION_FILES: usize = 40;
const LOOKBACK_DAYS: i64 = 14;
const CLI_CACHE_TTL_SECS: i64 = 180;

#[derive(Debug, Clone)]
struct CachedCodexCli {
    fetched_at: DateTime<Utc>,
    account_label: Option<String>,
    plan_label: Option<String>,
    buckets: BTreeMap<String, RateLimitBucket>,
}

/// Subscription quota adapter for OpenAI Codex CLI:
/// 1. Primary source: official `codex app-server` JSON-RPC `account/rateLimits/read` (live backend
///    rate limits, zero tokens consumed, cached for 180s).
/// 2. Local session tracking + offline fallback: `~/.codex/sessions/**/*.jsonl`.
pub struct CodexProvider {
    cli_cache: Mutex<Option<CachedCodexCli>>,
}

impl CodexProvider {
    pub fn new() -> Self {
        Self {
            cli_cache: Mutex::new(None),
        }
    }

    pub fn resolve_sessions_dir(config: &AppConfig) -> Option<PathBuf> {
        if let Some(dir) = &config.codex_sessions_dir {
            return Some(dir.clone());
        }
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".codex").join("sessions"))
    }

    /// Resolves the `codex` binary even when launched as a macOS `.app` bundle with minimal `PATH`.
    pub fn resolve_codex_binary(config: &AppConfig) -> Option<PathBuf> {
        if let Some(p) = &config.codex_binary_path
            && p.is_file()
        {
            return Some(p.clone());
        }
        let mut candidates = vec![
            PathBuf::from("/opt/homebrew/bin/codex"),
            PathBuf::from("/usr/local/bin/codex"),
        ];
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(home);
            candidates.push(h.join(".local/bin/codex"));
            candidates.push(h.join(".npm-global/bin/codex"));
        }
        for path in candidates {
            if path.is_file() {
                return Some(path);
            }
        }
        Some(PathBuf::from("codex"))
    }

    fn fetch_or_use_cached_cli(
        &self,
        ctx: &ProviderContext<'_>,
    ) -> Option<CachedCodexCli> {
        if ctx.config.disable_codex_cli {
            return None;
        }

        let cached = self
            .cli_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();

        let cache_fresh = cached
            .as_ref()
            .is_some_and(|c| (ctx.now - c.fetched_at).num_seconds() < CLI_CACHE_TTL_SECS);

        if !ctx.allow_cli_probe || (!ctx.force_cli_probe && cache_fresh) {
            return cached;
        }

        let codex_bin = Self::resolve_codex_binary(ctx.config)?;
        match invoke_codex_rate_limits_rpc(&codex_bin, ctx.now) {
            Ok((account_label, plan_label, buckets)) if !buckets.is_empty() => {
                let entry = CachedCodexCli {
                    fetched_at: ctx.now,
                    account_label,
                    plan_label,
                    buckets,
                };
                *self.cli_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry.clone());
                Some(entry)
            }
            _ => cached,
        }
    }
}

impl Default for CodexProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RateLimitBucket {
    pub(crate) limit_id: String,
    pub(crate) limit_name: Option<String>,
    pub(crate) plan_type: Option<String>,
    pub(crate) observed_at: DateTime<Utc>,
    pub(crate) primary: Option<RawWindow>,
    pub(crate) secondary: Option<RawWindow>,
}

#[derive(Debug, Clone)]
pub(crate) struct RawWindow {
    pub(crate) used_percent: f64,
    pub(crate) window_minutes: Option<u32>,
    pub(crate) resets_at: Option<DateTime<Utc>>,
}

impl QuotaProvider for CodexProvider {
    fn id(&self) -> &'static str {
        "codex"
    }

    fn display_name(&self) -> &'static str {
        "Codex"
    }

    fn watch_paths(&self, config: &AppConfig) -> Vec<PathBuf> {
        Self::resolve_sessions_dir(config).into_iter().collect()
    }

    fn collect(&self, ctx: &ProviderContext<'_>) -> ProviderOutput {
        // Always scan local rollout logs for today's token/project usage events and offline fallback.
        let mut log_buckets: BTreeMap<String, RateLimitBucket> = BTreeMap::new();
        let mut model_stats: BTreeMap<String, (u64, DateTime<Utc>)> = BTreeMap::new();
        let mut usage_events: Vec<UsageEvent> = Vec::new();
        let mut today_tokens: u64 = 0;
        let mut today_requests: u64 = 0;
        let today_start = ctx.now.date_naive();
        let lookback_cutoff = ctx.now - Duration::days(LOOKBACK_DAYS);

        if let Some(root) = Self::resolve_sessions_dir(ctx.config)
            && root.is_dir()
        {
            let files = collect_recent_jsonl_files(&root, MAX_SESSION_FILES);
            for (file_path, file_mtime) in files {
                if file_mtime < lookback_cutoff && !log_buckets.is_empty() {
                    continue;
                }
                let rel_path = file_path
                    .strip_prefix(&root)
                    .unwrap_or(&file_path)
                    .to_string_lossy()
                    .to_string();
                parse_codex_session_file(
                    &file_path,
                    &rel_path,
                    file_mtime,
                    today_start,
                    &mut log_buckets,
                    &mut model_stats,
                    &mut usage_events,
                    &mut today_tokens,
                    &mut today_requests,
                );
            }
        }

        // Prefer live official `codex app-server` rate limits when available.
        let cli_live = self.fetch_or_use_cached_cli(ctx);
        let (source_kind, active_buckets, account_label, plan_override, status_note) =
            if let Some(live) = cli_live {
                let note = Some(format!(
                    "来自 codex /usage (app-server) · 同步于 {}",
                    live.fetched_at.format("%H:%M UTC")
                ));
                (
                    DataSourceKind::LiveCli,
                    live.buckets,
                    live.account_label,
                    live.plan_label,
                    note,
                )
            } else if !log_buckets.is_empty() {
                let note = log_buckets
                    .values()
                    .map(|b| b.observed_at)
                    .max()
                    .map(|ts| format!("最近本地快照 {}", ts.format("%m-%d %H:%M UTC")));
                (DataSourceKind::LiveLocalLog, log_buckets, None, None, note)
            } else {
                return ProviderOutput {
                    quota: ProviderQuota {
                        provider_id: self.id().to_string(),
                        display_name: self.display_name().to_string(),
                        account_label: None,
                        plan_label: None,
                        source_kind: DataSourceKind::Offline,
                        primary_remaining_percent: None,
                        windows: Vec::new(),
                        active_models: rank_active_models(&model_stats),
                        today_tokens,
                        today_requests,
                        updated_at: ctx.now,
                        status_note: Some(
                            "未获取到 Codex 额度（请确认已登录 codex CLI）".to_string(),
                        ),
                        error: None,
                    },
                    usage_events,
                };
            };

        let mut plan_label = plan_override;
        let mut windows: Vec<QuotaWindow> = Vec::new();
        let multiple_buckets = active_buckets.len() > 1;

        for bucket in active_buckets.values() {
            if plan_label.is_none() {
                plan_label = bucket.plan_type.as_deref().map(format_plan_label);
            }
            let prefix = bucket_display_prefix(&bucket.limit_id, bucket.limit_name.as_deref());

            if let Some(raw) = &bucket.primary {
                let win_name = format_window_span(raw.window_minutes, "主窗口");
                let label = if multiple_buckets {
                    format!("{prefix} · {win_name}")
                } else {
                    win_name
                };
                let mut w = QuotaWindow::from_used_percent(
                    format!("{}:primary", bucket.limit_id),
                    label,
                    raw.window_minutes,
                    raw.used_percent,
                    raw.resets_at,
                    ctx.now,
                );
                if w.reset_elapsed {
                    w.detail = Some("窗口已重置，待新请求刷新".to_string());
                }
                windows.push(w);
            }

            if let Some(raw) = &bucket.secondary {
                let win_name = format_window_span(raw.window_minutes, "周额度");
                let label = if multiple_buckets {
                    format!("{prefix} · {win_name}")
                } else {
                    win_name
                };
                let mut w = QuotaWindow::from_used_percent(
                    format!("{}:secondary", bucket.limit_id),
                    label,
                    raw.window_minutes,
                    raw.used_percent,
                    raw.resets_at,
                    ctx.now,
                );
                if w.reset_elapsed {
                    w.detail = Some("窗口已重置，待新请求刷新".to_string());
                }
                windows.push(w);
            }
        }

        let primary_remaining_percent = windows
            .iter()
            .filter(|w| w.id.starts_with("codex:"))
            .map(|w| w.remaining_percent)
            .reduce(f64::min)
            .or_else(|| {
                windows
                    .iter()
                    .map(|w| w.remaining_percent)
                    .reduce(f64::min)
            });

        ProviderOutput {
            quota: ProviderQuota {
                provider_id: self.id().to_string(),
                display_name: self.display_name().to_string(),
                account_label,
                plan_label,
                source_kind,
                primary_remaining_percent,
                windows,
                active_models: rank_active_models(&model_stats),
                today_tokens,
                today_requests,
                updated_at: ctx.now,
                status_note,
                error: None,
            },
            usage_events,
        }
    }
}

type CodexRpcResult = (Option<String>, Option<String>, BTreeMap<String, RateLimitBucket>);

fn invoke_codex_rate_limits_rpc(
    codex_bin: &Path,
    now: DateTime<Utc>,
) -> Result<CodexRpcResult, String> {
    let mut child = Command::new(codex_bin)
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法启动 codex app-server: {e}"))?;

    // Keep `stdin` open until the JSON-RPC responses arrive; closing stdin sends EOF and
    // causes `codex app-server` to exit before completing the network request.
    let mut stdin_guard = child.stdin.take();
    if let Some(stdin) = stdin_guard.as_mut() {
        let requests = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"token-monitor","version":"0.1.0"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"account/read","params":{"refreshToken":false}}"#,
            "\n"
        );
        let _ = stdin.write_all(requests.as_bytes());
        let _ = stdin.flush();
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 codex app-server stdout".to_string())?;

    let (tx, rx) = std::sync::mpsc::channel::<(i64, String)>();
    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        let mut saw_limits = false;
        let mut saw_account = false;
        for line in reader.lines().take(64) {
            let Ok(line) = line else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed)
                && let Some(id) = val.get("id").and_then(Value::as_i64)
                && matches!(id, 2 | 3)
            {
                let _ = tx.send((id, trimmed.to_string()));
                if id == 2 {
                    saw_limits = true;
                } else {
                    saw_account = true;
                }
                if saw_limits && saw_account {
                    return;
                }
            }
        }
    });

    let deadline = std::time::Instant::now() + StdDuration::from_secs(15);
    let mut raw_limits: Option<String> = None;
    let mut raw_account: Option<String> = None;
    loop {
        let wait = if raw_limits.is_some() {
            StdDuration::from_millis(1_500)
                .min(deadline.saturating_duration_since(std::time::Instant::now()))
        } else {
            deadline.saturating_duration_since(std::time::Instant::now())
        };
        if wait.is_zero() {
            break;
        }
        match rx.recv_timeout(wait) {
            Ok((2, body)) => raw_limits = Some(body),
            Ok((3, body)) => raw_account = Some(body),
            Ok(_) => {}
            Err(_) => break,
        }
        if raw_limits.is_some() && raw_account.is_some() {
            break;
        }
    }

    drop(stdin_guard);
    let _ = child.kill();
    let _ = child.wait();

    let limits_json = raw_limits.ok_or_else(|| "codex app-server 未返回 rateLimits 响应".to_string())?;
    let (limits_plan, buckets) = parse_codex_app_server_response(&limits_json, now)?;
    let (account_label, account_plan) = raw_account
        .as_deref()
        .map(parse_codex_account_response)
        .unwrap_or((None, None));
    Ok((account_label, account_plan.or(limits_plan), buckets))
}

/// Parses a JSON-RPC `account/read` response from `codex app-server`, returning
/// `(masked_account_label, formatted_plan_label)`.
pub(crate) fn parse_codex_account_response(raw: &str) -> (Option<String>, Option<String>) {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return (None, None);
    };
    let Some(account) = val
        .get("result")
        .and_then(|r| r.get("account"))
        .and_then(Value::as_object)
    else {
        return (None, None);
    };

    let acc_type = account.get("type").and_then(Value::as_str).unwrap_or("");
    match acc_type {
        "chatgpt" => {
            let email_or_ws = account
                .get("email")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    account
                        .get("workspaceName")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                });
            let masked = email_or_ws
                .map(mask_account_label)
                .filter(|s| !s.is_empty());
            let plan = account
                .get("planType")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
                .map(format_plan_label);
            (masked, plan)
        }
        "apiKey" => (Some("API Key".to_string()), Some("API 按量".to_string())),
        "amazonBedrock" => (Some("Bedrock".to_string()), None),
        "gcp" => (Some("Vertex AI".to_string()), None),
        _ => (None, None),
    }
}

/// Parses a JSON-RPC `account/rateLimits/read` response from `codex app-server`.
pub(crate) fn parse_codex_app_server_response(
    raw: &str,
    now: DateTime<Utc>,
) -> Result<(Option<String>, BTreeMap<String, RateLimitBucket>), String> {
    let val: Value = serde_json::from_str(raw).map_err(|e| format!("JSON 解析失败: {e}"))?;
    let result = val
        .get("result")
        .ok_or_else(|| "codex RPC 响应缺少 result 字段".to_string())?;

    let mut buckets = BTreeMap::new();
    let mut plan_label = None;

    if let Some(by_id) = result.get("rateLimitsByLimitId").and_then(Value::as_object) {
        for (key, snap) in by_id {
            if let Some(bucket) = parse_camel_snapshot(snap, Some(key.as_str()), now) {
                if plan_label.is_none() {
                    plan_label = bucket.plan_type.as_deref().map(format_plan_label);
                }
                buckets.insert(bucket.limit_id.clone(), bucket);
            }
        }
    }

    if buckets.is_empty()
        && let Some(snap) = result.get("rateLimits")
        && let Some(bucket) = parse_camel_snapshot(snap, None, now)
    {
        plan_label = bucket.plan_type.as_deref().map(format_plan_label);
        buckets.insert(bucket.limit_id.clone(), bucket);
    }

    if buckets.is_empty() {
        return Err("codex RPC 响应未包含有效限额窗口".to_string());
    }

    Ok((plan_label, buckets))
}

fn parse_camel_snapshot(
    val: &Value,
    fallback_id: Option<&str>,
    now: DateTime<Utc>,
) -> Option<RateLimitBucket> {
    let obj = val.as_object()?;
    let primary = obj.get("primary").and_then(parse_raw_window);
    let secondary = obj.get("secondary").and_then(parse_raw_window);
    if primary.is_none() && secondary.is_none() {
        return None;
    }
    let limit_id = obj
        .get("limitId")
        .or_else(|| obj.get("limit_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or(fallback_id)
        .unwrap_or("codex")
        .to_string();
    let limit_name = obj
        .get("limitName")
        .or_else(|| obj.get("limit_name"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let plan_type = obj
        .get("planType")
        .or_else(|| obj.get("plan_type"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    Some(RateLimitBucket {
        limit_id,
        limit_name,
        plan_type,
        observed_at: now,
        primary,
        secondary,
    })
}

#[allow(clippy::too_many_arguments)]
fn parse_codex_session_file(
    file_path: &Path,
    rel_path: &str,
    fallback_ts: DateTime<Utc>,
    today_date: chrono::NaiveDate,
    buckets: &mut BTreeMap<String, RateLimitBucket>,
    model_stats: &mut BTreeMap<String, (u64, DateTime<Utc>)>,
    usage_events: &mut Vec<UsageEvent>,
    today_tokens: &mut u64,
    today_requests: &mut u64,
) {
    let Ok(file) = File::open(file_path) else {
        return;
    };
    let reader = BufReader::new(file);
    let mut current_cwd: Option<String> = None;
    let mut current_model: Option<String> = None;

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
        let Some(rec_type) = val.get("type").and_then(Value::as_str) else {
            continue;
        };
        let payload = val.get("payload").unwrap_or(&Value::Null);

        match rec_type {
            "session_meta" => {
                if let Some(cwd) = payload.get("cwd").and_then(Value::as_str)
                    && !cwd.is_empty()
                {
                    current_cwd = Some(cwd.to_string());
                }
            }
            "turn_context" => {
                if let Some(cwd) = payload.get("cwd").and_then(Value::as_str)
                    && !cwd.is_empty()
                {
                    current_cwd = Some(cwd.to_string());
                }
                if let Some(model) = payload.get("model").and_then(Value::as_str)
                    && !model.is_empty()
                {
                    current_model = Some(model.to_string());
                    if is_displayable_model_id(model) {
                        let ts = val
                            .get("timestamp")
                            .and_then(Value::as_str)
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|dt| dt.with_timezone(&Utc))
                            .unwrap_or(fallback_ts);
                        model_stats
                            .entry(model.to_string())
                            .and_modify(|(count, last_seen)| {
                                *count = count.saturating_add(1);
                                if ts > *last_seen {
                                    *last_seen = ts;
                                }
                            })
                            .or_insert((1, ts));
                    }
                }
            }
            "event_msg" => {
                if payload.get("type").and_then(Value::as_str) != Some("token_count") {
                    continue;
                }
                let ts = val
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.with_timezone(&Utc))
                    .unwrap_or(fallback_ts);

                if let Some(rl) = payload.get("rate_limits")
                    && let Some(bucket) = parse_camel_snapshot(rl, None, ts)
                {
                    let should_replace = buckets
                        .get(&bucket.limit_id)
                        .is_none_or(|prev| ts >= prev.observed_at);
                    if should_replace {
                        buckets.insert(bucket.limit_id.clone(), bucket);
                    }
                }

                if let Some(last_usage) = payload
                    .get("info")
                    .and_then(|i| i.get("last_token_usage"))
                    .and_then(Value::as_object)
                {
                    let input_tokens = last_usage
                        .get("input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let output_tokens = last_usage
                        .get("output_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let cache_tokens = last_usage
                        .get("cached_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    if input_tokens > 0 || output_tokens > 0 {
                        if ts.date_naive() == today_date {
                            *today_tokens = today_tokens
                                .saturating_add(input_tokens)
                                .saturating_add(output_tokens);
                            *today_requests = today_requests.saturating_add(1);
                        }
                        usage_events.push(UsageEvent {
                            event_uid: format!("codex:{rel_path}:{}", idx + 1),
                            timestamp: ts,
                            provider_id: "codex".to_string(),
                            model_id: current_model
                                .clone()
                                .unwrap_or_else(|| "codex-unknown".to_string()),
                            project_path: current_cwd.clone(),
                            input_tokens,
                            output_tokens,
                            cache_tokens,
                            estimated_cost_usd: None,
                            source: "codex_rollout_jsonl".to_string(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_raw_window(val: &Value) -> Option<RawWindow> {
    let obj = val.as_object()?;
    let used_percent = obj
        .get("usedPercent")
        .or_else(|| obj.get("used_percent"))
        .and_then(Value::as_f64)?;
    let window_minutes = obj
        .get("windowDurationMins")
        .or_else(|| obj.get("window_minutes"))
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let resets_at = obj
        .get("resetsAt")
        .or_else(|| obj.get("resets_at"))
        .and_then(Value::as_i64)
        .and_then(|secs| Utc.timestamp_opt(secs, 0).single());
    Some(RawWindow {
        used_percent,
        window_minutes,
        resets_at,
    })
}

fn collect_recent_jsonl_files(root: &Path, limit: usize) -> Vec<(PathBuf, DateTime<Utc>)> {
    let mut found = Vec::new();
    walk_jsonl(root, &mut found);
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found.truncate(limit);
    found
}

fn walk_jsonl(dir: &Path, out: &mut Vec<(PathBuf, DateTime<Utc>)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_jsonl(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(|| DateTime::<Utc>::from(SystemTime::UNIX_EPOCH));
            out.push((path, mtime));
        }
    }
}

fn format_window_span(minutes: Option<u32>, fallback: &str) -> String {
    match minutes {
        Some(m) if m == 300 => "5 小时窗口".to_string(),
        Some(m) if m == 10_080 => "周额度".to_string(),
        Some(m) if m == 1_440 => "日额度".to_string(),
        Some(m) if m % 1_440 == 0 => format!("{} 天窗口", m / 1_440),
        Some(m) if m % 60 == 0 => format!("{} 小时窗口", m / 60),
        Some(m) => format!("{m} 分钟窗口"),
        None => fallback.to_string(),
    }
}

fn bucket_display_prefix(limit_id: &str, limit_name: Option<&str>) -> String {
    if let Some(name) = limit_name.filter(|s| !s.is_empty()) {
        return name.to_string();
    }
    match limit_id {
        "codex" => "Codex 主池".to_string(),
        "premium" => "Premium 池".to_string(),
        other => other.to_string(),
    }
}

fn format_plan_label(plan: &str) -> String {
    match plan.to_ascii_lowercase().as_str() {
        "free" => "Free 订阅".to_string(),
        "go" => "Go 订阅".to_string(),
        "plus" => "Plus 订阅".to_string(),
        "pro" => "Pro 订阅".to_string(),
        "prolite" => "Pro Lite 订阅".to_string(),
        "promax" => "Pro Max 订阅".to_string(),
        "team" => "Team 订阅".to_string(),
        "business" | "self_serve_business_prolite" | "self_serve_business_usage_based" => {
            "Business 订阅".to_string()
        }
        "enterprise" | "ent26" | "enterprise_cbp_automation" | "enterprise_cbp_usage_based" => {
            "Enterprise 订阅".to_string()
        }
        "edu" => "Edu 订阅".to_string(),
        "edu_plus" => "Edu Plus 订阅".to_string(),
        "edu_pro" => "Edu Pro 订阅".to_string(),
        other => format!("{other} 订阅"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn parses_official_codex_app_server_rpc_response() {
        let now = DateTime::parse_from_rfc3339("2026-12-01T08:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let rpc = r#"{"id":2,"result":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":0,"windowDurationMins":300,"resetsAt":1796130760},"secondary":{"usedPercent":11,"windowDurationMins":10080,"resetsAt":1796634882},"planType":"plus"},"rateLimitsByLimitId":{"codex":{"limitId":"codex","primary":{"usedPercent":0,"windowDurationMins":300,"resetsAt":1796130760},"secondary":{"usedPercent":11,"windowDurationMins":10080,"resetsAt":1796634882},"planType":"plus"}}}}"#;

        let (plan, buckets) = parse_codex_app_server_response(rpc, now).unwrap();
        assert_eq!(plan.as_deref(), Some("Plus 订阅"));
        let codex = buckets.get("codex").unwrap();
        assert_eq!(codex.primary.as_ref().unwrap().used_percent, 0.0);
        assert_eq!(codex.primary.as_ref().unwrap().window_minutes, Some(300));
        assert_eq!(codex.secondary.as_ref().unwrap().used_percent, 11.0);
        assert_eq!(codex.secondary.as_ref().unwrap().window_minutes, Some(10_080));
    }

    #[test]
    fn parses_codex_account_response_and_masks_email() {
        let chatgpt = r#"{"id":3,"result":{"account":{"type":"chatgpt","email":"hnthgys@gmail.com","planType":"plus","workspaceName":null},"requiresOpenaiAuth":true}}"#;
        let (acc, plan) = parse_codex_account_response(chatgpt);
        assert_eq!(acc.as_deref(), Some("hn***s@gmail.com"));
        assert_eq!(plan.as_deref(), Some("Plus 订阅"));

        let team_ws = r#"{"id":3,"result":{"account":{"type":"chatgpt","email":null,"planType":"business","workspaceName":"AcmeCorp"},"requiresOpenaiAuth":true}}"#;
        let (acc, plan) = parse_codex_account_response(team_ws);
        assert_eq!(acc.as_deref(), Some("Ac***p"));
        assert_eq!(plan.as_deref(), Some("Business 订阅"));

        let api_key = r#"{"id":3,"result":{"account":{"type":"apiKey"},"requiresOpenaiAuth":true}}"#;
        let (acc, plan) = parse_codex_account_response(api_key);
        assert_eq!(acc.as_deref(), Some("API Key"));
        assert_eq!(plan.as_deref(), Some("API 按量"));

        assert_eq!(parse_codex_account_response("not-json"), (None, None));
    }

    #[test]
    fn parses_multiple_codex_buckets_and_usage_events() {
        let dir = TempDir::new().unwrap();
        let day_dir = dir.path().join("2026/12/01");
        fs::create_dir_all(&day_dir).unwrap();
        let session = day_dir.join("rollout-test.jsonl");

        let now = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let reset_5h = (now + Duration::hours(2)).timestamp();
        let reset_7d = (now + Duration::days(4)).timestamp();
        let reset_past = (now - Duration::minutes(10)).timestamp();

        let mut f = File::create(&session).unwrap();
        writeln!(f, "not-valid-json-should-be-skipped").unwrap();
        writeln!(
            f,
            r#"{{"type":"session_meta","timestamp":"2026-12-01T09:00:00Z","payload":{{"cwd":"/Users/dev/demo-project"}}}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"turn_context","timestamp":"2026-12-01T09:05:00Z","payload":{{"model":"gpt-6.2-sol","cwd":"/Users/dev/demo-project"}}}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"event_msg","timestamp":"2026-12-01T09:10:00Z","payload":{{"type":"token_count","info":{{"last_token_usage":{{"input_tokens":1200,"cached_input_tokens":300,"output_tokens":400}}}},"rate_limits":{{"limit_id":"codex","plan_type":"plus","primary":{{"used_percent":30.0,"window_minutes":300,"resets_at":{reset_5h}}},"secondary":{{"used_percent":12.0,"window_minutes":10080,"resets_at":{reset_7d}}}}}}}}}"#
        )
        .unwrap();
        writeln!(
            f,
            r#"{{"type":"event_msg","timestamp":"2026-12-01T09:12:00Z","payload":{{"type":"token_count","info":{{"last_token_usage":{{"input_tokens":500,"cached_input_tokens":0,"output_tokens":100}}}},"rate_limits":{{"limit_id":"premium","plan_type":"plus","primary":{{"used_percent":85.0,"window_minutes":300,"resets_at":{reset_past}}}}}}}}}"#
        )
        .unwrap();

        let cfg = AppConfig {
            codex_sessions_dir: Some(dir.path().to_path_buf()),
            disable_codex_cli: true,
            ..Default::default()
        };
        let provider = CodexProvider::new();
        let out = provider.collect(&ProviderContext {
            now,
            config: &cfg,
            allow_cli_probe: false,
            force_cli_probe: false,
        });

        assert_eq!(out.quota.source_kind, DataSourceKind::LiveLocalLog);
        assert_eq!(out.quota.plan_label.as_deref(), Some("Plus 订阅"));
        assert_eq!(out.quota.primary_remaining_percent, Some(70.0));
        assert_eq!(out.quota.windows.len(), 3);
        let prem = out
            .quota
            .windows
            .iter()
            .find(|w| w.id == "premium:primary")
            .unwrap();
        assert!(prem.reset_elapsed);
        assert_eq!(prem.remaining_percent, 100.0);

        assert_eq!(out.quota.today_tokens, 2200);
        assert_eq!(out.quota.today_requests, 2);
        assert_eq!(out.usage_events.len(), 2);
        assert_eq!(
            out.usage_events[0].project_path.as_deref(),
            Some("/Users/dev/demo-project")
        );
    }

    #[test]
    fn missing_sessions_dir_degrades_gracefully() {
        let dir = TempDir::new().unwrap();
        let cfg = AppConfig {
            codex_sessions_dir: Some(dir.path().join("does-not-exist")),
            disable_codex_cli: true,
            ..Default::default()
        };
        let out = CodexProvider::new().collect(&ProviderContext {
            now: Utc::now(),
            config: &cfg,
            allow_cli_probe: false,
            force_cli_probe: false,
        });
        assert_eq!(out.quota.source_kind, DataSourceKind::Offline);
        assert_eq!(out.quota.primary_remaining_percent, None);
    }
}
