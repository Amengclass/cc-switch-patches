//! 远端 Antigravity（agy）供应商切换。
//!
//! 与本机同一条纯投影 + 纯补丁链路：供应商行 → `AgyProjection` → `direct_patch` →
//! 改写 `~/.gemini/config/config.json`；路由模式用 `proxy_contract` 把网关指到
//! 本机反向隧道（token 为 `PROXY_MANAGED:<host>` 占位）。官方登录卡需要在本机走
//! OAuth 登录文件，远端不支持，调用方会先拒绝。

use crate::database::Database;
use crate::provider::Provider;

use super::connection::RemoteSession;
use super::effect::EffectReport;
use crate::live::patch::LivePatch;
use crate::live::project::agy::{direct_patch, AgyProjection};

/// 远端 Antigravity 网关配置文件。
pub fn remote_agy_config_path(home: &str) -> String {
    format!("{home}/.gemini/config/config.json")
}

#[allow(clippy::too_many_arguments)]
pub async fn apply_agy_provider_settings(
    db: &Database,
    session: &RemoteSession,
    container: Option<&str>,
    home: &str,
    host_name: &str,
    provider: &Provider,
    route_proxy: bool,
    route_base: Option<&str>,
    port: u16,
) -> Result<EffectReport, String> {
    if provider.has_official_category() {
        return Err(
            "Antigravity 的官方登录卡需要在该远端机器上完成 OAuth 登录，远程暂不能切换官方账号"
                .to_string(),
        );
    }
    let direct = crate::services::provider::agy_direct::projection(provider)
        .map_err(|e| format!("Antigravity 供应商配置不合法: {e}"))?;
    let target = if route_proxy {
        let base = route_base
            .unwrap_or(crate::remote::connection::REMOTE_TUNNEL_LISTEN_ADDR);
        let url = format!("http://{base}:{port}");
        let token =
            crate::proxy::remote_route::remote_token_for(session.host_id(), container);
        AgyProjection::proxy_contract(&direct, &url, &token)
    } else {
        direct
    };
    let prev = crate::remote::current::get_current_provider_config(
        db,
        session.host_id(),
        container,
        "agy",
    )
    .ok()
    .flatten()
    .and_then(|raw| serde_json::from_str::<Provider>(&raw).ok())
    .and_then(|provider| {
        crate::services::provider::agy_direct::projection(&provider).ok()
    });
    let patch = direct_patch(prev.as_ref(), &target);
    let path = remote_agy_config_path(home);
    let pre = session.read_remote_text(&path, container).await?;
    let updated = patch
        .apply_file(
            std::path::Path::new(&path),
            pre.as_deref().map(str::as_bytes),
        )
        .map_err(|e| format!("Antigravity config.json 改写失败: {e}"))?;
    let text = match updated {
        Some(bytes) => {
            String::from_utf8(bytes).map_err(|e| format!("改写结果不是 UTF-8: {e}"))?
        }
        None => String::new(),
    };
    session
        .write_settings_with_backup(&path, &text, container, None)
        .await?;
    Ok(EffectReport {
        target: host_name.to_string(),
        provider_name: provider.name.clone(),
        current_provider_id: Some(provider.id.clone()),
        conflicts_cleaned: 0,
        notes: vec![
            format!("已改写远端 {path} 的 gateway/models（其余字节不动）"),
            "Antigravity 在下次启动时读取新配置".to_string(),
        ],
        warnings: Vec::new(),
    })
}
