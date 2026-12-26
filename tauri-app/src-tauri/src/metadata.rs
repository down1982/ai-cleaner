//! Human-readable names for sessions and skills shown in the in-app cleanup list.
use crate::model::Leftover;
use crate::util::home_dir;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

const HEAD_BYTES: usize = 48 * 1024;

pub fn shorten_home(path: &str) -> String {
    let home = home_dir().to_string_lossy().into_owned();
    match path.strip_prefix(&home) {
        Some(rest) if rest.starts_with(['/', '\\']) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

fn clip(text: &str, max_chars: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let mut out: String = flat.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

/// `session_index.jsonl` maps session id -> (thread name, updated_at). Later lines win.
pub fn load_codex_session_index(codex_root: &Path) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    let Ok(text) = fs::read_to_string(codex_root.join("session_index.jsonl")) else {
        return map;
    };
    for line in text.lines() {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let (Some(id), Some(name)) = (
            val.get("id").and_then(|v| v.as_str()),
            val.get("thread_name").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        let updated = val
            .get("updated_at")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        map.insert(
            id.to_ascii_lowercase(),
            (name.to_string(), updated.to_string()),
        );
    }
    map
}

fn first_sentence(text: &str) -> String {
    let end = text
        .find(['。', '\n'])
        .or_else(|| text.find(". "))
        .unwrap_or(text.len());
    clip(&text[..end], 48)
}

fn unquote(value: &str) -> String {
    value
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_string()
}

/// Reads `name` / `description` from SKILL.md front matter (or package.json).
pub fn parse_skill_frontmatter(path: &Path) -> Option<(String, String)> {
    let md = if path.is_dir() {
        path.join("SKILL.md")
    } else {
        path.to_path_buf()
    };
    if let Some(text) = read_head(&md, 8 * 1024) {
        let mut lines = text.lines();
        if lines.next().map(str::trim) == Some("---") {
            let (mut name, mut desc) = (String::new(), String::new());
            let rest: Vec<&str> = lines.take_while(|l| l.trim() != "---").collect();
            let mut i = 0;
            while i < rest.len() {
                let line = rest[i];
                if let Some(v) = line.strip_prefix("name:") {
                    name = unquote(v);
                } else if let Some(v) = line.strip_prefix("description:") {
                    let v = v.trim();
                    if v.starts_with('>') || v.starts_with('|') {
                        if let Some(next) = rest[i + 1..].iter().find(|l| !l.trim().is_empty()) {
                            desc = unquote(next);
                        }
                    } else {
                        desc = unquote(v);
                    }
                }
                i += 1;
            }
            if !name.is_empty() {
                return Some((name, first_sentence(&desc)));
            }
        }
    }
    if path.is_dir() {
        let pkg = read_head(&path.join("package.json"), 16 * 1024)?;
        let val: serde_json::Value = serde_json::from_str(&pkg).ok()?;
        let name = val.get("name")?.as_str()?.to_string();
        let desc = val
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        return Some((name, first_sentence(desc)));
    }
    None
}

fn read_head(path: &Path, max: usize) -> Option<String> {
    let mut buf = vec![0u8; max];
    let n = File::open(path).ok()?.read(&mut buf).ok()?;
    buf.truncate(n);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn text_of(content: &serde_json::Value) -> Option<String> {
    match content {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(parts) => parts
            .iter()
            .find_map(|p| p.get("text").and_then(|t| t.as_str()).map(str::to_string)),
        _ => None,
    }
}

/// Returns (first user prompt snippet, project folder name from cwd).
pub fn extract_jsonl_session_meta(path: &Path) -> (Option<String>, Option<String>) {
    let Some(head) = read_head(path, HEAD_BYTES) else {
        return (None, None);
    };
    let (mut prompt, mut project) = (None, None);
    for line in head.lines().take(80) {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if project.is_none() {
            let cwd = val
                .get("cwd")
                .or_else(|| val.get("payload").and_then(|p| p.get("cwd")))
                .and_then(|v| v.as_str());
            project = cwd.and_then(|c| {
                Path::new(c)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            });
        }
        if prompt.is_none() {
            let payload = val.get("payload");
            let text = if payload.and_then(|p| p.get("type")).and_then(|t| t.as_str())
                == Some("user_message")
            {
                payload
                    .and_then(|p| p.get("message"))
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            } else if val.get("type").and_then(|t| t.as_str()) == Some("user") {
                val.get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(text_of)
            } else {
                None
            };
            prompt = text
                .map(|t| clip(&t, 40))
                .filter(|t| !t.is_empty() && !t.starts_with('<'));
        }
        if prompt.is_some() && project.is_some() {
            break;
        }
    }
    (prompt, project)
}

pub fn month_day(iso: &str) -> Option<String> {
    let date = iso.get(..10)?;
    let mut parts = date.split('-');
    let (_, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    (m.len() == 2 && d.len() == 2).then(|| format!("{m}-{d}"))
}

fn month_day_from_mtime(path: &Path) -> Option<String> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let dt: chrono::DateTime<chrono::Local> = modified.into();
    Some(dt.format("%m-%d").to_string())
}

fn rollout_uuid(file_name: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".jsonl")?;
    let start = stem.len().checked_sub(36)?;
    stem.get(start..).map(str::to_ascii_lowercase)
}

pub fn enrich_in_app_items(_profile: Option<&str>, items: &mut [Leftover]) {
    let codex_root = home_dir().join(".codex");
    let needs_index = items
        .iter()
        .any(|i| i.title.is_none() && i.path.contains("/.codex/sessions/"));
    let index = if needs_index {
        load_codex_session_index(&codex_root)
    } else {
        HashMap::new()
    };
    for item in items.iter_mut() {
        if item.title.is_some() {
            continue;
        }
        let path = Path::new(&item.path).to_path_buf();
        let short = shorten_home(&item.path);
        match item.category.as_deref() {
            Some("session") if item.path.ends_with(".jsonl") || item.path.ends_with(".ndjson") => {
                let uuid = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(rollout_uuid);
                let indexed = uuid.as_ref().and_then(|id| index.get(id).cloned());
                let (prompt, project) = extract_jsonl_session_meta(&path);
                let date = indexed
                    .as_ref()
                    .and_then(|(_, updated)| month_day(updated))
                    .or_else(|| month_day_from_mtime(&path));
                let title =
                    indexed
                        .map(|(name, _)| name)
                        .or(prompt)
                        .unwrap_or_else(|| match &uuid {
                            Some(id) => format!("未命名会话 · {}", &id[..8]),
                            None => item.name_part.trim_end_matches(".jsonl").to_string(),
                        });
                let mut sub = date.unwrap_or_default();
                if let Some(p) = project {
                    if !sub.is_empty() {
                        sub.push_str(" · ");
                    }
                    sub.push_str(&p);
                }
                item.title = Some(clip(&title, 60));
                item.subtitle = Some(if sub.is_empty() { short } else { sub });
            }
            Some("skill") => {
                let meta = parse_skill_frontmatter(&path);
                let (name, desc) = meta.unwrap_or_else(|| (item.name_part.clone(), String::new()));
                let mut sub = if desc.is_empty() { short } else { desc };
                if let (Some("symlink"), Some(src)) =
                    (item.lineage_tag.as_deref(), item.lineage_source.as_deref())
                {
                    if !sub.contains(src) {
                        sub.push_str(" · ");
                        sub.push_str(src);
                    }
                }
                item.title = Some(if name.is_empty() {
                    item.owner.clone()
                } else {
                    name
                });
                item.subtitle = Some(sub);
            }
            _ => {
                item.title = Some(item.owner.clone());
                item.subtitle = Some(short);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aicleaner-meta-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn shortens_home_prefix() {
        let home = home_dir().to_string_lossy().into_owned();
        assert_eq!(shorten_home(&format!("{home}/.codex/x")), "~/.codex/x");
        assert_eq!(shorten_home("/opt/x"), "/opt/x");
    }

    #[test]
    fn reads_codex_session_index_last_entry_wins() {
        let dir = temp("index");
        fs::write(
            dir.join("session_index.jsonl"),
            "{\"id\":\"AA\",\"thread_name\":\"旧\",\"updated_at\":\"2026-11-19T06:21:25Z\"}\n{\"id\":\"aa\",\"thread_name\":\"新\",\"updated_at\":\"2026-11-20T06:21:25Z\"}\n",
        )
        .unwrap();
        let map = load_codex_session_index(&dir);
        assert_eq!(map["aa"].0, "新");
        assert_eq!(month_day(&map["aa"].1).as_deref(), Some("11-20"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_skill_frontmatter_and_package_json() {
        let dir = temp("skill");
        fs::create_dir_all(dir.join("a")).unwrap();
        fs::write(
            dir.join("a/SKILL.md"),
            "---\nname: docmost\ndescription: \"旧版入口。其余说明\"\n---\nbody",
        )
        .unwrap();
        assert_eq!(
            parse_skill_frontmatter(&dir.join("a")),
            Some(("docmost".into(), "旧版入口".into()))
        );
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(
            dir.join("b/package.json"),
            "{\"name\":\"pkg\",\"description\":\"Hello. More\"}",
        )
        .unwrap();
        assert_eq!(
            parse_skill_frontmatter(&dir.join("b")),
            Some(("pkg".into(), "Hello".into()))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_prompt_and_project_from_jsonl() {
        let dir = temp("jsonl");
        let file = dir.join("s.jsonl");
        fs::write(
            &file,
            "{\"type\":\"session_meta\",\"payload\":{\"cwd\":\"/Users/x/Devlop\"}}\n{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"帮我检查 Notion\"}}\n",
        )
        .unwrap();
        let (prompt, project) = extract_jsonl_session_meta(&file);
        assert_eq!(prompt.as_deref(), Some("帮我检查 Notion"));
        assert_eq!(project.as_deref(), Some("Devlop"));
        assert_eq!(
            rollout_uuid("rollout-2026-12-04T09-07-23-01a23600-effe-73f3-b9ba-f7e52ed7f1f4.jsonl")
                .as_deref(),
            Some("01a23600-effe-73f3-b9ba-f7e52ed7f1f4")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
