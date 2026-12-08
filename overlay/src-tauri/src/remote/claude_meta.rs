//! Claude 会话元数据解析（纯函数，供远端列表复用）。
//!
//! 官方 v4.0.50 把 `parse_session_lines` 并进了 `scan_session_file`（需要本地 `Path`
//! 做扩展头读取），远端只有 `FileOps` 读到的头/尾行，拿不到本地路径，因此这里保留
//! 一份「按行解析」的版本。标题优先级 / 元数据规则与官方 v4.0.50 对齐；
//! fork 会话的扩展头（前 512KB 跳过 file-history-snapshot）远端不读，按原有头 10 行行为处理。

use std::path::Path;

use serde_json::Value;

use crate::session_manager::providers::utils::{
    extract_text, parse_timestamp_to_ms, path_basename, truncate_summary, TITLE_MAX_CHARS,
};
use crate::session_manager::SessionMeta;

const PROVIDER_ID: &str = "claude";

pub(crate) fn is_agent_session(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.starts_with("agent-") || name == "journal.jsonl")
        .unwrap_or(false)
}

pub(crate) fn parse_session_lines(
    path: &Path,
    head: Vec<String>,
    tail: Vec<String>,
    relocated_cwd: Option<String>,
) -> Option<SessionMeta> {
    let mut session_id: Option<String> = None;
    let mut project_dir: Option<String> = None;
    let mut created_at: Option<i64> = None;
    let mut first_user_message: Option<String> = None;
    let mut head_custom_title: Option<String> = None;
    let mut ai_title: Option<String> = None;

    for line in &head {
        let value: Value = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        let record_type = value.get("type").and_then(Value::as_str);
        let read_title = |field| {
            value
                .get(field)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
        };
        match record_type {
            Some("custom-title") => {
                head_custom_title = read_title("customTitle").or(head_custom_title)
            }
            Some("ai-title") => ai_title = read_title("aiTitle").or(ai_title),
            _ => {}
        }
        if session_id.is_none() {
            session_id = value
                .get("sessionId")
                .and_then(Value::as_str)
                .map(|s| s.to_string());
        }
        if project_dir.is_none() {
            project_dir = value
                .get("cwd")
                .and_then(Value::as_str)
                .filter(|cwd| !cwd.trim().is_empty())
                .map(|s| s.to_string());
        }
        if created_at.is_none() {
            created_at = value.get("timestamp").and_then(parse_timestamp_to_ms);
        }
        if first_user_message.is_none() {
            let is_user = record_type == Some("user")
                || value
                    .get("message")
                    .and_then(|m| m.get("role"))
                    .and_then(Value::as_str)
                    == Some("user");
            if is_user {
                if let Some(message) = value.get("message") {
                    let text = message.get("content").map(extract_text).unwrap_or_default();
                    let trimmed = text.trim();
                    if !trimmed.is_empty()
                        && !trimmed.starts_with("<command-name>")
                        && !is_injected_text(trimmed)
                    {
                        first_user_message = Some(trimmed.to_string());
                    }
                }
            }
        }
    }

    let mut last_active_at: Option<i64> = None;
    let mut summary: Option<String> = None;
    let mut custom_title: Option<String> = None;

    for line in tail.iter().rev() {
        let value: Value = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        if last_active_at.is_none() {
            last_active_at = value.get("timestamp").and_then(parse_timestamp_to_ms);
        }
        if custom_title.is_none() && value.get("type").and_then(Value::as_str) == Some("custom-title")
        {
            custom_title = value
                .get("customTitle")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if summary.is_none() {
            if value.get("isMeta").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(message) = value.get("message") {
                let text = message.get("content").map(extract_text).unwrap_or_default();
                let trimmed = text.trim();
                if !trimmed.is_empty()
                    && !trimmed.starts_with("<command-name>")
                    && !is_injected_text(trimmed)
                {
                    summary = Some(text);
                }
            }
        }
        if last_active_at.is_some() && summary.is_some() && custom_title.is_some() {
            break;
        }
    }

    // `/cd` 记录的 cwd 覆盖会话起始 cwd；远端不读 relocated 记录时保持原样。
    if relocated_cwd.is_some() {
        project_dir = relocated_cwd;
    }

    let session_id = session_id.or_else(|| infer_session_id_from_filename(path))?;

    // 标题优先级与官方 v4.0.50 一致：custom-title > 首条用户消息 > AI 标题 > 目录名
    let title = custom_title
        .or(head_custom_title)
        .or(first_user_message)
        .or(ai_title)
        .map(|t| truncate_summary(&t, TITLE_MAX_CHARS))
        .or_else(|| {
            project_dir
                .as_deref()
                .and_then(path_basename)
                .map(|v| v.to_string())
        });

    let summary = summary.map(|text| truncate_summary(&text, 160));

    Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id: session_id.clone(),
        title,
        summary,
        project_dir,
        created_at,
        last_active_at,
        source_path: Some(path.to_string_lossy().to_string()),
        resume_command: Some(format!("claude --resume {session_id}")),
    })
}

fn infer_session_id_from_filename(path: &Path) -> Option<String> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| stem.to_string())
}

/// 系统/工具注入、不是用户亲手输入的文本。
fn is_injected_text(text: &str) -> bool {
    text.contains("<local-command-caveat>")
        || text.starts_with("<local-command-stdout>")
        || text.starts_with("<local-command-stderr>")
        || text.starts_with("<task-notification>")
}
