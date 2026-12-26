use super::patch;
use crate::config::Config;
use crate::model::{AppEntry, Install, Leftover, ScanResult};
use crate::util::{home_dir, split_path};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

fn measure_entry(path: &Path) -> (u64, u64) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if meta.file_type().is_symlink() {
        return (0, 1);
    }
    if meta.is_file() {
        return (meta.size(), 1);
    }
    if !meta.is_dir() {
        return (0, 0);
    }
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else if m.is_file() {
                bytes = bytes.saturating_add(m.size());
                files = files.saturating_add(1);
            }
        }
    }
    (bytes, files)
}

fn contains_git_repo(root: &Path) -> bool {
    if root.join(".git").exists() {
        return true;
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut checked = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > 3 || checked > 400 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            checked += 1;
            let p = entry.path();
            if p.file_name().is_some_and(|n| n == ".git") {
                return true;
            }
            if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
                stack.push((p, depth + 1));
            }
        }
    }
    false
}

struct Collector {
    items: Vec<Leftover>,
    // APFS may resolve different spellings to one file. Row IDs/patches
    // on the same database/configuration still need distinct actions.
    seen: BTreeSet<(u64, u64, String)>,
}

impl Collector {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            seen: BTreeSet::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_item(
        &mut self,
        path: &Path,
        owner: &str,
        group: &str,
        selectable: bool,
        backup: bool,
        action_kind: &str,
        category: &str,
        archive_bucket: &str,
        patch_target: Option<&str>,
    ) {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return;
        };
        let key = (
            meta.dev(),
            meta.ino(),
            patch_target.unwrap_or("").to_owned(),
        );
        if !self.seen.insert(key) {
            return;
        }
        let is_symlink = meta.file_type().is_symlink();
        let kind = if is_symlink {
            "link"
        } else if meta.is_dir() {
            "dir"
        } else {
            "file"
        };
        let link_target = is_symlink
            .then(|| fs::read_link(path).ok())
            .flatten()
            .map(|t| t.to_string_lossy().into_owned());
        let (size, file_count) = if action_kind == "protected" {
            (0, 0)
        } else if is_symlink {
            (0, 1)
        } else if meta.is_file() {
            (meta.size(), 1)
        } else {
            // Directories are measured in parallel by `finalize_sizes`.
            (0, 0)
        };
        let (dir_part, name_part) = split_path(path);
        self.items.push(Leftover {
            id: format!("item-{}", self.items.len()),
            kind: kind.into(),
            path: path.to_string_lossy().into_owned(),
            dir_part,
            name_part,
            owner: owner.into(),
            size,
            file_count,
            group: group.into(),
            selectable,
            default_selected: selectable,
            backup,
            link_target,
            action_kind: Some(action_kind.into()),
            category: Some(category.into()),
            archive_bucket: Some(archive_bucket.into()),
            patch_target: patch_target.map(str::to_string),
            lineage_tag: None,
            lineage_source: None,
            lineage_detail: None,
            title: None,
            subtitle: None,
            extra_paths: Vec::new(),
            sqlite_adapter: None,
            sqlite_row_id: None,
        });
    }

    fn finalize_sizes(&mut self) {
        let dirs: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                (item.kind == "dir" || !item.extra_paths.is_empty())
                    && item.action_kind.as_deref() != Some("protected")
                    && item.action_kind.as_deref() != Some("sqlite_delete")
                    && item.kind != "link"
            })
            .map(|(idx, _)| idx)
            .collect();
        if dirs.is_empty() {
            return;
        }
        let measure_item = |item: &Leftover| -> (u64, u64) {
            let (mut size, mut files) = measure_entry(Path::new(&item.path));
            for extra in &item.extra_paths {
                let (s, f) = measure_entry(Path::new(extra));
                size = size.saturating_add(s);
                files = files.saturating_add(f);
            }
            (size, files)
        };
        let measured: Vec<(usize, (u64, u64))> = if dirs.len() == 1 {
            vec![(dirs[0], measure_item(&self.items[dirs[0]]))]
        } else {
            let workers = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(2)
                .clamp(2, 8)
                .min(dirs.len());
            let chunk = dirs.len().div_ceil(workers);
            let items = &self.items;
            let measure_item = &measure_item;
            std::thread::scope(|scope| {
                let handles: Vec<_> = dirs
                    .chunks(chunk)
                    .map(|part| {
                        scope.spawn(move || {
                            part.iter()
                                .map(|&idx| (idx, measure_item(&items[idx])))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().unwrap_or_default())
                    .collect()
            })
        };
        for (idx, (size, files)) in measured {
            self.items[idx].size = size;
            self.items[idx].file_count = files;
        }
    }

    fn push_in_app(
        &mut self,
        path: &Path,
        owner: &str,
        category: &str,
        archive_bucket: &str,
        default_selected: bool,
        selectable: bool,
    ) {
        let len_before = self.items.len();
        let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
        self.push_item(
            path,
            owner,
            "ai",
            selectable,
            selectable,
            if !selectable {
                "protected"
            } else if is_link {
                "unlink_symlink"
            } else {
                "delete"
            },
            category,
            archive_bucket,
            None,
        );
        if self.items.len() > len_before {
            if let Some(last) = self.items.last_mut() {
                last.default_selected = selectable && default_selected;
            }
        }
    }
}

fn bundle_identity(app: &AppEntry) -> (Option<String>, PathBuf) {
    match &app.install {
        Install::MacApp {
            bundle_id,
            app_path,
        } => (Some(bundle_id.clone()), app_path.clone()),
        _ => (None, PathBuf::from(&app.install_location)),
    }
}

fn orca_app_support_bucket(name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let session_items = [
        ("agent-session-domain.db", "本地会话库"),
        ("agent-session-domain.db-shm", "本地会话库索引"),
        ("agent-session-domain.db-wal", "本地会话库日志"),
        ("agent-session-attachments", "会话附件"),
        ("agent-session-runtimes", "会话运行时状态"),
        ("ai-vault", "AI Vault 会话检索库"),
        ("orchestration.db", "编排任务库"),
        ("orchestration.db-shm", "编排任务库索引"),
        ("orchestration.db-wal", "编排任务库日志"),
        ("bot-items.sqlite", "Bot 条目库"),
        ("bot-items.sqlite-shm", "Bot 条目库索引"),
        ("bot-items.sqlite-wal", "Bot 条目库日志"),
        ("bot-work.sqlite", "Bot 工作库"),
        ("bot-look-around.json", "Bot 巡检配置"),
        ("profiles", "Orca 配置档案"),
        ("terminal-history", "终端历史"),
        ("claude-agent-view", "Agent 会话视图"),
        ("codex-accounts", "Codex 账号状态"),
        ("agent-model-catalog.db", "模型目录库"),
        ("agent-model-catalog.db-shm", "模型目录索引"),
        ("mobile-notification-dismissals.db", "通知状态库"),
        ("mobile-notification-dismissals.db-shm", "通知状态索引"),
    ];
    for (item_name, label) in session_items {
        if name == item_name {
            return Some((label, "session", "sessions/app-support"));
        }
    }
    if name.starts_with("orca-") && name.ends_with(".json") {
        return Some(("Orca 统计与配置", "session", "sessions/app-support"));
    }
    if matches!(
        name,
        "Cache"
            | "GPUCache"
            | "Code Cache"
            | "GraphiteDawnCache"
            | "DawnWebGPUCache"
            | "DawnGraphiteCache"
            | "logs"
            | "Crashpad"
            | "Shared Dictionary"
    ) {
        return Some(("应用缓存与日志", "cache", "caches/app-support"));
    }
    None
}

fn collect_orca_ecosystem(c: &mut Collector, authorized: bool, backup_only: bool, app_path: &Path) {
    let home = home_dir();
    let lib = home.join("Library");
    let app_support = lib.join("Application Support").join("orca");

    // 1. Sessions & App Support split cleanly so session-only exports exclude heavy caches.
    if let Ok(entries) = fs::read_dir(&app_support) {
        let mut names: Vec<_> = entries
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .collect();
        names.sort();
        for name in names {
            let p = app_support.join(&name);
            let is_top_symlink = fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink());
            if is_top_symlink {
                if !backup_only {
                    c.push_item(
                        &p,
                        "运行时锁软链",
                        "desktop",
                        authorized,
                        true,
                        "unlink_symlink",
                        "cache",
                        "app-support-other",
                        None,
                    );
                }
                continue;
            }
            let Some((owner, category, bucket)) = orca_app_support_bucket(&name).or_else(|| {
                (!backup_only).then_some(("应用数据与运行时", "app_data", "app-support-other"))
            }) else {
                continue;
            };
            let is_session = category == "session";
            if backup_only && !is_session {
                continue;
            }
            c.push_item(
                &p, owner, "ai", authorized, true, "delete", category, bucket, None,
            );
        }
    }

    // 2. ~/.orca/bots (sessions/memories) and ~/.orca/agent-hooks (injected hooks)
    let dot_orca = home.join(".orca");
    if dot_orca.join("bots").exists() {
        c.push_item(
            &dot_orca.join("bots"),
            "Orca Bot 记忆与指令",
            "ai",
            authorized,
            true,
            "delete",
            "session",
            "sessions/dot-orca-bots",
            None,
        );
    }
    if !backup_only && dot_orca.join("agent-hooks").exists() {
        c.push_item(
            &dot_orca.join("agent-hooks"),
            "Orca 注入 Hook 脚本",
            "ai",
            authorized,
            true,
            "delete",
            "injected_hook",
            "injected/agent-hooks",
            None,
        );
    }
    if !backup_only {
        if let Ok(entries) = fs::read_dir(&dot_orca) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name != "bots" && name != "agent-hooks" {
                    c.push_item(
                        &entry.path(),
                        "Orca 配置目录数据",
                        "ai",
                        authorized,
                        true,
                        "delete",
                        "app_data",
                        "dot-orca-other",
                        None,
                    );
                }
            }
        }
    }

    // 3. Injected global skills (~/.agents/skills/*)
    if !backup_only {
        for skill_dir in [
            home.join(".agents").join("skills"),
            home.join(".codex").join("skills"),
            home.join(".claude").join("skills"),
        ] {
            for skill_name in ["orca-cli", "orca-computer-use", "orchestration"] {
                let candidate = skill_dir.join(skill_name);
                let skill_md = candidate.join("SKILL.md");
                if fs::read_to_string(&skill_md)
                    .ok()
                    .is_some_and(|s| s.to_ascii_lowercase().contains("orca"))
                {
                    c.push_item(
                        &candidate,
                        &format!("注入全局 Skill ({skill_name})"),
                        "ai",
                        authorized,
                        true,
                        "delete",
                        "injected_skill",
                        "injected/skills",
                        None,
                    );
                }
            }
        }
    }

    // 4. Surgical patches for Codex / Antigravity / Claude hooks & config.toml
    // Backed up even during session export so config history is preserved, patched only during cleanup.
    let codex_hooks = home.join(".codex").join("hooks.json");
    if fs::read_to_string(&codex_hooks)
        .ok()
        .is_some_and(|s| patch::contains_orca_hooks_codex(&s))
    {
        c.push_item(
            &codex_hooks,
            "Codex Hooks 注入（仅移除 Orca 条目）",
            "ai",
            authorized && !backup_only,
            true,
            if backup_only {
                "delete"
            } else {
                "surgical_patch"
            },
            "injected_hook",
            "injected/config-backups/codex",
            (!backup_only).then_some("codex_hooks_orca"),
        );
    }

    let agy_hooks = home.join(".gemini").join("config").join("hooks.json");
    if fs::read_to_string(&agy_hooks)
        .ok()
        .is_some_and(|s| patch::contains_orca_hooks_antigravity(&s))
    {
        c.push_item(
            &agy_hooks,
            "Antigravity Hooks 注入（仅移除 Orca 条目）",
            "ai",
            authorized && !backup_only,
            true,
            if backup_only {
                "delete"
            } else {
                "surgical_patch"
            },
            "injected_hook",
            "injected/config-backups/antigravity",
            (!backup_only).then_some("antigravity_hooks_orca"),
        );
    }

    for claude_cfg in [
        home.join(".claude").join("settings.json"),
        home.join(".claude").join("hooks.json"),
    ] {
        if fs::read_to_string(&claude_cfg)
            .ok()
            .is_some_and(|s| patch::contains_orca_hooks_claude(&s))
        {
            c.push_item(
                &claude_cfg,
                "Claude Hooks 注入（仅移除 Orca 条目）",
                "ai",
                authorized && !backup_only,
                true,
                if backup_only {
                    "delete"
                } else {
                    "surgical_patch"
                },
                "injected_hook",
                "injected/config-backups/claude",
                (!backup_only).then_some("claude_hooks_orca"),
            );
        }
    }

    let codex_toml = home.join(".codex").join("config.toml");
    if fs::read_to_string(&codex_toml)
        .ok()
        .is_some_and(|s| patch::contains_orca_bots_toml(&s))
    {
        c.push_item(
            &codex_toml,
            "Codex config.toml Bot 信任项（仅移除 .orca/bots）",
            "ai",
            authorized && !backup_only,
            true,
            if backup_only {
                "delete"
            } else {
                "surgical_patch"
            },
            "injected_hook",
            "injected/config-backups/codex",
            (!backup_only).then_some("codex_config_orca_bots"),
        );
    }

    // 5. CLI symlinks & Standard Library caches/preferences
    if !backup_only {
        for bin_dir in [
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
            home.join(".local").join("bin"),
        ] {
            let link = bin_dir.join("orca");
            if let Ok(meta) = fs::symlink_metadata(&link) {
                if meta.file_type().is_symlink() {
                    if let Ok(target) = fs::read_link(&link) {
                        let t_str = target.to_string_lossy();
                        let app_str = app_path.to_string_lossy();
                        if target.starts_with(app_path)
                            || t_str.contains("/Applications/Orca.app/")
                            || (!app_str.is_empty() && t_str.contains(app_str.as_ref()))
                        {
                            c.push_item(
                                &link,
                                "全局 CLI 软链",
                                "desktop",
                                authorized,
                                true,
                                "unlink_symlink",
                                "cli_symlink",
                                "cli-symlinks",
                                None,
                            );
                        }
                    }
                }
            }
        }

        for (path, owner, cat, bucket) in [
            (
                lib.join("Caches").join("orca-updater"),
                "更新器缓存",
                "cache",
                "caches",
            ),
            (
                lib.join("Caches").join("com.stablyai.orca"),
                "应用缓存",
                "cache",
                "caches",
            ),
            (
                lib.join("Caches").join("com.stablyai.orca.ShipIt"),
                "ShipIt 更新缓存",
                "cache",
                "caches",
            ),
            (
                lib.join("HTTPStorages").join("com.stablyai.orca"),
                "HTTP 存储",
                "app_data",
                "http-storages",
            ),
            (
                lib.join("Preferences").join("com.stablyai.orca.plist"),
                "偏好设置",
                "config",
                "preferences",
            ),
            (
                lib.join("Saved Application State")
                    .join("com.stablyai.orca.savedState"),
                "窗口状态",
                "cache",
                "saved-state",
            ),
            (lib.join("Logs").join("orca"), "应用日志", "cache", "logs"),
        ] {
            c.push_item(
                &path, owner, "desktop", authorized, true, "delete", cat, bucket, None,
            );
        }
        if let Ok(entries) = fs::read_dir(lib.join("Preferences").join("ByHost")) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("com.stablyai.orca.")
                {
                    c.push_item(
                        &entry.path(),
                        "ByHost 偏好设置",
                        "desktop",
                        authorized,
                        true,
                        "delete",
                        "config",
                        "preferences/ByHost",
                        None,
                    );
                }
            }
        }

        // 6. Protected user code workspace guard (~/orca)
        let user_orca = home.join("orca");
        if user_orca.is_dir() {
            let owner = if contains_git_repo(&user_orca) {
                "受保护用户代码目录（含 Git 仓库/工作区，禁止清理）"
            } else {
                "受保护工作区目录（禁止自动清理）"
            };
            c.push_item(
                &user_orca,
                owner,
                "desktop",
                false,
                false,
                "protected",
                "protected_workspace",
                "protected",
                None,
            );
        }
    }
}

fn push_protected_if_exists(c: &mut Collector, path: &Path, owner: &str) {
    c.push_item(
        path,
        owner,
        "desktop",
        false,
        false,
        "protected",
        "protected_workspace",
        "protected",
        None,
    );
}

fn push_matching_launch_agents(c: &mut Collector, lib: &Path, prefixes: &[&str], authorized: bool) {
    let Ok(entries) = fs::read_dir(lib.join("LaunchAgents")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if prefixes
            .iter()
            .any(|p| name.contains(&p.to_ascii_lowercase()))
        {
            c.push_item(
                &entry.path(),
                "LaunchAgent 配置",
                "desktop",
                authorized,
                true,
                "delete",
                "config",
                "launch-agents",
                None,
            );
        }
    }
}

fn push_entries_except(
    c: &mut Collector,
    dir: &Path,
    excluded: &[&str],
    owner: &str,
    category: &str,
    bucket: &str,
    authorized: bool,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<_> = entries
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    names.sort();
    for name in names {
        if excluded.contains(&name.as_str()) {
            continue;
        }
        c.push_item(
            &dir.join(name),
            owner,
            "ai",
            authorized,
            true,
            "delete",
            category,
            bucket,
            None,
        );
    }
}

fn collect_codex_ecosystem(
    c: &mut Collector,
    authorized: bool,
    backup_only: bool,
    app_path: &Path,
) {
    let home = home_dir();
    let lib = home.join("Library");
    let dot_codex = home.join(".codex");

    for (rel, owner) in [
        ("sessions", "Codex 本地会话"),
        ("archived_sessions", "Codex 归档会话"),
        ("history.jsonl", "Codex 历史记录"),
        ("log", "Codex 会话日志"),
        ("config.toml", "Codex 全局配置"),
        ("hooks.json", "Codex Hooks 配置"),
    ] {
        c.push_item(
            &dot_codex.join(rel),
            owner,
            "ai",
            authorized,
            true,
            "delete",
            "session",
            "sessions/codex",
            None,
        );
    }
    push_protected_if_exists(
        &mut *c,
        &dot_codex.join("auth.json"),
        "受保护凭据文件（auth.json）",
    );
    push_protected_if_exists(
        &mut *c,
        &home.join(".agents").join("skills"),
        "多 Agent 共享技能目录（~/.agents/skills，禁止整删）",
    );

    if !backup_only {
        c.push_item(
            &dot_codex.join("models_cache.json"),
            "模型缓存",
            "ai",
            authorized,
            true,
            "delete",
            "cache",
            "caches/codex",
            None,
        );
        push_entries_except(
            c,
            &dot_codex,
            &[
                "sessions",
                "archived_sessions",
                "history.jsonl",
                "log",
                "config.toml",
                "hooks.json",
                "auth.json",
                "models_cache.json",
            ],
            "Codex 运行数据",
            "app_data",
            "app-support/dot-codex",
            authorized,
        );
        collect_generic_macos(
            c,
            &synthetic_entry("com.openai.codex", "Codex", app_path, "codex"),
            "com.openai.codex",
            app_path,
            authorized,
            false,
        );
        c.push_item(
            &lib.join("Application Support").join("Codex"),
            "Codex 桌面应用数据",
            "desktop",
            authorized,
            true,
            "delete",
            "app_data",
            "app-support",
            None,
        );
    }
}

fn collect_claude_ecosystem(
    c: &mut Collector,
    authorized: bool,
    backup_only: bool,
    app_path: &Path,
) {
    let home = home_dir();
    let lib = home.join("Library");
    let dot_claude = home.join(".claude");

    for (rel, owner) in [
        ("projects", "Claude 项目会话"),
        ("history.jsonl", "Claude 对话历史"),
        ("todos", "Claude 任务清单"),
        ("plans", "Claude 执行计划"),
        ("settings.json", "Claude Code 设置"),
    ] {
        c.push_item(
            &dot_claude.join(rel),
            owner,
            "ai",
            authorized,
            true,
            "delete",
            "session",
            "sessions/claude",
            None,
        );
    }
    c.push_item(
        &home.join(".claude.json"),
        "Claude 全局 MCP 与项目状态",
        "ai",
        authorized,
        true,
        "delete",
        "session",
        "sessions/claude",
        None,
    );
    push_protected_if_exists(
        c,
        &dot_claude.join(".credentials.json"),
        "受保护认证凭据（.credentials.json）",
    );
    push_protected_if_exists(
        c,
        &home.join(".agents").join("skills"),
        "多 Agent 共享技能目录（~/.agents/skills，禁止整删）",
    );

    if !backup_only {
        c.push_item(
            &dot_claude.join("shell-snapshots"),
            "Shell 快照缓存",
            "ai",
            authorized,
            true,
            "delete",
            "cache",
            "caches/claude",
            None,
        );
        push_entries_except(
            c,
            &dot_claude,
            &[
                "projects",
                "history.jsonl",
                "todos",
                "plans",
                "settings.json",
                ".credentials.json",
                "shell-snapshots",
            ],
            "Claude Code 数据",
            "app_data",
            "app-support/dot-claude",
            authorized,
        );
        collect_generic_macos(
            c,
            &synthetic_entry(
                "com.anthropic.claudefordesktop",
                "Claude",
                app_path,
                "claude",
            ),
            "com.anthropic.claudefordesktop",
            app_path,
            authorized,
            false,
        );
        c.push_item(
            &lib.join("Application Support").join("Claude"),
            "Claude 桌面数据",
            "desktop",
            authorized,
            true,
            "delete",
            "app_data",
            "app-support",
            None,
        );
        push_matching_launch_agents(c, &lib, &["anthropic.claude"], authorized);
    }
}

fn collect_cursor_ecosystem(
    c: &mut Collector,
    authorized: bool,
    backup_only: bool,
    app_path: &Path,
) {
    let home = home_dir();
    let lib = home.join("Library");
    let app_support = lib.join("Application Support").join("Cursor");
    let dot_cursor = home.join(".cursor");

    for (path, owner) in [
        (
            app_support
                .join("User")
                .join("globalStorage")
                .join("state.vscdb"),
            "Cursor 全局会话状态库",
        ),
        (
            app_support
                .join("User")
                .join("globalStorage")
                .join("state.vscdb.backup"),
            "Cursor 状态备份",
        ),
        (
            app_support.join("User").join("workspaceStorage"),
            "Cursor 工作区会话",
        ),
        (dot_cursor.join("chats"), "Cursor 对话记录"),
        (dot_cursor.join("projects"), "Cursor 项目记忆"),
        (dot_cursor.join("mcp.json"), "Cursor MCP 配置"),
    ] {
        c.push_item(
            &path,
            owner,
            "ai",
            authorized,
            true,
            "delete",
            "session",
            "sessions/cursor",
            None,
        );
    }
    push_protected_if_exists(
        c,
        &lib.join("Application Support").join("Code"),
        "VS Code 独立数据目录（勿与 Cursor 混淆）",
    );

    if !backup_only {
        push_entries_except(
            c,
            &dot_cursor,
            &["chats", "projects", "mcp.json"],
            "Cursor 扩展与用户数据",
            "app_data",
            "app-support/dot-cursor",
            authorized,
        );
        collect_generic_macos(
            c,
            &synthetic_entry(
                "com.todesktop.230313mzl4w4u92",
                "Cursor",
                app_path,
                "cursor",
            ),
            "com.todesktop.230313mzl4w4u92",
            app_path,
            authorized,
            false,
        );
    }
}

fn collect_windsurf_ecosystem(
    c: &mut Collector,
    authorized: bool,
    backup_only: bool,
    app_path: &Path,
) {
    let home = home_dir();
    let lib = home.join("Library");
    let app_support = lib.join("Application Support").join("Windsurf");
    let dot_codeium_windsurf = home.join(".codeium").join("windsurf");

    for (path, owner) in [
        (
            dot_codeium_windsurf.join("cascade"),
            "Windsurf Cascade 会话",
        ),
        (dot_codeium_windsurf.join("memories"), "Windsurf 记忆目录"),
        (
            dot_codeium_windsurf.join("mcp_config.json"),
            "Windsurf MCP 配置",
        ),
        (
            app_support.join("User").join("workspaceStorage"),
            "Windsurf 工作区存储",
        ),
        (
            app_support.join("User").join("globalStorage"),
            "Windsurf 全局存储",
        ),
    ] {
        c.push_item(
            &path,
            owner,
            "ai",
            authorized,
            true,
            "delete",
            "session",
            "sessions/windsurf",
            None,
        );
    }
    // Never delete parent ~/.codeium because other IDEs may host Codeium extensions there.
    if home.join(".codeium").is_dir() {
        push_protected_if_exists(
            c,
            &home.join(".codeium"),
            "共享 Codeium 根目录（仅清理 windsurf 子目录，勿整删）",
        );
    }

    if !backup_only {
        push_entries_except(
            c,
            &dot_codeium_windsurf,
            &["cascade", "memories", "mcp_config.json"],
            "Windsurf 索引与运行时",
            "app_data",
            "app-support/codeium-windsurf",
            authorized,
        );
        c.push_item(
            &home.join(".windsurf"),
            "Windsurf 用户配置",
            "ai",
            authorized,
            true,
            "delete",
            "app_data",
            "app-support/dot-windsurf",
            None,
        );
        collect_generic_macos(
            c,
            &synthetic_entry("com.exafunction.windsurf", "Windsurf", app_path, "windsurf"),
            "com.exafunction.windsurf",
            app_path,
            authorized,
            false,
        );
    }
}

fn collect_openclaw_ecosystem(
    c: &mut Collector,
    authorized: bool,
    backup_only: bool,
    app_path: &Path,
) {
    let home = home_dir();
    let lib = home.join("Library");
    let dot_claw = home.join(".openclaw");

    for (rel, owner) in [
        ("agents", "OpenClaw 智能体"),
        ("sessions", "OpenClaw 会话"),
        ("workspace", "OpenClaw 工作区记忆"),
        ("memory", "OpenClaw 长期记忆"),
    ] {
        c.push_item(
            &dot_claw.join(rel),
            owner,
            "ai",
            authorized,
            true,
            "delete",
            "session",
            "sessions/openclaw",
            None,
        );
    }
    push_protected_if_exists(
        c,
        &dot_claw.join("openclaw.json"),
        "受保护网关配置与通道 Token（openclaw.json）",
    );

    if !backup_only {
        push_entries_except(
            c,
            &dot_claw,
            &["agents", "sessions", "workspace", "memory", "openclaw.json"],
            "OpenClaw 数据",
            "app_data",
            "app-support/dot-openclaw",
            authorized,
        );
        collect_generic_macos(
            c,
            &synthetic_entry("bot.molt.mac", "OpenClaw", app_path, "openclaw"),
            "bot.molt.mac",
            app_path,
            authorized,
            false,
        );
        push_matching_launch_agents(c, &lib, &["openclaw", "molt"], authorized);
    }
}

fn collect_opencode_ecosystem(
    c: &mut Collector,
    authorized: bool,
    backup_only: bool,
    app_path: &Path,
) {
    let home = home_dir();
    let share_dir = home.join(".local").join("share").join("opencode");

    push_protected_if_exists(
        c,
        &share_dir.join("auth.json"),
        "受保护 API 凭据（~/.local/share/opencode/auth.json）",
    );
    push_entries_except(
        c,
        &share_dir,
        &["auth.json"],
        "OpenCode 本地会话库",
        "session",
        "sessions/opencode",
        authorized,
    );
    c.push_item(
        &home.join(".local").join("state").join("opencode"),
        "OpenCode 状态目录",
        "ai",
        authorized,
        true,
        "delete",
        "session",
        "sessions/opencode-state",
        None,
    );
    c.push_item(
        &home.join(".config").join("opencode"),
        "OpenCode 全局配置",
        "ai",
        authorized,
        true,
        "delete",
        "config",
        "config/opencode",
        None,
    );

    if !backup_only {
        c.push_item(
            &home.join(".cache").join("opencode"),
            "OpenCode 缓存",
            "desktop",
            authorized,
            true,
            "delete",
            "cache",
            "caches/opencode",
            None,
        );
        collect_generic_macos(
            c,
            &synthetic_entry("ai.opencode.desktop", "OpenCode", app_path, "opencode"),
            "ai.opencode.desktop",
            app_path,
            authorized,
            false,
        );
    }
}

fn collect_antigravity_ecosystem(
    c: &mut Collector,
    authorized: bool,
    backup_only: bool,
    app_path: &Path,
) {
    let home = home_dir();
    let lib = home.join("Library");
    let agy_dir = home.join(".gemini").join("antigravity");
    let app_support = lib.join("Application Support").join("Antigravity");

    for (path, owner) in [
        (agy_dir.join("brain"), "Antigravity Brain 产物"),
        (agy_dir.join("conversations"), "Antigravity 会话记录"),
        (agy_dir.join("knowledge"), "Antigravity 知识记忆"),
        (
            app_support.join("User").join("workspaceStorage"),
            "Antigravity 工作区存储",
        ),
        (
            app_support.join("User").join("globalStorage"),
            "Antigravity 全局存储",
        ),
    ] {
        c.push_item(
            &path,
            owner,
            "ai",
            authorized,
            true,
            "delete",
            "session",
            "sessions/antigravity",
            None,
        );
    }

    push_protected_if_exists(
        c,
        &home.join(".gemini").join("settings.json"),
        "Gemini CLI 共享配置（~/.gemini/settings.json，禁止整删 ~/.gemini）",
    );
    push_protected_if_exists(
        c,
        &home.join(".gemini").join("config").join("rules"),
        "用户自定义规则目录（~/.gemini/config/rules）",
    );

    if !backup_only {
        push_entries_except(
            c,
            &agy_dir,
            &["brain", "conversations", "knowledge"],
            "Antigravity 运行数据",
            "app_data",
            "app-support/dot-antigravity",
            authorized,
        );
        collect_generic_macos(
            c,
            &synthetic_entry(
                "com.google.antigravity",
                "Antigravity",
                app_path,
                "antigravity",
            ),
            "com.google.antigravity",
            app_path,
            authorized,
            false,
        );
    }
}

// Ordinary desktop app candidates are guesses, not permission to follow
// links, erase repositories or operate on a shared service. Inspect every
// path component and fail closed on unreadable entries.
fn keep_reason(root: &Path) -> Option<&'static str> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        if path.file_name().is_some_and(|f| f == ".git") {
            return Some("包含 Git 仓库，已保护");
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Some("无法核对文件，已保留");
        };
        if meta.file_type().is_symlink() {
            if path == root {
                return Some("目录链接，已保留");
            }
            continue;
        }
        if meta.is_file() && meta.nlink() > 1 {
            return Some("包含硬链接，已保留该项");
        }
        if meta.is_dir() {
            let Ok(entries) = fs::read_dir(path) else {
                return Some("目录不可读，已保留");
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    return Some("目录不可读，已保留");
                };
                pending.push(entry.path());
            }
        }
    }
    None
}

fn collect_generic_macos(
    c: &mut Collector,
    app: &AppEntry,
    bundle_id: &str,
    app_path: &Path,
    authorized: bool,
    backup_only: bool,
) {
    if backup_only || super::apps::bundle_only(bundle_id) {
        return;
    }
    let home = home_dir();
    let lib = home.join("Library");
    let slug = app.name.trim().to_string();
    let compact: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let mut candidates: Vec<(PathBuf, &str, &str, &str)> = vec![
        (
            lib.join("Caches").join(bundle_id),
            "应用缓存",
            "cache",
            "caches",
        ),
        (
            lib.join("Caches").join(format!("{bundle_id}.ShipIt")),
            "更新缓存",
            "cache",
            "caches",
        ),
        (
            lib.join("HTTPStorages").join(bundle_id),
            "HTTP 存储",
            "app_data",
            "http-storages",
        ),
        (
            lib.join("Preferences").join(format!("{bundle_id}.plist")),
            "偏好设置",
            "config",
            "preferences",
        ),
        (
            lib.join("Saved Application State")
                .join(format!("{bundle_id}.savedState")),
            "窗口状态",
            "cache",
            "saved-state",
        ),
        (
            lib.join("WebKit").join(bundle_id),
            "WebKit 数据",
            "cache",
            "webkit",
        ),
        (
            lib.join("Containers").join(bundle_id),
            "沙盒容器",
            "app_data",
            "containers",
        ),
        (
            lib.join("Application Support").join(bundle_id),
            "应用数据",
            "app_data",
            "app-support",
        ),
        (
            lib.join("Logs").join(bundle_id),
            "应用日志",
            "cache",
            "logs",
        ),
    ];
    if !slug.is_empty() && !slug.contains(['/', '\\', '.']) {
        candidates.push((
            lib.join("Application Support").join(&slug),
            "应用数据",
            "app_data",
            "app-support",
        ));
        candidates.push((
            lib.join("Caches").join(&slug),
            "应用缓存",
            "cache",
            "caches",
        ));
        candidates.push((lib.join("Logs").join(&slug), "应用日志", "cache", "logs"));
    }
    if compact.len() >= 5 {
        candidates.push((
            home.join(format!(".{compact}")),
            "应用主目录",
            "app_data",
            "dot-app",
        ));
        candidates.push((
            lib.join("Application Support").join(&compact),
            "应用数据",
            "app_data",
            "app-support",
        ));
        candidates.push((
            lib.join("Application Support")
                .join(format!("{compact}-desktop")),
            "桌面端数据",
            "app_data",
            "app-support",
        ));
        candidates.push((
            lib.join("Caches").join(format!("{compact}-updater")),
            "更新器缓存",
            "cache",
            "caches",
        ));
    }
    // Bundle-specific paths that cannot be derived from the display name.
    let bid = bundle_id.to_ascii_lowercase();
    match bid.as_str() {
        "com.obsproject.obs-studio" => candidates.push((
            lib.join("Application Support/obs-studio"),
            "OBS 配置与场景",
            "config",
            "app-support",
        )),
        "com.t3tools.t3code" => {
            candidates.push((
                lib.join("Caches/t3code-updater"),
                "更新器缓存",
                "cache",
                "caches",
            ));
            for name in ["t3code-v2", "t3code-backend-recovery"] {
                candidates.push((
                    lib.join("Application Support").join(name),
                    "T3 应用数据",
                    "app_data",
                    "app-support",
                ));
            }
            push_protected_if_exists(c, &home.join(".t3"), "T3 工作区，已保护");
        }
        "com.amazon.kiro.crew" => candidates.push((
            lib.join("Logs/kirocrew-desktop"),
            "Kiro 日志",
            "cache",
            "logs",
        )),
        "com.lemon.lvpro" => candidates.push((
            lib.join("Preferences/com.lemon.lvpro.helper.renderer.plist"),
            "渲染器偏好设置",
            "config",
            "preferences",
        )),
        "com.jetbrains.datagrip" | "com.jetbrains.pycharm" => {
            let product = if bid.ends_with(".datagrip") {
                "DataGrip"
            } else {
                "PyCharm"
            };
            for (folder, owner, cat, bucket) in [
                (
                    "Application Support",
                    "IDE 设置与插件",
                    "config",
                    "app-support",
                ),
                ("Caches", "IDE 缓存与本地历史", "cache", "caches"),
                ("Logs", "IDE 日志", "cache", "logs"),
            ] {
                let parent = lib.join(folder).join("JetBrains");
                if let Ok(entries) = fs::read_dir(parent) {
                    for entry in entries.flatten() {
                        if is_product_version(&entry.file_name().to_string_lossy(), product) {
                            candidates.push((entry.path(), owner, cat, bucket));
                        }
                    }
                }
            }
        }
        _ => {}
    }
    for (path, owner, cat, bucket) in candidates {
        if fs::symlink_metadata(&path).is_err() {
            continue;
        }
        if let Some(reason) = keep_reason(&path) {
            push_protected_if_exists(c, &path, reason);
        } else {
            c.push_item(
                &path, owner, "desktop", authorized, true, "delete", cat, bucket, None,
            );
        }
    }
    if let Ok(entries) = fs::read_dir(lib.join("LaunchAgents")) {
        let bid_lower = bundle_id.to_ascii_lowercase();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let by_bid = name
                .strip_prefix(&bid_lower)
                .is_some_and(|s| s.starts_with('.'));
            let by_compact = compact.len() >= 5
                && name
                    .trim_end_matches(".plist")
                    .split(['.', '-', '_'])
                    .any(|seg| seg == compact);
            if by_bid || by_compact {
                push_protected_if_exists(c, &entry.path(), "后台启动项，需单独核对依赖");
            }
        }
    }
    // Generic CLI symlinks pointing inside this .app bundle
    if app_path.is_absolute() {
        for bin_dir in [
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
            home.join(".local").join("bin"),
        ] {
            let Ok(entries) = fs::read_dir(&bin_dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let link = entry.path();
                if fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()) {
                    if let Ok(target) = fs::read_link(&link) {
                        if target.starts_with(app_path) {
                            c.push_item(
                                &link,
                                "CLI 软链",
                                "desktop",
                                authorized,
                                true,
                                "unlink_symlink",
                                "cli_symlink",
                                "cli-symlinks",
                                None,
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Materialize only candidates already scoped by the local uninstall planner.
/// Never turn generic name matches or entire dot-directories into actions.
pub(super) fn approved_archive(paths: &[PathBuf]) -> Vec<Leftover> {
    let mut collector = Collector::new();
    for path in paths {
        collector.push_item(
            path,
            "应用专属数据",
            "desktop",
            true,
            true,
            "delete",
            "app_data",
            "app-support",
            None,
        );
    }
    collector.items
}

fn is_product_version(name: &str, product: &str) -> bool {
    let Some(version) = name.strip_prefix(product) else {
        return false;
    };
    let Some((year, minor)) = version.split_once('.') else {
        return false;
    };
    year.len() == 4
        && year.starts_with("20")
        && year.bytes().all(|c| c.is_ascii_digit())
        && (1..=2).contains(&minor.len())
        && minor.bytes().all(|c| c.is_ascii_digit())
}

fn synthetic_entry(bundle_id: &str, name: &str, app_path: &Path, profile: &str) -> AppEntry {
    AppEntry {
        id: format!("macapp|{}", bundle_id.to_ascii_lowercase()),
        name: name.into(),
        publisher: profile.into(),
        version: String::new(),
        install_date: String::new(),
        size_kb: 0,
        install_location: app_path.to_string_lossy().into_owned(),
        install_type: "macOS 应用 (.app)".into(),
        uninstall_string: String::new(),
        icon_source: None,
        action_token: String::new(),
        backup_profile: Some(profile.into()),
        ai_profile: Some(profile.into()),
        kind: "app".into(),
        has_npm: false,
        can_uninstall: false,
        install: Install::MacApp {
            bundle_id: bundle_id.into(),
            app_path: app_path.to_path_buf(),
        },
        data_profile: Some(profile.into()),
    }
}

pub fn scan(app: &AppEntry, config: &Config, authorized: bool, backup_only: bool) -> ScanResult {
    let mut c = Collector::new();
    let (bundle_id, app_path) = bundle_identity(app);
    let profile = if backup_only {
        app.local_backup_profile()
    } else {
        app.data_profile.as_deref()
    };
    match profile {
        Some("orca") => collect_orca_ecosystem(&mut c, authorized, backup_only, &app_path),
        Some("codex") => collect_codex_ecosystem(&mut c, authorized, backup_only, &app_path),
        Some("claude") => collect_claude_ecosystem(&mut c, authorized, backup_only, &app_path),
        Some("cursor") => collect_cursor_ecosystem(&mut c, authorized, backup_only, &app_path),
        Some("windsurf") => collect_windsurf_ecosystem(&mut c, authorized, backup_only, &app_path),
        Some("openclaw") => collect_openclaw_ecosystem(&mut c, authorized, backup_only, &app_path),
        Some("opencode") => collect_opencode_ecosystem(&mut c, authorized, backup_only, &app_path),
        Some("antigravity") => {
            collect_antigravity_ecosystem(&mut c, authorized, backup_only, &app_path);
        }
        _ => {
            if let Some(bid) = bundle_id.as_deref() {
                collect_generic_macos(&mut c, app, bid, &app_path, authorized, backup_only);
            }
        }
    }

    c.finalize_sizes();
    ScanResult {
        plan_id: 0,
        backup_only,
        in_app: false,
        notice: None,
        app_name: app.name.clone(),
        ai_supported: app.ai_profile.is_some() || app.data_profile.is_some(),
        items: c.items,
        backup_dir: config.backup_dir.clone(),
        zip_name: String::new(),
        backup_before_delete: true,
        symlink_guard: true,
    }
}

fn push_electron_caches(
    c: &mut Collector,
    app_support_dir: Option<&Path>,
    bundle_id: Option<&str>,
    compact: &str,
    app_name: &str,
) {
    let lib = home_dir().join("Library");
    if let Some(dir) = app_support_dir {
        for (sub, owner) in [
            ("Cache", "Electron 缓存"),
            ("Code Cache", "V8 编译缓存"),
            ("GPUCache", "GPU 着色器缓存"),
            ("GraphiteDawnCache", "Dawn 渲染缓存"),
            ("DawnGraphiteCache", "Dawn 渲染缓存"),
            ("DawnWebGPUCache", "WebGPU 缓存"),
            ("Crashpad", "崩溃日志"),
            ("logs", "应用日志"),
        ] {
            c.push_in_app(
                &dir.join(sub),
                owner,
                "cache",
                "caches/app-support",
                true,
                true,
            );
        }
    }
    if let Some(bid) = bundle_id {
        for (path, owner) in [
            (lib.join("Caches").join(bid), "系统缓存"),
            (
                lib.join("Caches").join(format!("{bid}.ShipIt")),
                "自动更新缓存",
            ),
            (
                lib.join("Saved Application State")
                    .join(format!("{bid}.savedState")),
                "窗口状态",
            ),
            (lib.join("Logs").join(bid), "系统日志"),
        ] {
            c.push_in_app(&path, owner, "cache", "caches/bundle", true, true);
        }
    }
    if !app_name.is_empty() && !app_name.contains(['/', '\\', '.']) {
        c.push_in_app(
            &lib.join("Caches").join(app_name),
            "应用缓存",
            "cache",
            "caches/name",
            true,
            true,
        );
        c.push_in_app(
            &lib.join("Logs").join(app_name),
            "应用日志",
            "cache",
            "caches/logs",
            true,
            true,
        );
    }
    if compact.len() >= 5 {
        c.push_in_app(
            &lib.join("Caches").join(format!("{compact}-updater")),
            "更新器缓存",
            "cache",
            "caches/updater",
            true,
            true,
        );
    }
}

fn push_subdirs_in_app(
    c: &mut Collector,
    dir: &Path,
    owner: &str,
    category: &str,
    archive_bucket: &str,
    default_selected: bool,
    skip_dot: bool,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            !(skip_dot && name.starts_with('.'))
        })
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() && contains_git_repo(&path) {
            push_protected_if_exists(c, &path, "包含 .git 代码仓库（只读保护）");
        } else {
            c.push_in_app(
                &path,
                owner,
                category,
                archive_bucket,
                default_selected,
                true,
            );
        }
    }
}

fn push_recent_session_files(
    c: &mut Collector,
    root: &Path,
    owner: &str,
    archive_bucket: &str,
    limit: usize,
) {
    if !root.is_dir() {
        return;
    }
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file()
                && p.extension().and_then(|s| s.to_str()).is_some_and(|e| {
                    matches!(e.to_ascii_lowercase().as_str(), "jsonl" | "ndjson" | "json")
                })
            {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                files.push((mtime, p));
            }
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (_, path) in files.into_iter().take(limit) {
        c.push_in_app(&path, owner, "session", archive_bucket, false, true);
    }
}

struct AgyRow {
    id: String,
    title: String,
    workspace: String,
    modified: String,
    parent: String,
}

fn query_antigravity_rows(db: &Path) -> Vec<AgyRow> {
    if !db.is_file() {
        return Vec::new();
    }
    let sep = "\u{1f}";
    let sql = "SELECT conversation_id, replace(replace(title, char(10), ' '), char(13), ' '), workspace_uris, last_modified_time, parent_conversation_id FROM conversation_summaries ORDER BY last_modified_time DESC;";
    let mut cmd = std::process::Command::new("/usr/bin/sqlite3");
    cmd.args(["-readonly", "-cmd", ".timeout 500", "-separator", sep])
        .arg(db)
        .arg(sql);
    let Ok(output) = crate::system::probe(&mut cmd, std::time::Duration::from_secs(3)) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(sep).collect();
            (f.len() >= 5 && !f[0].is_empty()).then(|| AgyRow {
                id: f[0].to_string(),
                title: f[1].trim().to_string(),
                workspace: f[2].to_string(),
                modified: f[3].to_string(),
                parent: f[4].trim().to_string(),
            })
        })
        .collect()
}

fn agy_project_name(workspace_uris: &str) -> Option<String> {
    let start = workspace_uris.find("file://")? + "file://".len();
    let rest = &workspace_uris[start..];
    let end = rest.find(['"', ',', ']']).unwrap_or(rest.len());
    let name = rest[..end]
        .trim_end_matches('/')
        .rsplit('/')
        .next()?
        .replace("%20", " ");
    (!name.is_empty()).then_some(name)
}

fn agy_conv_files(root: &Path, id: &str) -> Vec<PathBuf> {
    let convs = root.join("conversations");
    [
        convs.join(format!("{id}.db")),
        convs.join(format!("{id}.pb")),
        root.join("brain").join(id),
        convs.join(format!("{id}.db-wal")),
        convs.join(format!("{id}.db-shm")),
    ]
    .into_iter()
    .filter(|p| fs::symlink_metadata(p).is_ok())
    .collect()
}

fn push_agy_conversation(c: &mut Collector, files: Vec<PathBuf>, title: String, subtitle: String) {
    let Some((primary, extra)) = files.split_first() else {
        return;
    };
    c.push_in_app(
        primary,
        "Antigravity 会话",
        "session",
        "sessions/antigravity",
        false,
        true,
    );
    if let Some(last) = c.items.last_mut() {
        if Path::new(&last.path) == primary.as_path() {
            last.title = Some(title);
            last.subtitle = Some(subtitle);
            last.extra_paths = extra
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
        }
    }
}

/// Lists every Antigravity conversation as one readable item (with its sub-agent runs and sidecar files).
fn push_antigravity_conversations(c: &mut Collector, root: &Path) {
    let rows = query_antigravity_rows(&root.join("conversation_summaries.db"));
    let known: BTreeSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    let mut children: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
    let mut child_ids: BTreeSet<&str> = BTreeSet::new();
    for r in &rows {
        if !r.parent.is_empty() && known.contains(r.parent.as_str()) {
            children
                .entry(r.parent.as_str())
                .or_default()
                .push(r.id.as_str());
            child_ids.insert(r.id.as_str());
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for r in rows.iter().filter(|r| !child_ids.contains(r.id.as_str())) {
        let mut files = agy_conv_files(root, &r.id);
        if files.is_empty() {
            continue;
        }
        seen.insert(r.id.clone());
        let kids = children.get(r.id.as_str()).cloned().unwrap_or_default();
        let mut kid_count = 0;
        for kid in kids {
            let more = agy_conv_files(root, kid);
            if !more.is_empty() {
                kid_count += 1;
                files.extend(more);
            }
            seen.insert(kid.to_string());
        }
        let short: String = r.id.chars().take(8).collect();
        let title = if r.title.is_empty() {
            format!("未命名会话 · {short}")
        } else {
            r.title.clone()
        };
        let mut sub = crate::metadata::month_day(&r.modified).unwrap_or_default();
        if let Some(project) = agy_project_name(&r.workspace) {
            if !sub.is_empty() {
                sub.push_str(" · ");
            }
            sub.push_str(&project);
        }
        if kid_count > 0 {
            sub.push_str(&format!(" · 含 {kid_count} 个子任务"));
        }
        push_agy_conversation(c, files, title, sub);
    }

    // Conversations that exist on disk but are missing from the summary index.
    let mut ids: BTreeSet<String> = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(root.join("conversations")) {
        for e in entries.flatten() {
            let p = e.path();
            if matches!(p.extension().and_then(|x| x.to_str()), Some("db" | "pb")) {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    ids.insert(stem.to_string());
                }
            }
        }
    }
    if let Ok(entries) = fs::read_dir(root.join("brain")) {
        for e in entries.flatten() {
            if let Some(name) = e.file_name().to_str() {
                if name.len() >= 32 && name.contains('-') {
                    ids.insert(name.to_string());
                }
            }
        }
    }
    let mut rest: Vec<(std::time::SystemTime, String, Vec<PathBuf>)> = ids
        .into_iter()
        .filter(|id| {
            !seen.contains(id) && !child_ids.contains(id.as_str()) && !known.contains(id.as_str())
        })
        .filter_map(|id| {
            let files = agy_conv_files(root, &id);
            let mtime = fs::metadata(files.first()?).ok()?.modified().ok()?;
            Some((mtime, id, files))
        })
        .collect();
    rest.sort_by(|a, b| b.0.cmp(&a.0));
    for (mtime, id, files) in rest {
        let dt: chrono::DateTime<chrono::Local> = mtime.into();
        let short: String = id.chars().take(8).collect();
        push_agy_conversation(
            c,
            files,
            format!("历史会话 · {short}"),
            format!("{} · 无摘要记录", dt.format("%m-%d")),
        );
    }
}

fn push_sqlite_sessions(
    c: &mut Collector,
    db_path: &Path,
    adapter: &'static str,
    archive_bucket: &str,
) -> usize {
    if !db_path.is_file() {
        return 0;
    }
    let sessions = crate::sqlite_sessions::list_sessions(db_path, adapter);
    let count = sessions.len();
    for s in sessions {
        let patch_key = format!("{adapter}:{}", s.row_id);
        let len_before = c.items.len();
        c.push_item(
            db_path,
            s.owner,
            "ai",
            true,
            true,
            "sqlite_delete",
            "session",
            archive_bucket,
            Some(&patch_key),
        );
        if c.items.len() > len_before {
            if let Some(last) = c.items.last_mut() {
                last.default_selected = false;
                last.size = s.approx_bytes;
                last.file_count = 1;
                last.title = Some(s.title);
                last.subtitle = Some(s.subtitle);
                last.sqlite_adapter = Some(adapter.into());
                last.sqlite_row_id = Some(s.row_id);
            }
        }
    }
    count
}

fn push_launch_agents_for(c: &mut Collector, bundle_id: Option<&str>, tokens: &[&str]) {
    let dir = home_dir().join("Library").join("LaunchAgents");
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let bid_lower = bundle_id.map(str::to_ascii_lowercase);
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let by_bid = bid_lower.as_deref().is_some_and(|b| name.starts_with(b));
        let by_tok = name
            .trim_end_matches(".plist")
            .split(['.', '-', '_'])
            .any(|seg| tokens.contains(&seg));
        if by_bid || by_tok {
            c.push_in_app(
                &path,
                "LaunchAgent 后台服务",
                "config",
                "launch-agents",
                false,
                true,
            );
        }
    }
}

/// Deep read-only inventory of internal app assets (cache, runtime, session, skill, config)
/// for cleaning without uninstalling the host app.
pub fn scan_in_app(
    app: &AppEntry,
    config: &Config,
    installed_profiles: &BTreeSet<String>,
) -> ScanResult {
    let mut c = Collector::new();
    let home = home_dir();
    let lib = home.join("Library");
    let app_support = lib.join("Application Support");
    let (bundle_id, _app_path) = bundle_identity(app);
    let profile = app.data_profile.as_deref().or(app.ai_profile.as_deref());
    let compact: String = app
        .name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();

    match profile {
        _ if bundle_id.as_deref().is_some_and(super::apps::bundle_only) => {}
        Some("codex") => {
            let root = home.join(".codex");
            push_recent_session_files(
                &mut c,
                &root.join("sessions"),
                "Codex 会话",
                "sessions/codex",
                200,
            );
            for (rel, owner) in [
                ("archived_sessions", "已归档会话"),
                ("computer-use", "Computer Use 录制"),
                ("generated_images", "生成图片"),
                ("thread_history_1.sqlite", "会话线程索引库"),
            ] {
                c.push_in_app(
                    &root.join(rel),
                    owner,
                    "session",
                    "sessions/codex",
                    false,
                    true,
                );
            }
            push_protected_if_exists(
                &mut c,
                &root.join("worktrees"),
                "Codex 工作区 Worktrees（含 .git，只读保护）",
            );
            push_subdirs_in_app(
                &mut c,
                &root.join("skills"),
                "Codex Skill",
                "skill",
                "skills/codex",
                false,
                true,
            );
            push_subdirs_in_app(
                &mut c,
                &root.join("plugins"),
                "Codex 插件",
                "skill",
                "plugins/codex",
                false,
                true,
            );
            for (rel, owner) in [
                ("cache", "Codex 缓存"),
                (".tmp", "Codex 临时文件"),
                ("logs_2.sqlite", "运行日志库"),
                ("logs_2.sqlite-wal", "运行日志 WAL"),
                ("logs_2.sqlite-shm", "运行日志 SHM"),
            ] {
                c.push_in_app(&root.join(rel), owner, "cache", "caches/codex", true, true);
            }
            push_electron_caches(
                &mut c,
                Some(&app_support.join("Codex")),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
        }
        Some("antigravity") => {
            let root = home.join(".gemini").join("antigravity");
            let agy_support = app_support.join("Antigravity");
            push_antigravity_conversations(&mut c, &root);
            c.push_in_app(
                &root.join("knowledge"),
                "Antigravity 知识库",
                "session",
                "sessions/antigravity",
                false,
                true,
            );
            c.push_in_app(
                &root.join("conversation_summaries.db"),
                "会话摘要索引库",
                "config",
                "config/antigravity",
                false,
                true,
            );
            c.push_in_app(
                &agy_support.join("User").join("workspaceStorage"),
                "工作区存储",
                "config",
                "config/antigravity",
                false,
                true,
            );
            c.push_in_app(
                &root.join("brain").join("tempmediaStorage"),
                "临时媒体缓存",
                "cache",
                "caches/antigravity",
                true,
                true,
            );
            push_subdirs_in_app(
                &mut c,
                &home.join(".gemini").join("config").join("plugins"),
                "Gemini/Agy 插件",
                "skill",
                "skills/antigravity",
                false,
                true,
            );
            push_subdirs_in_app(
                &mut c,
                &home.join(".gemini").join("config").join("rules"),
                "用户自定义规则",
                "config",
                "config/antigravity",
                false,
                true,
            );
            c.push_in_app(
                &root.join("cache"),
                "Antigravity 缓存",
                "cache",
                "caches/antigravity",
                true,
                true,
            );
            push_electron_caches(
                &mut c,
                Some(&agy_support),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
        }
        Some("hermes") => {
            let root = home.join(".hermes");
            for (rel, owner) in [
                ("hermes-agent", "Hermes 内核运行时"),
                ("tools", "Hermes 下载工具"),
                ("installs", "Hermes 安装包"),
                (".disk_reserve", "磁盘预留占位"),
                ("hermes-setup", "安装器副本"),
            ] {
                c.push_in_app(
                    &root.join(rel),
                    owner,
                    "runtime",
                    "runtimes/hermes",
                    false,
                    true,
                );
            }
            for (rel, owner) in [
                ("cache", "Hermes 缓存"),
                ("logs", "Hermes 日志"),
                ("models_dev_cache.json", "模型列表缓存"),
            ] {
                c.push_in_app(&root.join(rel), owner, "cache", "caches/hermes", true, true);
            }
            push_electron_caches(
                &mut c,
                Some(&app_support.join("Hermes")),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
            push_subdirs_in_app(
                &mut c,
                &root.join("skills"),
                "Hermes 技能",
                "skill",
                "skills/hermes",
                false,
                true,
            );
            push_subdirs_in_app(
                &mut c,
                &root.join("plugins"),
                "Hermes 插件",
                "skill",
                "plugins/hermes",
                false,
                true,
            );
            let hermes_db = root.join("state.db");
            let hermes_rows = push_sqlite_sessions(&mut c, &hermes_db, "hermes", "sessions/hermes");
            if hermes_rows == 0 {
                c.push_in_app(
                    &hermes_db,
                    "Hermes 状态库",
                    "session",
                    "sessions/hermes",
                    false,
                    true,
                );
            } else {
                c.push_in_app(
                    &hermes_db,
                    "Hermes 完整状态库（整库）",
                    "config",
                    "config/hermes",
                    false,
                    true,
                );
            }
            for (rel, owner) in [
                ("kanban.db", "Hermes 看板库"),
                ("SOUL.md", "Agent 记忆配置"),
            ] {
                c.push_in_app(
                    &root.join(rel),
                    owner,
                    "session",
                    "sessions/hermes",
                    false,
                    true,
                );
            }
            c.push_in_app(
                &root.join("config.yaml"),
                "Hermes 配置",
                "config",
                "config/hermes",
                false,
                true,
            );
            push_launch_agents_for(&mut c, bundle_id.as_deref(), &["hermes"]);
            push_protected_if_exists(
                &mut c,
                &root.join(".env"),
                "Hermes 环境凭据（~/.hermes/.env，只读保护）",
            );
        }
        Some("openbot") => {
            let support = app_support.join("OpenBot");
            push_subdirs_in_app(
                &mut c,
                &support.join("provider-runtimes"),
                "OpenBot 私有运行时",
                "runtime",
                "runtimes/openbot",
                false,
                true,
            );
            let ob_db = support.join("openbot.db");
            let ob_rows = push_sqlite_sessions(&mut c, &ob_db, "openbot", "sessions/openbot");
            if ob_rows == 0 {
                c.push_in_app(
                    &ob_db,
                    "OpenBot 数据库",
                    "session",
                    "sessions/openbot",
                    false,
                    true,
                );
            } else {
                c.push_in_app(
                    &ob_db,
                    "OpenBot 完整数据库（整库）",
                    "config",
                    "config/openbot",
                    false,
                    true,
                );
            }
            c.push_in_app(
                &home.join(".openbot"),
                "OpenBot 用户数据",
                "session",
                "sessions/openbot",
                false,
                true,
            );
            push_electron_caches(
                &mut c,
                Some(&support),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
            push_launch_agents_for(&mut c, bundle_id.as_deref(), &["openbot"]);
        }
        Some("kirocrew") => {
            let root = home.join(".kiro");
            let support = app_support.join("kirocrew-desktop");
            c.push_in_app(
                &root.join("crew"),
                "KiroCrew 运行时",
                "runtime",
                "runtimes/kirocrew",
                false,
                true,
            );
            push_recent_session_files(
                &mut c,
                &root.join("session-index"),
                "KiroCrew 会话索引",
                "sessions/kirocrew",
                200,
            );
            for (path, owner) in [
                (root.join("sessions"), "KiroCrew 会话"),
                (root.join("mates"), "KiroCrew Mates"),
                (home.join(".kirocrew.breadcrumb"), "KiroCrew 状态标记"),
            ] {
                c.push_in_app(&path, owner, "session", "sessions/kirocrew", false, true);
            }
            push_subdirs_in_app(
                &mut c,
                &root.join("agents"),
                "KiroCrew Agent 规则",
                "skill",
                "skills/kirocrew",
                false,
                true,
            );
            c.push_in_app(
                &root.join("logs"),
                "KiroCrew 日志",
                "cache",
                "caches/kirocrew",
                true,
                true,
            );
            push_electron_caches(
                &mut c,
                Some(&support),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
            push_launch_agents_for(&mut c, bundle_id.as_deref(), &["kirocrew"]);
        }
        Some("openmausbot") => {
            let root = home.join(".openmausbot");
            let support = app_support.join("openmausbot");
            for (rel, owner) in [
                ("tools", "OpenMausBot 工具"),
                ("providers", "模型 Provider"),
            ] {
                c.push_in_app(
                    &root.join(rel),
                    owner,
                    "runtime",
                    "runtimes/openmausbot",
                    false,
                    true,
                );
            }
            push_subdirs_in_app(
                &mut c,
                &root.join("bots"),
                "Bot 实例与记忆",
                "session",
                "sessions/openmausbot",
                false,
                true,
            );
            let maus_db = root.join("messages.db");
            let maus_rows =
                push_sqlite_sessions(&mut c, &maus_db, "openmausbot", "sessions/openmausbot");
            if maus_rows == 0 {
                c.push_in_app(
                    &maus_db,
                    "消息数据库",
                    "session",
                    "sessions/openmausbot",
                    false,
                    true,
                );
            } else {
                c.push_in_app(
                    &maus_db,
                    "OpenMausBot 完整消息库（整库）",
                    "config",
                    "config/openmausbot",
                    false,
                    true,
                );
            }
            for (rel, owner) in [
                ("memory-journal", "记忆日志"),
                ("attachments", "会话附件"),
                ("task-workspaces", "任务工作区"),
            ] {
                c.push_in_app(
                    &root.join(rel),
                    owner,
                    "session",
                    "sessions/openmausbot",
                    false,
                    true,
                );
            }
            push_electron_caches(
                &mut c,
                Some(&support),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
        }
        Some("t3-code") => {
            let root = home.join(".t3");
            push_subdirs_in_app(
                &mut c,
                &root.join("tools"),
                "T3 Code 私有工具链",
                "runtime",
                "runtimes/t3",
                false,
                true,
            );
            let t3_db = root.join("userdata").join("statev2.sqlite");
            let t3_rows = push_sqlite_sessions(&mut c, &t3_db, "t3_v2", "sessions/t3");
            if t3_rows == 0 {
                c.push_in_app(
                    &root.join("userdata"),
                    "T3 用户数据",
                    "session",
                    "sessions/t3",
                    false,
                    true,
                );
            } else {
                c.push_in_app(
                    &t3_db,
                    "T3 完整会话库（整库）",
                    "config",
                    "config/t3",
                    false,
                    true,
                );
            }
            c.push_in_app(
                &root.join("projects"),
                "T3 项目记录",
                "session",
                "sessions/t3",
                false,
                true,
            );
            c.push_in_app(
                &root.join("caches"),
                "T3 缓存",
                "cache",
                "caches/t3",
                true,
                true,
            );
            push_electron_caches(
                &mut c,
                Some(&app_support.join(&app.name)),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
        }
        Some("cc-switch") => {
            let root = home.join(".cc-switch");
            c.push_in_app(
                &root.join("backups"),
                "CC Switch 备份",
                "session",
                "sessions/cc-switch",
                false,
                true,
            );
            c.push_in_app(
                &root.join("cc-switch.db"),
                "CC Switch 数据库",
                "session",
                "sessions/cc-switch",
                false,
                true,
            );
            c.push_in_app(
                &root.join("settings.json"),
                "CC Switch 配置",
                "config",
                "config/cc-switch",
                false,
                true,
            );
            c.push_in_app(
                &root.join("logs"),
                "CC Switch 日志",
                "cache",
                "caches/cc-switch",
                true,
                true,
            );
            push_electron_caches(
                &mut c,
                Some(&app_support.join("cc-switch")),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
        }
        Some("claude") => {
            push_recent_session_files(
                &mut c,
                &home.join(".claude").join("projects"),
                "Claude Code 会话",
                "sessions/claude",
                200,
            );
            c.push_in_app(
                &home.join(".claude.json"),
                "Claude MCP 与项目状态",
                "session",
                "sessions/claude",
                false,
                true,
            );
            let claude_support = app_support.join("Claude");
            c.push_in_app(
                &claude_support.join("local-agent-mode-sessions"),
                "Claude 桌面本地会话",
                "session",
                "sessions/claude",
                false,
                true,
            );
            push_electron_caches(
                &mut c,
                Some(&claude_support),
                bundle_id.as_deref(),
                &compact,
                &app.name,
            );
        }
        _ => {
            let support_by_name = (!app.name.trim().is_empty()
                && !app.name.contains(['/', '\\', '.']))
            .then(|| app_support.join(app.name.trim()));
            let support_by_bid = bundle_id.as_deref().map(|b| app_support.join(b));
            let support_by_compact = (compact.len() >= 5).then(|| app_support.join(&compact));
            for support in [&support_by_name, &support_by_bid, &support_by_compact]
                .into_iter()
                .flatten()
                .filter(|p| p.is_dir())
            {
                push_electron_caches(&mut c, Some(support), None, "", "");
            }
            push_electron_caches(&mut c, None, bundle_id.as_deref(), &compact, &app.name);
            if compact.len() >= 5 {
                let dot = home.join(format!(".{compact}"));
                if dot.is_dir() && !contains_git_repo(&dot) {
                    c.push_in_app(
                        &dot,
                        "应用主目录数据",
                        "session",
                        "sessions/app",
                        false,
                        true,
                    );
                }
            }
            if let Some(bid) = bundle_id.as_deref() {
                push_launch_agents_for(&mut c, Some(bid), &[compact.as_str()]);
            }
        }
    }

    c.finalize_sizes();
    crate::lineage::OriginIndex::build(installed_profiles).annotate(profile, &mut c.items);
    crate::metadata::enrich_in_app_items(profile, &mut c.items);

    let running = if let Install::MacApp {
        bundle_id: bid,
        app_path: path,
    } = &app.install
    {
        super::process::find_running_processes(bid, path)
            .map(|list| !list.is_empty())
            .unwrap_or(false)
    } else {
        false
    };
    let notice = running
        .then(|| {
            format!(
                "{} 正在运行：清理缓存或数据库前建议先退出应用，避免文件锁或配置回写。",
                app.name
            )
        })
        .or_else(|| {
            bundle_id
                .as_deref()
                .is_some_and(super::apps::bundle_only)
                .then(|| "仅处理可卸载的应用本体，保留用户数据、容器和共享组件。".to_string())
        });

    ScanResult {
        plan_id: 0,
        backup_only: false,
        in_app: true,
        notice,
        app_name: app.name.clone(),
        ai_supported: app.ai_profile.is_some() || app.data_profile.is_some(),
        items: c.items,
        backup_dir: config.backup_dir.clone(),
        zip_name: String::new(),
        backup_before_delete: true,
        symlink_guard: true,
    }
}

pub fn synthetic_uninstalled_app(profile: &str) -> Option<AppEntry> {
    // Retry an interrupted desktop cleanup even if the bundle is already gone.
    // Use fixed identities, never derive cleanup paths from caller input.
    let desktop = match profile.to_ascii_lowercase().as_str() {
        "obs-studio" => Some(("com.obsproject.obs-studio", "OBS Studio", "OBS")),
        "epic-games-launcher" => Some((
            "com.epicgames.eglv2",
            "Epic Games Launcher",
            "Epic Games Launcher",
        )),
        "t3-code" => Some((
            "com.t3tools.t3code",
            "T3 Code (Nightly)",
            "T3 Code (Nightly)",
        )),
        "kirocrew" => Some(("com.amazon.kiro.crew", "Kiro Crew", "KiroCrew")),
        "videofusion" => Some(("com.lemon.lvpro", "VideoFusion-macOS", "VideoFusion-macOS")),
        "pycharm" => Some(("com.jetbrains.pycharm", "PyCharm", "PyCharm")),
        "datagrip" => Some(("com.jetbrains.datagrip", "DataGrip", "DataGrip")),
        "dbeaver" => Some((
            "org.jkiss.dbeaver.core.product",
            "DBeaver Community",
            "DBeaver",
        )),
        _ => None,
    };
    if let Some((bid, name, folder)) = desktop {
        let path = Path::new("/Applications").join(format!("{folder}.app"));
        let mut app = synthetic_entry(bid, name, &path, profile);
        app.ai_profile = None;
        app.backup_profile = None;
        app.data_profile = None;
        return Some(app);
    }
    let (bundle_id, name, app_path, id) = match profile.to_ascii_lowercase().as_str() {
        "orca" => (
            "com.stablyai.orca",
            "Orca",
            "/Applications/Orca.app",
            "orca",
        ),
        "codex" => (
            "com.openai.codex",
            "Codex",
            "/Applications/Codex.app",
            "codex",
        ),
        "claude" => (
            "com.anthropic.claudefordesktop",
            "Claude",
            "/Applications/Claude.app",
            "claude",
        ),
        "cursor" => (
            "com.todesktop.230313mzl4w4u92",
            "Cursor",
            "/Applications/Cursor.app",
            "cursor",
        ),
        "windsurf" => (
            "com.exafunction.windsurf",
            "Windsurf",
            "/Applications/Windsurf.app",
            "windsurf",
        ),
        "openclaw" => (
            "bot.molt.mac",
            "OpenClaw",
            "/Applications/OpenClaw.app",
            "openclaw",
        ),
        "opencode" => (
            "ai.opencode.desktop",
            "OpenCode",
            "/Applications/OpenCode.app",
            "opencode",
        ),
        "antigravity" => (
            "com.google.antigravity",
            "Antigravity",
            "/Applications/Antigravity.app",
            "antigravity",
        ),
        _ => return None,
    };
    Some(synthetic_entry(bundle_id, name, Path::new(app_path), id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Fixture;

    #[test]
    fn collector_merges_aliases_without_losing_distinct_db_rows() {
        let f = Fixture::new();
        let path = f.path.join("Blender");
        fs::create_dir(&path).unwrap();
        let alias = f.path.join("blender");
        let mut c = Collector::new();
        for q in [&path, &alias, &path] {
            c.push_in_app(q, "data", "config", "data", false, true);
        }
        assert_eq!(c.items.len(), 1);
        if !alias.exists() {
            fs::create_dir(&alias).unwrap();
            c.push_in_app(&alias, "data", "config", "data", false, true);
            assert_eq!(c.items.len(), 2);
        }
        let n = c.items.len();
        for id in ["row1", "row2", "row1"] {
            c.push_item(
                &path,
                "row",
                "ai",
                true,
                true,
                "sqlite_delete",
                "session",
                "db",
                Some(id),
            );
        }
        assert_eq!(c.items.len(), n + 2);
    }

    #[test]
    fn archives_safe_siblings_but_protects_workspace_and_hardlinks() {
        let f = Fixture::new();
        let root = f.path.join("cache");
        fs::create_dir(&root).unwrap();
        let other = f.path.join("regular");
        fs::write(&other, b"keep").unwrap();
        fs::hard_link(&other, root.join("same")).unwrap();
        assert!(keep_reason(&root).unwrap().contains("硬链接"));
        let repo = f.path.join("data/a/b/c/d/e/.git");
        fs::create_dir_all(repo).unwrap();
        assert!(keep_reason(&f.path.join("data")).unwrap().contains("Git"));
        assert_eq!(
            keep_reason(&f.path.join("data/a/b/c/d/e/.git")),
            Some("包含 Git 仓库，已保护")
        );
        let safe = f.path.join("config");
        fs::write(&safe, b"ok").unwrap();
        assert!(keep_reason(&safe).is_none());
        let link = f.path.join("ref");
        std::os::unix::fs::symlink(&safe, &link).unwrap();
        assert!(keep_reason(&link).is_some());
    }

    #[test]
    fn offline_profiles_are_explicit_and_scope_jetbrains_by_product() {
        assert!(is_product_version("DataGrip2026.3", "DataGrip"));
        for name in [
            "DataGrip",
            "DataGrip2026.3-copy",
            "DataGrip2026.3.1",
            "PyCharm2026.3",
            "DataGrip../",
        ] {
            assert!(!is_product_version(name, "DataGrip"));
        }
        assert_eq!(
            synthetic_uninstalled_app("obs-studio").unwrap().id,
            "macapp|com.obsproject.obs-studio"
        );
        assert!(synthetic_uninstalled_app("../obs-studio").is_none());
    }

    #[test]
    fn synthetic_uninstalled_apps_cover_all_eight_macos_ecosystems() {
        for profile in [
            "orca",
            "codex",
            "claude",
            "cursor",
            "windsurf",
            "openclaw",
            "opencode",
            "antigravity",
        ] {
            let app = synthetic_uninstalled_app(profile)
                .unwrap_or_else(|| panic!("missing synthetic app for {profile}"));
            assert_eq!(app.data_profile.as_deref(), Some(profile));
            assert_eq!(app.ai_profile.as_deref(), Some(profile));
        }
        assert!(synthetic_uninstalled_app("nonexistent-app").is_none());
    }

    #[test]
    fn protected_credentials_helper_marks_items_non_selectable() {
        let fixture = Fixture::new();
        let cred = fixture.path.join("auth.json");
        fs::write(&cred, b"{\"token\":\"secret\"}").unwrap();

        let mut c = Collector::new();
        push_protected_if_exists(&mut c, &cred, "受保护凭据文件（auth.json）");
        assert_eq!(c.items.len(), 1);
        assert!(!c.items[0].selectable);
        assert!(!c.items[0].backup);
        assert_eq!(c.items[0].action_kind.as_deref(), Some("protected"));
    }

    #[test]
    fn protected_git_workspace_detection_identifies_git_trees() {
        let fixture = Fixture::new();
        let workspace = fixture.path.join("orca");
        let worktree = workspace.join("workspaces").join("mira").join("feat-x");
        fs::create_dir_all(worktree.join(".git")).unwrap();
        assert!(contains_git_repo(&workspace));

        let plain = fixture.path.join("plain");
        fs::create_dir_all(&plain).unwrap();
        fs::write(plain.join("notes.txt"), b"hello").unwrap();
        assert!(!contains_git_repo(&plain));
    }

    #[test]
    fn collector_keeps_empty_subdirs_so_app_container_can_be_pruned() {
        let fixture = Fixture::new();
        let container = fixture.path.join("Application Support").join("orca");
        let empty_sub = container.join("acp-tool-free");
        fs::create_dir_all(&empty_sub).unwrap();

        let mut c = Collector::new();
        c.push_item(
            &empty_sub,
            "应用数据与运行时",
            "ai",
            true,
            true,
            "delete",
            "app_data",
            "app-support-other",
            None,
        );
        assert_eq!(c.items.len(), 1);
        assert_eq!(c.items[0].kind, "dir");

        let backups = fixture.path.join("backups");
        let plan = crate::clean::Plan::capture_multi(
            77,
            "macapp|com.stablyai.orca",
            "Orca",
            "orca",
            backups,
            &mut c.items,
        )
        .unwrap();
        let selected = plan.all_group_ids();
        let res = crate::clean::run(&plan, &selected);
        assert!(res.ok, "{:?}", res.failure);
        assert!(!empty_sub.exists());
        assert!(!container.exists());
    }
}
