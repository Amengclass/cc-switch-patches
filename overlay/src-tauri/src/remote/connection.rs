//! SSH 连接与认证(russh 0.62,纯 Rust,无 C 工具链依赖)。
//!
//! 反向隧道机制（远端 app 走本机代理）：
//! 远端 app → `REMOTE_TUNNEL_LISTEN_ADDR:port`（远端 sshd 隧道入口）
//!   → SSH 隧道 → 本机 `server_channel_open_forwarded_tcpip`
//!   → 回连本机代理实际监听处（`TUNNEL_HOST` 同步 listen_address）
//!   → 本机代理转发到真实 API。
//! 注意两个地址默认都是 127.0.0.1 但语义不同：REMOTE 是「远端 sshd 监听」
//! （写死回环，无需 GatewayPorts）；TUNNEL_HOST 是「本机代理监听」
//! （随 listen_address 动态同步，用户可改）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use russh::client::{self, ChannelOpenHandle, Handle, Msg};
use russh::Channel;
use russh_sftp::client::SftpSession;
use tokio::io::AsyncReadExt;

use super::{AuthMethod, RemoteHost};

/// 反向隧道端口：默认 15721，随本机代理实际监听端口动态同步
/// （`commands.rs` 在开关/切换前经 `set_tunnel_port` 更新）。
static TUNNEL_PORT: AtomicU16 = AtomicU16::new(15721);

/// 更新反向隧道端口（与 ProxyStatus.port 对齐）。幂等，可在任意时刻调用。
pub fn set_tunnel_port(port: u16) {
    if port != 0 {
        TUNNEL_PORT.store(port, Ordering::Relaxed);
    }
}

fn tunnel_port() -> u16 {
    TUNNEL_PORT.load(Ordering::Relaxed)
}

/// 反向隧道回连本机时用的地址：默认 127.0.0.1，随本机代理实际监听地址动态同步
/// （`commands.rs` 经 `set_tunnel_host` 更新）。归一化：0.0.0.0 → 127.0.0.1，
/// :: → ::1（客户端无法用通配地址连接，与 `build_proxy_urls` 同一套规则）。
/// 用 `Option` 避免 static 初始化里的非常量调用（`to_string` 不允许）。
/// 与远端侧 `REMOTE_TUNNEL_LISTEN_ADDR`（sshd 隧道监听，写死）配套，见模块顶部机制说明。
static TUNNEL_HOST: Mutex<Option<String>> = Mutex::new(None);

/// 更新反向隧道回连地址（与 ProxyStatus.address 对齐）。幂等，可在任意时刻调用。
/// 0.0.0.0 / :: 是「监听所有网卡」的通配地址，回连时归一化为对应回环地址。
pub fn set_tunnel_host(address: &str) {
    if address.is_empty() {
        return;
    }
    let normalized = match address {
        "0.0.0.0" => "127.0.0.1".to_string(),
        "::" => "::1".to_string(),
        other => other.to_string(),
    };
    match TUNNEL_HOST.lock() {
        Ok(mut g) => *g = Some(normalized),
        Err(p) => *p.into_inner() = Some(normalized),
    }
}

fn tunnel_host() -> String {
    match TUNNEL_HOST.lock() {
        Ok(g) => g.clone().unwrap_or_else(|| "127.0.0.1".to_string()),
        Err(p) => p
            .into_inner()
            .clone()
            .unwrap_or_else(|| "127.0.0.1".to_string()),
    }
}

/// 主机级反向隧道状态：host_id → 是否有任一存活连接持有隧道。
///
/// 隧道是「主机」级资源——任何一条连接把远端 15721 绑定成功，整台主机的
/// 远端接管即走隧道。多条并发连接只有第一条能绑定，其余 tcpip_forward 会被
/// EADDRINUSE 拒绝（"rejected by the other party"），这**不代表隧道不存在**。
/// 所以把真实状态提到主机级共享：`tunnel_is_active()` 查这里，避免 reapply 恰好
/// 落在非持连接上时误判「隧道未建立」而降级直连、回退开关。
static HOST_TUNNEL_STATE: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// 记录/清除某主机的隧道状态（true = 有任一连接持有；false = 无）。
fn set_host_tunnel(host_id: &str, active: bool) {
    let mut g = HOST_TUNNEL_STATE.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    if active {
        map.insert(host_id.to_string(), true);
    } else {
        map.remove(host_id);
    }
}

/// 某主机当前是否已有可用反向隧道（任一连接持有）。
fn host_tunnel_is_active(host_id: &str) -> bool {
    let g = HOST_TUNNEL_STATE.lock().unwrap();
    g.as_ref()
        .and_then(|m| m.get(host_id))
        .copied()
        .unwrap_or(false)
}

/// 远端 sshd 隧道监听地址（tcpip_forward 请求的地址）。
/// 唯一真源：connection.rs 隧道请求、providers.rs 的 base_url/DNAT 均引用此常量，
/// 保证「sshd 监听地址」与「远端 app 连的地址」配套一致（跨机方案见 enhanced-plan.md）。
/// 与 TUNNEL_HOST（本机代理监听地址，回连用）语义不同，勿混淆。
pub const REMOTE_TUNNEL_LISTEN_ADDR: &str = "127.0.0.1";

/// 认证时接受任意主机密钥。
/// TODO(M2):引入 known_hosts 校验,防止中间人攻击。
#[derive(Clone, Debug)]
pub struct RemoteHandler;

impl client::Handler for RemoteHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::ssh_key::PublicKey,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }

    /// 反向隧道：远端连上本机声明的 127.0.0.1:端口（即远端 localhost:15721）时，
    /// 把该 SSH 通道桥接到本机对应端口（cc-switch 本地代理）。
    /// 仅当本机对该连接发起过 tcpip_forward 时才会触发，不会干扰其他功能。
    /// 回连目标用 `tunnel_host():tunnel_port()`（本机代理实际监听处），而非远端传来的
    /// `connected_address`——否则本机代理监听地址一改（如自定义局域网 IP），
    /// 远端传来的仍是 127.0.0.1，隧道桥接就会失败。
    #[allow(clippy::too_many_arguments)]
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<Msg>,
        _connected_address: &str,
        _connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        let target = format!("{}:{}", tunnel_host(), tunnel_port());
        tokio::spawn(async move {
            let upstream = match tokio::net::TcpStream::connect(&target).await {
                Ok(s) => s,
                Err(e) => {
                    log::warn!("反向隧道桥接失败（本机 {target} 不可达: {e}）");
                    return;
                }
            };
            let (mut ssh_side, mut tcp_side) = (channel.into_stream(), upstream);
            let _ = tokio::io::copy_bidirectional(&mut ssh_side, &mut tcp_side).await;
        });
        Ok(())
    }
}

/// 已建立的远程会话:持有 SSH 通道与 SFTP 句柄。
/// 池内以 `Arc<RemoteSession>` 共享同一底层连接；字段访问经 deref coercion
/// 在 `&Arc<RemoteSession>` 上照常工作（38 处调用点零改动）。
pub struct RemoteSession {
    pub channel: Handle<RemoteHandler>,
    pub sftp: SftpSession,
    /// 本连接所属 host_id：隧道状态按主机共享，查询主机级状态需要它。
    host_id: String,
    /// 反向隧道是否由【本连接】建立（远端 15721 → 本机代理）。
    /// 用互斥锁保护：取连接时按宿主当前意图对账（补建/取消），不重建连接。
    /// 注意这只是「本连接是否持有」；整机是否可用看主机级 HOST_TUNNEL_STATE。
    tunnel_active: Mutex<bool>,
    /// ProxyJump：跳板机连接。目标连接的传输跑在它的 direct-tcpip 通道上，
    /// 必须与目标连接同生命周期（提前 drop 会把目标连接一起断掉）。
    _jump: Option<Arc<Handle<RemoteHandler>>>,
}

impl Drop for RemoteSession {
    fn drop(&mut self) {
        // 本连接是隧道持有者且被丢弃（池淘汰/验活失败/操作结束）→ 主机级
        // 隧道状态应随之清除：远端 sshd 会在连接关闭时释放 15721 转发，
        // 若不清理，主机级状态会残留 true，误以为隧道仍可用。
        let held = self.tunnel_active.lock().map(|g| *g).unwrap_or(false);
        if held {
            set_host_tunnel(&self.host_id, false);
        }
    }
}

/// 把参数安全地包进单引号（POSIX shell 转义）：单引号内一切字面化，
/// `$`、反引号、`$(...)`、换行都不会被外层 shell 展开。参数里的单引号按
/// `'\''` 转义，因此也可安全包裹整段含引号的脚本。
pub fn shell_quote(s: &str) -> String {
    // POSIX 单引号转义：闭合 → 插入转义后的单引号 → 再打开。
    // 不能用双引号兜底：调用方经常把整段脚本（含 `$f`、`$(...)`）再包一层
    // `sh -c`，双引号会让外层 shell 提前展开变量/命令替换，脚本到内层时已经
    // 是空值（远端 SQLite 库探测、sha256 冲突校验都曾因此静默失效）。
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl RemoteSession {
    /// 本连接所属的 host_id（远端接管路由标记写入 live 时需要）。
    pub fn host_id(&self) -> &str {
        &self.host_id
    }

    /// 反向隧道是否已建立（远端 127.0.0.1:port → 本机代理）。
    /// 供切换判定用：意图走路由但隧道未建时，应降级直连并提示用户。
    ///
    /// 以**主机级**状态为准：任一存活连接持有隧道即视为本主机可用
    /// （并发多连接只有第一条能绑定远端端口，其余被拒属正常，不代表没隧道）。
    pub fn tunnel_is_active(&self) -> bool {
        if host_tunnel_is_active(&self.host_id) {
            return true;
        }
        match self.tunnel_active.lock() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        }
    }

    /// 本连接是否「自己」持有反向隧道（不含主机级共享状态）。
    /// 用于连接池换入换出时判断「不要挤掉持隧道的连接」。
    fn session_holds_tunnel(&self) -> bool {
        match self.tunnel_active.lock() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        }
    }

    /// 按宿主当前意图对账反向隧道（远端 127.0.0.1:15721 → 本机代理）：
    /// - 意图要隧道且未建 → 补发 tcpip_forward；
    /// - 意图不要隧道且已建 → 撤销 cancel_tcpip_forward；
    /// - 其余情况（已一致）不动。
    ///   全程复用现有连接，不重建。成功/撤销会同步**主机级**隧道状态
    ///   （HOST_TUNNEL_STATE）：绑定成功即整机可用，不依赖本连接是唯一持有者。
    pub async fn sync_route_tunnel(&self, host_id: &str, host_display: &str, wants_tunnel: bool) {
        // 锁内只做状态判定（不跨 await）：决定动作后立即释放锁。
        enum Action {
            None,
            Forward,
            Cancel,
        }
        let action = {
            let active = match self.tunnel_active.lock() {
                Ok(g) => *g,
                Err(p) => *p.into_inner(),
            };
            match (wants_tunnel, active) {
                (true, false) => Action::Forward,
                (false, true) => Action::Cancel,
                _ => Action::None,
            }
        };
        let port = tunnel_port();
        match action {
            Action::None => {}
            Action::Forward => {
                match self
                    .channel
                    .tcpip_forward(REMOTE_TUNNEL_LISTEN_ADDR, port as u32)
                    .await
                {
                    Ok(_) => {
                        if let Ok(mut g) = self.tunnel_active.lock() {
                            *g = true;
                        }
                        set_host_tunnel(host_id, true);
                        log::info!(
                            "主机 {host_display} 已建立反向隧道：远端 {}:{port} → 本机代理",
                            REMOTE_TUNNEL_LISTEN_ADDR
                        );
                    }
                    Err(e) => {
                        // 端口可能已被本机另一条连接持有（并发多连接只有第一条能
                        // 绑定，其余 EADDRINUSE 被拒）→ 主机隧道其实存在，仅 debug；
                        // 真失败（远端禁了端口转发）时主机级状态为 false，才告警。
                        if host_tunnel_is_active(host_id) {
                            log::debug!(
                                "主机 {host_display} 本连接未抢到隧道（其他连接已持有），共享主机隧道: {e}"
                            );
                        } else {
                            log::warn!(
                                "主机 {host_display} 反向隧道建立失败（本机路由不可用）: {e}"
                            );
                        }
                    }
                }
            }
            Action::Cancel => match self
                .channel
                .cancel_tcpip_forward(REMOTE_TUNNEL_LISTEN_ADDR, port as u32)
                .await
            {
                Ok(()) => {
                    if let Ok(mut g) = self.tunnel_active.lock() {
                        *g = false;
                    }
                    set_host_tunnel(host_id, false);
                    log::info!("主机 {host_display} 已撤销反向隧道");
                }
                Err(e) => log::warn!("主机 {host_display} 反向隧道撤销失败: {e}"),
            },
        }
    }

    /// 在已建立的 SSH 会话上执行一条 POSIX sh 脚本，并把数据流式传入 stdin。
    /// **强制 `sh -c`**：不依赖远端默认 login shell（zsh/fish 等语法差异防护）。
    /// 数据经 base64 编码后写入，脚本需自行 `base64 -d` 解码（见 write_settings_with_backup）。
    pub async fn exec_with_stdin(&self, script: &str, stdin_data: &[u8]) -> Result<String, String> {
        let cmd = format!("sh -c {}", shell_quote(script));
        exec_command_with_stdin(&self.channel, &cmd, stdin_data).await
    }

    /// 读取远端文件文本（不存在 / 为空时返回 None）。
    /// 走 exec `cat`（宿主机 `sh -c` / 容器 `docker exec`），不依赖 SFTP
    /// （容器目标无 SFTP）。供远端读-改-写类切换（gemini settings.json 等）使用。
    ///
    /// 用 [`exec_command_raw`]（不 trim）：文件末尾换行必须原样保留，
    /// 否则用读回内容算的 sha256 与磁盘真文件对不上。
    pub async fn read_remote_text(
        &self,
        path: &str,
        container: Option<&str>,
    ) -> Result<Option<String>, String> {
        let cat = format!("cat {} 2>/dev/null", shell_quote(path));
        let cmd = match container {
            None => format!("sh -c {}", shell_quote(&cat)),
            Some(c) => {
                let ops = super::docker::DockerExecFileOps::new(&self.channel, c)?;
                format!("docker exec {} sh -c {}", ops.container, shell_quote(&cat))
            }
        };
        let out = exec_command_raw(&self.channel, &cmd).await?;
        Ok(if out.is_empty() { None } else { Some(out) })
    }

    /// 写远端文件：目标存在才备份 `.bak`；`base64 -d > tmp && mv tmp path` 原子替换，
    /// 任一环节失败走 `|| rm -f tmp` 清理临时文件（磁盘满/权限不足不留残）
    /// - 数据 base64 编码经 stdin 管道传入，不嵌入命令字符串，无大小限制
    ///
    /// `expected_hash` 为写前读到的文件 sha256（十六进制）：非 None 时在同一脚本内
    /// 先校验远端文件未被外部修改，不一致则输出 `REMOTE_CONFLICT` 并返回 Err
    /// （脏写防护，0 额外 RTT）；None 跳过校验（claude 保持历史行为）。
    pub async fn write_settings_with_backup(
        &self,
        path: &str,
        content: &str,
        container: Option<&str>,
        expected_hash: Option<&str>,
    ) -> Result<(), String> {
        // 远端 live 配置（claude settings.json、gemini .env、codex config.toml、
        // openclaw.json、agy config.json 等）都可能含 API Key：默认按 600 落盘。
        // 调用方需要别的权限时走 *_mode 版本显式指定。
        self.write_settings_with_backup_mode(path, content, container, expected_hash, Some("600"))
            .await
    }

    /// 只改权限，不碰内容（内容没变化时也要保证含密钥文件的 600）。
    pub async fn ensure_mode(
        &self,
        path: &str,
        container: Option<&str>,
        mode: &str,
    ) -> Result<(), String> {
        let script = format!("chmod {} {}", mode, shell_quote(path));
        let cmd = match container {
            None => format!("sh -c {}", shell_quote(&script)),
            Some(c) => {
                let ops = super::docker::DockerExecFileOps::new(&self.channel, c)?;
                format!(
                    "docker exec {} sh -c {}",
                    ops.container,
                    shell_quote(&script)
                )
            }
        };
        exec_command_raw(&self.channel, &cmd).await.map(|_| ())
    }

    /// 与 [`Self::write_settings_with_backup`] 相同，额外在替换后设置文件权限。
    /// 含密钥的配置（`~/.dsh/.credentials.yaml` 等）远端必须 600：DSH 等应用会直接
    /// 拒绝加载「其他用户可读」的凭据文件，本机 `atomic_write_private` 也是这个模式。
    pub async fn write_settings_with_backup_mode(
        &self,
        path: &str,
        content: &str,
        container: Option<&str>,
        expected_hash: Option<&str>,
        mode: Option<&str>,
    ) -> Result<(), String> {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(content.as_bytes());
        let parent = match path.rsplit_once('/') {
            Some((d, _)) if !d.is_empty() => d,
            _ => "/",
        };
        let tmp = format!("{path}.ccswitch.tmp");
        let hash_guard = match expected_hash {
            Some(h) if !h.is_empty() => format!(
                // 远端没有 sha256sum（精简容器常见）时算不出真实值，此时**放行**而不是
                // 拿空串去比：宁可漏过一次校验，也不能误报「已被外部修改」挡住正常切换。
                "cur=$(sha256sum {p} 2>/dev/null | cut -d' ' -f1); \
                 if [ -f {p} ] && [ -n \"$cur\" ] && [ \"$cur\" != '{h}' ]; then echo REMOTE_CONFLICT; exit 0; fi; ",
                p = shell_quote(path),
                h = h,
            ),
            _ => String::new(),
        };
        let chmod = match mode {
            // .bak 与正本同样是含密钥的配置，权限要一起收紧。
            Some(mode) => format!(
                " && chmod {mode} {p} && {{ [ ! -f {bak} ] || chmod {mode} {bak}; }}",
                p = shell_quote(path),
                bak = shell_quote(&format!("{path}.bak")),
            ),
            None => String::new(),
        };
        let script = format!(
            "{guard}[ -f {p} ] && cp {p} {bak}; mkdir -p {parent} && (base64 -d > {tmp} && mv {tmp} {p}{chmod}) || rm -f {tmp}; echo ATOMIC_OK",
            guard = hash_guard,
            p = shell_quote(path),
            bak = shell_quote(&format!("{path}.bak")),
            parent = shell_quote(parent),
            tmp = shell_quote(&tmp),
            chmod = chmod,
        );
        let out = match container {
            // 宿主机：强制 sh -c（不依赖远端默认 login shell）
            None => self.exec_with_stdin(&script, b64.as_bytes()).await?,
            // 容器：docker exec -i，容器名沿用 DockerExecFileOps 的合法性校验
            Some(c) => {
                let ops = super::docker::DockerExecFileOps::new(&self.channel, c)?;
                let cmd = format!(
                    "docker exec -i {} sh -c {}",
                    ops.container,
                    shell_quote(&script),
                );
                exec_command_with_stdin(&self.channel, &cmd, b64.as_bytes()).await?
            }
        };
        if out.contains("REMOTE_CONFLICT") {
            return Err(format!(
                "远端 {path} 已被外部修改，切换中止（避免覆盖你的改动）；如需强制覆盖请手动处理"
            ));
        }
        Ok(())
    }
}

/// 连接空闲超时：超过 10 分钟未使用的连接在下次取用/清理时丢弃重建。
/// 对齐 OpenSSH ControlPersist 主流值（Debian/Ubuntu 默认 10m），配合
/// keepalive 心跳保证长连接不被 NAT/防火墙掐断。
const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(600);
/// keepalive 心跳间隔：很多路由器/NAT 对静默 TCP 连接 5 分钟无数据即掐断。
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(60);
/// 验活命令（毫秒级往返，确认池中连接仍有效）。
const POOL_PROBE_CMD: &str = "printf ok";
/// 池最多保留的连接数：超出时丢弃最久未用的（防主机多时堆积）。
const POOL_MAX_SIZE: usize = 8;

/// 池化连接：SSH 会话 + 最近使用时间。
struct PooledSession {
    session: Arc<RemoteSession>,
    last_used: Instant,
}

/// 全局连接池：按 host_id 缓存已建立的 SSH 会话。
///
/// 用静态而非挂在 AppState：`connect()` 是自由函数，38 处命令调用点零改动；
/// 进程退出自动释放；测试用假 host（id 唯一）天然隔离。
/// Option 包装：`HashMap::new()` 非 const，无法直接放 static。
static CONNECTION_POOL: Mutex<Option<HashMap<String, PooledSession>>> = Mutex::new(None);

fn pool() -> std::sync::MutexGuard<'static, Option<HashMap<String, PooledSession>>> {
    CONNECTION_POOL.lock().unwrap()
}

/// 建立到远程主机的 SSH 连接并初始化 SFTP。
///
/// 已保存的主机走连接池：10 分钟空闲内复用同一连接（含 keepalive 保活），
/// 省掉重复的 TCP 建连 / SSH 握手 / SFTP 初始化；未保存主机
/// （test_remote_connection_info 的 id="temp"）直接建连不进池。
///
/// 带 10 秒总超时：对不可达/无响应主机，Windows 系统 TCP 超时约 21 秒才报错，
/// 这里统一在 10 秒内提前返回「连接超时」，避免界面长时间无响应；
/// 正常在线主机 1~2 秒完成连接，不受影响。
pub async fn connect(
    host: &RemoteHost,
    password: Option<&str>,
) -> Result<Arc<RemoteSession>, String> {
    // 未保存的主机不参与池（无稳定 host_id 作 key，且是一次性探测）
    if host.id.is_empty() || host.id == "temp" {
        return connect_fresh(host, password).await;
    }
    pooled_connect(host, password).await
}

/// `~/.ssh/config` 解析结果（只取连接需要的四项）。
#[derive(Clone)]
struct SshConfigEntry {
    hostname: Option<String>,
    port: Option<u16>,
    user: Option<String>,
    identity_file: Option<String>,
    /// `ProxyJump`（原样，可能是 `user@host:port` / 逗号分隔多跳）
    proxy_jump: Option<String>,
}

/// 用系统 `ssh -G <alias>` 解析 SSH 配置（不建连，纯展开）。
///
/// 比自己解析 `~/.ssh/config` 更可靠：Include、Match、通配符、ProxyJump 等
/// 都由 OpenSSH 自己处理。系统没有 ssh 或解析失败时返回 None（退回原值）。
fn resolve_ssh_config(alias: &str) -> Option<SshConfigEntry> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};

    static CACHE: LazyLock<Mutex<HashMap<String, Option<SshConfigEntry>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = CACHE.lock() {
        if let Some(hit) = cache.get(alias) {
            return hit.clone();
        }
    }

    let parsed = (|| {
        let output = std::process::Command::new("ssh")
            .args(["-G", alias])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut entry = SshConfigEntry {
            hostname: None,
            port: None,
            user: None,
            identity_file: None,
            proxy_jump: None,
        };
        for line in text.lines() {
            let mut parts = line.splitn(2, char::is_whitespace);
            let key = parts.next().unwrap_or("").to_ascii_lowercase();
            let value = parts.next().unwrap_or("").trim();
            if value.is_empty() || value.eq_ignore_ascii_case("none") {
                continue;
            }
            match key.as_str() {
                "hostname" if entry.hostname.is_none() => entry.hostname = Some(value.to_string()),
                "port" if entry.port.is_none() => entry.port = value.parse().ok(),
                "user" if entry.user.is_none() => entry.user = Some(value.to_string()),
                "identityfile" if entry.identity_file.is_none() => {
                    entry.identity_file = Some(value.to_string())
                }
                "proxyjump" if entry.proxy_jump.is_none() => {
                    entry.proxy_jump = Some(value.to_string())
                }
                _ => {}
            }
        }
        // 什么都没解析出来（例如 alias 本身就是主机名）时不缓存空结果也没意义
        Some(entry)
    })();

    if let Ok(mut cache) = CACHE.lock() {
        cache.insert(alias.to_string(), parsed.clone());
    }
    parsed
}

/// `~/.ssh/config` 里某个别名的 `IdentityFile`（供「私钥」表单自动填充）。
pub(crate) fn ssh_config_identity_file(alias: &str) -> Option<String> {
    resolve_ssh_config(alias.trim()).and_then(|cfg| cfg.identity_file)
}

/// 是否是 IP 字面量（IP 不做 ssh config 展开）。
fn is_ip_literal(value: &str) -> bool {
    use std::net::IpAddr;
    value.trim().parse::<IpAddr>().is_ok()
}

/// 把 `RemoteHost` 与 `~/.ssh/config` 合成实际连接参数：
/// `HostName` 总是优先；端口/用户名/私钥只在用户没显式改过时由配置补全
/// （端口 22 视为未设置，用户名空视为未设置）。
struct EffectiveParams {
    host: String,
    port: u16,
    user: String,
    key_path: Option<String>,
    /// `ProxyJump` 原始规格（`[user@]host[:port]`，多跳取第一跳）
    proxy_jump: Option<String>,
}

fn effective_connection_params(host: &RemoteHost) -> EffectiveParams {
    let cfg = if is_ip_literal(&host.host) {
        None
    } else {
        resolve_ssh_config(host.host.trim())
    };

    let target_host = cfg
        .as_ref()
        .and_then(|c| c.hostname.clone())
        .unwrap_or_else(|| host.host.clone());
    let target_port = if host.port == 22 {
        cfg.as_ref().and_then(|c| c.port).unwrap_or(host.port)
    } else {
        host.port
    };
    let user = if host.username.trim().is_empty() {
        cfg.as_ref()
            .and_then(|c| c.user.clone())
            .unwrap_or_default()
    } else {
        host.username.clone()
    };
    let key_path = host
        .private_key_path
        .clone()
        .filter(|p| !p.trim().is_empty())
        .or_else(|| cfg.as_ref().and_then(|c| c.identity_file.clone()));
    let proxy_jump = cfg
        .and_then(|c| c.proxy_jump)
        .map(|spec| spec.trim().to_string())
        .filter(|spec| !spec.is_empty());

    EffectiveParams {
        host: target_host,
        port: target_port,
        user,
        key_path,
        proxy_jump,
    }
}

/// 解析 `ProxyJump`：`[user@]host[:port]`。多跳（逗号分隔）只取第一跳。
fn parse_jump_spec(spec: &str) -> (String, Option<String>, Option<u16>) {
    let first = spec.split(',').next().unwrap_or(spec).trim();
    let (user, host_port) = match first.rsplit_once('@') {
        Some((user, rest)) => (Some(user.to_string()), rest),
        None => (None, first),
    };
    // IPv6 需要 [addr]:port；这里只处理常见的 host:port（含 [..] 两种写法）
    let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
        match rest.split_once(']') {
            Some((addr, after)) => {
                let port = after.strip_prefix(':').and_then(|p| p.parse::<u16>().ok());
                (format!("[{addr}]"), port)
            }
            None => (host_port.to_string(), None),
        }
    } else {
        match host_port.rsplit_once(':') {
            Some((host, port_text)) if !host.contains(':') => {
                (host.to_string(), port_text.parse::<u16>().ok())
            }
            _ => (host_port.to_string(), None),
        }
    };
    (host, user, port)
}

/// 在一条已建立的 SSH 连接上完成认证（跳板机与目标机共用）。
async fn authenticate_channel(
    channel: &mut Handle<RemoteHandler>,
    auth_method: AuthMethod,
    username: &str,
    password: Option<&str>,
    key_path: Option<&str>,
) -> Result<(), String> {
    match auth_method {
        AuthMethod::Password => {
            let pw = password.unwrap_or_default();
            let auth = channel
                .authenticate_password(username, pw)
                .await
                .map_err(|e| format!("认证失败: {e}"))?;
            if !auth.success() {
                return Err("认证失败: 服务器拒绝了用户名/密码".to_string());
            }
        }
        AuthMethod::Key => {
            let raw_path = key_path
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .ok_or_else(|| {
                    "密钥认证：未配置私钥文件路径（也可在 ~/.ssh/config 里设置 IdentityFile）"
                        .to_string()
                })?;
            let key_file = expand_tilde(raw_path);
            // 口令复用凭据存储（未加密私钥时为空）
            let passphrase = password.filter(|p| !p.is_empty());
            let key = russh::keys::load_secret_key(&key_file, passphrase)
                .map_err(|e| format!("加载私钥失败 {}: {e}", key_file.display()))?;
            let rsa_hash = if key.algorithm().is_rsa() {
                channel
                    .best_supported_rsa_hash()
                    .await
                    .ok()
                    .flatten()
                    .flatten()
            } else {
                None
            };
            let auth = channel
                .authenticate_publickey(
                    username,
                    russh::keys::PrivateKeyWithHashAlg::new(std::sync::Arc::new(key), rsa_hash),
                )
                .await
                .map_err(|e| format!("认证失败: {e}"))?;
            if !auth.success() {
                return Err("认证失败: 服务器拒绝了该私钥".to_string());
            }
        }
    }
    Ok(())
}

/// 私钥路径展开 `~/`（Windows 下 `~` 也按当前用户 home 处理）。
fn expand_tilde(path: &str) -> std::path::PathBuf {
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    std::path::PathBuf::from(path)
}

/// 建连核心（不经过池）：TCP → SSH 握手 → SFTP，带 10 秒总超时与 keepalive。
pub(crate) async fn connect_fresh(
    host: &RemoteHost,
    password: Option<&str>,
) -> Result<Arc<RemoteSession>, String> {
    // ~/.ssh/config 兼容：别名 → HostName/Port/User/IdentityFile/ProxyJump
    let params = effective_connection_params(host);
    let host_display = format!("{}:{}", params.host, params.port);
    let connect_fut = async {
        let config = Arc::new(client::Config {
            keepalive_interval: Some(KEEPALIVE_INTERVAL),
            ..client::Config::default()
        });

        // ProxyJump：先连跳板机，再在它的 direct-tcpip 通道上跑目标机的 SSH 握手。
        // 跳板机连接必须保活到目标连接结束（见 `RemoteSession::_jump`）。
        let mut jump_keepalive: Option<Arc<Handle<RemoteHandler>>> = None;
        let mut channel = match params.proxy_jump.as_deref() {
            Some(spec) if !spec.trim().is_empty() => {
                let (jump_alias, jump_user, jump_port) = parse_jump_spec(spec);
                let jump_cfg = resolve_ssh_config(&jump_alias);
                let jump_host = jump_cfg
                    .as_ref()
                    .and_then(|c| c.hostname.clone())
                    .unwrap_or_else(|| jump_alias.clone());
                let jump_port = jump_port
                    .or_else(|| jump_cfg.as_ref().and_then(|c| c.port))
                    .unwrap_or(22);
                let jump_user = jump_user
                    .or_else(|| jump_cfg.as_ref().and_then(|c| c.user.clone()))
                    .unwrap_or_else(|| params.user.clone());
                let jump_key = jump_cfg
                    .as_ref()
                    .and_then(|c| c.identity_file.clone())
                    .or_else(|| params.key_path.clone());
                let jump_display = format!("{jump_host}:{jump_port}");

                let mut jump = client::connect(
                    config.clone(),
                    (jump_host.as_str(), jump_port),
                    RemoteHandler,
                )
                .await
                .map_err(|e| format!("SSH 连接跳板机失败 {jump_display}: {e}"))?;
                authenticate_channel(
                    &mut jump,
                    host.auth_method,
                    &jump_user,
                    password,
                    jump_key.as_deref(),
                )
                .await
                .map_err(|e| format!("跳板机 {jump_display} {e}"))?;
                let jump = Arc::new(jump);

                let forwarded = jump
                    .channel_open_direct_tcpip(
                        params.host.clone(),
                        u32::from(params.port),
                        "127.0.0.1",
                        0,
                    )
                    .await
                    .map_err(|e| {
                        format!("跳板机 {jump_display} 转发到 {host_display} 失败: {e}")
                    })?;
                let target =
                    client::connect_stream(config.clone(), forwarded.into_stream(), RemoteHandler)
                        .await
                        .map_err(|e| format!("经跳板机连接 {host_display} 失败: {e}"))?;
                jump_keepalive = Some(jump);
                target
            }
            _ => client::connect(config, (params.host.as_str(), params.port), RemoteHandler)
                .await
                .map_err(|e| format!("SSH 连接失败 {host_display}: {e}"))?,
        };

        authenticate_channel(
            &mut channel,
            host.auth_method,
            &params.user,
            password,
            params.key_path.as_deref(),
        )
        .await?;

        let sftp_channel = channel
            .channel_open_session()
            .await
            .map_err(|e| format!("打开 SFTP 会话失败: {e}"))?;
        // 关键：必须先在会话通道上请求 `sftp` 子系统，否则服务器不会启动
        // sftp-server，SFTP 版本握手必然超时。
        sftp_channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| format!("请求 SFTP 子系统失败: {e}"))?;
        let stream = sftp_channel.into_stream();
        let sftp = SftpSession::new(stream)
            .await
            .map_err(|e| format!("初始化 SFTP 失败: {e}"))?;

        // 反向隧道不在此处建立，统一由 pooled_connect 取连接时按宿主当前意图
        // sync_route_tunnel 对账（补建/取消），避免开关变更后旧连接缺隧道。
        let session = Arc::new(RemoteSession {
            channel,
            sftp,
            host_id: host.id.clone(),
            tunnel_active: Mutex::new(false),
            _jump: jump_keepalive,
        });

        // 探测远端真实 `$HOME`（best-effort）：default_home() 的推导只在未探测时兜底
        // （remote/mod.rs）。失败/不可信不影响建连，只丢失「比推导更准」的机会。
        ensure_probed_home(&session, host, &host_display).await;

        Ok(session)
    };

    tokio::time::timeout(Duration::from_secs(10), connect_fut)
        .await
        .map_err(|_| format!("连接 {host_display} 超时（10 秒内未建立连接，请检查地址/网络）"))?
}

/// 确保已探测并缓存该主机的远端 `$HOME`（best-effort；已缓存则跳过）。
/// 复用已建立的会话查 `$HOME`，一次往返。临时探测主机（无稳定 host_id）不缓存。
async fn ensure_probed_home(session: &Arc<RemoteSession>, host: &RemoteHost, host_display: &str) {
    if super::home_is_cached(&host.id) {
        return;
    }
    match probe_remote_home(&session.channel).await {
        Ok(Some(home)) => {
            log::debug!("[remote] {host_display} 探测远端 $HOME: {home}");
            super::remember_probed_home(&host.id, &home);
        }
        Ok(None) => {
            log::debug!("[remote] {host_display} 远端 $HOME 为空或非绝对路径，回退推导值");
        }
        Err(e) => {
            log::debug!("[remote] {host_display} 探测远端 $HOME 失败: {e}");
        }
    }
}

/// 探测远端 shell 的 `$HOME`。返回 None 表示不可信（空/非绝对路径），调用方回退推导。
///
/// 语义：claude/codex/openclaw 等远端 CLI 都按运行时 `$HOME` 展开 `~/` 落盘，
/// 所以取 shell 的 `$HOME` 才与它们实际使用路径一致（`getent passwd` 的授信 home
/// 字段在 LDAP/NSS 或自定义 home 下可能与此不一致）。经现有 exec 通道执行，
/// 由 sshd 经用户 shell 展开 `$HOME`。
async fn probe_remote_home(channel: &Handle<RemoteHandler>) -> Result<Option<String>, String> {
    let out = exec_command(channel, "printf '%s' \"$HOME\"").await?;
    let home = out.trim();
    Ok(if home.starts_with('/') {
        Some(home.to_string())
    } else {
        None
    })
}

/// 连接失败冷却：某主机最近失败后，冷却期内直接快速报错（不再白等 TCP 超时）。
/// 离线机器切 app / 反复操作时立即失败，15 秒后自动恢复重试（服务器可能已恢复）。
const CONNECT_FAIL_COOLDOWN: Duration = Duration::from_secs(15);

/// 最近连接失败时间（host_id → 失败时刻），用于失败冷却。
static CONNECT_FAIL_AT: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

fn record_connect_fail(key: &str) {
    CONNECT_FAIL_AT
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(key.to_string(), Instant::now());
}

fn clear_connect_fail(key: &str) {
    if let Some(map) = CONNECT_FAIL_AT.lock().unwrap().as_mut() {
        map.remove(key);
    }
}

/// 从池中取（或新建）连接：验活复用，失效自动重建；失败带冷却。
async fn pooled_connect(
    host: &RemoteHost,
    password: Option<&str>,
) -> Result<Arc<RemoteSession>, String> {
    let key = host.id.clone();
    let host_display = format!("{}:{}", host.host, host.port);

    // 失败冷却：最近 15 秒内建连失败过 → 快速失败，不再白等 TCP 超时
    {
        let fails = CONNECT_FAIL_AT.lock().unwrap();
        if let Some(map) = fails.as_ref() {
            if let Some(at) = map.get(&key) {
                if at.elapsed() < CONNECT_FAIL_COOLDOWN {
                    let wait = CONNECT_FAIL_COOLDOWN.as_secs_f64() - at.elapsed().as_secs_f64();
                    return Err(format!(
                        "连接 {host_display} 失败（最近一次连接未成功，{:.0} 秒后自动重试）",
                        wait.max(1.0)
                    ));
                }
            }
        }
    }

    // 取候选：锁内只做短操作（取出 + 判过期），async 验活/建连在锁外
    let candidate: Option<Arc<RemoteSession>> = {
        let mut pool = pool();
        let map = pool.get_or_insert_with(HashMap::new);
        match map.remove(&key) {
            Some(p) if p.last_used.elapsed() < POOL_IDLE_TIMEOUT => Some(p.session),
            _ => None,
        }
    };

    if let Some(session) = candidate {
        // 验活：连接可能已被远端/网络断开（重启、NAT 超时等）
        let alive = tokio::time::timeout(
            Duration::from_secs(3),
            exec_command(&session.channel, POOL_PROBE_CMD),
        )
        .await
        .map(|r| r.is_ok())
        .unwrap_or(false);
        if alive {
            // 复用连接前按宿主当前意图对账隧道（开关变更后自动补建/撤销，不重建）
            session
                .sync_route_tunnel(&host.id, &host_display, host_wants_tunnel(host))
                .await;
            // 缓存可能已被「编辑主机」清空（forget_probed_home）：复用旧连接时代回退
            // 推导/写到旧路径，这里补一次探测。一次往返，成本可忽略。
            ensure_probed_home(&session, host, &host_display).await;
            clear_connect_fail(&key);
            put_back(&key, session.clone());
            return Ok(session);
        }
        // 失效：drop 关闭旧连接，走重建
        drop(session);
    }

    match connect_fresh(host, password).await {
        Ok(session) => {
            session
                .sync_route_tunnel(&host.id, &host_display, host_wants_tunnel(host))
                .await;
            clear_connect_fail(&key);
            put_back(&key, session.clone());
            Ok(session)
        }
        Err(e) => {
            record_connect_fail(&key);
            Err(e)
        }
    }
}

/// 该宿主是否「需要反向隧道」：任一 app 开了远端接管（宿主机目标），或任一容器
/// 任一 app 开了接管（容器目标经隧道走 DNAT）。
/// 注意：不再读旧布尔 `route_through_local_proxy`——它是迁移前兼容字段，
/// per-app 字段（route_proxy_apps / route_proxy_container_apps）已完全覆盖语义；
/// 若保留会误判（旧库升级后布尔残留 1 而 per-app 全关，也会去建隧道）。
fn host_wants_tunnel(host: &RemoteHost) -> bool {
    host.route_proxy_apps.values().any(|&v| v)
        || host
            .route_proxy_container_apps
            .values()
            .any(|m| m.values().any(|&v| v))
}

/// 放回池（顺带惰性清理：过期 / 超量）。
fn put_back(key: &str, session: Arc<RemoteSession>) {
    let mut pool = pool();
    let map = pool.get_or_insert_with(HashMap::new);
    // 惰性清理过期项（避免后台任务依赖 tokio runtime）
    map.retain(|_, p| p.last_used.elapsed() < POOL_IDLE_TIMEOUT);
    // 超量时丢弃最久未用的（预留 1 个位置放当前连接）
    if map.len() >= POOL_MAX_SIZE {
        let mut entries: Vec<(String, PooledSession)> = map.drain().collect();
        entries.sort_by_key(|(_, p)| p.last_used);
        entries.truncate(POOL_MAX_SIZE - 1);
        map.extend(entries);
    }
    // 并发抖动保护：若池里已有一条**持有反向隧道**的连接，不替换它——
    // 并发操作会创建冗余连接，若把持隧道者挤出池，其连接被关、隧道丢失，
    // 后续 reapply 就误判「隧道未建立」而降级直连。
    // 冗余连接（未持隧道）由调用方持有，操作结束后自然释放，不影响池。
    if let Some(existing) = map.get(key) {
        if existing.session.session_holds_tunnel() && !session.session_holds_tunnel() {
            return;
        }
    }
    map.insert(
        key.to_string(),
        PooledSession {
            session,
            last_used: Instant::now(),
        },
    );
}

/// 立即对该宿主的池连接（若存在且存活）对账一次反向隧道。
/// 开关变更后调用：让「开→立即补隧道 / 关→立即撤隧道」即时生效，
/// 不必等下一次取连接。无活跃连接则无事可做（下次取连接时兜底对账）。
pub async fn sync_tunnel_now(host: &RemoteHost) {
    let key = host.id.clone();
    let host_display = format!("{}:{}", host.host, host.port);
    let wants = host_wants_tunnel(host);

    let candidate: Option<Arc<RemoteSession>> = {
        let mut pool = pool();
        let map = pool.get_or_insert_with(HashMap::new);
        match map.remove(&key) {
            Some(p) if p.last_used.elapsed() < POOL_IDLE_TIMEOUT => Some(p.session),
            _ => None,
        }
    };
    let Some(session) = candidate else {
        return;
    };
    // 验活：连接可能已被远端/网络断开
    let alive = tokio::time::timeout(
        Duration::from_secs(3),
        exec_command(&session.channel, POOL_PROBE_CMD),
    )
    .await
    .map(|r| r.is_ok())
    .unwrap_or(false);
    if alive {
        session
            .sync_route_tunnel(&host.id, &host_display, wants)
            .await;
        put_back(&key, session);
    }
    // 不存活则丢弃（下次连接会重建并对账）
}

/// 在已建立的 SSH 会话上执行一条远端命令并返回其输出（trim 后）。
///
/// 这是「exec 通道」的封装：让服务器跑命令并把结果拿回来。用于探测远端
/// 环境（如 `command -v claude` 判断 Claude Code 是否安装）。
pub async fn exec_command(
    session: &Handle<RemoteHandler>,
    command: &str,
) -> Result<String, String> {
    let raw = exec_command_raw(session, command).await?;
    Ok(raw.trim().to_string())
}

/// 同 [`exec_command`]，但**不做 trim**：原样返回命令 stdout。
///
/// 读取文件内容（`cat`）时必须用这个——`trim()` 会削掉文件末尾换行，
/// 导致用读回内容算的 sha256 与磁盘真文件对不上（`write_settings_with_backup`
/// 的 `expected_hash` 校验会误报「已被外部修改」）。
pub async fn exec_command_raw(
    session: &Handle<RemoteHandler>,
    command: &str,
) -> Result<String, String> {
    // 硬超时：容器/远端命令挂住时（docker exec 卡死、磁盘卡住等）不能无限转圈，
    // 超时后把明确错误抛给前端。
    let fut = async {
        let ch = session
            .channel_open_session()
            .await
            .map_err(|e| format!("打开命令通道失败: {e}"))?;
        ch.exec(true, command)
            .await
            .map_err(|e| format!("执行命令失败: {e}"))?;
        let mut stream = ch.into_stream();
        let mut output = Vec::new();
        stream
            .read_to_end(&mut output)
            .await
            .map_err(|e| format!("读取命令输出失败: {e}"))?;
        Ok::<Vec<u8>, String>(output)
    };
    let output = tokio::time::timeout(COMMAND_TIMEOUT, fut)
        .await
        .map_err(|_| format!("远端命令超时（{}s）：{command}", COMMAND_TIMEOUT.as_secs()))??;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

/// 单条远端命令的硬超时。
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// 执行命令并通过 stdin 管道传入数据（不嵌入命令字符串，避免大文件撑爆 SSH 通道）。
///
/// 流程：打开通道 → exec 命令 → data() 分块写入 stdin → eof() → 读 stdout。
/// 数据经 base64 编码后写入，远端命令需自行 `base64 -d` 解码。
pub async fn exec_command_with_stdin(
    session: &Handle<RemoteHandler>,
    command: &str,
    stdin_data: &[u8],
) -> Result<String, String> {
    let ch = session
        .channel_open_session()
        .await
        .map_err(|e| format!("打开命令通道失败: {e}"))?;
    ch.exec(true, command)
        .await
        .map_err(|e| format!("执行命令失败: {e}"))?;

    // 分块写入 stdin，每块 64KB

    const CHUNK: usize = 64 * 1024;
    let mut written = 0usize;
    while written < stdin_data.len() {
        let end = (written + CHUNK).min(stdin_data.len());
        ch.data(&stdin_data[written..end])
            .await
            .map_err(|e| format!("写入 stdin 失败: {e}"))?;
        written = end;
    }
    ch.eof().await.map_err(|e| format!("发送 EOF 失败: {e}"))?;

    let mut stream = ch.into_stream();
    let mut output = Vec::new();
    stream
        .read_to_end(&mut output)
        .await
        .map_err(|e| format!("读取命令输出失败: {e}"))?;
    Ok(String::from_utf8_lossy(&output).trim().to_string())
}

#[cfg(test)]
mod shell_quote_tests {
    use super::shell_quote;

    #[test]
    fn quotes_plain_string_with_single_quotes() {
        assert_eq!(shell_quote("abc"), "'abc'");
        // 单引号内的变量/命令替换不展开：转义后必须仍是字面量
        assert_eq!(shell_quote("$cur $(sha256sum x)"), "'$cur $(sha256sum x)'");
        assert_eq!(shell_quote("a'b"), "'a'\''b'");
    }
}
