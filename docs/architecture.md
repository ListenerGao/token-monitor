# 架构与数据源设计

## 1. 分层架构

项目采用 Rust Cargo Workspace，严格隔离核心逻辑与 GUI 展示：

- **`crates/core`（`token-monitor-core`）**：纯业务逻辑，不依赖 Rune 或任何图形库，包含领域模型、插件化 `QuotaProvider` Trait、Codex / Antigravity 适配器、SQLite 持久化、菜单栏聚合器与刷新调度器。
- **`crates/app`（`token-monitor-app`）**：基于 `anomalyco/rune` 的 macOS 原生菜单栏常驻应用，负责 `NSStatusBar` 托盘图标/标题、点击定位无边框毛玻璃弹窗、设置与手动校准表单，以及低额度系统通知。

## 2. 数据源分级策略

| 级别 | 枚举值 | 含义 | 当前实现 |
| --- | --- | --- | --- |
| L1 | `LiveCli` / `LiveApi` | 官方公开 CLI 状态命令 / RPC 或用量接口 | **Codex**：优先通过官方 `codex app-server` JSON-RPC `account/rateLimits/read` + `account/read` 实时获取 5 小时与周额度、脱敏账号与订阅套餐（零 Token 消耗、180 秒缓存）；**Antigravity**：通过官方非交互子命令 `agy --log-file /dev/null usage --json`（附带 `AGY_CLI_DISABLE_AUTO_UPDATE=true` 与 25 秒超时强杀，180 秒缓存）读取 Gemini / Claude / GPT 4 个配额窗口，不拉起 PTY、不写入 `cli-*.log`，合盖暗唤醒断网时不触发交互式 OAuth 浏览器弹窗；展示与落盘均仅保留脱敏账号；后期接入 OpenRouter / DeepSeek API |
| L2 | `LiveLocalLog` | 官方工具本地合法落盘会话日志 | **Codex** 扫描 `~/.codex/sessions/**/*.jsonl` 提取项目路径与 Token（离线时兼作额度兜底）；**Antigravity** 扫描本地 `transcript.jsonl` 统计 Token |
| L3 | `CalibratedTracked` | 手动周期校准 + 本地会话活动追踪 | **Antigravity 离线兜底**：当 `agy` 不可用时，回退至手动校准剩余与重置时间 + 本地会话追踪 |
| -- | `Offline` | 尚未发现本地日志或尚未完成首次校准 | 明确展示引导提示，绝不伪造百分比 |

## 3. 扩展口子设计

### 3.1 新增模型适配器

只需在 `crates/core/src/providers/` 下新增一个实现 `QuotaProvider` Trait 的结构体，并在 `ProviderRegistry::with_default_providers()` 注册即可：

- `id()` / `display_name()`：声明唯一 ID 与显示名称
- `watch_paths(config)`：声明需要监听 mtime 变化的本地路径（纯 API 型返回空列表）
- `collect(ctx)`：返回标准 `ProviderQuota` 与本次发现的 `Vec<UsageEvent>`

后期接入需要 API Key 的平台时，通过 `storage::CredentialStore` Trait 对接 macOS Keychain，密钥绝不写入 `config.json` 或 SQLite。

### 3.2 按天 / 按项目 Token 与费用复盘口子

本地 SQLite（`~/Library/Application Support/token-monitor/quota.db`，首次启动自动平滑迁移旧版 `model-quota-dashboard` 目录）已内置两张核心表及聚合查询接口：

- `quota_snapshots`：按状态变化即写 + 5 分钟心跳节流落盘额度快照，支撑后续历史趋势图并控制数据库体积
- `usage_events`：以确定性 `event_uid` 去重落盘每次请求的 `timestamp`、`day_utc`、`provider_id`、`model_id`、`project_path`、`input_tokens`、`output_tokens`、`cache_tokens`、`estimated_cost_usd`
- 已提供 `QuotaStore::daily_usage_summary(now, days)` 与 `QuotaStore::project_usage_summary(now, days)`，后续新增复盘面板时可直接消费
