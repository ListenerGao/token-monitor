# token-monitor

**Token Monitor** 是基于 Rust 与 [Rune](https://github.com/anomalyco/rune) 构建的 macOS 菜单栏 AI 模型额度与 Token 监控看板：常驻顶部菜单栏以精简仪表图标实时反馈额度健康状态，点击展开弹窗查看今日总消耗、各模型剩余额度进度与重置倒计时。

![Token Monitor 菜单栏看板的浅色与深色外观，示例数据](assets/popover-preview.png)

## 核心功能

- **菜单栏常驻展示**：无 Dock 图标运行，顶部菜单栏仅常驻一枚精修开放仪表盘图标（遵循 macOS 状态栏视觉比例，正常态自适应系统明暗，低额度自动转琥珀橙 / 红，悬停显示今日 Token 与最低额度摘要）；点击图标展开毛玻璃看板，顶部「今日用量主卡」集中呈现今日总消耗、额度健康胶囊、今日请求与最近重置倒计时；点击桌面或其他窗口即可收起，再次点击菜单栏图标可重新展开。
- **Codex 订阅实时采集**：优先通过官方 `codex app-server` 的 `account/rateLimits/read` 与 `account/read` 接口实时拉取 5 小时 / 周窗口剩余百分比、精确重置倒计时、脱敏账号与订阅套餐类型（零 Token 消耗，带 180 秒缓存），离线时自动回退至 `~/.codex/sessions` 本地会话日志，并持续记录项目目录与 Token 用量。
- **Antigravity 订阅实时采集**：优先通过官方 `agy --settings` 单次会话 `statusLine` JSON 契约实时获取脱敏账号、订阅套餐类型（如 `AI Pro 订阅`）与 Gemini / Claude / GPT 4 个配额窗口（永不修改用户 `settings.json`，带 180 秒缓存），失败时自动回退至 `agy --output-format json -p=/usage` 或手动校准，并叠加本地会话 Token 追踪。
- **多模型与复盘预留**：通过 `QuotaProvider` Trait 可插拔接入更多模型；本地 SQLite 同步落盘 `quota_snapshots` 与 `usage_events`，为后期按天 / 按项目的 Token 与费用复盘预留数据结构。

## 快速开始

运行前提：macOS 14+，已安装 Rust (`rustc` / `cargo`) 与 Xcode Command Line Tools。

```bash
cargo run -p token-monitor-app
```

打包并安装到「应用程序」（`/Applications/Token Monitor.app`）：

```bash
./scripts/bundle-macos.sh --install
open "/Applications/Token Monitor.app"
```

## 使用说明

一键检测本机 Codex 与 Antigravity 实时采集结果（JSON 输出）：

```bash
cargo run -p token-monitor-app -- --probe
```

开发调试时启动并直接展开面板（默认仅驻留菜单栏，点击图标展开）：

```bash
cargo run -p token-monitor-app -- --open
```

无头渲染预览（供开发与视觉回归自检）：

```bash
cargo run -p token-monitor-app -- --snap .tmp/verify/popover-dark.png --scene dark
cargo run -p token-monitor-app -- --snap .tmp/verify/popover-light.png --scene light
```

运行核心库单元测试：

```bash
cargo test -p token-monitor-core
```

## 相关文档

- [项目进度与验证](ROADMAP.md)
- [架构与数据源设计](docs/architecture.md)
