//! 远端 CodeBuddy 供应商读写（`~/.codebuddy/models.json`）。
//!
//! 供应商就是 models.json 里的一条模型（id 即供应商 ID），默认模型在 settings.json。
//! 写入复用本机纯函数，保留用户文件布局（JsoncDocument）。

use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

pub const CODEBUDDY_REMOTE_DIR: &str = ".codebuddy";

pub fn remote_codebuddy_models_path(root: &str) -> String {
    format!("{root}/{CODEBUDDY_REMOTE_DIR}/models.json")
}

pub fn remote_codebuddy_settings_path(root: &str) -> String {
    format!("{root}/{CODEBUDDY_REMOTE_DIR}/settings.json")
}

/// 写入一个 CodeBuddy 供应商（additive）。
pub async fn apply_codebuddy_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let models_path = remote_codebuddy_models_path(root);
    let settings_path = remote_codebuddy_settings_path(root);
    let models_text = session
        .read_remote_text(&models_path, container)
        .await?
        .unwrap_or_default();
    let settings_text = session
        .read_remote_text(&settings_path, container)
        .await?
        .unwrap_or_default();
    let updated = crate::codebuddy_config::apply_provider_text(
        &models_text,
        &settings_text,
        provider_id,
        Some(settings.clone()),
        false,
    )
    .map_err(|e| format!("CodeBuddy 模型配置不合法: {e}"))?;
    if let Some(text) = updated {
        session
            .write_settings_with_backup_mode(&models_path, &text, container, None, Some("600"))
            .await?;
    }
    // 切换 = 让 CodeBuddy 真正用这条模型：settings.json 的 `model` 写
    // `custom-local:<id>`（CodeBuddy 自己 /model 里的写法）。远端没有 /model 交互，
    // 切换动作直接写同样的值，否则 CLI 停在官方登录态（Authentication required）。
    let mut document = if settings_text.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str::<Value>(&settings_text)
            .map_err(|e| format!("解析远端 CodeBuddy settings.json 失败: {e}"))?
    };
    document["model"] = Value::String(format!("custom-local:{provider_id}"));
    let mut out = serde_json::to_string_pretty(&document)
        .map_err(|e| format!("序列化远端 settings.json 失败: {e}"))?;
    out.push('\n');
    if out != settings_text {
        session
            .write_settings_with_backup_mode(&settings_path, &out, container, None, Some("600"))
            .await?;
    }
    session.ensure_mode(&models_path, container, "600").await?;
    session
        .ensure_mode(&settings_path, container, "600")
        .await?;
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: Some(provider_id.to_string()),
        conflicts_cleaned: 0,
        notes: vec![
            format!("已更新远端 {models_path} 的模型 {provider_id}"),
            format!("已把默认模型切到 custom-local:{provider_id}（与在 /model 中选择等价）"),
        ],
        warnings: Vec::new(),
    })
}

/// 从远端 CodeBuddy models.json 移除一个模型。
pub async fn remove_codebuddy_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    let models_path = remote_codebuddy_models_path(root);
    let settings_path = remote_codebuddy_settings_path(root);
    let models_text = session
        .read_remote_text(&models_path, container)
        .await?
        .unwrap_or_default();
    let settings_text = session
        .read_remote_text(&settings_path, container)
        .await?
        .unwrap_or_default();
    let updated = crate::codebuddy_config::apply_provider_text(
        &models_text,
        &settings_text,
        provider_id,
        None,
        false,
    )
    .map_err(|e| format!("移除 CodeBuddy 模型失败: {e}"))?;
    if let Some(text) = updated {
        session
            .write_settings_with_backup(&models_path, &text, container, None)
            .await?;
    }
    Ok(())
}
