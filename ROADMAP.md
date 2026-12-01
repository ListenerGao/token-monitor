# model-quota-dashboard ROADMAP

> 本项目进度快照源；同一事项只留一个当前状态，历史「下一步」不构成授权。

## 当前阶段

MVP 第一版已交付验收（Codex + Antigravity 订阅套餐 + macOS 菜单栏常驻与弹窗面板）

## 进行中

- 无

## 待办

- 后期扩展：新增按天 / 按项目的 Token 与费用复盘页面（复用已落盘的 SQLite `usage_events` 与聚合查询）
- 后期扩展：接入更多模型适配器（Claude Code、Cursor、DeepSeek、OpenRouter 等）
- 后期扩展：接入 macOS Keychain 实现 `CredentialStore`（为 API Key 型模型提供安全存储）

## 阻塞与待确认

- 无

## 最近完成

- 2026-12-01 00:17：Codex 升级为直连官方 `codex app-server` JSON-RPC `account/rateLimits/read` 实时获取 5 小时与周额度（零 Token 消耗，离线自动回退本地会话日志），Codex 与 Antigravity 均实现官方 CLI 实时采集并重装至 `/Applications/QuotaPulse.app`
- 2026-12-01 00:07：Antigravity 升级为直连官方 `agy --output-format json -p=/usage` 实时读取 Gemini 与 Claude / GPT 5 小时及周额度（保留手动校准兜底），优化启动首屏两段式异步刷新并重装至 `/Applications/QuotaPulse.app`
- 2026-11-30 23:57：完成品牌命名 **QuotaPulse**（中文显示名「额度脉搏」）、生成标准 macOS 圆角矩形 `assets/AppIcon.icns` 图标，打包并安装至 `/Applications/QuotaPulse.app`
- 2026-11-30 23:34：完成 M0--M5 第一版交付，包含 Rust + Rune macOS 菜单栏看板、Codex 实时本地日志解析、Antigravity 手动校准 + 本地会话追踪、SQLite 双表与本地 `.app` 打包脚本

## 最近验证

- 2026-12-01 00:17：双官方 CLI 实时采集与重装验收，`cargo test --workspace` 13/13 通过，`--probe` 实测 Codex（`live_cli`：5h 100% / 周 89%）与 Antigravity（`live_cli`：Gemini 5h 55% / 周 88%，Claude/GPT 满额未使用，菜单栏均值 72%）全部直连成功，已重装并拉起 `/Applications/QuotaPulse.app`（PID 37936）
- 2026-12-01 00:07：Antigravity 官方 CLI 实时采集与重装验证，`cargo test --workspace` 12/12 通过，`--probe` 成功实时读取 Codex（90%）与 Antigravity（Gemini 5h 60% / 周 88%，Claude/GPT 满额未使用，菜单栏均值 75%），无头截图自检通过并已重装启动 `/Applications/QuotaPulse.app`（PID 10650）
- 2026-11-30 23:57：安装版实机启动验证，`./scripts/bundle-macos.sh --install` 成功写入 `/Applications/QuotaPulse.app`（含 1.5 MB `AppIcon.icns` 与 `zh_CN`/`en` 本地化名称），`open /Applications/QuotaPulse.app --args --open` 常驻运行（PID 84205）
- 2026-11-30 23:48：实机启动验证，`open dist/ModelQuotaDashboard.app --args --open` 排查并修复了 macOS 上 `Tray::new` 早于事件循环初始化导致的 `CGSConnectionByID` 崩溃（改为首帧主线程 `handle.update` 创建托盘），重新打包后进程常驻运行（PID 56591）
- 2026-11-30 23:33：本地 `.app` 打包与实机探针验证，`./scripts/bundle-macos.sh` 与 `./dist/ModelQuotaDashboard.app/Contents/MacOS/ModelQuotaDashboard --probe` 均通过，成功解析本机 Codex Plus 订阅窗口（5h 已重置 / 周额度剩 90%）与 Antigravity 今日 128 次对话（2.28M tokens）并落盘 SQLite
- 2026-11-30 23:33：Rune 无头渲染视觉验收，渲染并读图核对 `dark` / `light` / `warning` / `calibrate` 四个场景，修复校准页说明换行与本地时间显示后复验通过（未在真实桌面 GUI 模拟点击托盘弹出，需启动 `.app` 目视确认菜单栏定位）
- 2026-11-30 23:30：全量单元测试 `cargo test --workspace` 11/11 通过（0 警告），覆盖 Codex 多池解析、Antigravity 校准与跨周期滚转、均值/最低口径聚合、阈值边缘告警、SQLite 去重与复盘查询
