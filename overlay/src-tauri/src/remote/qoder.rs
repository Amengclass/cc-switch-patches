//! 远端 Qoder CLI 供应商读写。
//!
//! Qoder 国际版 / 国内版是同一个应用、目录不同：`~/.qoder` 与 `~/.qoder-cn`。
//! 远端无法读取本机 `qoderEdition` 设置，按目录存在性选择（都存在时用国际版）；
//! 供应商在 `settings.json.providers`，默认模型是 `model.name`。

use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

/// 探测远端应使用的 Qoder 数据目录（返回绝对路径与展示名）。
pub async fn remote_qoder_dir(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
) -> (String, &'static str) {
    let global = format!("{root}/.qoder");
    if session
        .read_remote_text(&format!("{global}/settings.json"), container)
        .await
        .ok()
        .flatten()
        .is_some()
    {
        return (global, "Qoder CLI");
    }
    let cn = format!("{root}/.qoder-cn");
    if session
        .read_remote_text(&format!("{cn}/settings.json"), container)
        .await
        .ok()
        .flatten()
        .is_some()
    {
        return (cn, "Qoder CLI (国内版)");
    }
    (global, "Qoder CLI")
}

/// 写入一个 Qoder 供应商（additive）。
pub async fn apply_qoder_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let (dir, label) = remote_qoder_dir(session, container, root).await;
    let path = format!("{dir}/settings.json");
    let text = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    let text = if text.trim().is_empty() { "{}".to_string() } else { text };
    let updated = crate::qoder_models::apply_provider_text(&text, provider_id, settings)
        .map_err(|e| format!("Qoder 供应商配置不合法: {e}"))?;
    if let Some(out) = updated {
        session
            .write_settings_with_backup(&path, &out, container, None)
            .await?;
    }
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: None,
        conflicts_cleaned: 0,
        notes: vec![
            format!("已更新远端 {path} 的 providers.{provider_id}"),
            format!("{label} 为累加模式：供应商已加入，可在 Qoder 内选择模型"),
        ],
        warnings: Vec::new(),
    })
}

/// 从远端 Qoder settings.json 移除一家供应商。
pub async fn remove_qoder_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    let (dir, _) = remote_qoder_dir(session, container, root).await;
    let path = format!("{dir}/settings.json");
    let text = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(());
    }
    let updated = crate::qoder_models::remove_provider_text(&text, provider_id)
        .map_err(|e| format!("移除 Qoder 供应商失败: {e}"))?;
    if let Some(out) = updated {
        session
            .write_settings_with_backup(&path, &out, container, None)
            .await?;
    }
    Ok(())
}
