use crate::model::AppEntry;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

pub struct AiProfile {
    pub id: &'static str,
    pub label: &'static str,
    pub name_contains: &'static [&'static str],
    pub publisher_contains: &'static [&'static str],
    pub base: &'static str,
    pub items: &'static [DataItem],
}

pub struct DataItem {
    pub rel: &'static str,
    pub owner: &'static str,
    pub default_selected: bool,
}

pub const PROFILES: &[AiProfile] = &[
    AiProfile {
        id: "codex",
        label: "Codex",
        name_contains: &["codex"],
        publisher_contains: &["openai"],
        base: ".codex",
        items: &[
            DataItem { rel: "sessions", owner: "会话", default_selected: true },
            DataItem { rel: "history.jsonl", owner: "会话", default_selected: true },
            DataItem { rel: "config.toml", owner: "配置", default_selected: true },
            DataItem { rel: "auth.json", owner: "凭据", default_selected: false },
            DataItem { rel: "log", owner: "日志", default_selected: false },
        ],
    },
    AiProfile {
        id: "claude",
        label: "Claude",
        name_contains: &["claude"],
        publisher_contains: &["anthropic"],
        base: ".claude",
        items: &[
            DataItem { rel: "projects", owner: "会话", default_selected: true },
            DataItem { rel: "history.jsonl", owner: "会话", default_selected: true },
            DataItem { rel: "todos", owner: "会话", default_selected: true },
            DataItem { rel: "settings.json", owner: "配置", default_selected: true },
            DataItem { rel: "statsig", owner: "日志", default_selected: false },
            DataItem { rel: "shell-snapshots", owner: "缓存", default_selected: false },
        ],
    },
    AiProfile {
        id: "cursor",
        label: "Cursor",
        name_contains: &["cursor"],
        publisher_contains: &["anysphere"],
        base: "AppData\\Roaming\\Cursor\\User",
        items: &[
            DataItem { rel: "workspaceStorage", owner: "会话", default_selected: true },
            DataItem { rel: "globalStorage", owner: "配置", default_selected: true },
            DataItem { rel: "History", owner: "缓存", default_selected: false },
        ],
    },
    AiProfile {
        id: "windsurf",
        label: "Windsurf",
        name_contains: &["windsurf"],
        publisher_contains: &["codeium"],
        base: "AppData\\Roaming\\Windsurf\\User",
        items: &[
            DataItem { rel: "workspaceStorage", owner: "会话", default_selected: true },
            DataItem { rel: "globalStorage", owner: "配置", default_selected: true },
            DataItem { rel: "History", owner: "缓存", default_selected: false },
        ],
    },
    AiProfile {
        id: "chatgpt",
        label: "ChatGPT",
        name_contains: &["chatgpt"],
        publisher_contains: &["openai"],
        base: "AppData\\Roaming\\ChatGPT",
        items: &[
            DataItem { rel: "conversations", owner: "会话", default_selected: true },
            DataItem { rel: "settings.json", owner: "配置", default_selected: true },
            DataItem { rel: "logs", owner: "日志", default_selected: false },
        ],
    },
    AiProfile {
        id: "gemini-cli",
        label: "Gemini CLI",
        name_contains: &["gemini"],
        publisher_contains: &["google"],
        base: ".gemini",
        items: &[
            DataItem { rel: "tmp", owner: "会话", default_selected: true },
            DataItem { rel: "settings.json", owner: "配置", default_selected: true },
            DataItem { rel: "oauth_creds.json", owner: "凭据", default_selected: false },
        ],
    },
];

pub fn match_profile(name: &str, publisher: &str) -> Option<&'static AiProfile> {
    let n = name.to_lowercase();
    let p = publisher.to_lowercase();
    PROFILES.iter().find(|prof| {
        prof.name_contains.iter().any(|k| n.contains(k))
            || (n.is_empty() && !p.is_empty() && prof.publisher_contains.iter().any(|k| p.contains(k)))
    })
}

struct Hive {
    root: RegKey,
    path: &'static str,
    scope: &'static str,
}

fn hives() -> Vec<Hive> {
    vec![
        Hive {
            root: RegKey::predef(HKEY_LOCAL_MACHINE),
            path: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            scope: "系统 · 64 位",
        },
        Hive {
            root: RegKey::predef(HKEY_LOCAL_MACHINE),
            path: "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            scope: "系统 · 32 位",
        },
        Hive {
            root: RegKey::predef(HKEY_CURRENT_USER),
            path: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            scope: "当前用户",
        },
    ]
}

fn string_val(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name).unwrap_or_default().trim().to_string()
}

fn raw_date(key: &RegKey) -> String {
    if let Ok(v) = key.get_value::<String, _>("InstallDate") {
        return v;
    }
    key.get_value::<u32, _>("InstallDate").map(|v| v.to_string()).unwrap_or_default()
}

fn format_date(raw: &str) -> String {
    let d: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() == 8 {
        format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        String::new()
    }
}

pub fn list_installed() -> Vec<AppEntry> {
    let mut out = Vec::new();
    for hive in hives() {
        let Ok(uninstall) = hive.root.open_subkey(hive.path) else { continue };
        for sub in uninstall.enum_keys().flatten() {
            let Ok(key) = uninstall.open_subkey(&sub) else { continue };
            let name = string_val(&key, "DisplayName");
            if name.is_empty() {
                continue;
            }
            if key.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
                continue;
            }
            if name.starts_with("KB") && name.len() < 12 {
                continue;
            }
            let publisher = string_val(&key, "Publisher");
            let version = string_val(&key, "DisplayVersion");
            let install_date = format_date(&raw_date(&key));
            let size_kb = key.get_value::<u32, _>("EstimatedSize").unwrap_or(0) as u64;
            let install_location = string_val(&key, "InstallLocation").trim_end_matches('\\').to_string();
            let uninstall_string = string_val(&key, "UninstallString");
            let quiet_uninstall_string = string_val(&key, "QuietUninstallString");
            let is_msi = key.get_value::<u32, _>("WindowsInstaller").unwrap_or(0) == 1;
            let install_type = if is_msi {
                format!("{} (MSI)", hive.scope)
            } else {
                hive.scope.to_string()
            };
            let ai_profile = match_profile(&name, &publisher).map(|p| p.id.to_string());
            out.push(AppEntry {
                id: format!("{}\\{}\\{}", hive.path, sub, hive.scope),
                name,
                publisher,
                version,
                install_date,
                size_kb,
                install_location,
                install_type,
                uninstall_string,
                quiet_uninstall_string,
                ai_profile,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}
