//! 远端 Kimi Code 供应商读写。
//!
//! 与本机 `kimi_config` 语义对齐，远端只做 I/O：
//! - 配置文件 `~/.kimi-code/config.toml`，供应商在 `[providers.<id>]`，
//!   模型在 `[models.<key>]`（每个模型带 `provider = "<id>"`）；
//! - CC Switch 的一个供应商 = `{ provider: {...}, models: { <key>: {...} } }`；
//! - 写入复用本机纯函数（`apply_provider` / `render_config`），保留用户注释与其它表。

use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

/// 远端 Kimi Code 配置目录（相对 home）。
pub const KIMI_REMOTE_DIR: &str = ".kimi-code";

/// 远端 config.toml 绝对路径。
pub fn remote_kimi_config_path(root: &str) -> String {
    format!("{root}/{KIMI_REMOTE_DIR}/config.toml")
}

/// 读远端 config.toml；缺失/空文件视为空文档。
pub async fn read_remote_kimi_document(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
) -> Result<(String, Value), String> {
    let path = remote_kimi_config_path(root);
    let text = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Ok((text, serde_json::json!({})));
    }
    let value = crate::kimi_config::parse_config_text(&text)
        .map_err(|e| format!("解析远端 Kimi Code config.toml 失败: {e}"))?;
    Ok((text, value))
}

/// 写入一个 Kimi Code 供应商（additive：不碰别的供应商）。
pub async fn apply_kimi_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let path = remote_kimi_config_path(root);
    let (original, before) = read_remote_kimi_document(session, container, root).await?;
    let after = crate::kimi_config::apply_provider(&before, provider_id, Some(settings.clone()), false)
        .map_err(|e| format!("Kimi Code 供应商配置不合法: {e}"))?;
    let text = crate::kimi_config::render_config(&original, &before, &after)
        .map_err(|e| format!("序列化远端 Kimi Code config.toml 失败: {e}"))?;
    if text != original {
        session
            .write_settings_with_backup(&path, &text, container, None)
            .await?;
    }
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: None,
        conflicts_cleaned: 0,
        notes: vec![
            format!("已更新远端 {path} 的 providers.{provider_id} 及其 models"),
            "Kimi Code 为累加模式：新供应商已加入，可在 Kimi Code 内切换默认模型".to_string(),
        ],
        warnings: Vec::new(),
    })
}

/// 从远端 Kimi Code 配置移除一个供应商（对齐本机 remove_from_live_config）。
pub async fn remove_kimi_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    let path = remote_kimi_config_path(root);
    let (original, before) = read_remote_kimi_document(session, container, root).await?;
    if !before
        .get("providers")
        .and_then(Value::as_object)
        .is_some_and(|providers| providers.contains_key(provider_id))
    {
        return Ok(());
    }
    let after = crate::kimi_config::apply_provider(&before, provider_id, None, false)
        .map_err(|e| format!("移除 Kimi Code 供应商失败: {e}"))?;
    let text = crate::kimi_config::render_config(&original, &before, &after)
        .map_err(|e| format!("序列化远端 Kimi Code config.toml 失败: {e}"))?;
    session
        .write_settings_with_backup(&path, &text, container, None)
        .await
}
