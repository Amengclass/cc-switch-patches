# Changelog

本项目的所有重要变更都记录在此。

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。
本项目的「版本号」对应**所基于的官方版本**（如 `3.20.1` = 基于官方 v3.20.1）。

## [4.0.50] - 2026-12-08

### Changed

- **跟进官方 v4.0.50**（`b0950d3`）：官方新增 Agy 管理员网关提示、桌面配置命令、
  深度链接预览、WebDAV / DSH 用量与工具管理恢复等改动全部保留
- **适配官方会话解析重构**：v4.0.50 把 `parse_session_lines` 并进 `scan_session_file`
  （需要本地路径读取 fork 扩展头），远端列表改用 `remote/claude_meta.rs` 的按行解析，
  标题优先级与官方一致（custom-title > 首条用户消息 > AI 标题 > 目录名）
- 本版同时包含 4.0.49-5 / -6 / -7：代理模式切换即保存、远端漂移误报修复、悬浮窗黑条修复

## [4.0.49-7] - 2026-12-08

### Fixed

- **悬浮窗收起后的色条偶尔整条变黑**：WebView2 对隐藏窗口会停止合成，重新
  `show` 到屏幕上时首帧之前是一整块黑（实测光标移进去触发展开/再收起才恢复）。
  色条窗口改为常驻屏幕外保持「已显示」，不再 `hide`；显示到边缘后再做一次 1px
  尺寸微调强制重新布局并绘制一帧

## [4.0.49-6] - 2026-12-08

### Fixed

- **远端切换卡片后误报「远端配置已被外部修改」**：漂移检测改成按各应用实际写入的
  语义比较——Claude 只比投影写出的关键字段与供应商独有字段，卡片里的
  `permissions` / `theme` / `statusLine` 等用户键不再参与比较
- **卡片带空对象时子集判断恒为 false**：Gemini 常见的 `"config": {}` 现在按
  「没有额外要求」处理，切换后不再误报
- **「导入为新卡片」只导入供应商拥有的字段**：不再把整份 `settings.json` 的
  permissions / theme / statusLine 固化进卡片（否则导入出来的卡看着和刚切的一样，
  下次切换又会制造新的漂移）

## [4.0.49-5] - 2026-12-07

### Changed

- **切换「跟随系统代理 / 直连」立即生效**：不再需要额外点「保存」，切换后提示
  「已切换为直连」等，避免出现「看起来切了、实际没保存」的中间态
- 自定义代理保持原生布局：地址输入框、扫描/测试/清除、保存按钮仍在同一行；
  地址、用户名、密码填完后再写库，切换走再切回会保留草稿

## [4.0.49-4] - 2026-12-07

### Added

- **全局出站代理增加「直连」选项**：设置里可选「跟随系统代理 / 直连 / 自定义代理」。
  「直连」使用 `direct://` 标记，构建 HTTP 客户端时调用 `no_proxy()`，即使系统代理
  （Windows 注册表或 `HTTP_PROXY/HTTPS_PROXY/ALL_PROXY`）开着也不走代理
- IP 检测识别直连模式并显示对应说明

### Fixed

- **「留空表示直连」文案与实际行为不符**：留空实际是「跟随系统代理」。现在三态显式区分，
  旧数据（空值）仍保持跟随系统代理，不改变老用户行为

## [4.0.49-3] - 2026-12-07

### Fixed

- **Codex 切换后误报「远端配置已被外部修改」**：Codex 卡片存的是 `{auth, config(TOML)}`，
  live 是补丁后的完整文件（保留 `[mcp_servers]`、不写模型目录、`auth` 可能被清空），
  原来整份比较/比 auth 必然不等。改为只比实际写入并拥有的部分：
  `model_provider`、`model`、卡片声明的 `[model_providers.*]` 表
- **容器下拉偶尔只剩「宿主机」**：容器列表拉取失败时只清了列表、没有重试入口。
  现在打开容器下拉且列表为空时会自动补拉一次，恢复后正常显示容器

## [4.0.49-2] - 2026-12-07

### Added

- **关于页 CC Switch Magic 卡片**：官方 CC Switch 卡片下方新增一张独立卡片，
  标题 `CC Switch Magic`，显示本层版本（`v4.0.49-Magic`）并提供 GitHub / Release 入口

### Changed

- **远端终端弹窗文案**：标题「在远端打开终端」→「打开远端终端」；
  说明改为「用本机终端连接远端，在所选目录中启动 {{app}}，命令都在远端执行。
  首次连接主机会自动配置免密登录。」，明确窗口在本机、命令在远端执行
- **构建流水线**：新增 `release` 分支发版通道 —— 同一分支连续构建可命中 Rust 缓存
  （首次冷编译约 30 分钟、随 runner 负载波动；后续约 10–15 分钟），完成后自动把 `v<官方版本>-Magic`
  tag 指到该提交；tag 触发方式保持不变。
  （曾尝试把 macOS 拆成 arm64 / x64 两个 job，但 Intel runner 单核性能差，
  关键路径反而从 21 分钟涨到 30 分钟，已回滚。）

### Verified

- dev 实测：关于页第二张卡片位于官方卡片下方（间距 28px），版本与 GitHub 按钮正常渲染
- `tsc --noEmit` 通过；补丁层回环 2381 / 2381；L3 55 / 55、L5 零丢失

## [4.0.49-1] - 2026-12-07

基线跟到官方 `v4.0.49`（`def5f2a`）。官方本次发布涉及 114 个文件，其中与补丁层重叠 13 个；
两处前端重构与我们的改动落在同一段代码，已按三方合并重贴，官方新增行为一行未丢。

### Changed

- **基线升级** `v4.0.48` → `v4.0.49`：overlay / patches / structured / anchors 全部按新基线重新生成，
  13 个补丁在官方 v4.0.49 上**零冲突、零冻结**应用
- **`src/App.tsx` 三方合并**：官方把「复制供应商」的排序计划抽成 `planDuplicateSortOrder`
  （原卡没有 `sortIndex` 时按当前显示顺序补齐，修复 #4234）；合并后保留我们的远端分支——
  远端目标下这批 sort 更新仍写远端 SSOT，不写本机 DB
- **`src/hooks/useDragSort.ts` 三方合并**：接上官方的 `sortProvidersForDisplay` /
  `planDuplicateSortOrder` 抽离，同时保留补丁层的远端乐观更新、失败回滚与远端 SSOT 写回
- 官方新增的「每个应用都可配置目录」（Claude Desktop / MiniMax / Kimi / Antigravity / Copilot /
  WorkBuddy / CodeBuddy / Qoder）、agy 深链网关、终端候选等能力原样保留，补丁层不干预

### Verified

- `cargo check --lib`：通过（exit 0，仅存量 warning）
- `node node_modules/typescript/bin/tsc --noEmit`：通过
- L3 功能断言：**55 / 55 通过**
- L5 官方更新零丢失门禁：`✓ 官方更新零丢失`（151 个双方都改过的文件，豁免 0 处；
  3 条提示均为「我方旧行被官方重构」的预期项）
- repack 回环：2381 / 2381 文件，字节一致 2380，唯一差异是工具链重生成的 `src-tauri/Cargo.lock`

复现：

```powershell
.\scripts\apply.ps1 -TargetDir <空目录> -OfficialDir <官方 v4.0.49> -Version v4.0.49
.\scripts\verify.ps1 -OfficialDir <官方 v4.0.49> -Version v4.0.49 `
  -UpgradeFrom <官方 v4.0.48> -UpgradeTo <官方 v4.0.49> -OurRepo <我们的 v4.0.48 组装树>
```

## [4.0.48-5] - 2026-12-06

远端读入的语义收口：不再往候选池里塞一张随刷新重建的镜像卡，改成「只在配置漂移时提示」；
同时把远端终端窗口标题钉死成机器名，并修掉批量应用底栏的挤压。

### Added

- **远端配置漂移提示**（不是卡片）：live 与候选池里任何卡片都不同时，在列表顶部显示一行提示，
  带 `base_url · model` 摘要和两个动作——「重新应用当前卡」（把当前卡重写回 live）、
  「导入为新卡片」（显式建卡，之后就是普通卡）。提示行不参与排序 / 拖拽 / 切换，
  窄窗口自动换行，`role="status"`
- **远端终端标题钉死**：CLI 启动前设 `CLAUDE_CODE_DISABLE_TERMINAL_TITLE=1`；
  CLI 退出后的交互 shell 用 rcfile 在 PS1 末尾追加固定标题转义（Ubuntu 默认 PS1 带
  `\e]0;user@host: \w\a`，`cd` 一次标题就变）。全程显示 `CC Switch Remote - user@host [容器]`

### Changed

- **远端 live 不再自动生成 `default` 卡**：非 additive 应用只在候选池为空时首导一次（对齐本机启动导入）；
  已有卡片后不再每次刷新都 upsert 镜像卡
- **设置项改名**「SSH 远端自动读入当前配置」→「检测远端配置漂移」，并真正控制这次 live 探测：
  关闭即跳过远端读取（少一次往返），漂移提示不出现
- **批量应用底栏宽度**：Provider 来源 170px、供应商 130px，App 标识限宽 96px、间距收紧；
  长名字截断、`min-w-0` 不溢出，取消 / 批量应用不再被挤到下一行

### Fixed

- **镜像卡内容过期**：切换供应商后，旧 `default` 卡会带着上一份配置留在列表里。
  现在切换成功即从 query 缓存摘掉镜像卡（不再等 SSH 刷新），后端下一次同步也会按去重规则清理
- **内容去重**：live 与某张卡是同一份配置时（卡片字段 ⊆ live，live 里混着
  `permissions/theme/statusLine` 等无关字段，不能整份比较）不再保留第二张卡；
  `current` 指向 `default` 时自动指回那张内容相同的卡

### Verified

- dev 模式实测（宿主机 `root@192.168.37.128`）：
  - 远端面板 managed 状态下页面无任何「远端当前生效」字样，卡片高亮是唯一「当前」；
  - 状态条位置在列表内容区（模式切换条 y=67 未动，提示行从 y=100 起）；
  - 批量应用底栏总宽 738 / 内容 738，无横向溢出；
  - 远端 shell 每次提示符都发 `]0;CC Switch Remote - root@192.168.37.128`，`cd /tmp` 后不再变
- `pnpm exec tsc --noEmit` 通过；补丁层 `repack.ps1` 回环校验 2374 文件一致（仅 Cargo.lock 工具链重生成）

## [4.0.48-4] - 2026-12-06

远端体验收口：把「切换完还要去 Xshell 验证」变成点一下就能在远端终端里看到结果，
同时修掉批量应用底栏被长名字挤压、以及桌面应用在远端场景下误导性的可选状态。

### Added

- **远端「以此供应商打开终端」**：供应商卡片上的终端按钮在远端目标下可用。
  后端复用应用托管的 ed25519 密钥（`~/.cc-switch/ssh/id_ed25519`，与「密码 → 密钥」同一把），
  用已有密码/密钥连接把公钥幂等写入远端 `authorized_keys`（`~/.ssh` 700、文件 600），
  再用本机系统 `ssh` 验证免密可用；随后按**设置里的终端类型**（cmd / PowerShell /
  Windows Terminal …）启动 `ssh -t`，容器目标走 `docker exec -it`，全过程无需输入密码
- **远端与本机共用同一个「打开终端」确认弹窗**：目录 / 跳过权限确认 / 附加参数都在，
  远端只是把本地文件夹选择器换成「远端工作目录」输入（留空 = 登录目录，支持绝对路径与 `~`），
  提交走远端命令
- **远端工作目录改为常驻选择器**：弹窗打开就是「路径框 + 目录列表」，不再有
  「输入框 + 浏览…」两段式；路径框本身可输入（点一下全选，Enter 跳转、Esc 放弃），
  面包屑直接显示在框内，每段可点；列表只列目录，导航到哪底部「打开终端」就用哪
- **上一级只有一处**：路径框左侧一个向上箭头（同 Windows 资源管理器），到 `/` 时置灰
- 上次成功打开的目录按主机 / 容器分别记住，下次打开弹窗直接载入
- **终端里能看出是哪台机器**：窗口标题写成 `CC Switch Remote - user@host [容器]`，
  连接后先打印一行 `[CC Switch] Remote host: user@host (container: …)`
- **CLI 退出后不再直接断连**：落到远端交互 shell（`$SHELL -i`），可以继续 `cd` / `ls`
  检查其他目录，输入 `exit` 才断开
- 供应商未在远端生效时明确拦截：「远端当前供应商是「X」，尚未切到「Y」。请先切换后再打开终端。」
  避免终端读 live 配置时验错对象
- 桌面型应用（Claude Desktop / WorkBuddy / ZCode）在远端目标下侧栏置灰不可选，
  悬停提示「桌面应用，远端无图形环境无法运行」；切到远端时若当前停在这类应用上会自动回到 Claude

### Changed

- **批量应用底部栏固定宽度**：来源选择 180px、供应商选择 220px，App 标识限宽 120px 截断；
  超长名称不再撑开选择框、不再向右挤压「取消 / 批量应用」
- **文档收敛**：fork 时代的 `docs/enhanced-plan.md` 不再单独维护，其设计原则、范围边界与
  未完成项已合并进 `docs/MAGIC.md`（新增「定位与边界」章节，后续计划按当前代码重新核对）

### Fixed

- **远端终端默认工作目录**：默认值 `~` 被单引号包住后不会展开（`cd '~'` 报目录不存在）。
  改为空目录不 `cd`（`sh -lc` 默认在 home），`~` / `~/x` 交给 shell 做波浪号展开
- **Windows 批处理引号 / 百分号**：远端脚本里的 `exec "${SHELL}"` 双引号会提前闭合
  ssh 参数、`printf '%s'` 的 `%` 会被 cmd 展开。改为无引号的 `${SHELL:-/bin/sh}`，
  并在批处理层把 `%` 转义成 `%%`
- **确认弹窗输入被重置**：状态初始化 effect 依赖 provider 对象身份，后台查询刷新时
  会把正在输入的目录和「打开中」清空；改为依赖 `provider.id`
- **补丁层 repack 归属**：`agy.rs` / `zcode.rs` / `AppGlyph.tsx` 的完整 diff 由独立补丁
  （0141/0142/0250）拥有，`gen-patches.ps1` 显式排除，避免主题补丁重复收录后回环应用冲突；
  `dsh_config.rs` 只被独立补丁占一个 hunk，其独立补丁合并回 `0120-rust-adaptations.patch`

### Verified

- 宿主机（Ubuntu + 本机 SSH）与容器（`test_docker`）各实测一次：点开终端后远端
  `claude` 在新 pty 启动，本地 ssh 连接保持；容器命令为
  `ssh ... "docker exec -it 'test_docker' sh -lc 'exec claude'"`
- 未切换供应商时点击返回明确的中文提示（toast：
  「打开终端失败: 远端当前供应商是「CLI claude」，尚未切到「OpenCode Go」。…」）；
  桌面应用置灰、底栏宽度均通过 DOM 计算样式核对
- 远端目录浏览：点「浏览…」列出 `/root` 下全部目录，进入 `.claude` 后「选择此目录」
  回填 `/root/.claude`；再次打开弹窗时按主机记住该目录
- 选择 `/root/.claude` 确认后生成
  `cc_switch_remote_<pid>_*.bat`，远端进程树为
  `sh -lc cd '/root/.claude' || …; claude --dangerously-skip-permissions; …; exec ${SHELL:-/bin/sh} -i`，
  `readlink /proc/<claude>/cwd` = `/root/.claude`；窗口标题为
  `CC Switch Remote - root@192.168.37.128`
- CLI 退出后的 shell 兜底单独用 `ssh -tt` 验证：脚本执行完 `exec ${SHELL:-/bin/sh} -i`
  后出现远端交互提示符，能执行 `pwd`，输入 `exit` 才断开
- Windows 批处理 `%` 转义实测：`echo printf %%s done` 输出 `printf %s done`，
  远端 pty 的 `ps` 中命令为 `printf '%s'`（未被 cmd 吞掉）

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