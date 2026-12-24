<p align="center">
  <img src="assets/AppIcon-1024.png" alt="Token Monitor" width="128"/>
</p>

<h1 align="center">Token Monitor</h1>

<p align="center"><a href="#快速上手"><strong>快速上手</strong></a> &nbsp;·&nbsp; <a href="#看看效果">看看效果</a> &nbsp;·&nbsp; <a href="#日常使用">使用说明</a> &nbsp;·&nbsp; <a href="#常见问题">常见问题</a> &nbsp;·&nbsp; <a href="docs/architecture.md">架构设计</a> &nbsp;·&nbsp; <a href="ROADMAP.md">进度</a></p>

<p align="center">
  <img src="https://img.shields.io/badge/macOS-14%2B-2753c8?style=flat-square&logo=apple&logoColor=white&labelColor=161b22" alt="macOS 14+"/>
  <img src="https://img.shields.io/badge/Rust-Rune%20UI-1f6f63?style=flat-square&logo=rust&logoColor=white&labelColor=161b22" alt="Rust + Rune"/>
  <img src="https://img.shields.io/badge/privacy-local--only-3fb950?style=flat-square&labelColor=161b22" alt="privacy: local-only"/>
  <img src="https://img.shields.io/badge/license-MIT-8b949e?style=flat-square&labelColor=161b22" alt="MIT License"/>
</p>

<br/>

<p align="center"><strong>开源 · MIT · 只读官方 CLI 与本机日志，凭据与对话内容不出本机</strong></p>
<h3 align="center">Mac 菜单栏上的 AI 模型额度与 Token 监控看板：今日消耗、各窗口已用比例和重置倒计时，点一下就能看清。</h3>
<p align="center">无 Dock 图标常驻顶部菜单栏，自动汇聚 Codex 与 Antigravity 订阅套餐的实时配额和今日 Token 用量。不抓取 Cookie、不绕过认证、不上传数据，离线也能自动回退到本地日志与手动校准。</p>
<p align="center">维护者：<strong>ListenerGao</strong>。</p>

> [!IMPORTANT]
> 需要 **macOS 14 或更高版本**，目前提供从源码本地编译并打包为 `Token Monitor.app` 的安装方式，需本机已安装 Rust 工具链与 Xcode Command Line Tools。实时额度采集依赖已登录的官方 CLI（`codex` / `agy`）；未安装或离线时会自动回退到本地日志或手动校准。

<br/>

## 它是什么

**Token Monitor** 是一个基于 Rust 与 [Rune](https://github.com/anomalyco/rune) 构建的 macOS 原生菜单栏监控工具：把分散在不同 AI 编程工具里的订阅额度、重置倒计时与今日 Token 消耗收敛到一个轻量毛玻璃面板里。

平时它只作为一枚开放仪表盘图标安静驻留在屏幕顶部菜单栏（无 Dock 图标）；额度充裕时自适应系统明暗配色，任意平台进入低额度预警或告急时自动变色提醒，点一下图标即可展开全局明细。

## 你能得到什么

- **菜单栏纯图标常驻**：不占用宝贵的菜单栏宽度，开放仪表盘亮弧与指针按最高负载窗口的已用比例顺时针推进，悬停即可查看「今日 Token + 最紧迫窗口」摘要；任意平台已用 ≥ 80%（剩余 ≤ 20%）自动变琥珀橙，≥ 95%（剩余 ≤ 5%）变红并推送系统通知。
- **今日用量主卡，拒绝失真平均值**：顶部深海主卡聚焦唯一可跨平台累加的「今日总消耗 Token」与「今日请求 / 最近重置倒计时」，底栏状态行直接点出最高已用平台与预警窗口，避免高额度平台掩盖限流风险。
- **Codex 订阅实时采集**：优先直连官方 `codex app-server` 获取 5 小时 / 周额度、精确重置倒计时、脱敏账号与订阅档位（零 Token 消耗），离线自动回退至 `~/.codex/sessions` 本地会话日志。
- **Antigravity 订阅实时采集**：通过官方非交互子命令 `agy --log-file /dev/null usage --json` 实时读取 Gemini / Claude / GPT 4 个配额窗口（25 秒超时控制、零 `cli-*.log` 堆积，合盖暗唤醒断网时绝不误弹浏览器登录页），离线自动回退手动校准。
- **本机落盘与扩展预留**：通过 `QuotaProvider` Trait 可插拔接入更多模型；本地 SQLite 同步记录 `quota_snapshots` 与 `usage_events`，为后续按天 / 按项目的 Token 与费用复盘打好底层。

## 看看效果

**菜单栏毛玻璃看板（左：浅色模式 / 右：深色模式，示例数据）**

顶部「今日总消耗」主卡集中展示跨平台累计 Token、状态概览行、今日请求数与最近重置倒计时；下方卡片依次列出各平台的脱敏账号、套餐档位、各窗口已用进度与百分比、活跃模型与今日用量。

![Token Monitor 菜单栏看板的浅色与深色外观，示例数据](assets/popover-preview.png)

## 支持的模型与数据源

当前首批支持 Codex 与 Antigravity 订阅套餐，按「官方 CLI 优先、本地日志兜底、离线手动校准」三级策略自动降级：

| 平台 | 首选实时源（L1） | 本地回退源（L2 / L3） | 展示内容 |
| --- | --- | --- | --- |
| **Codex** | `codex app-server`（`account/rateLimits/read` + `account/read`） | `~/.codex/sessions/**/*.jsonl` 本地会话日志 | 5 小时 / 周额度、重置倒计时、脱敏账号、套餐档位、活跃模型、今日请求与 Token |
| **Antigravity** | `agy --log-file /dev/null usage --json` | 本地 `transcript.jsonl` + 手动周期校准 | Gemini & Claude / GPT 4 窗口、重置倒计时、活跃模型、今日请求与 Token |

## 快速上手

三步从源码打包并安装到「应用程序」：

1. 克隆仓库并进入项目目录：

   ```bash
   git clone https://github.com/ListenerGao/token-monitor.git
   cd token-monitor
   ```

2. 构建 Release 应用包并安装到 `/Applications/Token Monitor.app`：

   ```bash
   ./scripts/bundle-macos.sh --install
   ```

3. 启动应用：

   ```bash
   open "/Applications/Token Monitor.app"
   ```

启动后顶部菜单栏会出现开放仪表盘图标，点击即可展开看板。详细开发环境与调试命令见[安装与开发](#安装与开发)。

## 安装与开发

### 运行前准备

| 需要 | 说明 |
| --- | --- |
| 系统 | **macOS 14 或更高版本** |
| 构建工具 | 已安装 Rust（`rustc` / `cargo`）与 Xcode Command Line Tools |
| 官方 CLI（可选） | 已登录 `codex` 或 `agy` 时可实时拉取官方配额；未安装也能运行本地日志统计与手动校准 |

### 本地开发与调试命令

直接开发运行（默认仅驻留菜单栏，点击图标展开）：

```bash
cargo run -p token-monitor-app
```

启动并立刻展开弹窗面板：

```bash
cargo run -p token-monitor-app -- --open
```

一键探针，以 JSON 输出本机 Codex 与 Antigravity 实时采集结果（便于排障）：

```bash
cargo run -p token-monitor-app -- --probe
```

无头渲染预览（debug 构建自动开启，供 UI 视觉回归核对）：

```bash
cargo run -p token-monitor-app -- --snap .tmp/verify/popover-dark.png --scene dark
cargo run -p token-monitor-app -- --snap .tmp/verify/popover-light.png --scene light
```

运行单元测试：

```bash
# 核心逻辑定向快验
cargo test -p token-monitor-core

# 全量 Workspace 校验
cargo test --workspace
```

## 日常使用

### 菜单栏与弹窗交互

- **展开与收起**：左键点击顶部菜单栏仪表图标展开毛玻璃看板；点击桌面或其他应用窗口、或按 `Esc` / `⌘W` 即可自动收起。
- **悬停摘要**：鼠标停留在菜单栏图标上，不展开面板也能看到「今日 Token + 最低额度窗口」摘要。
- **右键快捷菜单**：右键菜单栏图标可快速「打开 / 隐藏额度看板」、「立即刷新」或「退出 Token Monitor」。
- **视觉预警**：仪表盘实心亮弧与指针表示最高负载窗口的已用比例（0% 至 100% 顺时针推进）；全部已用 < 80% 时自适应系统浅色 / 深色菜单栏，任意平台已用 ≥ 80% 自动变为琥珀橙，≥ 95% 变为正红。

### 顶部「今日用量主卡」解读

- **今日总消耗**：左侧大字显示今日所有已启用平台的累计 Token 总量，上方注明接入平台数。
- **底栏状态行**：全部充裕时显示 `● 状态充裕 · 最高已用 <平台> <百分比>`；任一平台触发预警或告急时转为琥珀 / 红色并直接点名最紧迫窗口（如 `Codex 5h 已用 88% · 仅剩 12%`）。
- **今日请求与最近重置**：右侧展示今日累计请求数，以及全平台最近一次即将到来的窗口重置倒计时（预警 / 告急时高亮显示，方便决定是否稍等重置）。

### 手动校准与低额度通知

- **Antigravity 离线校准**：点击面板右上角「设置」，在「Antigravity 手动校准」中通过分段预设或输入框填写当前剩余百分比、距下次重置小时数与重置周期并保存。平时优先使用官方 CLI 实时数据，仅离线时启用校准值并按周期自动滚转。
- **高负载预警通知**：在「设置 → 提醒偏好」中通过开关控制。开启后，当任意平台已用首次达到 80%（预警）或 95%（告急）时触发一次 macOS 原生系统通知，同级别停留不重复打扰。

## 快捷键

面板处于焦点状态时支持以下快捷键：

| 快捷键 | 作用 |
| --- | --- |
| `⌘R` | 立即刷新所有平台额度与用量 |
| `Esc` / `⌘W` | 收起看板面板（应用继续常驻菜单栏） |
| `⌘Q` | 退出 Token Monitor |

## 常见问题

- **首次打开后数据为空或某平台显示「待同步」**：先确认本机已登录对应的官方 CLI（`codex` 或 `agy`），或在终端执行 `cargo run -p token-monitor-app -- --probe` 查看原始采集结果与错误提示。离线状态下可在「设置」里为 Antigravity 填一次手动校准。
- **为什么顶部不再显示「平均剩余」**：跨平台算术平均容易掩盖限流风险（例如 Codex 已用 100%、另一平台已用 0% 时平均仍是 50%）。现已改为「今日总消耗 Token + 最高已用窗口状态行」，各窗口进度条与菜单栏仪表盘也统一按已用比例展示并按最紧迫窗口着色。
- **刷新频率与对官方 CLI 的开销**：启动时先秒出本地日志与缓存，再异步探测官方 CLI；后台每 30 秒检查一次本地日志变化，官方 CLI 探针带 180 秒缓存，窗口重置时间一到立即触发刷新，Codex RPC 路径零 Token 消耗。
- **为什么低额度通知只弹了一次**：告警采用边缘触发机制，仅在状态从正常跌入预警（≤ 20%）或从预警跌入告急（≤ 5%）的瞬间提醒一次，避免刷屏。
- **从旧版 `QuotaPulse` / `model-quota-dashboard` 升级后历史数据会丢吗**：不会。首次启动检测到新数据目录不存在时，会自动把 `~/Library/Application Support/model-quota-dashboard` 平滑迁移到 `~/Library/Application Support/token-monitor`，旧版配置中的 `aggregation_mode` 字段也会自动兼容。

## 更新和卸载

**更新**：先退出正在运行的 Token Monitor（右键菜单栏图标 →「退出 Token Monitor」），拉取最新代码后重新执行打包安装命令即可，配置与 SQLite 历史数据均会保留：

```bash
git pull
./scripts/bundle-macos.sh --install
open "/Applications/Token Monitor.app"
```

**卸载**：

1. 右键菜单栏图标，选择「退出 Token Monitor」。
2. 把「应用程序」里的 `Token Monitor.app` 拖到废纸篓。
3. 如需连同本地配置与历史统计数据一起清空，在访达里按 `⇧⌘G`，前往 `~/Library/Application Support/token-monitor` 并删除该目录。

## 隐私

- **只读公开契约与本地日志**：只调用官方 CLI 公开接口及读取本机合法落盘的会话日志文件，严禁逆向私有协议、抓取浏览器 Cookie 或绕过账号认证边界。
- **账号信息自动脱敏**：邮箱或账号标识在界面展示与本地落盘前均自动脱敏（如 `de***v@gmail.com`）。
- **数据不出本机**：额度快照与 Token 统计仅写入本机 `~/Library/Application Support/token-monitor/quota.db`，不向任何第三方服务器上传遥测、账号或对话内容。
- **凭据安全边界**：配置文件与日志绝不明文存储密钥或 Token；后续接入 API Key 型模型将统一走 macOS 系统 Keychain。

## 特性

写给想了解实现原理的进阶用户。

- **纯 Rust + Rune 原生渲染**：Workspace 严格隔离 `crates/core`（纯业务逻辑，零 GUI 依赖，可独立单测）与 `crates/app`（基于 `anomalyco/rune` 的原生 Metal 渲染与 macOS `NSStatusBar` 面板），启动快、内存占用低。
- **非交互零打扰探针**：Antigravity 采集走官方 `agy --log-file /dev/null usage --json`（禁用后台自动更新并带 25 秒超时控制），不改写用户 `settings.json`、不堆积 CLI 日志，合盖休眠断网时也不会误弹 Google 登录页。
- **事件去重与复盘底层**：SQLite `usage_events` 表以确定性 `event_uid` 对每条本地会话记录去重入库，已预留 `daily_usage_summary` 与 `project_usage_summary` 聚合查询，方便后续扩展按天 / 按项目复盘视图。
- **可扩展适配器接口**：在 `crates/core/src/providers/` 实现 `QuotaProvider` Trait 并注册即可接入新模型（如 Claude Code、Cursor、DeepSeek、OpenRouter 等），详见[架构与数据源设计](docs/architecture.md)。

## 文档

- **使用**：[支持的模型与数据源](#支持的模型与数据源) · [快速上手](#快速上手) · [安装与开发](#安装与开发) · [日常使用](#日常使用) · [快捷键](#快捷键) · [常见问题](#常见问题) · [更新和卸载](#更新和卸载) · [隐私](#隐私)
- **技术与项目**：[架构与数据源设计](docs/architecture.md) · [项目进度与验证](ROADMAP.md) · [项目开发规范](AGENTS.md)

## 致谢

- [Rune](https://github.com/anomalyco/rune)：现代 Rust 原生桌面 UI 框架，支撑本项目的无边框毛玻璃面板、托盘图标与无头视觉回归能力

<br/>

---

<p align="center">
  <sub>本项目代码以 MIT 许可证开源</sub>
  <br/>
  <sub>Codex、Antigravity 等商标及对应 CLI 归各自官方所有，本项目仅为本机只读监控看板</sub>
</p>
