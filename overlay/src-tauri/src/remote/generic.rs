//! 通用远端兜底：官方新增、而补丁层还没写专门适配的应用。
//!
//! 设计原则：**能自动推导的绝不手写表**。
//!
//! - 配置目录：优先复用官方自己的 `commands::config::app_config_dir(app)`
//!   —— 官方每新增一个应用，都必须在这个 match 里登记，否则它自己的设置页
//!   「打开配置文件夹」都不可用。把它相对 home 的部分搬到远端，新应用天然就有路径。
//!   推导不出来时，再按 `.<app>` / `.config/<app>` 这类常见约定探测。
//! - MCP：在配置目录里探测 `mcp.json` / `.mcp.json` / `mcp_config.json` /
//!   已经含 `mcpServers` 的 `settings.json`，命中就用（绝大多数 CLI 都是这个形状）。
//! - 技能：`<配置目录>/skills`。
//! - 提示词：探测 `AGENTS.md` / `CLAUDE.md` / `GEMINI.md` / `prompt.md` 等常见文件名。
//!
//! - 供应商 live 写入：按配置文件扩展名选 JSON / TOML / YAML 后端，把 provider 的
//!   `settingsConfig` **深合并**进去（只覆盖它给出的键，其余内容原样保留），写前留 `.bak`。
//!   结构特殊导致解析/序列化失败时返回明确错误，不会写坏文件。

use serde_json::{json, Value};

use super::effect::EffectReport;
use crate::fsops::FileOps;

/// 官方 `app_config_dir(app)` 给出的本机配置目录，取它相对 home 的部分。
///
/// 例：本机 `C:\Users\me\.kimi-code` → `.kimi-code`。
/// 目录不在 home 下（如 macOS 的 Application Support）时返回 None，交给候选探测。
pub fn official_rel_dir(app: &str) -> Option<String> {
    let dir = crate::commands::config::app_config_dir(app).ok()?;
    let home = crate::config::get_home_dir();
    let rel = dir.strip_prefix(&home).ok()?;
    let rel = rel.to_string_lossy().replace('\\', "/");
    if rel.is_empty() || rel.starts_with("..") || rel.contains(':') {
        return None;
    }
    Some(rel)
}

/// 配置目录候选（相对 home，按优先级）。
pub fn dir_candidates(app: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(rel) = official_rel_dir(app) {
        out.push(rel);
    }
    for rel in [
        format!(".{app}"),
        format!(".config/{app}"),
        format!(".{app}-code"),
        format!(".{app}-cli"),
    ] {
        if !out.contains(&rel) {
            out.push(rel);
        }
    }
    out
}

/// 在远端探测实际存在的配置目录（相对 home）。
pub async fn detect_dir<F: FileOps>(fs: &F, root: &str, app: &str) -> Option<String> {
    for rel in dir_candidates(app) {
        if fs.is_dir(&format!("{root}/{rel}")).await {
            return Some(rel);
        }
    }
    None
}

const MCP_FILES: &[&str] = &[
    "mcp.json",
    ".mcp.json",
    "mcp_config.json",
    "mcp-config.json",
    "settings.json",
    "config.json",
];

/// 远端该应用的 MCP 容器文件。
///
/// 优先返回「已经含 mcpServers 的文件」（不新建第二份配置）；
/// 都没有时落在 `<配置目录>/mcp.json`（新建，最常见约定）。
pub async fn mcp_json_path<F: FileOps>(fs: &F, root: &str, app: &str) -> Option<String> {
    let dir = detect_dir(fs, root, app).await?;
    for name in MCP_FILES {
        let path = format!("{root}/{dir}/{name}");
        if let Ok(Some(text)) = fs.read_text_optional(&path).await {
            if text.contains("mcpServers") || text.contains("mcp_servers") {
                return Some(path);
            }
        }
    }
    Some(format!("{root}/{dir}/mcp.json"))
}

/// 读该应用 live 里的 MCP id 集合（按钮态用）。
pub async fn read_mcp_ids<F: FileOps>(fs: &F, root: &str, app: &str) -> Vec<String> {
    let Some(path) = mcp_json_path(fs, root, app).await else {
        return Vec::new();
    };
    let Ok(Some(text)) = fs.read_text_optional(&path).await else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    doc.get("mcpServers")
        .or_else(|| doc.get("mcp_servers"))
        .and_then(Value::as_object)
        .map(|servers| servers.keys().cloned().collect())
        .unwrap_or_default()
}

async fn read_object<F: FileOps>(fs: &F, path: &str) -> Result<Value, String> {
    let text = fs.read_text_optional(path).await?.unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str::<Value>(&text)
        .map_err(|e| format!("解析远端 {path} 失败（通用适配只处理 JSON）: {e}"))
}

async fn write_object<F: FileOps>(fs: &F, path: &str, doc: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(doc)
        .map_err(|e| format!("序列化远端 {path} 失败: {e}"))?;
    fs.write_text_atomic(path, &format!("{text}\n")).await
}

/// 写入 / 更新 MCP server（通用 JSON `mcpServers` 形状）。
pub async fn upsert_mcp<F: FileOps>(
    fs: &F,
    root: &str,
    app: &str,
    items: &[(String, Value)],
) -> Result<(), String> {
    let Some(path) = mcp_json_path(fs, root, app).await else {
        return Ok(());
    };
    let mut doc = read_object(fs, &path).await?;
    let obj = doc
        .as_object_mut()
        .ok_or_else(|| format!("远端 {path} 不是 JSON 对象"))?;
    let servers = obj
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Default::default()));
    let Some(servers) = servers.as_object_mut() else {
        return Err(format!("远端 {path} 的 mcpServers 不是对象"));
    };
    for (id, spec) in items {
        servers.insert(id.clone(), spec.clone());
    }
    write_object(fs, &path, &doc).await
}

/// 从 live 移除 MCP server（通用 JSON `mcpServers` 形状）。
pub async fn remove_mcp<F: FileOps>(
    fs: &F,
    root: &str,
    app: &str,
    ids: &[String],
) -> Result<(), String> {
    let Some(path) = mcp_json_path(fs, root, app).await else {
        return Ok(());
    };
    let mut doc = read_object(fs, &path).await?;
    let Some(servers) = doc
        .get_mut("mcpServers")
        .and_then(Value::as_object_mut)
    else {
        return Ok(());
    };
    for id in ids {
        servers.remove(id);
    }
    write_object(fs, &path, &doc).await
}

/// 技能目录（相对 home）。官方 app_config_dir 能推导就用它，否则用约定。
pub fn skills_rel(app: &str) -> Option<String> {
    official_rel_dir(app).map(|dir| format!("{dir}/skills"))
}

const PROMPT_FILES: &[&str] = &[
    "AGENTS.md",
    "CLAUDE.md",
    "GEMINI.md",
    "prompt.md",
    "system-prompt.md",
    "SYSTEM.md",
];

/// 远端提示词文件：命中已有文件就用，否则默认 `<配置目录>/AGENTS.md`。
pub async fn prompt_path<F: FileOps>(fs: &F, root: &str, app: &str) -> Option<String> {
    let dir = detect_dir(fs, root, app).await?;
    for name in PROMPT_FILES {
        let path = format!("{root}/{dir}/{name}");
        if fs.exists(&path).await {
            return Some(path);
        }
    }
    Some(format!("{root}/{dir}/AGENTS.md"))
}

// ============================================================================
// 通用 live 写入（D 方案：按扩展名选格式，深合并 provider 的 settingsConfig）
// ============================================================================

/// 候选配置文件名（按优先级）。命中第一个已存在的文件就写它，都不存在时新建 config.json。
const LIVE_FILES: &[&str] = &[
    "config.json",
    "settings.json",
    "providers.json",
    "models.json",
    "config.toml",
    "settings.toml",
    "config.yaml",
    "config.yml",
    "settings.yaml",
    "settings.yml",
];

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Json,
    Toml,
    Yaml,
}

fn fmt_of(path: &str) -> Fmt {
    if path.ends_with(".toml") {
        Fmt::Toml
    } else if path.ends_with(".yaml") || path.ends_with(".yml") {
        Fmt::Yaml
    } else {
        Fmt::Json
    }
}

fn parse_doc(text: &str, fmt: Fmt) -> Result<Value, String> {
    match fmt {
        Fmt::Json => serde_json::from_str(text).map_err(|e| format!("JSON 解析失败: {e}")),
        Fmt::Toml => {
            let v: toml::Value = toml::from_str(text).map_err(|e| format!("TOML 解析失败: {e}"))?;
            serde_json::to_value(v).map_err(|e| format!("TOML 转 JSON 失败: {e}"))
        }
        Fmt::Yaml => {
            let v: serde_yaml::Value =
                serde_yaml::from_str(text).map_err(|e| format!("YAML 解析失败: {e}"))?;
            serde_json::to_value(v).map_err(|e| format!("YAML 转 JSON 失败: {e}"))
        }
    }
}

fn render_doc(doc: &Value, fmt: Fmt) -> Result<String, String> {
    match fmt {
        Fmt::Json => serde_json::to_string_pretty(doc)
            .map(|s| format!("{s}\n"))
            .map_err(|e| format!("JSON 序列化失败: {e}")),
        Fmt::Toml => {
            // TOML 没有 null：先剔除，否则序列化直接报错。
            let cleaned = strip_nulls(doc);
            toml::to_string_pretty(&cleaned)
                .map_err(|e| format!("TOML 序列化失败（配置结构可能不被 TOML 支持）: {e}"))
        }
        Fmt::Yaml => serde_yaml::to_string(doc).map_err(|e| format!("YAML 序列化失败: {e}")),
    }
}

fn strip_nulls(v: &Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, val)| !val.is_null())
                .map(|(k, val)| (k.clone(), strip_nulls(val)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(strip_nulls).collect()),
        other => other.clone(),
    }
}

/// 深合并：对象逐键递归（只覆盖 patch 里出现的键，保留配置里的其它内容），
/// 数组/标量整体替换。`env` 这类对象因此是「按变量合并」，不会把别的环境变量抹掉。
fn deep_merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(t), Value::Object(p)) => {
            for (k, v) in p {
                match t.get_mut(k) {
                    Some(slot) if slot.is_object() && v.is_object() => deep_merge(slot, v),
                    Some(slot) => *slot = v.clone(),
                    None => {
                        t.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (t, p) => *t = p.clone(),
    }
}

/// 找出远端该应用要写的 live 文件（相对 home 的绝对路径 + 是否已存在）。
pub async fn detect_live_file<F: FileOps>(fs: &F, root: &str, app: &str) -> Option<(String, bool)> {
    let dir = detect_dir(fs, root, app).await?;
    for name in LIVE_FILES {
        let path = format!("{root}/{dir}/{name}");
        if fs.exists(&path).await {
            return Some((path, true));
        }
    }
    Some((format!("{root}/{dir}/config.json"), false))
}

/// 通用 live 写入：把 provider 的 `settingsConfig` 深合并进远端配置文件。
///
/// 这是给「官方新增、补丁层还没有专门适配」的应用用的兜底：格式按扩展名判断
/// （JSON / TOML / YAML），语义是**只覆盖 provider 给出的键**，其余键原样保留；
/// 写前留 `.bak`。结构特殊（例如 profile 目录、非平面映射）时解析/序列化会失败，
/// 此时返回明确错误，不会写坏文件。
pub async fn apply_provider_live<F: FileOps>(
    fs: &F,
    root: &str,
    app: &str,
    target_name: &str,
    provider_name: &str,
    settings: &Value,
    provider_id: &str,
) -> Result<EffectReport, String> {
    let Some((path, existed)) = detect_live_file(fs, root, app).await else {
        return Err(format!(
            "远端没有找到「{app}」的配置目录（试过 {}），无法写入 live 配置",
            dir_candidates(app).join(" / ")
        ));
    };

    let fmt = fmt_of(&path);
    let original = fs.read_text_optional(&path).await?.unwrap_or_default();
    let before = if original.trim().is_empty() {
        json!({})
    } else {
        parse_doc(&original, fmt).map_err(|e| format!("解析远端 {path} 失败：{e}"))?
    };

    let mut after = before.clone();
    deep_merge(&mut after, settings);
    if after == before {
        return Ok(EffectReport {
            target: target_name.to_string(),
            provider_name: provider_name.to_string(),
            current_provider_id: Some(provider_id.to_string()),
            conflicts_cleaned: 0,
            notes: vec![format!("远端 {path} 已与目标供应商一致，未改动")],
            warnings: Vec::new(),
        });
    }

    // 写前备份：只备份原本就存在的文件（新建文件没有可备份内容）
    if existed {
        let bak = format!("{path}.bak");
        fs.write_text_atomic(&bak, &original).await?;
    }
    fs.write_text_atomic(&path, &render_doc(&after, fmt)?)
        .await
        .map_err(|e| format!("写入远端 {path} 失败：{e}"))?;

    let mut warnings = Vec::new();
    if !existed {
        warnings.push(format!(
            "通用适配新建了 {path}。如果该应用实际读取别的文件，请把它的配置文件名告诉我，我补一条声明式适配"
        ));
    }
    Ok(EffectReport {
        target: target_name.to_string(),
        provider_name: provider_name.to_string(),
        current_provider_id: Some(provider_id.to_string()),
        conflicts_cleaned: 0,
        notes: vec![
            format!("已按通用合并写入远端 {path}（{} 格式）", fmt_name(fmt)),
            format!("已保存到远端 SSOT：~/.cc-switch/providers/{app}.json"),
        ],
        warnings,
    })
}

fn fmt_name(fmt: Fmt) -> &'static str {
    match fmt {
        Fmt::Json => "JSON",
        Fmt::Toml => "TOML",
        Fmt::Yaml => "YAML",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_candidates_include_official_rel_and_conventions() {
        let list = dir_candidates("kimi");
        assert!(list.contains(&".kimi-code".to_string()) || list.contains(&".kimi".to_string()));
        assert!(list.contains(&".kimi".to_string()));
        assert!(list.contains(&".config/kimi".to_string()));
    }

    #[test]
    fn skills_rel_appends_skills() {
        let rel = skills_rel("kimi").unwrap();
        assert!(rel.ends_with("/skills"));
    }

    #[test]
    fn deep_merge_keeps_keys_not_in_patch() {
        let mut base = json!({"env": {"A": "1", "B": "2"}, "model": "old", "keep": true});
        let patch = json!({"env": {"B": "3"}, "model": "new"});
        deep_merge(&mut base, &patch);
        assert_eq!(base["env"]["A"], "1");
        assert_eq!(base["env"]["B"], "3");
        assert_eq!(base["model"], "new");
        assert_eq!(base["keep"], true);
    }

    #[test]
    fn toml_roundtrip_drops_nulls() {
        let doc = json!({"a": 1, "nested": {"x": "y"}, "gone": null});
        let text = render_doc(&doc, Fmt::Toml).unwrap();
        assert!(text.contains("a = 1"));
        assert!(!text.contains("gone"));
        let back = parse_doc(&text, Fmt::Toml).unwrap();
        assert_eq!(back["nested"]["x"], "y");
    }

    #[test]
    fn yaml_roundtrip_keeps_structure() {
        let doc = json!({"env": {"KEY": "v"}, "list": [1, 2]});
        let text = render_doc(&doc, Fmt::Yaml).unwrap();
        let back = parse_doc(&text, Fmt::Yaml).unwrap();
        assert_eq!(back["env"]["KEY"], "v");
        assert_eq!(back["list"][1], 2);
    }

    #[test]
    fn fmt_is_chosen_by_extension() {
        assert!(matches!(fmt_of("a/b/config.toml"), Fmt::Toml));
        assert!(matches!(fmt_of("a/b/config.yml"), Fmt::Yaml));
        assert!(matches!(fmt_of("a/b/config.json"), Fmt::Json));
    }
}
