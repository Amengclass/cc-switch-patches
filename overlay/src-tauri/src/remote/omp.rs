//! 远端 Oh My Pi 供应商读写（`~/.omp/agent/models.yml`）。
//!
//! 与本机一致：在 YAML 文本上原位增删改一个 provider，保留其它 provider、注释和
//! 引用写法；omp 对整份文件的 schema 校验很严，写入前用本机校验函数把关。

use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

/// 远端 models.yml 候选名（与 omp 一致：已存在的 models.yaml 优先）。
pub async fn remote_omp_models_path(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
) -> String {
    let yaml = format!("{root}/.omp/agent/models.yaml");
    if session
        .read_remote_text(&yaml, container)
        .await
        .ok()
        .flatten()
        .is_some()
    {
        return yaml;
    }
    format!("{root}/.omp/agent/models.yml")
}

/// 写入一个 OMP 供应商（additive）。
pub async fn apply_omp_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let path = remote_omp_models_path(session, container, root).await;
    let legacy = format!("{root}/.omp/agent/models.json");
    let original = session.read_remote_text(&path, container).await?.unwrap_or_default();
    if original.is_empty()
        && session
            .read_remote_text(&legacy, container)
            .await
            .ok()
            .flatten()
            .is_some()
    {
        return Err(format!(
            "远端 {legacy} 仍存在：omp 首次启动会自行迁移旧配置，先启动一次 omp 再切换，避免丢供应商"
        ));
    }
    let text = crate::omp_config::edit_provider_text(&original, provider_id, Some(settings))
        .map_err(|e| format!("OMP 供应商配置不合法: {e}"))?;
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
            format!("已更新远端 {path} 的 providers.{provider_id}"),
            "OMP 为累加模式：供应商已加入，可在 OMP 内选择".to_string(),
        ],
        warnings: Vec::new(),
    })
}

/// 从远端 OMP models.yml 移除一个供应商。
pub async fn remove_omp_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    let path = remote_omp_models_path(session, container, root).await;
    let original = session
        .read_remote_text(&path, container)
        .await?
        .unwrap_or_default();
    if original.trim().is_empty() {
        return Ok(());
    }
    let text = crate::omp_config::edit_provider_text(&original, provider_id, None)
        .map_err(|e| format!("移除 OMP 供应商失败: {e}"))?;
    if text != original {
        session
            .write_settings_with_backup(&path, &text, container, None)
            .await?;
    }
    Ok(())
}
