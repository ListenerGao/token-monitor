# token-monitor ROADMAP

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

- 2026-12-24 09:41：修复合盖 DarkWake 断网期间后台轮询 Antigravity 配额误触发 Chrome 弹出 Google OAuth 登录页的问题。移除 `antigravity.rs` 中的 `/usr/bin/script` 交互式 `statusLine` 探测与 `-p=/usage` 兜底，统一改用官方非交互子命令 `agy --log-file /dev/null usage --json`（附带 `AGY_CLI_DISABLE_AUTO_UPDATE=true`、`Stdio::null()` 与 25 秒子进程超时强杀），同步兼容 `reset_time` 省略时的满额未使用识别，消除每 3 分钟的 `cli-*.log` 堆积与孤儿进程隐患；已同步文档并重装重启 `/Applications/Token Monitor.app`。
- 2026-12-17 11:05：统一全链路额度展示为「已用比例」并按 `gemini-frontend-design` 完成面板视觉重构。各模型窗口进度条改为深色实心段表示已用比例、右侧同步为「已用 xx%」，顶部菜单栏仪表盘亮弧与指针同步改为最高负载已用比例；面板切换为冷调银白 / 黑曜石配色、深海蓝绿总览主卡与统一三档字阶，去除冗余装饰胶囊（保留卡片右上角清爽椭圆订阅标签），设置页升级为 macOS 分段选择器与滑动拨钮，已刷新 README 双栏样图与文档并重装重启 `/Applications/Token Monitor.app`。
- 2026-12-17 09:41：修复长时间运行后菜单栏弹窗无法打开与 macOS 15 启动竞态导致的左右键无响应问题。开启 `.release_gpu_when_closed()` 关闭即释放面板与 GPU 资源、提升窗口层级至 `NSStatusWindowLevel`（25）、拆分右键显式 `open` / `hide` 并增加 `200 ms` 打开期失焦防抖、按实际显示器边界与缩放定位并兼容菜单栏管理工具屏外坐标兜底；在 `main()` 入口与 `Info.plist` 双层固化 `RUNE_LAUNCH_PLAIN=1` 消除 Rune 并发连接 WindowServer 竞态；同时修复后台目录扫描节流、隐藏态停发每秒 UI 唤醒，并将 `quota_snapshots` 落盘改为变化即写 + 5 分钟心跳，完成本机 `quota.db` 历史去重压缩（`95.44 MB` -> `14.57 MB`）并重装重启 `/Applications/Token Monitor.app`。
- 2026-12-07 00:05：菜单栏保留纯图标展示（不显示旁侧用量文字，悬停看摘要）并将开放仪表盘图标恢复为原始自适应明暗版本，已重装重启 `/Applications/Token Monitor.app`。
- 2026-12-06 23:38：菜单栏改为纯图标展示（移除旁侧用量文字与多余菜单切换项，保留悬停摘要 Tooltip），并按 macOS HIG 精修开放仪表盘图标（16 pt 光学外径、纤细圆弧、等宽圆帽细指针与圆心轴点），已重装重启 `/Applications/Token Monitor.app`。
- 2026-12-06 23:26：顶部总览卡片升级为「今日用量主卡」（大号今日总 Token + 额度健康胶囊 + 今日请求与最近重置倒计时），彻底移除跨平台「平均剩余」伪指标；核心聚合与菜单栏改为追踪最紧迫瓶颈并提供「今日 Token / 最紧迫剩余 %」双显示口径（自动兼容旧版 `average` 配置），已刷新 README 双栏预览图并重装启动 `/Applications/Token Monitor.app`。
- 2026-12-07 14:50：项目名与应用名统一更名为 **token-monitor** / **Token Monitor**（Cargo 包名 `token-monitor-core` / `token-monitor-app`、Bundle ID `com.listenergao.token-monitor`、安装包 `/Applications/Token Monitor.app`），新增旧版数据目录 `model-quota-dashboard` -> `token-monitor` 启动自动平滑迁移，刷新 README 双栏预览图并同步全部文档。
- 2026-12-07 14:37：过滤卡片底部 `MODEL_PLACEHOLDER_*` 内部占位名与 `*-unknown` 兜底值，并将 Codex 与 Antigravity 的活跃模型展示改为按使用次数与最近使用时间降序排列（用量统计不受影响），已重装启动 `/Applications/QuotaPulse.app`。
- 2026-12-02 15:00：卡片头部改为在标题右侧展示脱敏账号胶囊、右上角展示订阅套餐类型胶囊。Codex 通过 `codex app-server` `account/read` 实时获取脱敏邮箱与完整套餐档位；Antigravity 优先通过官方 `agy --settings` 单次会话 `statusLine` JSON 载荷获取脱敏邮箱、精简套餐名（如 `AI Pro 订阅`）与 4 个配额窗口（失败自动回退 `agy -p=/usage`）。已刷新 README 双栏预览图并重装启动 `/Applications/QuotaPulse.app`。
- 2026-12-02 11:46：修复点击菜单栏图标展开弹窗时高亮色闪灭一下的问题。新增 macOS `kCFRunLoopBeforeWaiting`（优先级 `-1`）一次性观察者与期望高亮状态保护，在 CoreAnimation 画面提交前补回按压态，并重装启动 `/Applications/QuotaPulse.app`。
- 2026-12-01 17:22：修复弹窗失焦收起后菜单栏按钮仍高亮的问题，窗口回调同步更新按钮和右键菜单，已替换并启动系统安装版。
- 2026-12-01 17:14：完成 380 × 650 pt 菜单栏弹窗的失焦收起与重新展开验收，README 已配浅色与深色总览图。
- 2026-12-01 01:02：重排 QuotaPulse 总览与校准页，顶部仪表集中显示剩余额度、今日请求与 Token 用量。应用图标与菜单栏采用同一仪表造型，已生成项目内 Release 应用包。
- 2026-12-01 00:17：Codex 升级为直连官方 `codex app-server` JSON-RPC `account/rateLimits/read` 实时获取 5 小时与周额度（零 Token 消耗，离线自动回退本地会话日志），Codex 与 Antigravity 均实现官方 CLI 实时采集并重装至 `/Applications/QuotaPulse.app`
- 2026-12-01 00:07：Antigravity 升级为直连官方 `agy --output-format json -p=/usage` 实时读取 Gemini 与 Claude / GPT 5 小时及周额度（保留手动校准兜底），优化启动首屏两段式异步刷新并重装至 `/Applications/QuotaPulse.app`
- 2026-11-30 23:57：完成品牌命名 **QuotaPulse**（中文显示名「额度脉搏」）、生成标准 macOS 圆角矩形 `assets/AppIcon.icns` 图标，打包并安装至 `/Applications/QuotaPulse.app`
- 2026-11-30 23:34：完成 M0--M5 第一版交付，包含 Rust + Rune macOS 菜单栏看板、Codex 实时本地日志解析、Antigravity 手动校准 + 本地会话追踪、SQLite 双表与本地 `.app` 打包脚本

## 最近验证

- 2026-12-24 09:41：Antigravity 非交互配额采集改造与重装验收，`cargo test --workspace` 24/24 通过（0 警告，新增真实 `agy usage --json` 省略 `reset_time` 解析、CLI 参数与环境变量校验、非零退出及超时强杀单测）；`cargo build --release -p token-monitor-app` 与 `./scripts/bundle-macos.sh --install` 编译安装通过，产物字符串核验 `/usr/bin/script`、`-p=/usage`、`--print-timeout`、`statusLine` 均归零；重启 `/Applications/Token Monitor.app`（PID 88156），`codesign --verify --deep --strict` 通过且与 `dist/Token Monitor.app` 二进制 SHA-256 一致，安装版 `--probe` 实机同时读到 Codex（`live_cli` 2 窗口）与 Antigravity（`live_cli` 4 窗口，未用满额识别正常）；合盖 DarkWake 断网场景已由 `agy` `usageMode` 静态调用图（零 `StartOAuthProcess`/`OpenBrowser` 路径）与超时单测覆盖，尚未经完整过夜合盖周期复测。
- 2026-12-17 11:05：已用比例统一与面板视觉重构验收，`cargo test -p token-monitor-app --offline --locked` 4/4 通过（0 警告，含窗口与托盘已用换算边界单测）；无头渲染并逐张读图核对 `light` / `dark` / `warning` / `calibrate` 四场景及最新 `1552 × 1300` 双栏样图 `assets/popover-preview.png`；重装并启动 `/Applications/Token Monitor.app`（PID 53561），`codesign` 与二进制 SHA-256 一致，实机桌面确认观感与交互正常。
- 2026-12-17 09:41：菜单栏弹窗稳定性、启动竞态与后台限流全链路验收，`cargo test --workspace --offline --locked` 22/22 全部通过（0 警告，含弹窗多屏/屏外定位夹紧与快照限流单测）；`./scripts/tests/tray-highlight.sh` `healthy` 与 `storage-unavailable` 双场景全部通过（exit 0）；重装并常规 `open` 拉起 `/Applications/Token Monitor.app`（`codesign` 与 SHA-256 一致），统一日志确认仅主线程建立单一 `main` SkyLight 连接且无 `_RegisterApplication err=-50` 报错，实机左键弹窗与右键菜单均恢复正常，空闲 CPU 降至 `0.0%`；本机 `quota.db` 去重与 `VACUUM` 通过 `PRAGMA integrity_check`（`64,752` -> `8,586` 条快照，`8,239` 条 `usage_events` 未动，体积 `95.44 MB` -> `14.57 MB`）。
- 2026-12-07 00:05：恢复原始菜单栏图标验收，`cargo test -p token-monitor-app --offline --locked` 1/1 通过（0 警告）；重装重启 `/Applications/Token Monitor.app`（PID 72453），签名校验通过且与项目包二进制 SHA-256 一致。
- 2026-12-06 23:38：菜单栏纯图标与精修仪表盘验收，`cargo test --workspace --offline --locked` 20/20 通过（0 警告，含旧版 `average` / `today_tokens` / `minimum` 配置兼容单测）；核对 44 × 44 实像素图标四档状态图与精简后的设置页无头截图；重装重启 `/Applications/Token Monitor.app`（PID 50932），签名校验通过且与项目包二进制 SHA-256 一致（菜单栏实机外观由系统顶部栏直接呈现）。
- 2026-12-06 23:26：今日用量主卡与最紧迫口径全链路验收，`cargo test --workspace --offline --locked` 20/20 通过（0 警告，覆盖不均衡瓶颈识别、最近重置、双菜单栏口径与旧 `average` 配置兼容）；Rune 无头渲染并核对 `light` / `dark` / `warning` / `calibrate` 四场景及 1552 × 1300 README 双栏预览图；重装并拉起 `/Applications/Token Monitor.app`（PID 40772），签名校验通过且与项目包二进制 SHA-256 一致（未在桌面模拟点击系统菜单栏）。
- 2026-12-07 14:50：全链路更名验收，`cargo test --workspace` 19/19 通过（0 警告，含旧数据目录自动迁移单测）；`./scripts/tests/tray-highlight.sh` 两组场景全部通过（exit 0）；重新渲染并核对 1552 × 1300 浅色 / 深色双栏预览图；安装并启动 `/Applications/Token Monitor.app`，签名校验通过且与项目包二进制一致。
- 2026-12-07 14:37：占位模型过滤与活跃模型热度排序验收，`cargo test -p model-quota-core --locked` 17/17 全部通过（0 警告）；`--probe` 实测 Antigravity 活跃模型输出 `["gemini-4-neon-high", "gemini-4-hydrogen-tiered-high"]` 且彻底移除 `MODEL_PLACEHOLDER_M532`；已重装启动 `/Applications/QuotaPulse.app`（PID 99531），签名校验通过且与项目包二进制一致。
- 2026-12-02 15:00：脱敏账号与订阅套餐全链路验收，`cargo test --workspace --locked` 17/17 全部通过（0 警告），覆盖脱敏函数、Codex `account/read` 与 Antigravity `statusLine` 解析；`--probe` 实机同时读到 Codex（`hn***s@gmail.com` / `Plus 订阅`）与 Antigravity（`hn***s@gmail.com` / `AI Pro 订阅`、4 窗口完整）；无头渲染核对浅色、深色与双栏预览图（1552 × 1300）无溢出截断；`/Applications/QuotaPulse.app`（PID 31025）通过签名校验且与项目包二进制一致。
- 2026-12-02 11:46：原生菜单栏按钮回归测试 `./scripts/tests/tray-highlight.sh` 先复现帧边界闪灭（exit 6），修复后 `healthy` 与 `storage-unavailable` 两组场景全部通过（exit 0）；`cargo test --workspace --locked` 14/14 全部通过（0 警告）；已重装 `/Applications/QuotaPulse.app`（PID 23608），签名校验通过且与 `dist/QuotaPulse.app` 二进制一致，桌面实点确认无闪烁。
- 2026-12-01 17:22：macOS 原生按钮回归测试在本地数据库不可用时复现旧版高亮残留。修复后，临时数据库可用和不可用两组测试均通过，核对了初始收起、按钮展开、外部窗口取得焦点、再次展开和按钮收起五个状态。安装包通过签名校验，系统安装版与项目包可执行文件一致。
- 2026-12-01 17:14：Rune 虚拟桌面中，点击校准预设后显示 60%，点击面板外后窗口消失。macOS 实机上，项目 Release 包在另一个窗口获得焦点后收起并保持运行。测试构建随后调用菜单栏按钮使用的处理函数，同一进程重新显示面板。终端缺少模拟点击权限，未覆盖鼠标点击系统菜单栏图标的完整路径。系统安装版与项目 Release 包的构建 UUID 不同。
- 2026-12-01 01:26：默认弹窗加高到 680 pt。按本机最新快照的窗口数与备注行渲染，浅色、深色和预警首屏均完整显示 Codex 两行、Antigravity 四行与卡片底部。已替换安装版，系统报告可见窗口为 380 × 680 pt。
- 2026-12-01 01:11：更新弹窗底色与操作按钮圆角，通过浅色、深色、预警与校准页截图核对。已替换并展开系统安装版，窗口为 380 × 590 pt；实机截图受屏幕录制权限限制。
- 2026-12-01 01:02：Rune 渲染核对浅色、深色、低额度、空数据与校准页。模拟点击验证校准预设、通知开关，以及平均 76% 切至最低 70%。仪表边界测试和本地应用包签名校验通过，ICNS 可解出十种规格。验证范围为项目构建，系统菜单栏外观未做桌面实测。
- 2026-12-01 00:17：双官方 CLI 实时采集与重装验收，`cargo test --workspace` 13/13 通过，`--probe` 实测 Codex（`live_cli`：5h 100% / 周 89%）与 Antigravity（`live_cli`：Gemini 5h 55% / 周 88%，Claude/GPT 满额未使用，菜单栏均值 72%）全部直连成功，已重装并拉起 `/Applications/QuotaPulse.app`（PID 37936）
- 2026-12-01 00:07：Antigravity 官方 CLI 实时采集与重装验证，`cargo test --workspace` 12/12 通过，`--probe` 成功实时读取 Codex（90%）与 Antigravity（Gemini 5h 60% / 周 88%，Claude/GPT 满额未使用，菜单栏均值 75%），无头截图自检通过并已重装启动 `/Applications/QuotaPulse.app`（PID 10650）
- 2026-11-30 23:57：安装版实机启动验证，`./scripts/bundle-macos.sh --install` 成功写入 `/Applications/QuotaPulse.app`（含 1.5 MB `AppIcon.icns` 与 `zh_CN`/`en` 本地化名称），`open /Applications/QuotaPulse.app --args --open` 常驻运行（PID 84205）
- 2026-11-30 23:48：实机启动验证，`open dist/ModelQuotaDashboard.app --args --open` 排查并修复了 macOS 上 `Tray::new` 早于事件循环初始化导致的 `CGSConnectionByID` 崩溃（改为首帧主线程 `handle.update` 创建托盘），重新打包后进程常驻运行（PID 56591）
- 2026-11-30 23:33：本地 `.app` 打包与实机探针验证，`./scripts/bundle-macos.sh` 与 `./dist/ModelQuotaDashboard.app/Contents/MacOS/ModelQuotaDashboard --probe` 均通过，成功解析本机 Codex Plus 订阅窗口（5h 已重置 / 周额度剩 90%）与 Antigravity 今日 128 次对话（2.28M tokens）并落盘 SQLite
