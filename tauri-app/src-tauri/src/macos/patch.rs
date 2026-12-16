//! Surgical JSON/TOML patchers that remove Orca injections while preserving user settings.
use serde_json::{Map, Value};

fn value_mentions_orca(value: &Value) -> bool {
    match value {
        Value::String(s) => {
            let lower = s.to_ascii_lowercase();
            lower.contains("orca-agent-hook")
                || lower.contains("codex-hook.sh")
                || lower.contains("antigravity-hook.sh")
                || lower.contains("antigravity-tui-state")
                || lower.contains("orca_pane_key")
                || lower.contains(".orca/agent-hooks")
                || lower.contains("reporting status to orca")
                || lower.contains("orca-status")
        }
        Value::Array(items) => items.iter().any(value_mentions_orca),
        Value::Object(map) => map
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("orca-status") || value_mentions_orca(v)),
        _ => false,
    }
}

pub fn contains_orca_hooks_codex(content: &str) -> bool {
    serde_json::from_str::<Value>(content)
        .ok()
        .is_some_and(|v| value_mentions_orca(&v))
}

pub fn patch_codex_hooks_json(content: &str) -> Result<String, String> {
    let mut root: Value =
        serde_json::from_str(content).map_err(|e| format!("无法解析 Codex hooks.json：{e}"))?;
    let Some(obj) = root.as_object_mut() else {
        return Err("Codex hooks.json 根节点不是对象。".into());
    };
    if let Some(Value::Object(hooks_map)) = obj.get_mut("hooks") {
        let mut cleaned_events = Map::new();
        for (event, entries) in std::mem::take(hooks_map) {
            if let Value::Array(arr) = entries {
                let mut kept_groups = Vec::new();
                for mut item in arr {
                    if let Some(group_obj) = item.as_object_mut() {
                        if let Some(Value::Array(inner)) = group_obj.get_mut("hooks") {
                            inner.retain(|h| !value_mentions_orca(h));
                            if !inner.is_empty() {
                                kept_groups.push(item);
                            }
                        } else if !value_mentions_orca(&item) {
                            kept_groups.push(item);
                        }
                    } else if !value_mentions_orca(&item) {
                        kept_groups.push(item);
                    }
                }
                if !kept_groups.is_empty() {
                    cleaned_events.insert(event, Value::Array(kept_groups));
                }
            } else if !value_mentions_orca(&entries) {
                cleaned_events.insert(event, entries);
            }
        }
        *hooks_map = cleaned_events;
    }
    let mut out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    out.push('\n');
    Ok(out)
}

pub fn contains_orca_hooks_antigravity(content: &str) -> bool {
    serde_json::from_str::<Value>(content)
        .ok()
        .is_some_and(|v| value_mentions_orca(&v))
}

pub fn patch_antigravity_hooks_json(content: &str) -> Result<String, String> {
    let mut root: Value = serde_json::from_str(content)
        .map_err(|e| format!("无法解析 Antigravity hooks.json：{e}"))?;
    let Some(obj) = root.as_object_mut() else {
        return Err("Antigravity hooks.json 根节点不是对象。".into());
    };
    obj.remove("orca-status");
    obj.retain(|_, v| !value_mentions_orca(v));
    let mut out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    out.push('\n');
    Ok(out)
}

pub fn contains_orca_hooks_claude(content: &str) -> bool {
    serde_json::from_str::<Value>(content)
        .ok()
        .is_some_and(|v| v.get("hooks").is_some_and(value_mentions_orca))
}

pub fn patch_claude_hooks_json(content: &str) -> Result<String, String> {
    let mut root: Value =
        serde_json::from_str(content).map_err(|e| format!("无法解析 Claude 配置：{e}"))?;
    let Some(obj) = root.as_object_mut() else {
        return Err("Claude 配置根节点不是对象。".into());
    };
    if let Some(Value::Object(hooks_map)) = obj.get_mut("hooks") {
        let mut cleaned_events = Map::new();
        for (event, entries) in std::mem::take(hooks_map) {
            if let Value::Array(arr) = entries {
                let mut kept = Vec::new();
                for mut item in arr {
                    if let Some(group_obj) = item.as_object_mut() {
                        if let Some(Value::Array(inner)) = group_obj.get_mut("hooks") {
                            inner.retain(|h| !value_mentions_orca(h));
                            if !inner.is_empty() {
                                kept.push(item);
                            }
                        } else if !value_mentions_orca(&item) {
                            kept.push(item);
                        }
                    } else if !value_mentions_orca(&item) {
                        kept.push(item);
                    }
                }
                if !kept.is_empty() {
                    cleaned_events.insert(event, Value::Array(kept));
                }
            } else if !value_mentions_orca(&entries) {
                cleaned_events.insert(event, entries);
            }
        }
        *hooks_map = cleaned_events;
    }
    let mut out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    out.push('\n');
    Ok(out)
}

fn is_orca_bot_project_header(trimmed: &str) -> bool {
    if !trimmed.starts_with('[') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("projects.") && (lower.contains("/.orca/") || lower.contains("\\.orca\\"))
}

pub fn contains_orca_bots_toml(content: &str) -> bool {
    content
        .lines()
        .any(|line| is_orca_bot_project_header(line.trim()))
}

pub fn patch_codex_config_toml(content: &str) -> Result<String, String> {
    let had_trailing_newline = content.ends_with('\n');
    let mut kept = Vec::new();
    let mut skipping_section = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && !trimmed.starts_with("[[") {
            if is_orca_bot_project_header(trimmed) {
                skipping_section = true;
                // Trim immediate trailing blank line before the removed section if duplicated.
                while kept.last().is_some_and(|l: &&str| l.trim().is_empty()) {
                    let prev_idx = kept.len().saturating_sub(2);
                    if kept.len() >= 2 && kept[prev_idx].trim().is_empty() {
                        kept.pop();
                    } else {
                        break;
                    }
                }
                continue;
            }
            skipping_section = false;
        } else if trimmed.starts_with("[[") {
            skipping_section = false;
        }
        if skipping_section {
            continue;
        }
        kept.push(line);
    }
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    let mut out = kept.join("\n");
    if had_trailing_newline && !out.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

pub fn apply_patch(patch_id: &str, content: &str) -> Result<String, String> {
    match patch_id {
        "codex_hooks_orca" => patch_codex_hooks_json(content),
        "antigravity_hooks_orca" => patch_antigravity_hooks_json(content),
        "claude_hooks_orca" => patch_claude_hooks_json(content),
        "codex_config_orca_bots" => patch_codex_config_toml(content),
        other => Err(format!("未知的配置文件修补规则：{other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_hooks_patch_removes_only_orca_entries_and_preserves_user_hooks() {
        let sample = r#"{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": ": orca-agent-hook-form=2; /bin/sh \"${HOME-}/.orca/agent-hooks/codex-hook.sh\"",
            "statusMessage": "Reporting status to Orca"
          },
          {
            "type": "command",
            "command": "/usr/local/bin/my-custom-hook"
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": ": orca-agent-hook-form=2; /bin/sh \"${HOME-}/.orca/agent-hooks/codex-hook.sh\""
          }
        ]
      }
    ]
  }
}"#;
        assert!(contains_orca_hooks_codex(sample));
        let patched = patch_codex_hooks_json(sample).unwrap();
        assert!(!patched.contains("orca"));
        assert!(patched.contains("my-custom-hook"));
        let parsed: Value = serde_json::from_str(&patched).unwrap();
        assert!(parsed["hooks"].get("SessionStart").is_some());
        assert!(parsed["hooks"].get("Stop").is_none());
    }

    #[test]
    fn antigravity_hooks_patch_removes_orca_status_and_preserves_others() {
        let sample = r#"{
  "orca-status": {
    "PreInvocation": [{"type": "command", "command": "/Users/u/.orca/agent-hooks/antigravity-hook.sh"}]
  },
  "user-hook": {
    "PreToolUse": [{"type": "command", "command": "/Users/u/bin/audit.sh"}]
  }
}"#;
        assert!(contains_orca_hooks_antigravity(sample));
        let patched = patch_antigravity_hooks_json(sample).unwrap();
        let parsed: Value = serde_json::from_str(&patched).unwrap();
        assert!(parsed.get("orca-status").is_none());
        assert!(parsed.get("user-hook").is_some());
    }

    #[test]
    fn codex_config_toml_patch_removes_only_dot_orca_bots_and_keeps_user_orca_workspaces() {
        let sample = r#"model = "gpt-5"

[projects."/Users/u/.orca/bots/daily-standup-notes"]
trust_level = "trusted"

[projects."/Users/u/orca/workspaces/mira/leatherjacket"]
trust_level = "trusted"

[projects."/Users/u/.orca/bots/bot"]
trust_level = "trusted"

[features]
shell_snapshot = true
"#;
        assert!(contains_orca_bots_toml(sample));
        let patched = patch_codex_config_toml(sample).unwrap();
        assert!(!patched.contains(".orca/bots"));
        assert!(patched.contains("/Users/u/orca/workspaces/mira/leatherjacket"));
        assert!(patched.contains("[features]"));
        assert!(patched.contains("shell_snapshot = true"));
    }
}
