//! 远端 DeepSeek Harness 供应商读写。
//!
//! 与本机一致：供应商写在每个 profile 的 `cordis.patch.yml` 的
//! `llm-pi-ai.config.providers` 映射里，API Key 存 `~/.dsh/.credentials.yaml` 的
//! `refs` 下（`apiKeyEnv` 引用）。web / desktop 始终写入，headless / acp 仅在远端
//! 已存在时写入；写入复用本机纯函数。

use indexmap::IndexMap;
use serde_json::Value;

use super::connection::RemoteSession;
use super::effect::EffectReport;

pub const DSH_REMOTE_DIR: &str = ".dsh";
const TARGET_PROFILES: [&str; 4] = ["web", "desktop", "headless", "acp"];

pub fn remote_dsh_profile_path(root: &str, profile: &str) -> String {
    format!("{root}/{DSH_REMOTE_DIR}/profiles/{profile}/cordis.patch.yml")
}

pub fn remote_dsh_credentials_path(root: &str) -> String {
    format!("{root}/{DSH_REMOTE_DIR}/.credentials.yaml")
}

async fn read_text(
    session: &RemoteSession,
    container: Option<&str>,
    path: &str,
) -> Result<String, String> {
    Ok(session
        .read_remote_text(path, container)
        .await?
        .unwrap_or_default())
}

/// 列出远端参与写入的 profile（web/desktop 总是；其余按文件是否存在）。
pub async fn remote_dsh_profiles(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    for profile in TARGET_PROFILES {
        let path = remote_dsh_profile_path(root, profile);
        if matches!(profile, "web" | "desktop")
            || session
                .read_remote_text(&path, container)
                .await
                .ok()
                .flatten()
                .is_some()
        {
            out.push(profile.to_string());
        }
    }
    out
}

/// 读远端所有 profile 的供应商（权威 profile 优先，首个出现的 key 生效）。
pub async fn read_remote_dsh_providers(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
) -> Result<IndexMap<String, Value>, String> {
    let credentials = read_text(session, container, &remote_dsh_credentials_path(root)).await?;
    let mut merged: IndexMap<String, Value> = IndexMap::new();
    for (index, profile) in remote_dsh_profiles(session, container, root)
        .await
        .iter()
        .enumerate()
    {
        let path = remote_dsh_profile_path(root, profile);
        let text = read_text(session, container, &path).await?;
        if text.trim().is_empty() {
            continue;
        }
        match crate::dsh_config::providers_from_text(&text, &credentials) {
            Ok(providers) => {
                for (id, provider) in providers {
                    merged.entry(id).or_insert(provider);
                }
            }
            Err(error) if index > 0 => {
                log::warn!("跳过无法解析的远端 DSH profile {profile}: {error}");
            }
            Err(error) => return Err(format!("解析远端 {path} 失败: {error}")),
        }
    }
    Ok(merged)
}

/// 写入一个 DSH 供应商：所有 profile + credentials 一次改完。
pub async fn apply_dsh_provider_settings(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let home_patch = read_text(
        session,
        container,
        &format!("{root}/{DSH_REMOTE_DIR}/cordis.patch.yml"),
    )
    .await?;
    if crate::dsh_config::home_patch_shadows_providers(&home_patch)
        .map_err(|e| format!("解析远端 home 级补丁失败: {e}"))?
    {
        return Err(
            "远端 ~/.dsh/cordis.patch.yml 里配置了 llm-pi-ai，供应商会被它覆盖；请先移除该配置"
                .to_string(),
        );
    }

    let credentials_path = remote_dsh_credentials_path(root);
    let credentials = read_text(session, container, &credentials_path).await?;
    let (credentials_next, native) =
        crate::dsh_config::native_provider(provider_id, settings, &credentials)
            .map_err(|e| format!("DSH 供应商配置不合法: {e}"))?;

    let profiles = remote_dsh_profiles(session, container, root).await;
    for profile in &profiles {
        let path = remote_dsh_profile_path(root, profile);
        let text = read_text(session, container, &path).await?;
        let updated = crate::dsh_config::update_provider(&text, provider_id, Some(native.clone()), false)
            .map_err(|e| format!("写入远端 {path} 失败: {e}"))?;
        let updated = crate::dsh_config::restore_headless_credentials_named(
            profile,
            &updated,
            &native,
            &credentials_next,
        )
        .map_err(|e| format!("写入远端 {path} 失败: {e}"))?;
        if updated != text {
            session
                .write_settings_with_backup(&path, &updated, container, None)
                .await?;
        }
    }
    if credentials_next != credentials {
        session
            .write_settings_with_backup(&credentials_path, &credentials_next, container, None)
            .await?;
    }
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: None,
        conflicts_cleaned: 0,
        notes: vec![
            format!("已更新远端 {} 个 DSH profile 的 llm-pi-ai 供应商", profiles.len()),
            "DSH 为累加模式：供应商已加入，可在 DSH 内选择".to_string(),
        ],
        warnings: Vec::new(),
    })
}

/// 从远端所有 DSH profile 移除一个供应商（credentials 保留，便于重新添加）。
pub async fn remove_dsh_provider(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
    provider_id: &str,
) -> Result<(), String> {
    for profile in remote_dsh_profiles(session, container, root).await {
        let path = remote_dsh_profile_path(root, &profile);
        let text = read_text(session, container, &path).await?;
        if text.trim().is_empty() {
            continue;
        }
        let updated = crate::dsh_config::update_provider(&text, provider_id, None, false)
            .map_err(|e| format!("移除远端 {path} 的供应商失败: {e}"))?;
        if updated != text {
            session
                .write_settings_with_backup(&path, &updated, container, None)
                .await?;
        }
    }
    Ok(())
}
