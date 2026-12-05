//! 远端 ZCode 供应商读写（`~/.zcode/v2/provider_config.json`）。
//!
//! 供应商是 `config.providerConfigRules.providerRules` 里的规则，模型上限规则在
//! `config.modelConfigRules`；写入复用本机纯函数（含 schemaVersion 保护）。

use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

pub const ZCODE_REMOTE_DIR: &str = ".zcode";

pub fn remote_zcode_provider_config_path(root: &str) -> String {
    format!("{root}/{ZCODE_REMOTE_DIR}/v2/provider_config.json")
}

/// 写入一个 ZCode 供应商（additive）。
pub async fn apply_zcode_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let path = remote_zcode_provider_config_path(root);
    let text = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    let mut document: Value = if text.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(&text).map_err(|e| format!("解析远端 ZCode provider_config.json 失败: {e}"))?
    };
    crate::zcode_config::set_provider_in_document(&mut document, provider_id, settings)
        .map_err(|e| format!("ZCode 供应商配置不合法: {e}"))?;
    let out = serde_json::to_string_pretty(&document)
        .map_err(|e| format!("序列化远端 provider_config.json 失败: {e}"))?;
    session
        .write_settings_with_backup(&path, &out, container, None)
        .await?;
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: None,
        conflicts_cleaned: 0,
        notes: vec![
            format!("已更新远端 {path} 的供应商规则 {provider_id}"),
            "ZCode 为累加模式：供应商已加入，可在 ZCode 内选择".to_string(),
        ],
        warnings: Vec::new(),
    })
}

/// 从远端 ZCode provider_config.json 移除一个供应商规则。
pub async fn remove_zcode_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    let path = remote_zcode_provider_config_path(root);
    let text = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(());
    }
    let mut document: Value =
        serde_json::from_str(&text).map_err(|e| format!("解析远端 ZCode provider_config.json 失败: {e}"))?;
    if !crate::zcode_config::remove_provider_in_document(&mut document, provider_id) {
        return Ok(());
    }
    let out = serde_json::to_string_pretty(&document)
        .map_err(|e| format!("序列化远端 provider_config.json 失败: {e}"))?;
    session
        .write_settings_with_backup(&path, &out, container, None)
        .await
}
