# Changelog

本项目的所有重要变更都记录在此。

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。
本项目的「版本号」对应**所基于的官方版本**（如 `3.20.1` = 基于官方 v3.20.1）。

## [4.0.48-3] - 2026-12-06

补齐上一轮真机联调中暴露的最后两块：**Agy / ZCode 的远端会话**，以及**远端密钥文件权限**的
全链路收口。

### Added

- **Antigravity（Agy）远端会话**：远端扫描 `~/.gemini/antigravity-cli/brain`（另兼容
  `antigravity/brain`、`antigravity-ide/brain`、`antigravity-acp/brain`），读取每个会话目录下的
  `.system_generated/logs/transcript_full.jsonl`；会话详情复用官方解析器（新增
  `parse_transcript_content` / `load_messages_from_content`），删除会话时移除整个会话目录
- **ZCode 远端会话**：直接读远端 `~/.zcode/cli/db/db.sqlite`（与用量同步同库），列表沿用官方
  可见性条件（interactive / fork / workflow_parent，排除软删与子会话），消息从
  `message` + `part` 两表还原并按 message 归组，删除时按 part → message → session 顺序清理
- 补丁层新增 `0141-rust-agy-remote-sessions.patch`、`0142-rust-zcode-remote-sessions.patch`
  （官方 `providers/agy.rs`、`providers/zcode.rs` 的纯解析函数暴露给远端复用）
- **桌面端应用角标**：WorkBuddy / ZCode 没有命令行聊天客户端（本身即桌面应用），在
  `AppGlyph` 里加上与 Claude Desktop 相同的显示器角标；应用页、侧栏、会话、MCP 等所有
  引用应用图标的位置统一生效，避免被误认为可在远端终端直接运行的工具
  （新增 `0250-ts-desktop-badges.patch`）

### Fixed

- **远端 shell 引号转义（影响所有 SQLite 会话源）**：`shell_quote` 遇到含单引号的脚本
  时会回退到双引号，外层 `sh -c` 提前展开其中的 `$f`、`$cur`、`$(...)`——远端数据库
  探测命令里的 `$f` 因此变成空串，探测永远返回空，`hermes / mcode / zcode / opencode`
  的远端会话整块被跳过；写文件的 sha256 冲突校验也静默失效。改为 POSIX 单引号转义
  （`'` → `'\''`）并补回归测试
- **远端密钥文件 644 → 600**：SFTP 原子写、Docker 容器内写、以及在连接层直接写的
  配置/备份文件，统一在落盘后 `chmod 600`（原先只有 DSH 凭据单独处理）。覆盖
  Claude/Kimi/Copilot/CodeBuddy/Qoder/Agy/WorkBuddy/ZCode 等含密钥的配置，
  `~/.cc-switch/providers/*.json` 与 `.bak` 备份一并收紧

### Verified

- 真机（Ubuntu 24.04 + 本机 SSH）与容器（`test_docker`）各跑一轮 30 项断言，全部通过：
  - Agy：扫描 `transcript_full.jsonl` → 列表出现、标题/时间正确、详情读出
    `E2E_AGY_REPLY`、删除后整个会话目录消失
  - ZCode：扫描真实 SQLite 库 → 列表出现（软删会话被排除）、详情读出
    `E2E_ZCODE_REPLY`、删除后 `session/message/part` 三表清零
  - 权限：切换后 live 配置、SSOT、`.bak` 实测 `600`（宿主机与容器一致）
- 引号修复的连带验证：宿主机会话扫描里，`opencode` 的 SQLite 会话也随数据库探测恢复
  而重新出现（此前同一 bug 导致所有 SQLite 源被整块跳过）；容器首次扫描时自动上传
  `~/.cc-switch/sqlite-helper`（2.0 MB），能正常执行查询

## [4.0.48-2] - 2026-12-05

真机联调修订：把远端切换从「写进配置」推进到「远端的 CLI 立刻能回答」。

### Fixed

- **Kimi Code 远端切换不生效**：远端适配器只累加 `providers.<id>`，没把 `default_model`
  指向该供应商的模型，CLI 仍按旧账号请求（`Prompt turn ended with reason: failed`）。
  现在切完同步 `default_model`，与本机 `switch_and_commit` 语义一致
- **DSH 远端切换不生效**：`llm-pi-ai` 供应商写进去了，但 DSH 的默认模型由它自己的
  `agent-default-model` 补丁项决定，CLI 仍走官方账户（`MISSING_CREDENTIAL`）。现在切换时
  一并写入各 profile 的 `agent-default-model`（与在 DSH 界面里选模型等价）
- **DSH 凭据文件权限**：远端写出的 `~/.dsh/.credentials.yaml` 是 644，DSH 拒绝加载
  （`readable beyond its owner`）。含密钥的文件统一写成 600，内容没变时也校正权限
- **DSH 漏写 profile**：原先只写已存在 `cordis.patch.yml` 的 profile，用户没改过补丁层的
  `headless` 会被跳过。改为按 `cordis.yml` 判定 profile 是否已初始化
- **Copilot / CodeBuddy / Qoder 远端切换不生效**：三者都是累加模式，远端没有 `/model`
  交互入口，切换后 CLI 停在官方登录态（`No supported model available` /
  `Authentication required` / `Not logged in`）。现在切换同时写入各自的默认模型指针：
  Copilot `settings.json.model = "<id>/<model>"`、CodeBuddy `settings.json.model =
  "custom-local:<id>"`、Qoder `settings.json.model.name = "<id>/<model>"`
- 含密钥的远端配置文件统一 600：Kimi `config.toml`、Copilot `providers.json`/`settings.json`、
  CodeBuddy `models.json`/`settings.json`、Qoder `settings.json`、DSH `.credentials.yaml`

### Changed

- 补丁层新增 `0140-rust-dsh-default-model.patch`（在官方 `dsh_config` 上追加
  `set_default_model`）：`dsh_config.rs` 已被主题补丁修改，保持「一个文件只走一条路径」，
  不再为它叠加锚点（锚点托管的文件会整份跳过行补丁，反而丢掉 0120 的辅助函数）

### Verified

- 真机（Ubuntu 24.04 + 本机 SSH）逐个执行「应用内添加 → 切换 → 用该应用自己的 CLI 发一条
  消息」：Kimi Code、DeepSeek Harness、Copilot CLI、CodeBuddy、Claude Code 均返回
  `LIVE_TEST_OK`；Qoder 配置写入正确，但其 CLI 自身要求先 `/login`（Qoder 账号由 Qoder
  管理，不属于供应商配置）
- 容器场景（`docker exec`）：Kimi Code 在 `test_docker` 容器内返回 `LIVE_TEST_OK`，
  容器内 `~/.kimi-code/config.toml` 权限 600

## [4.0.48-1] - 2026-12-05

基于官方 **v4.0.48** 的补丁层。这是补丁层第一次「完全由流水线产出」：手工适配的树只作为参考，
最终以 `repack → apply → 回环校验` 的结果为准。

### Added

- **远端覆盖官方 v4.0.48 全部应用**：Claude / Codex / Gemini / Grok Build / OpenCode / OpenClaw /
  Hermes / Pi / MiniMax Code 之外，新增的 Kimi Code、DeepSeek Harness、Antigravity、Oh My Pi、
  Copilot CLI、WorkBuddy、CodeBuddy、ZCode、Qoder 均有完整的供应商读写/切换、MCP、技能、提示词、会话支持
- **通用远端兜底 `remote/generic.rs`**：官方以后新增应用时，配置目录直接复用官方自己的
  `app_config_dir(app)`（官方每加一个应用必须在那里登记），MCP / 技能 / 提示词按常见文件名探测，
  不再需要为每个新应用手写一张表；供应商在远端 SSOT 的增删改查对任意应用都成立
- **通用 live 写入**：切换供应商时按配置文件扩展名选 JSON / TOML / YAML 后端，把 `settingsConfig`
  深合并进远端配置（只覆盖它给出的键，其余内容原样保留），写前留 `.bak`；结构不支持时明确报错。
  新应用无需任何代码即可完成「切换并生效」
- **回环校验**：`repack.ps1` 生成补丁后会自动重新组装一棵树并逐文件比对，锚点托管文件里
  任何没写进 `anchors/*.json` 的改动都会在这一步报错，而不是静默丢失
- Claude Code Desktop 的目标选择器改为**只读「本机」占位**：切到该应用时侧栏高度不变，应用列表不再抖动；
  占位本身用禁用样式（灰字 + 虚线描边 + 降低不透明度 + `not-allowed` 光标），一眼能看出不可切换
- 远端 MCP / 技能 / 提示词 / 会话对 v4.0.48 新增应用的路径与格式适配（含 DSH profile 级 MCP、
  CodeBuddy 路径探测、Qoder 国内/国际版、WorkBuddy 账号目录）

### Changed

- 补丁层基线 `v4.0.4` → `v4.0.48`：overlay 67 个、主题补丁 10 个、锚点 8 个、i18n delta 4205 个叶子
- i18n 语言列表改为**跟随官方目录自动发现**：官方新增 de / ko / ru / tr 后不再需要手工补列表
- `repack.ps1` 在打包前统一换行符（CRLF → LF）：避免 Windows 工作树的换行差异让整个文件进补丁
- `gen-patches.ps1` 遇到「没有归入任何主题」的改动文件直接失败，不再静默丢弃
- 锚点加固：只认函数名/字段名而不认参数列表（`parse_session_lines` 在 v4.0.48 变成多行签名仍能命中），
  并补上托盘文案在 ko / de / ru / tr 的条目

### Fixed

- 上一版锚点会误删 `use std::fs::File;`（v4.0.48 里该导入仍被其它函数使用）导致编译失败
- 远端会话扫描对未知应用不再 `unreachable!()` panic，降级为空列表

## [4.0.4-2] - 2026-12-05

基于官方 **v4.0.4** 的补丁层修订。

### Changed

- 供应商拖拽排序改用 `DragOverlay` 浮层：被拖的卡跟手，列表原位留空
- 松手时用 `flushSync` 把新顺序和 dnd-kit 的落位测量压进同一次提交，修复向上拖动松手「跳一下」
- 补丁层规模：修改文件 129 → 131（新增改动文件 `ProviderCard.tsx`、`index.css`）

### Added

- 拖拽落位后 1.1s 高亮圈提示落点，自动淡出

### Fixed

- 切换目标选择器时仍停留在旧目标的供应商编辑页：现在先确认未保存修改、关闭旧目标面板，并重挂目标级内容页（MCP / Skills / 提示词 / 会话）

## [4.0.4-1] - 2026-11-06

基于官方 **v4.0.4** 的补丁层版本。

### Added

- 远端技能更新 / 卸载前自动备份到目标的 `~/.cc-switch/skill-backups/`，备份失败即中止删除
- 远端供应商用量查询（卡片与展开面板）与按 provider 精确读取的编辑器视图
- 远端会话路径 chip 改为复制远端路径；远端会话不再显示本机用量汇总
- Skills / Prompts 的查询缓存按主机 / 容器隔离，多目标互不串台
- 官方 v4.0.4 的全部改动已重新贴回，L5 门禁确认零丢失

### Changed

- 补丁层基线 `v3.20.4` → `v4.0.4`：overlay 56 个、主题补丁 10 个、i18n delta 980 个叶子
- 窗口尺寸统一为 920×650（平台配置覆盖主配置）
- 去掉视图 / app 切换的淡入淡出，消除「页面闪一下」

### Fixed

- 本地用量缓存 key 被远端维度污染，导致既有缓存与相关组件失效
- PromptPanel 撤销 / 复制、Pi 模板撤销、Hermes 记忆页草稿在 v4.0.4 重基后的本地行为回归

## [Unreleased]

### Added

- 正式开源：中英双语 README、`LICENSE`（MIT）、本更新日志
- 全平台自动构建（GitHub Actions）：Windows 便携版 + `.msi` + `-Setup.exe`、macOS `.dmg`、Linux `.deb` + `.AppImage`，命名遵循官方规则
- `scripts/_proxy.ps1`：git 代理自动探测（本机有代理就走，CI 直连）
- 42 条功能断言（`checks/feature-checks.ps1`）

### Changed

- 应用显示名与窗口标题改为 **CC Switch Magic**（走结构化覆盖，长期生效）
- `Cargo.toml` 改为**补丁机制**（`0310-rust-cargo`，含包名 `cc-switch-magic` 与新增依赖）
- 仓库改名 `cc-switch-magic` → `cc-switch-patches`（避免与编译产物同名）
- 脚本路径改用正斜杠，支持在 Linux / macOS runner 上组装
- P2 收敛侵入面：把逻辑从官方文件搬进 overlay 模块，官方文件只留一行调用
  - `database/schema.rs` 92 → 4 行
  - `lib.rs` 162 → 125 行
  - `services/proxy.rs` 47 → 6 行
  - `tray.rs` 43 → 31 行
  - `useProviderActions.ts` 59 → 20 行

### Fixed

- `App.tsx` 给 `UsageScriptModal` 传了它不接受的 props（TypeScript 类型错误）
- 补丁主题前缀重叠 —— 同一文件被写进两个补丁，导致二次应用冲突
- overlay 文件按**原字节**恢复（避免 git 往返改变换行符）
- 树比对排除规则改为按路径段判断（顶层 `node_modules` / `target` 之前未被排除）
- 补丁写入改用 `git diff --output`，避免 PowerShell 文本管道破坏非 UTF-8 字节

## [3.20.4-1] - 2026-09-28

基于官方 **v3.20.4** 的补丁层版本。

### Added

- 远端（SSH 主机 / Docker 容器）支持官方 v3.20.4 新增的第 10 个托管应用 **MiniMax Code（mcode）**：供应商读写、MCP、Skills、提示词四项能力；会话（只读 SQLite）跟随官方现状，暂不介入
- `remote/mcode.rs`：远端 `~/.minimax/config.yaml` 的读写 + `kind: custom` 过滤（加法模式，不整文件覆盖）
- 功能断言扩到 55 条（新增 J 节：11 条 mcode 断言 + 2 条回归断言）

### Fixed

- 切换页面 / 切换 app 时页面「闪一下，同一份数据像加载了两次」：`App.tsx` 的视图切换与供应商列表原本用 `AnimatePresence mode="wait"`，会先淡出并卸载旧页面、再挂载新页面，中间留出一段空白窗口（新页面又是挂载后才发请求）；改为直接渲染、即时切换
- 远端提示词路径不再静默兜底到 `claude` —— 未知应用返回错误，而不是写错文件
- 远端 MCP / Skills 的 `pi` 此前漏在清单外，已补上
- Mcode 无自动安装命令时，「安装」按钮不再弹出空白命令框，改为提示「当前版本暂未支持」

### Changed

- 补丁基线从官方 v3.20.3 升到 **v3.20.4**（`base.json`）

## [3.20.1-1] - 2026-09-12

基于官方 **v3.20.1** 的首个补丁层版本。

### Added

- 三层补丁结构：`overlay/`（55 个新文件）+ `patches/`（10 个主题补丁）+ `structured/`（i18n / 配置 / 依赖）
- 四层验证：结构（`cargo check` / `typecheck`）、逻辑（测试）、断言、还原比对
- 工具链：`apply` / `build` / `verify` / `repack` / `gen-patches` / `compare-trees`

[Unreleased]: https://github.com/Amengclass/cc-switch-patches/commits/main
[3.20.4-1]: https://github.com/Amengclass/cc-switch-patches/releases
[3.20.1-1]: https://github.com/Amengclass/cc-switch-patches/releases