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

/// 列出远端参与写入的 profile（web/desktop 总是；其余按 profile 是否已初始化）。
///
/// 判据是 profile 目录里的 `cordis.yml`（DSH 初始化 profile 时一定会写它），而不是
/// `cordis.patch.yml`：用户从没改过补丁层的 profile 只有模板注释/`[]`，但那也是
/// 真实存在的 profile，供应商必须写进去，CLI 才看得到。
pub async fn remote_dsh_profiles(
    session: &RemoteSession,
    container: Option<&str>,
    root: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    for profile in TARGET_PROFILES {
        let initialized = session
            .read_remote_text(
                &format!("{root}/{DSH_REMOTE_DIR}/profiles/{profile}/cordis.yml"),
                container,
            )
            .await
            .ok()
            .flatten()
            .is_some();
        if matches!(profile, "web" | "desktop") || initialized {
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
    // 切换后要同步的默认模型：DSH 的模型 id 在 native 的 models 数组里。
    let selected_model = native
        .get("models")
        .and_then(serde_json::Value::as_array)
        .and_then(|models| models.first())
        .and_then(|model| model.get("id"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    for profile in &profiles {
        let path = remote_dsh_profile_path(root, profile);
        let mut text = read_text(session, container, &path).await?;
        if text.trim().is_empty() {
            // patch 层可以不存在：DSH 把缺失/空文件当空列表，补一个 `[]` 才能走官方
            // `replace_entry` 的「插入入口」分支。
            text = "[]\n".to_string();
        }
        let updated =
            crate::dsh_config::update_provider(&text, provider_id, Some(native.clone()), false)
                .map_err(|e| format!("写入远端 {path} 失败: {e}"))?;
        let updated = match &selected_model {
            Some(model) => crate::dsh_config::set_default_model(&updated, provider_id, model)
                .map_err(|e| format!("写入远端 {path} 的默认模型失败: {e}"))?,
            None => updated,
        };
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
        // 600：DSH 的 credentials-local 拒绝加载其他用户可读的凭据文件
        // （否则每次启动都报 readable beyond its owner 并退回到“无凭据”）。
        session
            .write_settings_with_backup_mode(
                &credentials_path,
                &credentials_next,
                container,
                None,
                Some("600"),
            )
            .await?;
    }
    // 内容没变时上面不会重写文件，但旧文件可能是 644；DSH 对凭据文件权限是硬门槛。
    session
        .ensure_mode(&credentials_path, container, "600")
        .await?;
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: Some(provider_id.to_string()),
        conflicts_cleaned: 0,
        notes: vec![
            format!(
                "已更新远端 {} 个 DSH profile 的 llm-pi-ai 供应商",
                profiles.len()
            ),
            match &selected_model {
                Some(model) => format!(
                    "已把各 profile 的默认模型切到 {provider_id}/{model}（与在 DSH 内选择等价）"
                ),
                None => "供应商没有模型，未改动默认模型".to_string(),
            },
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
