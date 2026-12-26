//! Read-only JSON-RPC 2.0 Stdio MCP server for AI Coding Agents (Claude Code / Codex / Antigravity).
//! Exposes strictly read-only inspection & verification tools so Agents can audit disk bloat,
//! local model weights, shared Skills/MCP/Hooks health, and backup integrity without silent deletion.
use crate::{audit, clean, config, models, registry, rules, shared_layer, workflow};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::Path;

const PROTOCOL_VERSION: &str = "2024-11-05";

fn tool_definitions() -> Value {
    json!([
        {
            "name": "audit_ai_footprint",
            "description": "Read-only parallel audit of all installed AI apps (safe caches, historical sessions, lineage copies/symlinks) plus uninstalled orphan AI app leftovers.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "list_installed_ai_apps",
            "description": "List installed AI applications detected on this machine (built-in 39-app catalog + zero-false-positive token heuristic).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_all": {
                        "type": "boolean",
                        "description": "If true, include non-AI installed apps as well (default false)."
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "scan_app_assets",
            "description": "Read-only 5-category in-app asset scan (cache, runtime, session, skill, config) with lineage markers and readable session titles for a specific installed app.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "app": {
                        "type": "string",
                        "description": "Application name, id, or profile (e.g. codex, claude, cursor, antigravity, hermes)."
                    }
                },
                "required": ["app"],
                "additionalProperties": false
            }
        },
        {
            "name": "scan_local_models",
            "description": "Discover local LLM weight files (Ollama, LM Studio, HuggingFace Hub, Jan, AnythingLLM, ModelScope) with sizes, quantization tags, and shared blob notes.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "scan_shared_layer",
            "description": "Audit cross-Agent shared directories (~/.agents, ~/.claude, ~/.codex, ~/.gemini, ~/.cursor) for dangling symlinks, byte-identical duplicate skill copies, and dead Hook/MCP absolute paths.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "list_and_verify_backups",
            "description": "List AI Cleaner unified backup archives in the configured backup directory, or verify full SHA-256 integrity of a specific archive by filename.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "verify_name": {
                        "type": "string",
                        "description": "Optional archive filename inside the backup directory to SHA-256 verify."
                    }
                },
                "additionalProperties": false
            }
        }
    ])
}

fn call_tool(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "audit_ai_footprint" => {
            let catalog = rules::Catalog::baseline();
            let inventory = registry::list_installed(&catalog);
            let report = audit::run_audit(&inventory);
            serde_json::to_value(report).map_err(|e| e.to_string())
        }
        "list_installed_ai_apps" => {
            let include_all = args
                .get("include_all")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let catalog = rules::Catalog::baseline();
            let inventory = registry::list_installed(&catalog);
            let apps: Vec<Value> = inventory
                .apps
                .iter()
                .filter(|a| include_all || a.ai_profile.is_some())
                .map(|a| {
                    json!({
                        "id": a.id,
                        "name": a.name,
                        "version": a.version,
                        "installType": a.install_type,
                        "aiProfile": a.ai_profile,
                        "dataProfile": a.data_profile,
                        "canUninstall": a.can_uninstall,
                        "location": a.install_location
                    })
                })
                .collect();
            Ok(json!({ "count": apps.len(), "apps": apps }))
        }
        "scan_app_assets" => {
            let query = args
                .get("app")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("Missing required parameter: app")?;
            let q = query.to_ascii_lowercase();
            let catalog = rules::Catalog::baseline();
            let inventory = registry::list_installed(&catalog);
            let app = inventory
                .apps
                .iter()
                .find(|a| {
                    a.name.to_ascii_lowercase() == q
                        || a.id.to_ascii_lowercase() == q
                        || a.ai_profile
                            .as_deref()
                            .is_some_and(|p| p.to_ascii_lowercase() == q)
                        || a.data_profile
                            .as_deref()
                            .is_some_and(|p| p.to_ascii_lowercase() == q)
                })
                .or_else(|| {
                    inventory
                        .apps
                        .iter()
                        .find(|a| a.name.to_ascii_lowercase().contains(&q))
                })
                .ok_or_else(|| format!("Application not found: {query}"))?;
            let (scan, _) = workflow::scan_in_app(&inventory, &app.id, 1)?;
            serde_json::to_value(scan).map_err(|e| e.to_string())
        }
        "scan_local_models" => {
            let report = models::scan_local_models();
            serde_json::to_value(report).map_err(|e| e.to_string())
        }
        "scan_shared_layer" => {
            let report = shared_layer::scan_shared_layer();
            serde_json::to_value(report).map_err(|e| e.to_string())
        }
        "list_and_verify_backups" => {
            let cfg = config::load();
            let dir = Path::new(&cfg.backup_dir);
            if let Some(fname) = args
                .get("verify_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if fname.contains('/') || fname.contains('\\') || fname.contains("..") {
                    return Err("verify_name must be a plain archive filename.".into());
                }
                let verified = clean::history::verify_standalone_zip(&dir.join(fname))
                    .map_err(|e| e.to_string())?;
                return serde_json::to_value(verified).map_err(|e| e.to_string());
            }
            let hist = clean::history::list(dir).map_err(|e| e.to_string())?;
            serde_json::to_value(hist).map_err(|e| e.to_string())
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}

pub fn handle_request(req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications have no `id` and expect no response
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }

    let response = match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "ai-cleaner",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        }),
        "ping" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": tool_definitions()
            }
        }),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(tool_name, &arguments) {
                Ok(data) => {
                    let pretty =
                        serde_json::to_string_pretty(&data).unwrap_or_else(|_| "{}".into());
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [
                                {
                                    "type": "text",
                                    "text": pretty
                                }
                            ],
                            "structuredContent": data,
                            "isError": false
                        }
                    })
                }
                Err(err) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [
                            {
                                "type": "text",
                                "text": err
                            }
                        ],
                        "isError": true
                    }
                }),
            }
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Method not found: {method}")
            }
        }),
    };
    Some(response)
}

pub fn run_stdio() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("MCP stdin 读取失败：{e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {err}") }
                });
                let _ = writeln!(out, "{err_resp}");
                let _ = out.flush();
                continue;
            }
        };
        if let Some(resp) = handle_request(&req) {
            writeln!(out, "{resp}").map_err(|e| format!("MCP stdout 写入失败：{e}"))?;
            out.flush()
                .map_err(|e| format!("MCP stdout 刷新失败：{e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list_return_six_readonly_tools() {
        let init =
            handle_request(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "ai-cleaner");

        let list =
            handle_request(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 6);
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"audit_ai_footprint"));
        assert!(names.contains(&"scan_local_models"));
        assert!(names.contains(&"scan_shared_layer"));

        // Notification yields no output
        assert!(
            handle_request(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
                .is_none()
        );

        // Unknown tool returns structured isError: true
        let bad = handle_request(&json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call",
            "params": {"name": "delete_everything", "arguments": {}}
        }))
        .unwrap();
        assert_eq!(bad["result"]["isError"], true);
    }
}
