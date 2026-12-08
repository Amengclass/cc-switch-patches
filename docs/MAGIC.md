# 我们比官方多了什么（MAGIC）

> 基线：官方 `v4.0.50`。本文是**人读清单**，机器校验见 `checks/feature-checks.ps1`。
> 规模：**新增 70 个文件 / 修改 213 个（含结构化 11 个）/ 删除 1 个**。补丁以「官方源码 + 本补丁层」方式组装，见 [README](../README.md)。
> **本文同时承接 fork 时代 `docs/enhanced-plan.md` 的职责**：设计原则、范围边界、后续计划，
> 以及原来的三份附录（冲突 env 名单 / 切换生效提示 / 风险与对策）都已并入本文；
> 旧文档仅作历史参考（其待办已在 2026-12-06 按当前代码逐项核对，多数已完成）。

---

## 零、定位与边界（设计原则）

- **定位**：「一处配置、多机生效」的统一控制面——在本机 GUI 定义 Provider，应用到本机 + 任意远程主机 / 容器；
  不是单纯的文件同步工具。原版 Web 版是「在服务器上开网页改服务器自己的配置」，本层是「本机 GUI 直连任意远端」。
- **范围**：上游功能一处不裁（多 CLI 切换、MCP、Prompts、Skills、会话、云同步、深链等全部保留）；
  新增能力只有三类——SSH 远端统一控制面、桌面悬浮球、少量本地体验增强。
- **上游零裁剪 / 同步策略**：远程能力作为独立新增层叠加，不 fork 业务逻辑；上游同步按需 merge / 补丁重放，
  冲突只允许出现在补丁层，不落在官方代码里。
- **本机优先**：本机实现是远端功能的标准参考；配置产出追求与本机逐字节一致，本机代码能不改就不改；
  改动不得破坏原生 cc-switch 行为（第一守则）。
- **可还原**：设置里关闭「启用远端功能」即回到原生体验，只隐藏入口、不删数据。
- **写远端**：临时文件 + `rename` 原子写回，失败保留 `.bak` 回滚；不承诺「实时生效」，
  提示只描述确定行为并给出验证方式。
- **鉴权与连接**：密码用 Windows DPAPI 加密；支持私钥、应用托管密钥、单跳 ProxyJump、
  `~/.ssh/config` 别名解析；`ssh-agent` 与多跳暂未支持。
- **终端**：配置管理走 `russh`（可精确回传错误、不依赖本机 ssh）；「打开终端」则按设计调用系统 `ssh`，
  因为它需要真实 pty 与用户交互。

---

## 一、SSH 远程主机统一控制面（核心）

> 定位「**一处配置、多机生效**」：在本机 GUI 定义 Provider，直接应用到本机 + 任意远程主机 / Docker 容器。

### 远程主机管理
- SSH 连接 · 主机 CRUD（名称/host/port/用户名/密码）
- 密码用 **Windows DPAPI** 加密存 `~/.cc-switch/remote_passwords.json`
- 测试连接（russh，含超时控制）
- 读取远端 `~/.claude/settings.json` 并展示当前 Provider / 模型 / env
- 检测远端 CLI 安装状态（各 app 独立）

### 远程切换 Provider
- env 块合并 → **原子写回**（远端临时文件 + rename）→ 失败回滚（`.bak`）
- 切换后明确提示生效方式（本机/远端、claude 运行中/未运行）
- 切换提速：宿主机从多趟 SFTP（15~20 RTT）改为**一次 exec + stdin 管道**（~1 RTT）
- CLI 应用全覆盖：claude / codex / gemini / grokbuild / opencode / openclaw / hermes /
  pi / mcode(MiniMax) / kimi / dsh / agy / omp / copilot / workbuddy / codebuddy / zcode / qoder
  （桌面型 Claude Desktop / WorkBuddy / ZCode 无远端 CLI，远端目标下置灰）
- 产出与本机逐字节一致（复用本机 catalog / live config / auth 判定链路）

### 远端 live 与候选池的关系（2026-12-06 重新设计）

候选池永远是远端 SSOT（`~/.cc-switch/providers/{app}.json`）；live 文件只作为「这台机器实际在跑什么」读取，
不再派生成一张可切换的卡片。

- **非 additive（claude / codex / gemini / grokbuild）**：SSOT 为空时首导一次 `default`（对齐本机启动导入）；
  之后不再自动建镜像卡。live 与某张卡一致时什么都不显示，「当前」只由卡片高亮表达。
- **漂移提示**：live 与所有卡都不同时，在列表顶部显示一行提示（不是卡片、不参与排序/拖拽/切换），
  带 `base_url · model` 摘要和两个动作——「重新应用当前卡」（把当前卡重写回 live）、「导入为新卡片」（显式建卡）。
- **路由托管**：live 是 `PROXY_MANAGED` 占位时显示中性提示，不参与卡片逻辑。
- **开关**：设置 → 「检测远端配置漂移」控制是否做这次探测；关闭可省一次远端读。
- **比较口径**：Claude 用「卡片投影 ⊆ live」；Codex 的 live 是打补丁后的完整 TOML，
  只比 `model_provider` / `model` / 卡片声明的 `[model_providers.*]` 表，
  忽略 `[mcp_servers]` 等用户段和会被官方清空的 auth。
- **为什么不做镜像卡**：卡片是可切换的选项，观测是状态；混在一起会出现「两个当前 / 删了又回来 / 切换后旧卡残留」，
  且 live 里混着 `permissions/theme/statusLine` 等无关字段，只能做子集比较，天然不精确。

### 目标选择器 + Docker 容器
- 头部连体胶囊选择器：**本机 / 服务器 / 容器**，实时探活（在线绿点 / 离线灰点）
- 容器目标：`docker ps` 列表 + 容器下拉
- 各面板均已按目标分流

### 远程功能面板
| 面板 | 能力 |
|---|---|
| Sessions | 浏览 / 查看消息 / 删除远端 `~/.claude/projects/*.jsonl`（含 SQLite hybrid：hermes / opencode） |
| MCP | 读写远端 `~/.claude.json` 的 `mcpServers`（原子写回） |
| Prompts | 远端 `~/.cc-switch/prompts.json` SSOT + 启用项写 `~/.claude/CLAUDE.md` |
| Skills | 远端 SSOT + `skills.json` + symlink/copy，与本机完全对称（含 ZIP 安装 / 导入 / 更新） |

### 批量应用
- 全屏面板：多选宿主机/容器 + 搜索 + 逐落点实时进度
- 后端广播命令一次连接改完，一键把**一个 Provider**推到多个落点
- 底部固定栏可选 **Provider 来源**（本机 / 各宿主机 / 各容器），后端按所选来源读完整定义再写入落点 SSOT
- 底部栏固定宽度（来源 170 / 供应商 130），长名字截断、`min-w-0` 不溢出，不挤压取消/应用按钮

### 远端打开终端
- 供应商卡片上的「打开终端」在远端目标下可用：与本机共用同一个确认弹窗
  （远端工作目录 / 跳过权限确认 / 附加参数）
- 远端工作目录是**常驻选择器**：路径框 + 目录列表一直显示（宿主机走 shell、
  容器走 `docker exec`）；路径框内是面包屑，点任意一段跳转；左侧唯一的 ↑
  回上一级；路径框可直接输入，Enter 跳转、Esc 放弃；列表只列目录，
  底部「打开终端」直接使用当前目录
- 复用应用托管的 ed25519 密钥（`~/.cc-switch/ssh/id_ed25519`），幂等写入远端
  `authorized_keys`（700/600），本机系统 `ssh` 免密直连；不改用户 `~/.ssh`、不改主机认证方式
- 终端类型跟随设置里的「首选终端」；容器目标自动用 `docker exec -it`
- 窗口标题与连接横幅标明 `user@host` / 容器名；CLI 退出后落到远端交互 shell，
  可继续检查目录，`exit` 才断开
- **标题钉死**：CLI 启动前设 `CLAUDE_CODE_DISABLE_TERMINAL_TITLE=1`（否则 Claude 启动后把标题改成
  「✳ Claude Code」）；CLI 退出后的交互 shell 用 rcfile 在 PS1 末尾追加固定标题转义
  （Ubuntu 默认 PS1 带 `\e]0;user@host: \w\a`，`cd` 一次标题就变），保证全程显示机器名
- 首次在某目录启动时 Claude Code 会问「是否信任此文件夹」（Enter = 信任）；这是 CLI 自己的确认，
  不是终端卡住，信任状态由 CLI 自行持久化
- 供应商未在远端生效时明确拦截，避免拿错配置验证

### 桌面应用的远端边界
- Claude Desktop / WorkBuddy / ZCode 没有可在无图形环境运行的 CLI：
  远端目标下侧栏置灰不可选（悬停说明原因），批量应用也排除
- 切到远端时若当前停在桌面应用上，自动回到 Claude

### 路由托管 / 接管
- SSH 反向隧道按意图对账（不重建连接）+ 端口动态化
- per-container DNAT（按容器 IP），容器×app 独立接管开关
- 隧道失败自动降级直连 + 警告提示 + DB 开关回退
- **本机代理按「远端各自」的当前供应商路由**（`PROXY_MANAGED:<host_id>` token 标记）
- 宿主机仅需开放 22 端口

### 远端功能总开关
- 设置 → 通用 → 远端设置：「启用远端功能」默认开启
- 关闭即**还原原生 cc-switch**（隐藏全部远端入口，不删数据）

---

## 二、桌面悬浮球（加速球）

- 桌面常驻透明小球 + 悬停展开面板（各 app 当前供应商 / 模型 / 余量）
- 独立窗口：透明 + 置顶 + 无边框 + 跳过任务栏；`floating.html` 独立 Vite 入口
- 拖动：Rust 端 `GetCursorPos` 全局光标轮询 + `GetAsyncKeyState`，绕开 WebView 事件
- 单击开主窗；松手边缘吸附（速度可调：快/中/慢/关闭）
- **边缘收起**：拖到屏幕边缘收成细条胶囊，悬停展开
- 右键菜单（设置 / 隐藏），与面板互斥
- 余量显示：**只读 `UsageCache` 缓存，绝不主动查 API**
- 显示目标：置顶 app 优先，否则跟随最近活跃
- 路由接管状态实时同步（流心动画边框）

---

## 三、本地体验增强

- **图像拦截钩子**：三道闸防止纯文本模型因上下文含图片块触发 400
  （PreToolUse `Read` / PreToolUse `*screenshot*` / PostToolUse `mcp__*`）
- **关于页 Magic 卡片**：官方 CC Switch 卡片下方单独一张 `CC Switch Magic` 卡片，
  显示本层版本并提供 GitHub / Release 入口
- **更新提示回归上游**：用官方 `UpdateBadge`，新增 `show_update_badge` 开关
- **窗口尺寸** 920×650（改 `tauri.windows.conf.json`，平台配置会 merge 覆盖主 config）
- Sonner toast portaling 修复、目标选择器可滚动、聚焦样式统一

---

## 四、其它

- OpenClaw 支持（MCP 模块 + 配置读写 + 远端 env/tools/agents 面板）
- 独立子 crate `src-tauri/sqlite-helper/`（远端 SQLite 会话直查）

---

## 后续计划

> 来源：fork 时代 `docs/enhanced-plan.md` 的未完成项 + 本补丁层新增计划，
> 已于 2026-12-06 按当前代码逐项核对。原文档里已落地的事项（`APP_INSTALL_CMDS` 包名、
> 远端 Skills 备份/恢复/更新、悬浮窗与主界面 i18n、批量应用 Provider 池来源、
> hermes / openclaw 远端面板等）不再重复列出。

| 优先级 | 事项 | 现状 / 说明 |
|---|---|---|
| 中 | **远端终端扩展到其余 CLI** | 当前白名单 claude / codex / agy / grokbuild / copilot；待补 gemini、opencode、kimi、dsh、codebuddy、qoder、omp(`pi`)。每个应用需先确认：远端启动命令、配置目录、环境变量 / 临时配置、远端安装检测 |
| 低 | **目录选择器增强** | 已支持面包屑 / 上一级 / 直接输入；待补「新建目录」「显示隐藏目录」开关 |
| 低 | **多跳 ProxyJump / ssh-agent** | 当前仅单跳，多跳逗号列表取第一跳；无实际需求前不做 |
| 低 | **团队共享与审计** | 切换记录、操作日志、只读成员视图；`host_switches` 表未落地 |
| 低 | **macOS 打包验证** | Windows 已验证；macOS 构建 / 签名未验证，README 随版本更新 |
| 不做 | **远端隧道监听地址跨机可配** | 当前固定回环；无跨机需求，明确不提前实现（要做需远端 sshd `GatewayPorts clientspecified`） |

---

## 附录 A：冲突环境变量名单（`ANTHROPIC_*`）

```
ANTHROPIC_API_KEY
ANTHROPIC_AUTH_TOKEN
ANTHROPIC_BASE_URL
ANTHROPIC_MODEL
ANTHROPIC_SMALL_FAST_MODEL
ANTHROPIC_DEFAULT_OPUS_MODEL
ANTHROPIC_DEFAULT_SONNET_MODEL
ANTHROPIC_DEFAULT_HAIKU_MODEL
ANTHROPIC_CUSTOM_HEADERS
ANTHROPIC_PROXY_URL
```

扫描命中规则：`export ANTHROPIC_<上述名单>=...` 或 `set -x ANTHROPIC_...`；命中即提示冲突并纳入清理候选，
清理前强制 `.bak`，删除而非覆盖。

## 附录 B：切换生效方式提示

| 场景 | 提示内容 |
|---|---|
| 本机 · claude 未运行 | 「已写入 `~/.claude/settings.json`，下次启动 `claude` 生效」 |
| 本机 · claude 运行中 | 「热重载已生效；若未开启热重载，重启当前会话生效」 |
| 远程 · claude 未运行 | 「已写入远端 `~/.claude/settings.json`，SSH 登录后运行 `claude` 即生效」 |
| 远程 · claude 运行中 | 「新会话立即生效；已运行会话按热重载生效」 |
| 任一 · 清理过冲突 env | 「已清理冲突变量，请 `source ~/.bashrc` 或重新登录终端；原值已备份至 `settings.bak`」 |

## 附录 C：风险与对策

| 风险 | 对策 |
|---|---|
| 上游同步成本 | 按需 merge / 补丁重放，阶段性质检；关键修复手动 cherry-pick |
| 远端 SFTP 原子 rename 在部分服务器行为不一致 | 先在目标机型验证；失败回滚到 `.bak` |
| env 清理误删用户配置 | 强制 `.bak` + diff 预览 + 二次确认，删除而非覆盖 |
| 远端 `~/.claude` 不可写 | 切换前预检可写，不可写则报明确错误 |
| 密码明文风险 | DPAPI 加密；提供「每次询问」选项 |
| 热重载对远端是否真生效不确定 | 提示文案不承诺「实时生效」，只描述确定行为并给出验证命令 |

## 我们删掉的官方文件（1 个）

| 文件 | 原因 |
|---|---|
| `session-manager.md` | 已过时；内容由 `docs/MAGIC.md` 与官方文档承接（fork 时代的 `enhanced-plan.md` 也已收敛进本文） |
