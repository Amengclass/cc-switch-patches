//! 远端 WorkBuddy 供应商读写（`~/.workbuddy/models.json`）。
//!
//! 每个模型条目带 `ccSwitchProviderId` 归属标记；CC Switch 的一张卡展开成多条模型。
//! 写入复用本机纯函数，语义（同一 model id 唯一、availableModels 维护）完全一致。

use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

pub const WORKBUDDY_REMOTE_DIR: &str = ".workbuddy";

pub fn remote_workbuddy_models_path(root: &str) -> String {
    format!("{root}/{WORKBUDDY_REMOTE_DIR}/models.json")
}

/// 写入一个 WorkBuddy 供应商（additive）。
pub async fn apply_workbuddy_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let path = remote_workbuddy_models_path(root);
    let original = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    let mut document = crate::workbuddy_config::parse_models_text(&original)
        .map_err(|e| format!("解析远端 WorkBuddy models.json 失败: {e}"))?;
    let changed = crate::workbuddy_config::apply_provider_entries(
        &mut document,
        provider_id,
        Some(settings),
    )
    .map_err(|e| format!("WorkBuddy 供应商配置不合法: {e}"))?;
    if changed {
        let json = serde_json::to_string_pretty(&Value::Object(document))
            .map_err(|e| format!("序列化远端 models.json 失败: {e}"))?;
        session
            .write_settings_with_backup(&path, &format!("{json}\n"), container, None)
            .await?;
    }
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: None,
        conflicts_cleaned: 0,
        notes: vec![
            format!("已更新远端 {path} 中归属 {provider_id} 的模型条目"),
            "WorkBuddy 为累加模式：模型已加入，可在 WorkBuddy 模型菜单选择".to_string(),
        ],
        warnings: Vec::new(),
    })
}

/// 从远端 WorkBuddy 移除一个供应商的全部模型条目。
pub async fn remove_workbuddy_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    let path = remote_workbuddy_models_path(root);
    let original = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    let mut document = crate::workbuddy_config::parse_models_text(&original)
        .map_err(|e| format!("解析远端 WorkBuddy models.json 失败: {e}"))?;
    if !crate::workbuddy_config::apply_provider_entries(&mut document, provider_id, None)
        .map_err(|e| format!("移除 WorkBuddy 供应商失败: {e}"))?
    {
        return Ok(());
    }
    let json = serde_json::to_string_pretty(&Value::Object(document))
        .map_err(|e| format!("序列化远端 models.json 失败: {e}"))?;
    session
        .write_settings_with_backup(&path, &format!("{json}\n"), container, None)
        .await
}
