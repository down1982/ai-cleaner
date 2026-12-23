use crate::config::Config;
use crate::model::{AppEntry, Leftover, ScanResult};
#[cfg(windows)]
use crate::util::env_dir;
#[cfg(not(windows))]
use crate::util::home_dir;
use crate::util::split_path;
use std::collections::BTreeSet;
use std::fs;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub fn data_root(profile: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let home = env_dir("USERPROFILE").filter(|dir| dir.is_absolute())?;
    #[cfg(not(windows))]
    let home = Some(home_dir()).filter(|dir| dir.is_absolute())?;
    match profile {
        "codex" => Some(home.join(".codex")),
        "claude" => Some(home.join(".claude")),
        _ => None,
    }
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

pub fn customized_root(profile: &str) -> bool {
    let variable = match profile {
        "codex" => "CODEX_HOME",
        "claude" => "CLAUDE_CONFIG_DIR",
        _ => return false,
    };
    std::env::var_os(variable)
        .filter(|v| !v.is_empty())
        .is_some_and(|custom| {
            data_root(profile).is_none_or(|root| {
                !root
                    .as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&custom.to_string_lossy())
            })
        })
}

pub(crate) fn is_directory(name: &str) -> bool {
    matches!(name, "sessions" | "archived_sessions" | "projects")
}

pub(crate) fn local_items(profile: &str) -> &'static [(&'static str, &'static str, bool)] {
    match profile {
        "codex" => &[
            ("sessions", "会话", true),
            ("archived_sessions", "归档会话", true),
            ("history.jsonl", "历史", true),
            ("config.toml", "配置", true),
            ("auth.json", "凭据", false),
            ("models_cache.json", "缓存", false),
        ],
        "claude" => &[
            ("projects", "会话", true),
            ("history.jsonl", "历史", true),
            ("settings.json", "配置", true),
            ("todos", "待办事项", false),
            ("shell-snapshots", "缓存", false),
        ],
        _ => &[],
    }
}

pub fn scan(app: &AppEntry, config: &Config, authorized: bool) -> ScanResult {
    collect(app, config, authorized, false)
}

pub fn backup_preview(app: &AppEntry, config: &Config) -> ScanResult {
    collect(app, config, true, true)
}

pub fn scan_in_app(
    app: &AppEntry,
    config: &Config,
    installed_profiles: &BTreeSet<String>,
) -> ScanResult {
    #[cfg(target_os = "macos")]
    if matches!(app.install, crate::model::Install::MacApp { .. }) {
        return crate::macos::leftovers::scan_in_app(app, config, installed_profiles);
    }
    // The generic inventory contains shared profile data, not per-app cleanup
    // rules. Only an uninstall with a verified cleanup plan may delete it.
    let mut result = collect(app, config, false, false);
    result.in_app = true;
    for item in &mut result.items {
        item.default_selected = false;
    }
    let profile = app.data_profile.as_deref().or(app.ai_profile.as_deref());
    crate::lineage::OriginIndex::build(installed_profiles).annotate(profile, &mut result.items);
    result
}

fn collect(app: &AppEntry, config: &Config, authorized: bool, backup_only: bool) -> ScanResult {
    #[cfg(target_os = "macos")]
    if matches!(app.install, crate::model::Install::MacApp { .. }) {
        return crate::macos::leftovers::scan(app, config, authorized, backup_only);
    }
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    let mut notice = None;
    let mut add = |path: &Path, owner: &str, supported: bool, allowed: bool| {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return;
        };
        if !seen.insert(path.to_string_lossy().to_lowercase()) {
            return;
        }
        let (dir_part, name_part) = split_path(path);
        let link = is_link(&meta);
        let mut selectable = allowed && !link;
        // Junctions, credentials, unrelated projects and ordinary directory guesses remain read-only.
        if !(meta.is_file() || meta.is_dir()) {
            selectable = false;
        }
        let (size, file_count) = if meta.is_file() && !link {
            (meta.len(), 1)
        } else {
            (0, 0)
        };
        items.push(Leftover {
            id: format!("item-{}", items.len()),
            kind: if link {
                "link"
            } else if meta.is_dir() {
                "dir"
            } else {
                "file"
            }
            .into(),
            path: path.to_string_lossy().into_owned(),
            dir_part,
            name_part,
            owner: owner.into(),
            size,
            file_count,
            group: if supported { "ai" } else { "desktop" }.into(),
            selectable,
            default_selected: selectable,
            backup: false,
            link_target: None,
            action_kind: None,
            category: None,
            archive_bucket: None,
            patch_target: None,
            lineage_tag: None,
            lineage_source: None,
            lineage_detail: None,
            title: None,
            subtitle: None,
            extra_paths: Vec::new(),
            sqlite_adapter: None,
            sqlite_row_id: None,
        });
    };
    let profile = if backup_only {
        app.local_backup_profile()
    } else {
        app.data_profile.as_deref()
    };
    if let Some(profile) = profile {
        if let Some(root) = data_root(profile) {
            let blocked = local_items(profile).iter().any(|(relative, _, backup)| {
                *backup
                    && match fs::symlink_metadata(root.join(relative)) {
                        Ok(meta) => is_link(&meta),
                        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
                    }
            });
            if blocked {
                notice = Some("会话或配置含链接或无法读取，本次只提供预览。".into());
            }
            for (relative, owner, backup) in local_items(profile) {
                add(
                    &root.join(relative),
                    owner,
                    true,
                    authorized && !blocked && *backup,
                );
            }
        }
    }
    if !backup_only && !app.install_location.is_empty() {
        let owner = if matches!(app.install, crate::model::Install::StandaloneCli(_)) {
            "PATH 启动器"
        } else {
            "安装目录"
        };
        add(Path::new(&app.install_location), owner, false, false);
    }
    #[cfg(windows)]
    if !backup_only && app.local_backup_profile() == Some("claude") {
        let home = crate::util::home_dir();
        add(&home.join(".claude.json"), "Claude 共用配置", false, false);
        if let Ok(entries) = fs::read_dir(&home) {
            for e in entries.flatten() {
                if e.file_name()
                    .to_string_lossy()
                    .starts_with(".claude.json.backup")
                    && e.file_type().is_ok_and(|t| t.is_file())
                {
                    add(&e.path(), "Claude 共用配置备份", false, false);
                }
            }
        }
        if let Some(local) = env_dir("LOCALAPPDATA") {
            add(
                &local.join("claude-cli-nodejs"),
                "Claude 共用缓存",
                false,
                false,
            );
        }
    }
    #[cfg(windows)]
    if !backup_only
        && config.scan_hidden
        && !app.name.is_empty()
        && app.name != "."
        && app.name != ".."
        && !app.name.chars().any(|c| matches!(c, '/' | '\\' | ':'))
    {
        for root in [
            env_dir("LOCALAPPDATA"),
            env_dir("APPDATA"),
            env_dir("PROGRAMDATA"),
        ]
        .into_iter()
        .flatten()
        {
            add(&root.join(&app.name), "应用数据", false, false);
        }
    }
    ScanResult {
        plan_id: 0,
        backup_only,
        in_app: false,
        notice,
        app_name: app.name.clone(),
        ai_supported: app.ai_profile.is_some(),
        items,
        backup_dir: config.backup_dir.clone(),
        zip_name: String::new(),
        backup_before_delete: true,
        symlink_guard: true,
    }
}
