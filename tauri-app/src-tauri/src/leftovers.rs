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

#[cfg(windows)]
pub fn windows_deep_profile(app: &AppEntry) -> Option<&'static str> {
    // A downloaded label must never grant access to local files.
    let verified = match &app.install {
        crate::model::Install::Win32 { .. } => {
            app.publisher
                .trim()
                .eq_ignore_ascii_case("STARRYY PRIVATE LIMITED")
                && strip_win32_display_suffix(&app.name).eq_ignore_ascii_case("Croli")
                && crate::rules::Catalog::baseline().identify(app) == Some("croli")
        }
        crate::model::Install::Other => {
            app.id == "win-leftover|croli" && app.data_profile.as_deref() == Some("croli")
        }
        _ => false,
    };
    verified.then_some("croli")
}

#[cfg(not(windows))]
pub fn windows_deep_profile(_app: &AppEntry) -> Option<&'static str> {
    None
}

#[cfg(windows)]
pub fn synthetic_windows_uninstalled_app(profile: &str) -> Option<AppEntry> {
    match profile.trim().to_ascii_lowercase().as_str() {
        "croli" => Some(AppEntry {
            id: "win-leftover|croli".into(),
            name: "Croli".into(),
            publisher: "STARRYY PRIVATE LIMITED".into(),
            version: String::new(),
            install_date: String::new(),
            size_kb: 0,
            install_location: String::new(),
            install_type: "已卸载残留".into(),
            uninstall_string: String::new(),
            icon_source: None,
            action_token: String::new(),
            backup_profile: None,
            ai_profile: Some("croli".into()),
            kind: "app".into(),
            has_npm: false,
            can_uninstall: false,
            install: crate::model::Install::Other,
            data_profile: Some("croli".into()),
        }),
        _ => None,
    }
}

pub(crate) fn strip_win32_display_suffix(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    loop {
        let trimmed = s.trim_end();
        if let Some(open) = trimmed.rfind('(') {
            if trimmed.ends_with(')') && open > 0 {
                s = trimmed[..open].trim_end().to_string();
                continue;
            }
        }
        break;
    }
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() >= 2 {
        let last = parts.last().copied().unwrap_or_default();
        let ver = last.strip_prefix('v').unwrap_or(last);
        if ver.chars().next().is_some_and(|c| c.is_ascii_digit())
            && ver.contains('.')
            && ver
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            return parts[..parts.len() - 1].join(" ");
        }
    }
    s
}

fn dir_stats(root: &Path) -> (u64, u64) {
    const MAX_ENTRIES: usize = 200_000;
    let mut stack = vec![root.to_path_buf()];
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_ENTRIES {
                return (bytes, files);
            }
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if is_link(&meta) {
                continue;
            }
            if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
                files = files.saturating_add(1);
            } else if meta.is_dir() {
                stack.push(p);
            }
        }
    }
    (bytes, files)
}

#[cfg(windows)]
fn normalize_win_path_lower(p: &Path) -> String {
    let raw = p.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    stripped.replace('/', "\\").to_ascii_lowercase()
}

#[cfg(windows)]
fn collect_windows_croli(items: &mut Vec<Leftover>, seen: &mut BTreeSet<String>, authorized: bool) {
    let Some(home) = env_dir("USERPROFILE").filter(|d| d.is_absolute()) else {
        return;
    };
    let appdata = env_dir("APPDATA").filter(|d| d.is_absolute());
    let local = env_dir("LOCALAPPDATA").filter(|d| d.is_absolute());

    let mut push_dir = |path: PathBuf, owner: &str, category: &str, bucket: &str| {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return;
        };
        let key = path.to_string_lossy().to_lowercase();
        if !seen.insert(key) {
            return;
        }
        let link = is_link(&meta);
        let selectable = authorized && !link && (meta.is_dir() || meta.is_file());
        let (size, file_count) = if link {
            (0, 0)
        } else if meta.is_file() {
            (meta.len(), 1)
        } else if meta.is_dir() {
            dir_stats(&path)
        } else {
            (0, 0)
        };
        let (dir_part, name_part) = split_path(&path);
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
            group: "ai".into(),
            selectable,
            default_selected: selectable,
            backup: selectable,
            link_target: None,
            action_kind: Some("delete".into()),
            category: Some(category.into()),
            archive_bucket: Some(bucket.into()),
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

    if let Some(roaming) = &appdata {
        push_dir(
            roaming.join("Croli"),
            "Croli 应用数据",
            "app_data",
            "croli-roaming",
        );
    }
    if let Some(loc) = &local {
        push_dir(loc.join("Croli"), "Croli 本地缓存", "cache", "croli-local");
        push_dir(
            loc.join("app.croli"),
            "Croli 本地状态",
            "cache",
            "croli-local-app",
        );
        push_dir(
            loc.join("croli-updater"),
            "Croli 更新缓存",
            "cache",
            "croli-updater",
        );
    }
    let croli_home = home.join(".croli");
    push_dir(
        croli_home.clone(),
        "Croli 主目录数据",
        "app_data",
        "croli-home",
    );

    // Detect cross-agent skill junctions/symlinks injected by Croli into other AI tools.
    let mut target_roots = vec![normalize_win_path_lower(&croli_home)];
    if let Some(roaming) = &appdata {
        target_roots.push(normalize_win_path_lower(&roaming.join("Croli")));
    }
    let skill_dirs = [
        ("Codex", home.join(".codex").join("skills")),
        ("Claude Code", home.join(".claude").join("skills")),
        (
            "Antigravity",
            home.join(".gemini").join("config").join("skills"),
        ),
        ("共享层", home.join(".agents").join("skills")),
    ];
    for (agent_name, skill_dir) in skill_dirs {
        let Ok(entries) = fs::read_dir(&skill_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if !is_link(&meta) {
                continue;
            }
            let Ok(raw_target) = fs::read_link(&p) else {
                continue;
            };
            let norm_target = normalize_win_path_lower(&raw_target);
            let points_to_croli = target_roots.iter().any(|root| {
                norm_target == *root
                    || norm_target
                        .strip_prefix(root)
                        .is_some_and(|rest| rest.starts_with('\\'))
            });
            if !points_to_croli {
                continue;
            }
            let key = p.to_string_lossy().to_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let (dir_part, name_part) = split_path(&p);
            items.push(Leftover {
                id: format!("item-{}", items.len()),
                kind: "link".into(),
                path: p.to_string_lossy().into_owned(),
                dir_part,
                name_part,
                owner: format!("{agent_name} 注入技能软链"),
                size: 0,
                file_count: 1,
                group: "ai".into(),
                selectable: authorized,
                default_selected: authorized,
                backup: authorized,
                link_target: Some(raw_target.to_string_lossy().into_owned()),
                action_kind: Some("unlink_symlink".into()),
                category: Some("injection".into()),
                archive_bucket: Some("croli-links".into()),
                patch_target: None,
                lineage_tag: Some("symlink".into()),
                lineage_source: Some("croli".into()),
                lineage_detail: Some("由 Croli 注入到其他 Agent 的技能目录联接".into()),
                title: None,
                subtitle: None,
                extra_paths: Vec::new(),
                sqlite_adapter: None,
                sqlite_row_id: None,
            });
        }
    }

    // Optional Croli-hosted Claude Code session buckets under ~/.claude/projects.
    // Categorized as "session" and default_selected = false so users explicitly choose
    // whether to keep or remove conversation history (CLI: --keep-sessions / --remove-sessions).
    let claude_projects = home.join(".claude").join("projects");
    if let Ok(entries) = fs::read_dir(&claude_projects) {
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let is_croli_bucket = name.ends_with("-croli") || name.contains("-croliprojects-");
            if !is_croli_bucket {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            let link = is_link(&meta);
            if link || !meta.is_dir() {
                continue;
            }
            let key = p.to_string_lossy().to_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let (size, file_count) = dir_stats(&p);
            let (dir_part, name_part) = split_path(&p);
            items.push(Leftover {
                id: format!("item-{}", items.len()),
                kind: "dir".into(),
                path: p.to_string_lossy().into_owned(),
                dir_part,
                name_part,
                owner: "Croli 托管对话会话".into(),
                size,
                file_count,
                group: "ai".into(),
                selectable: authorized,
                default_selected: false,
                backup: authorized,
                link_target: None,
                action_kind: Some("delete".into()),
                category: Some("session".into()),
                archive_bucket: Some("croli-sessions".into()),
                patch_target: None,
                lineage_tag: Some("orphan".into()),
                lineage_source: Some("croli".into()),
                lineage_detail: Some(
                    "由 Croli 驱动 Claude Code 产生的对话历史，可选择保留或归档后清理".into(),
                ),
                title: None,
                subtitle: None,
                extra_paths: Vec::new(),
                sqlite_adapter: None,
                sqlite_row_id: None,
            });
        }
    }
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
    #[cfg(windows)]
    if !backup_only && windows_deep_profile(app) == Some("croli") {
        collect_windows_croli(&mut items, &mut seen, authorized);
    }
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
        let (size, file_count) = if link {
            (0, 0)
        } else if meta.is_file() {
            (meta.len(), 1)
        } else if meta.is_dir() {
            dir_stats(path)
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
    if !backup_only && config.scan_hidden {
        let cleaned_name = strip_win32_display_suffix(&app.name);
        let mut candidates = BTreeSet::new();
        for cand in [app.name.trim(), cleaned_name.trim()] {
            if !cand.is_empty()
                && cand != "."
                && cand != ".."
                && !cand.chars().any(|c| matches!(c, '/' | '\\' | ':'))
            {
                candidates.insert(cand.to_string());
            }
        }
        for root in [
            env_dir("LOCALAPPDATA"),
            env_dir("APPDATA"),
            env_dir("PROGRAMDATA"),
        ]
        .into_iter()
        .flatten()
        {
            for cand in &candidates {
                add(&root.join(cand), "应用数据", false, false);
            }
        }
    }
    #[cfg(windows)]
    if !backup_only {
        if let Some(profile) = profile.or_else(|| windows_deep_profile(app)) {
            for item in &mut items {
                item.apply_session_default(profile);
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_win32_display_version_and_scope_suffixes() {
        assert_eq!(
            strip_win32_display_suffix("Croli 0.0.24 (所有用户)"),
            "Croli"
        );
        assert_eq!(
            strip_win32_display_suffix("KiroCrew 0.15.0-rc.5"),
            "KiroCrew"
        );
        assert_eq!(
            strip_win32_display_suffix("Antigravity 2.43.1"),
            "Antigravity"
        );
        assert_eq!(
            strip_win32_display_suffix("DeepSeek Harness"),
            "DeepSeek Harness"
        );
        assert_eq!(strip_win32_display_suffix("Warp (x64)"), "Warp");
    }
}
