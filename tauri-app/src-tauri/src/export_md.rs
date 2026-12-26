//! Read-only export of selected AI sessions (JSONL / JSON / Markdown / directories / SQLite rows)
//! into human-readable, Obsidian-friendly Markdown files without modifying originals.
use crate::clean;
use crate::model::Leftover;
use crate::sqlite_sessions;
use crate::util::sanitize_file_stem;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;
const MAX_MESSAGES_PER_SESSION: usize = 400;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownExportReport {
    pub output_dir: String,
    pub exported_count: usize,
    pub total_bytes: u64,
    pub index_file: String,
}

fn extract_text_from_value(val: &Value) -> String {
    match val {
        Value::String(s) => s.trim().to_string(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(|item| {
                if let Some(s) = item.as_str() {
                    let t = s.trim();
                    (!t.is_empty()).then(|| t.to_string())
                } else if let Some(obj) = item.as_object() {
                    for key in ["text", "input_text", "output_text", "content", "thinking"] {
                        if let Some(s) = obj.get(key).and_then(Value::as_str) {
                            let t = s.trim();
                            if !t.is_empty() {
                                return Some(t.to_string());
                            }
                        }
                    }
                    None
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
        Value::Object(obj) => {
            for key in ["text", "content", "body", "message"] {
                if let Some(v) = obj.get(key) {
                    let t = extract_text_from_value(v);
                    if !t.is_empty() {
                        return t;
                    }
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

fn extract_pair_from_json(val: &Value) -> Option<(String, String)> {
    let obj = val.as_object()?;
    let target = obj
        .get("message")
        .and_then(Value::as_object)
        .or_else(|| obj.get("payload").and_then(Value::as_object))
        .unwrap_or(obj);

    let role = target
        .get("role")
        .or_else(|| obj.get("role"))
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("message")
        .trim()
        .to_string();

    for key in ["content", "text", "parts", "body", "prompt", "response"] {
        if let Some(v) = target.get(key).or_else(|| obj.get(key)) {
            let text = extract_text_from_value(v);
            if !text.is_empty() {
                return Some((role, text));
            }
        }
    }
    None
}

fn read_capped_string(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut buf = String::new();
    file.take(MAX_READ_BYTES).read_to_string(&mut buf).ok()?;
    Some(buf)
}

fn extract_from_file(path: &Path) -> Vec<(String, String)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let Some(raw) = read_capped_string(path) else {
        return Vec::new();
    };
    if matches!(ext.as_str(), "md" | "markdown" | "txt") {
        let trimmed = raw.trim();
        return if trimmed.is_empty() {
            Vec::new()
        } else {
            vec![("document".into(), trimmed.to_string())]
        };
    }
    if ext == "jsonl" {
        let mut out = Vec::new();
        for line in raw.lines() {
            if out.len() >= MAX_MESSAGES_PER_SESSION {
                break;
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(line) {
                if let Some(pair) = extract_pair_from_json(&val) {
                    out.push(pair);
                }
            }
        }
        return out;
    }
    if ext == "json" {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(arr) = val.as_array() {
                return arr
                    .iter()
                    .take(MAX_MESSAGES_PER_SESSION)
                    .filter_map(extract_pair_from_json)
                    .collect();
            }
            if let Some(arr) = val
                .get("messages")
                .or_else(|| val.get("items"))
                .or_else(|| val.get("turns"))
                .and_then(Value::as_array)
            {
                return arr
                    .iter()
                    .take(MAX_MESSAGES_PER_SESSION)
                    .filter_map(extract_pair_from_json)
                    .collect();
            }
            if let Some(pair) = extract_pair_from_json(&val) {
                return vec![pair];
            }
        }
    }
    Vec::new()
}

fn extract_from_dir(dir: &Path) -> Vec<(String, String)> {
    let mut sections = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return sections;
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    for file in files.into_iter().take(24) {
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "md" | "markdown" | "jsonl" | "json" | "txt") {
            continue;
        }
        let fname = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let extracted = extract_from_file(&file);
        for (role, text) in extracted {
            if sections.len() >= MAX_MESSAGES_PER_SESSION {
                break;
            }
            let label = if role == "document" {
                format!("文件：{fname}")
            } else {
                role
            };
            sections.push((label, text));
        }
    }
    sections
}

fn role_heading(role: &str) -> String {
    match role.to_ascii_lowercase().as_str() {
        "user" | "human" => "用户".into(),
        "assistant" | "model" | "ai" => "助手".into(),
        "system" => "系统".into(),
        "tool" => "工具".into(),
        other => other.to_string(),
    }
}

pub fn render_session_markdown(item: &Leftover, app_name: &str) -> String {
    let title = item
        .title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&item.name_part);
    let exported_at = chrono::Local::now().to_rfc3339();

    let messages = if item.action_kind.as_deref() == Some("sqlite_delete") {
        match (
            item.sqlite_adapter.as_deref(),
            item.sqlite_row_id.as_deref(),
        ) {
            (Some(adapter), Some(row_id)) => {
                sqlite_sessions::extract_messages(Path::new(&item.path), adapter, row_id)
            }
            _ => Vec::new(),
        }
    } else {
        let p = Path::new(&item.path);
        if p.is_file() {
            extract_from_file(p)
        } else if p.is_dir() {
            extract_from_dir(p)
        } else {
            Vec::new()
        }
    };

    let mut md = String::new();
    md.push_str("---\n");
    md.push_str(&format!("title: \"{}\"\n", title.replace('"', "'")));
    md.push_str(&format!("app: \"{}\"\n", app_name.replace('"', "'")));
    md.push_str(&format!("owner: \"{}\"\n", item.owner.replace('"', "'")));
    md.push_str(&format!("exported_at: \"{exported_at}\"\n"));
    md.push_str(&format!(
        "source_path: \"{}\"\n",
        item.path.replace('"', "'")
    ));
    if let Some(sub) = item.subtitle.as_deref().filter(|s| !s.is_empty()) {
        md.push_str(&format!("summary: \"{}\"\n", sub.replace('"', "'")));
    }
    md.push_str("---\n\n");
    md.push_str(&format!("# {title}\n\n"));
    if let Some(sub) = item.subtitle.as_deref().filter(|s| !s.is_empty()) {
        md.push_str(&format!("> {app_name} · {} · {sub}\n\n", item.owner));
    }

    if messages.is_empty() {
        md.push_str("_未提取到纯文本对话记录（可能为二进制状态文件或空会话），原始位置见上方 `source_path`。_\n");
    } else {
        for (idx, (role, text)) in messages.iter().enumerate() {
            md.push_str(&format!("## {}. {}\n\n", idx + 1, role_heading(role)));
            md.push_str(text);
            md.push_str("\n\n");
        }
    }
    md
}

pub fn export_sessions_markdown(
    items: &[Leftover],
    app_name: &str,
    dest_parent: &Path,
) -> Result<MarkdownExportReport, String> {
    if items.is_empty() {
        return Err("请至少选择一条会话进行导出。".into());
    }
    clean::prepare_destination(dest_parent).map_err(|e| format!("无法访问导出目录。{e}"))?;
    let stem: String = sanitize_file_stem(app_name).chars().take(36).collect();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut out_dir = dest_parent.join(format!("{stem}-sessions-md-{stamp}"));
    for idx in 1..100u32 {
        if !out_dir.exists() {
            break;
        }
        out_dir = dest_parent.join(format!("{stem}-sessions-md-{stamp}-{idx}"));
    }
    fs::create_dir_all(&out_dir).map_err(|e| format!("无法创建导出目录。{e}"))?;

    let mut total_bytes = 0u64;
    let mut index_lines = vec![
        format!("# {app_name} · 会话 Markdown 归档"),
        String::new(),
        format!(
            "- 导出时间：{}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        ),
        format!("- 会话数量：{} 条", items.len()),
        String::new(),
        "| # | 标题 | 摘要 | 文件 |".to_string(),
        "| --- | --- | --- | --- |".to_string(),
    ];

    for (idx, item) in items.iter().enumerate() {
        let raw_title = item
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&item.name_part);
        let file_stem: String = sanitize_file_stem(raw_title).chars().take(48).collect();
        let file_name = format!("{:03}-{}.md", idx + 1, file_stem);
        let content = render_session_markdown(item, app_name);
        let bytes = content.as_bytes();
        fs::write(out_dir.join(&file_name), bytes)
            .map_err(|e| format!("写入导出文件失败（{file_name}）。{e}"))?;
        total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        let safe_title = raw_title.replace('|', "\\|");
        let safe_sub = item.subtitle.as_deref().unwrap_or("").replace('|', "\\|");
        index_lines.push(format!(
            "| {} | {} | {} | [{}](./{}) |",
            idx + 1,
            safe_title,
            safe_sub,
            file_name,
            file_name
        ));
    }

    let index_path = out_dir.join("INDEX.md");
    let index_content = index_lines.join("\n") + "\n";
    fs::write(&index_path, index_content.as_bytes())
        .map_err(|e| format!("写入索引文件失败。{e}"))?;
    total_bytes = total_bytes.saturating_add(index_content.len() as u64);

    Ok(MarkdownExportReport {
        output_dir: out_dir.to_string_lossy().into_owned(),
        exported_count: items.len(),
        total_bytes,
        index_file: index_path.to_string_lossy().into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{row, Fixture};

    #[test]
    fn exports_jsonl_session_to_readable_markdown_without_modifying_source() {
        let fixture = Fixture::new();
        let src = fixture.path.join("session-demo.jsonl");
        let sample = concat!(
            "{\"role\":\"user\",\"content\":\"如何清理 AI 应用缓存？\"}\n",
            "{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"先备份再清理缓存目录。\"}]}\n"
        );
        fs::write(&src, sample).unwrap();

        let mut item = row(&src, "Codex 会话", true);
        item.category = Some("session".into());
        item.title = Some("清理缓存讨论".into());
        item.subtitle = Some("12-20 · 2 条消息".into());

        let out_parent = fixture.path.join("exports");
        let report = export_sessions_markdown(&[item], "Codex", &out_parent).unwrap();
        assert_eq!(report.exported_count, 1);
        assert!(Path::new(&report.index_file).is_file());

        let out_dir = PathBuf::from(&report.output_dir);
        let md_files: Vec<_> = fs::read_dir(&out_dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()) != Some("INDEX.md"))
            .collect();
        assert_eq!(md_files.len(), 1);
        let body = fs::read_to_string(&md_files[0]).unwrap();
        assert!(body.contains("# 清理缓存讨论"));
        assert!(body.contains("## 1. 用户"));
        assert!(body.contains("如何清理 AI 应用缓存？"));
        assert!(body.contains("## 2. 助手"));
        assert!(body.contains("先备份再清理缓存目录。"));
        // Source untouched
        assert_eq!(fs::read_to_string(&src).unwrap(), sample);
    }
}
