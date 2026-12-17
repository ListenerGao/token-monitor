# token-monitor 项目规范

## 项目定位与核心功能

**Token Monitor** 是基于 Rust 与 `anomalyco/rune` 构建的 macOS 菜单栏 AI 模型额度与 Token 监控看板，常驻顶部菜单栏以开放仪表盘展示最高负载已用比例，点击展开弹窗查看各模型已用比例、重置倒计时与今日 Token 用量，并预留多模型扩展与按天 / 按项目复盘口子。

- 菜单栏常驻（无 Dock 图标）仅显示开放仪表盘图标（自适应系统明暗，低额度变色，悬停看摘要），点击弹出毛玻璃看板查看今日总消耗主卡、各模型明细与重置倒计时
- 首批支持 Codex 与 Antigravity 订阅套餐（均优先直连官方 CLI：`codex app-server` 与 `agy --settings` `statusLine` / `-p=/usage`，实时展示脱敏账号、套餐类型与各窗口剩余额度，离线自动回退至本地会话日志与手动校准）
- 插件化 `QuotaProvider` Trait 与本地 SQLite 双表（`quota_snapshots` / `usage_events`），便于后续扩展新模型及按天 / 按项目复盘页面

## 核心目录结构

```text
token-monitor/
├── crates/
│   ├── core/              # 领域模型、QuotaProvider Trait、Codex / Antigravity 适配器、SQLite 与聚合调度
│   └── app/               # Rune 原生 UI、macOS Tray 菜单栏与毛玻璃弹窗面板
├── assets/                # 应用图标原图与 macOS AppIcon.icns
├── scripts/               # 本地 .app 打包与安装脚本（Token Monitor.app）
└── docs/                  # 现行产品与架构文档
```

## 文档入口

- 项目说明与使用手册：`README.md`
- 当前进度与验证快照：`ROADMAP.md`
- 架构与数据源设计：`docs/architecture.md`

## 约定与注意事项

- 工具与风格：使用标准 Rust (`cargo`) Workspace；`crates/core` 不依赖任何 GUI / Rune crate，保证采集、聚合与 SQLite 可独立单测
- 标杆与禁区：根 `Cargo.toml` 中的 `[patch.crates-io]` 必须与 `rune` 依赖锁定同一 `rev`，升级 Rune 时需同步核对上游 `Cargo.toml`
- 常见雷区：Rune 无头验收（`--snap` / `--tree`）在 debug 构建自动开启，UI 改动后务必出图核对浅色 / 深色与边界状态；macOS 15+ 须保持 `RUNE_LAUNCH_PLAIN=1`（已在 `main()` 单线程入口与 `Info.plist` `LSEnvironment` 双层固化），避免 Rune 并发 `CGMainDisplayID()` 线程抢占主 SkyLight 连接导致 `_RegisterApplication() err=-50` 与托盘点击失效

## 项目红线

- 只读取公开 CLI 输出与本机合法落盘会话 / 状态文件，严禁逆向私有协议、抓取敏感 Cookie 或绕过账号认证边界
- 凭据类配置绝不明文落盘或写入日志；后期接入 API Key 型模型统一走系统 Keychain

## 常用命令与验证

安装与开发启动：

```bash
cargo run -p token-monitor-app
```

日常局部改动（定向快验）：

```bash
cargo test -p token-monitor-core
```

跨模块核心改动或发布前（全量校验）：

```bash
cargo test --workspace
cargo run -p token-monitor-app -- --snap .tmp/verify/popover-dark.png --scene dark
```
