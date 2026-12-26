//! Global read-only AI ecosystem audit, orphan-leftover discovery, and safe global cache sweep.
use crate::model::{Leftover, ScanResult};
use crate::{clean, config, leftovers, registry, workflow};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

#[cfg(target_os = "macos")]
const KNOWN_ORPHAN_PROFILES: &[&str] = &[
    "orca",
    "codex",
    "claude",
    "cursor",
    "windsurf",
    "openclaw",
    "opencode",
    "antigravity",
    "kirocrew",
    "t3-code",
    "obs-studio",
    "epic-games-launcher",
    "videofusion",
    "pycharm",
    "datagrip",
    "dbeaver",
];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppAuditRow {
    pub app_id: String,
    pub name: String,
    pub profile: String,
    pub install_type: String,
    pub cache_bytes: u64,
    pub cache_items: usize,
    pub session_bytes: u64,
    pub session_items: usize,
    pub skill_config_bytes: u64,
    pub skill_config_items: usize,
    pub lineage_items: usize,
    pub total_bytes: u64,
    pub total_items: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanAuditRow {
    pub profile: String,
    pub name: String,
    pub item_count: usize,
    pub total_bytes: u64,
    pub sample_paths: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    pub scanned_apps: usize,
    pub total_cache_bytes: u64,
    pub total_cache_items: usize,
    pub total_session_bytes: u64,
    pub total_session_items: usize,
    pub total_lineage_items: usize,
    pub orphan_count: usize,
    pub total_orphan_bytes: u64,
    pub apps: Vec<AppAuditRow>,
    pub orphans: Vec<OrphanAuditRow>,
    pub duration_ms: u64,
}

pub(crate) fn installed_profile_set(inventory: &registry::Inventory) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for entry in &inventory.apps {
        if let Some(p) = &entry.data_profile {
            set.insert(p.clone());
        }
        if let Some(p) = &entry.ai_profile {
            set.insert(p.clone());
        }
    }
    set
}

#[derive(Default)]
pub(crate) struct ItemSummary {
    pub cache_bytes: u64,
    pub cache_items: usize,
    pub session_bytes: u64,
    pub session_items: usize,
    pub skill_config_bytes: u64,
    pub skill_config_items: usize,
    pub lineage_items: usize,
    pub total_bytes: u64,
    pub total_items: usize,
}

pub(crate) fn summarize_items(items: &[Leftover]) -> ItemSummary {
    let mut out = ItemSummary::default();
    for item in items {
        out.total_items += 1;
        out.total_bytes = out.total_bytes.saturating_add(item.size);
        if item.lineage_tag.is_some() {
            out.lineage_items += 1;
        }
        match item.category.as_deref() {
            Some("cache" | "runtime") if item.selectable => {
                out.cache_items += 1;
                out.cache_bytes = out.cache_bytes.saturating_add(item.size);
            }
            Some("session") => {
                out.session_items += 1;
                out.session_bytes = out.session_bytes.saturating_add(item.size);
            }
            Some("skill" | "config") => {
                out.skill_config_items += 1;
                out.skill_config_bytes = out.skill_config_bytes.saturating_add(item.size);
            }
            _ => {}
        }
    }
    out
}

pub fn run_audit(inventory: &registry::Inventory) -> AuditReport {
    let started = Instant::now();
    let cfg = config::checked().unwrap_or_else(|_| config::load());
    let installed_profiles = installed_profile_set(inventory);

    let ai_apps: Vec<_> = inventory
        .apps
        .iter()
        .filter(|app| app.ai_profile.is_some())
        .collect();

    let mut apps = std::thread::scope(|scope| {
        let handles: Vec<_> = ai_apps
            .iter()
            .map(|app| {
                let cfg_ref = &cfg;
                let profiles_ref = &installed_profiles;
                scope.spawn(move || {
                    let scan = leftovers::scan_in_app(app, cfg_ref, profiles_ref);
                    let sum = summarize_items(&scan.items);
                    AppAuditRow {
                        app_id: app.id.clone(),
                        name: app.name.clone(),
                        profile: app
                            .data_profile
                            .as_deref()
                            .or(app.ai_profile.as_deref())
                            .unwrap_or("ai")
                            .to_string(),
                        install_type: app.install_type.clone(),
                        cache_bytes: sum.cache_bytes,
                        cache_items: sum.cache_items,
                        session_bytes: sum.session_bytes,
                        session_items: sum.session_items,
                        skill_config_bytes: sum.skill_config_bytes,
                        skill_config_items: sum.skill_config_items,
                        lineage_items: sum.lineage_items,
                        total_bytes: sum.total_bytes,
                        total_items: sum.total_items,
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect::<Vec<_>>()
    });

    apps.sort_by(|a, b| {
        b.cache_bytes
            .cmp(&a.cache_bytes)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
            .then_with(|| a.name.cmp(&b.name))
    });

    #[cfg(target_os = "macos")]
    let mut orphans: Vec<OrphanAuditRow> = {
        let missing_profiles: Vec<&str> = KNOWN_ORPHAN_PROFILES
            .iter()
            .copied()
            .filter(|p| !installed_profiles.contains(*p))
            .collect();
        std::thread::scope(|scope| {
            let handles: Vec<_> = missing_profiles
                .iter()
                .map(|&profile| {
                    let cfg_ref = &cfg;
                    scope.spawn(move || {
                        let synth = crate::macos::leftovers::synthetic_uninstalled_app(profile)?;
                        if !workflow::can_clean(inventory, &synth.id, profile) {
                            return None;
                        }
                        let scan = leftovers::scan(&synth, cfg_ref, true);
                        let actionable: Vec<&Leftover> = scan
                            .items
                            .iter()
                            .filter(|i| {
                                i.selectable && (i.size > 0 || i.file_count > 0 || i.kind == "link")
                            })
                            .collect();
                        if actionable.is_empty() {
                            return None;
                        }
                        let total_bytes = actionable
                            .iter()
                            .fold(0u64, |acc, item| acc.saturating_add(item.size));
                        let sample_paths = actionable
                            .iter()
                            .take(3)
                            .map(|item| item.path.clone())
                            .collect();
                        Some(OrphanAuditRow {
                            profile: profile.to_string(),
                            name: synth.name,
                            item_count: actionable.len(),
                            total_bytes,
                            sample_paths,
                        })
                    })
                })
                .collect();
            handles
                .into_iter()
                .filter_map(|h| h.join().ok().flatten())
                .collect()
        })
    };
    #[cfg(not(target_os = "macos"))]
    let mut orphans: Vec<OrphanAuditRow> = Vec::new();

    orphans.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.item_count.cmp(&a.item_count))
    });

    let total_cache_bytes = apps
        .iter()
        .fold(0u64, |a, r| a.saturating_add(r.cache_bytes));
    let total_cache_items = apps.iter().map(|r| r.cache_items).sum();
    let total_session_bytes = apps
        .iter()
        .fold(0u64, |a, r| a.saturating_add(r.session_bytes));
    let total_session_items = apps.iter().map(|r| r.session_items).sum();
    let total_lineage_items = apps.iter().map(|r| r.lineage_items).sum();
    let total_orphan_bytes = orphans
        .iter()
        .fold(0u64, |a, r| a.saturating_add(r.total_bytes));

    AuditReport {
        scanned_apps: apps.len(),
        total_cache_bytes,
        total_cache_items,
        total_session_bytes,
        total_session_items,
        total_lineage_items,
        orphan_count: orphans.len(),
        total_orphan_bytes,
        apps,
        orphans,
        duration_ms: started.elapsed().as_millis() as u64,
    }
}

/// Gather all selectable `cache` and `runtime` items across installed AI apps into a single
/// transparent `InAppPreview` so users can review & sweep safe caches in one step.
pub fn scan_global_safe_caches(
    inventory: &registry::Inventory,
    plan_id: u64,
) -> Result<(ScanResult, Option<workflow::InAppPreview>), String> {
    let cfg_res = config::checked();
    let cfg = cfg_res.clone().unwrap_or_else(|_| config::load());
    let installed_profiles = installed_profile_set(inventory);

    let ai_apps: Vec<_> = inventory
        .apps
        .iter()
        .filter(|app| app.ai_profile.is_some())
        .collect();

    let per_app: Vec<(String, Vec<Leftover>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = ai_apps
            .iter()
            .map(|app| {
                let cfg_ref = &cfg;
                let profiles_ref = &installed_profiles;
                scope.spawn(move || {
                    let scan = leftovers::scan_in_app(app, cfg_ref, profiles_ref);
                    (app.name.clone(), scan.items)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });

    let mut seen_paths = BTreeSet::new();
    let mut items = Vec::new();
    for (app_name, app_items) in per_app {
        for mut item in app_items {
            if !item.selectable {
                continue;
            }
            if !matches!(item.category.as_deref(), Some("cache" | "runtime")) {
                continue;
            }
            if item.action_kind.as_deref() == Some("sqlite_delete") {
                continue;
            }
            if !seen_paths.insert(item.path.to_ascii_lowercase()) {
                continue;
            }
            item.id = format!("global-cache-{}", items.len());
            item.owner = format!("{app_name} · {}", item.owner);
            item.default_selected = true;
            items.push(item);
        }
    }
    items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));

    let mut result = ScanResult {
        plan_id: 0,
        backup_only: false,
        in_app: true,
        notice: Some(
            "仅汇总已安装 AI 应用的可安全清理缓存与运行时文件，不包含会话、技能、配置、凭据或代码仓。"
                .into(),
        ),
        app_name: "全部 AI 应用 · 安全缓存".into(),
        ai_supported: true,
        items,
        backup_dir: cfg.backup_dir.clone(),
        zip_name: String::new(),
        backup_before_delete: true,
        symlink_guard: true,
    };

    if let Err(err) = cfg_res {
        for item in &mut result.items {
            item.selectable = false;
            item.default_selected = false;
        }
        result.notice = Some(format!("{err} 本次仅提供只读预览。"));
        return Ok((result, None));
    }

    let backup_dir = PathBuf::from(&result.backup_dir);
    if let Err(err) = clean::validate_destination(&backup_dir) {
        for item in &mut result.items {
            item.selectable = false;
            item.default_selected = false;
        }
        result.notice = Some(format!("请在设置中检查备份目录。{err}"));
        return Ok((result, None));
    }

    if result.items.is_empty() {
        return Ok((result, None));
    }

    result.plan_id = plan_id;
    result.zip_name = format!(
        "ai-ecosystem-caches-{}-{plan_id}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let preview = workflow::InAppPreview::new(
        plan_id,
        "global-safe-caches".into(),
        result.app_name.clone(),
        "ai-ecosystem".into(),
        backup_dir,
        result.items.clone(),
    );
    Ok((result, Some(preview)))
}

#[cfg(target_os = "macos")]
pub fn scan_orphan_profile(
    inventory: &registry::Inventory,
    profile: &str,
    plan_id: u64,
) -> Result<(ScanResult, Option<workflow::Preview>), String> {
    let normalized = profile.trim().to_ascii_lowercase();
    let installed = installed_profile_set(inventory);
    if installed.contains(&normalized) {
        return Err("该应用当前已安装，请在软件列表中使用“应用内清理”或“卸载”。".into());
    }
    let synth = crate::macos::leftovers::synthetic_uninstalled_app(&normalized)
        .ok_or_else(|| format!("不支持的孤儿残留画像：{profile}"))?;
    if !workflow::can_clean(inventory, &synth.id, &normalized) {
        return Err("安装清单不完整或应用仍在使用这些数据。".into());
    }
    workflow::scan_orphan(&synth, &normalized, plan_id)
}

#[cfg(not(target_os = "macos"))]
pub fn scan_orphan_profile(
    _inventory: &registry::Inventory,
    _profile: &str,
    _plan_id: u64,
) -> Result<(ScanResult, Option<workflow::Preview>), String> {
    Err("当前平台暂未提供孤儿残留一键清扫。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::row;
    use std::path::Path;

    #[test]
    fn summarize_items_splits_categories_and_lineage() {
        let mut cache = row(Path::new("/tmp/c"), "缓存", true);
        cache.category = Some("cache".into());
        cache.size = 1000;

        let mut runtime = row(Path::new("/tmp/r"), "运行时", true);
        runtime.category = Some("runtime".into());
        runtime.size = 500;

        let mut session = row(Path::new("/tmp/s"), "会话", true);
        session.category = Some("session".into());
        session.size = 2000;

        let mut skill = row(Path::new("/tmp/k"), "技能", true);
        skill.category = Some("skill".into());
        skill.lineage_tag = Some("copied".into());
        skill.size = 300;

        let mut readonly_cache = row(Path::new("/tmp/ro"), "只读缓存", false);
        readonly_cache.category = Some("cache".into());
        readonly_cache.size = 9999;

        let sum = summarize_items(&[cache, runtime, session, skill, readonly_cache]);
        assert_eq!(sum.cache_items, 2);
        assert_eq!(sum.cache_bytes, 1500);
        assert_eq!(sum.session_items, 1);
        assert_eq!(sum.session_bytes, 2000);
        assert_eq!(sum.skill_config_items, 1);
        assert_eq!(sum.skill_config_bytes, 300);
        assert_eq!(sum.lineage_items, 1);
        assert_eq!(sum.total_items, 5);
        assert_eq!(sum.total_bytes, 13799);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn scan_orphan_profile_rejects_unknown_or_installed() {
        let mut inv = registry::Inventory {
            apps: Vec::new(),
            win32_complete: true,
            npm_complete: true,
            msix_complete: true,
            complete: true,
        };
        assert!(scan_orphan_profile(&inv, "nonexistent-ai", 1).is_err());

        let installed = crate::macos::leftovers::synthetic_uninstalled_app("codex").unwrap();
        inv.apps.push(installed);
        assert!(scan_orphan_profile(&inv, "codex", 2).is_err());
        let desktop = crate::macos::leftovers::synthetic_uninstalled_app("obs-studio").unwrap();
        inv.apps.push(desktop);
        assert!(scan_orphan_profile(&inv, "obs-studio", 3).is_err());
        inv.complete = false;
        assert!(scan_orphan_profile(&inv, "dbeaver", 4).is_err());
    }
}
