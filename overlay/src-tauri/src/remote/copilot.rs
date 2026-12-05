//! 远端 GitHub Copilot CLI 供应商读写（`~/.copilot/providers.json`）。
//!
//! 自带模型卡在 providers.json：`providers` 数组 + `models` 数组，默认模型在
//! settings.json 的 `model`（`<供应商>/<模型>`）。写入复用本机纯函数。

use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

pub const COPILOT_REMOTE_DIR: &str = ".copilot";

pub fn remote_copilot_providers_path(root: &str) -> String {
    format!("{root}/{COPILOT_REMOTE_DIR}/providers.json")
}

pub fn remote_copilot_settings_path(root: &str) -> String {
    format!("{root}/{COPILOT_REMOTE_DIR}/settings.json")
}

/// 写入一个 Copilot 自带模型供应商（additive）。
pub async fn apply_copilot_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let path = remote_copilot_providers_path(root);
    let settings_path = remote_copilot_settings_path(root);
    let text = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    let settings_text = session
        .read_remote_text(&settings_path, container)
        .await?
        .unwrap_or_default();
    let before: Value = if text.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(&text)
            .map_err(|e| format!("解析远端 Copilot providers.json 失败: {e}"))?
    };
    let selected = crate::copilot_config::selected_model_in_text(&settings_text);
    let after = crate::copilot_config::apply_provider_document(
        &before,
        provider_id,
        Some(settings),
        selected.as_deref(),
    )
    .map_err(|e| format!("Copilot 供应商配置不合法: {e}"))?;
    if after != before {
        let mut out = serde_json::to_string_pretty(&after)
            .map_err(|e| format!("序列化远端 providers.json 失败: {e}"))?;
        out.push('\n');
        session
            .write_settings_with_backup_mode(&path, &out, container, None, Some("600"))
            .await?;
    }
    // 切换 = 让 Copilot 真正用这家：settings.json 的 `model` 指向 `<供应商>/<模型>`。
    // 本机是在 /model 里手选；远端没有这个交互入口，切换动作直接写同样的值，
    // 否则 CLI 仍按官方登录态请求（No supported model available）。
    let selected_model = settings
        .get("models")
        .and_then(Value::as_array)
        .and_then(|models| models.first())
        .and_then(|model| model.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut selected_note = "供应商没有模型，未改动默认模型".to_string();
    if let Some(model) = &selected_model {
        let mut document = if settings_text.trim().is_empty() {
            serde_json::json!({})
        } else {
            serde_json::from_str::<Value>(&settings_text)
                .map_err(|e| format!("解析远端 Copilot settings.json 失败: {e}"))?
        };
        document["model"] = Value::String(format!("{provider_id}/{model}"));
        let mut out = serde_json::to_string_pretty(&document)
            .map_err(|e| format!("序列化远端 settings.json 失败: {e}"))?;
        out.push('\n');
        if out != settings_text {
            session
                .write_settings_with_backup_mode(&settings_path, &out, container, None, Some("600"))
                .await?;
        }
        selected_note = format!("已把默认模型切到 {provider_id}/{model}（与在 /model 中选择等价）");
    }
    session.ensure_mode(&path, container, "600").await?;
    session
        .ensure_mode(&settings_path, container, "600")
        .await?;
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: Some(provider_id.to_string()),
        conflicts_cleaned: 0,
        notes: vec![
            format!("已更新远端 {path} 的供应商 {provider_id}"),
            selected_note,
        ],
        warnings: Vec::new(),
    })
}

/// 从远端 Copilot providers.json 移除一家供应商及其模型。
pub async fn remove_copilot_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    let path = remote_copilot_providers_path(root);
    let settings_path = remote_copilot_settings_path(root);
    let text = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(());
    }
    let settings_text = session
        .read_remote_text(&settings_path, container)
        .await?
        .unwrap_or_default();
    let before: Value = serde_json::from_str(&text)
        .map_err(|e| format!("解析远端 Copilot providers.json 失败: {e}"))?;
    let selected = crate::copilot_config::selected_model_in_text(&settings_text);
    let after = crate::copilot_config::apply_provider_document(
        &before,
        provider_id,
        None,
        selected.as_deref(),
    )
    .map_err(|e| format!("移除 Copilot 供应商失败: {e}"))?;
    if after != before {
        let mut out = serde_json::to_string_pretty(&after)
            .map_err(|e| format!("序列化远端 providers.json 失败: {e}"))?;
        out.push('\n');
        session
            .write_settings_with_backup(&path, &out, container, None)
            .await?;
    }
    Ok(())
}
