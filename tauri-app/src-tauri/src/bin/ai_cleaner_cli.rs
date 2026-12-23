use ai_cleaner_lib::{
    audit, clean, config, leftovers, mcp_server, models,
    model::AppEntry,
    registry, rules, shared_layer, transfer, workflow,
};
#[cfg(target_os = "macos")]
use ai_cleaner_lib::model::Install;
use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() {
    eprintln!(
        "AI Cleaner CLI (macOS / cross-platform)\n\
         用法:\n\
         \tai-cleaner-cli helper-status\n\
         \tai-cleaner-cli install-helper\n\
         \tai-cleaner-cli uninstall-helper\n\
         \tai-cleaner-cli list-apps [--ai] [--json]\n\
         \tai-cleaner-cli audit [--json]\n\
         \tai-cleaner-cli scan-models [--json]\n\
         \tai-cleaner-cli scan-shared [--json]\n\
         \tai-cleaner-cli scan <app-query>\n\
         \tai-cleaner-cli scan-in-app <app-query> [--json]\n\
         \tai-cleaner-cli clean-in-app <app-query> [--categories cache,runtime] [--skip-cache-backup] [--confirm] [--json]\n\
         \tai-cleaner-cli scan-leftovers <profile>\n\
         \tai-cleaner-cli clean-leftovers <profile> --confirm\n\
         \tai-cleaner-cli export-sessions <app-query> --out <zip-path> [--stop-first]\n\
         \tai-cleaner-cli uninstall-and-clean <app-id>... (--dry-run | --confirm) [--plan-token <token>] [--json]\n\
         \tai-cleaner-cli list-backups [--json]\n\
         \tai-cleaner-cli verify <zip-path>\n\
         \tai-cleaner-cli restore <zip-path> [--out <dir>] [--only <filter>] [--in-place --confirm]\n\
         \tai-cleaner-cli mcp"
    );
}

fn find_app<'a>(apps: &'a [AppEntry], query: &str) -> Result<&'a AppEntry, String> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Err("请提供应用名称或完整 ID。".into());
    }
    let matches: Vec<&AppEntry> = apps
        .iter()
        .filter(|a| {
            a.name.to_ascii_lowercase() == q
                || a.id.to_ascii_lowercase() == q
                || a.ai_profile
                    .as_deref()
                    .is_some_and(|p| p.to_ascii_lowercase() == q)
                || a.data_profile
                    .as_deref()
                    .is_some_and(|p| p.to_ascii_lowercase() == q)
        })
        .collect();
    if matches.len() == 1 {
        return Ok(matches[0]);
    }
    if matches.len() > 1 {
        return Err("多个安装使用同一名称或档案，请使用完整应用 ID。".into());
    }
    // A complete bundle name or a word prefix wins over a substring in
    // another product, e.g. OBS Studio vs Obsidian, Unity vs Community.
    let words: Vec<_> = apps
        .iter()
        .filter(|a| {
            let name = a.name.to_ascii_lowercase();
            let stem = Path::new(&a.install_location)
                .file_stem()
                .and_then(|s| s.to_str());
            (a.id.starts_with("macapp|") && stem.is_some_and(|s| s.eq_ignore_ascii_case(&q)))
                || name
                    .strip_prefix(&q)
                    .is_some_and(|s| s.starts_with([' ', '-', '(']))
        })
        .collect();
    if words.len() == 1 {
        return Ok(words[0]);
    }
    if q.chars().count() < 4 {
        return Err(format!("没有唯一匹配的应用，请使用完整名称或 ID：{query}"));
    }
    let fuzzy: Vec<&AppEntry> = apps
        .iter()
        .filter(|a| {
            a.name.to_ascii_lowercase().contains(&q) || a.id.to_ascii_lowercase().contains(&q)
        })
        .collect();
    match fuzzy.len() {
        0 => Err(format!("未找到匹配 \"{query}\" 的已安装应用。")),
        1 => Ok(fuzzy[0]),
        _ => Err(format!(
            "匹配 \"{query}\" 的应用不止一个：{}",
            fuzzy
                .iter()
                .map(|a| format!("{} ({})", a.name, a.id))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn require_exact(app: &AppEntry, query: &str) -> Result<(), String> {
    let q = query.trim();
    if !q.is_empty()
        && [
            Some(app.name.as_str()),
            Some(app.id.as_str()),
            app.ai_profile.as_deref(),
            app.data_profile.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|s| s.eq_ignore_ascii_case(q))
    {
        Ok(())
    } else {
        Err(format!(
            "模糊匹配到 {}，未修改应用或数据。请使用完整 ID：{}",
            app.name, app.id
        ))
    }
}

fn cmd_audit(as_json: bool) -> Result<(), String> {
    let catalog = rules::Catalog::baseline();
    let inventory = registry::list_installed(&catalog);
    let report = audit::run_audit(&inventory);
    if as_json {
        let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        println!("{text}");
        return Ok(());
    }
    println!(
        "全机 AI 生态体检（{} 款已安装 AI 应用 · 耗时 {} ms）",
        report.scanned_apps, report.duration_ms
    );
    println!(
        "  可释放安全缓存: {} 项 ({} B)\n  历史会话占用:   {} 项 ({} B)\n  拷贝/软链/残留: {} 项\n  孤儿应用残留:   {} 款 ({} B)",
        report.total_cache_items,
        report.total_cache_bytes,
        report.total_session_items,
        report.total_session_bytes,
        report.total_lineage_items,
        report.orphan_count,
        report.total_orphan_bytes
    );
    if !report.apps.is_empty() {
        println!("\n已安装 AI 应用分布:");
        for row in &report.apps {
            println!(
                "  {:<22} 缓存 {:>10} B ({:>2}) | 会话 {:>10} B ({:>3}) | 微签 {:>2}",
                row.name,
                row.cache_bytes,
                row.cache_items,
                row.session_bytes,
                row.session_items,
                row.lineage_items
            );
        }
    }
    if !report.orphans.is_empty() {
        println!("\n已卸载孤儿残留:");
        for o in &report.orphans {
            println!(
                "  {:<16} ({}) {:>3} 项 {:>10} B",
                o.name, o.profile, o.item_count, o.total_bytes
            );
        }
    }
    Ok(())
}

fn cmd_scan(query: &str) -> Result<(), String> {
    let catalog = rules::Catalog::baseline();
    let inventory = registry::list_installed(&catalog);
    let app = find_app(&inventory.apps, query)?;
    let cfg = config::load();
    println!("应用: {} ({})", app.name, app.id);
    println!("版本: {}  类型: {}", app.version, app.install_type);
    println!("位置: {}", app.install_location);
    println!(
        "AI Profile: {}  Data Profile: {}  可卸载: {}",
        app.ai_profile.as_deref().unwrap_or("-"),
        app.data_profile.as_deref().unwrap_or("-"),
        app.can_uninstall
    );

    #[cfg(target_os = "macos")]
    if let Install::MacApp {
        bundle_id,
        app_path,
    } = &app.install
    {
        let procs = ai_cleaner_lib::macos::process::find_running_processes(bundle_id, app_path)?;
        let jobs = ai_cleaner_lib::macos::process::find_launchd_jobs(bundle_id)?;
        println!("运行中进程: {} 个", procs.len());
        for p in &procs {
            println!("  PID {} -> {}", p.pid, p.command);
        }
        println!("Launchd 任务: {} 个", jobs.len());
        for j in &jobs {
            println!("  {j}");
        }
    }

    let scan_res = leftovers::scan(app, &cfg, true);
    println!("\n生态残留与注入组件 ({} 项):", scan_res.items.len());
    for item in &scan_res.items {
        let action = item.action_kind.as_deref().unwrap_or("delete");
        let cat = item.category.as_deref().unwrap_or("-");
        println!(
            "  [{:<14}] {:<12} {:>5} 文件 {:>10} B | {} | {}",
            action, cat, item.file_count, item.size, item.owner, item.path
        );
    }
    println!("\nAI Cleaner 自有归档目录: {}", cfg.backup_dir);
    Ok(())
}

fn cmd_list_apps(only_ai: bool, as_json: bool) -> Result<(), String> {
    let catalog = rules::Catalog::baseline();
    let inventory = registry::list_installed(&catalog);
    let filtered: Vec<&AppEntry> = inventory
        .apps
        .iter()
        .filter(|a| !only_ai || a.ai_profile.is_some())
        .collect();
    if as_json {
        let rows: Vec<serde_json::Value> = filtered
            .iter()
            .map(|a| {
                serde_json::json!({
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
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({"count": rows.len(), "apps": rows}))
                .map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!("已安装应用 ({} 款):", filtered.len());
    for app in filtered {
        println!(
            "  {:<24} {:<16} {:<12} {}",
            app.name,
            app.ai_profile.as_deref().unwrap_or("-"),
            app.install_type,
            app.version
        );
    }
    Ok(())
}

fn cmd_scan_models(as_json: bool) -> Result<(), String> {
    let report = models::scan_local_models();
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!(
        "本地大模型权重扫描（共 {} 个模型 · 合计 {} B · 耗时 {} ms）",
        report.total_models, report.total_bytes, report.duration_ms
    );
    for m in &report.models {
        println!(
            "  [{:<11}] {:>12} B  {:<8} {} | {}",
            m.provider,
            m.size_bytes,
            if m.quantization.is_empty() { "-" } else { &m.quantization },
            m.name,
            m.detail
        );
    }
    Ok(())
}

fn cmd_scan_shared(as_json: bool) -> Result<(), String> {
    let report = shared_layer::scan_shared_layer();
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!(
        "跨 Agent 共享层体检（{} 个目录 · {} 个技能 · 耗时 {} ms）",
        report.scanned_roots, report.total_skills, report.duration_ms
    );
    println!(
        "  失效软链: {} 项\n  完全一致重复技能副本: {} 项 (可省 {} B)\n  Hook/MCP 失效绝对路径: {} 项",
        report.dangling_links.len(),
        report.duplicate_skills.len(),
        report.reclaimable_bytes,
        report.dead_config_refs.len()
    );
    for l in &report.dangling_links {
        println!("  [断链] [{}] {} -> {}", l.agent, l.path, l.target);
    }
    for d in &report.duplicate_skills {
        println!(
            "  [重复] {} ({} B): {} == {}",
            d.skill_name, d.reclaimable_bytes, d.duplicate_path, d.canonical_path
        );
    }
    for r in &report.dead_config_refs {
        println!(
            "  [死路径] [{}] {} ({}) -> {}",
            r.config_agent, r.config_path, r.key_hint, r.missing_path
        );
    }
    Ok(())
}

fn cmd_clean_in_app(
    query: &str,
    categories: Option<&str>,
    skip_cache_backup: bool,
    confirm: bool,
    as_json: bool,
) -> Result<(), String> {
    let catalog = rules::Catalog::baseline();
    let inventory = registry::list_installed(&catalog);
    let app = find_app(&inventory.apps, query)?;
    if confirm {
        require_exact(app, query)?;
    }
    let (scan_res, preview_opt) = workflow::scan_in_app(&inventory, &app.id, 1)?;
    let allowed_cats: Option<std::collections::BTreeSet<String>> = categories.map(|raw| {
        raw.split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    });
    let chosen_items: Vec<_> = scan_res
        .items
        .iter()
        .filter(|i| {
            if !i.selectable {
                return false;
            }
            if let Some(cats) = &allowed_cats {
                i.category
                    .as_deref()
                    .is_some_and(|c| cats.contains(&c.to_ascii_lowercase()))
            } else {
                matches!(i.category.as_deref(), Some("cache" | "runtime"))
            }
        })
        .cloned()
        .collect();

    if !confirm {
        let total_bytes: u64 = chosen_items.iter().map(|i| i.size).sum();
        if as_json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "dryRun": true,
                    "app": app.name,
                    "matchedCount": chosen_items.len(),
                    "totalBytes": total_bytes,
                    "items": chosen_items
                }))
                .map_err(|e| e.to_string())?
            );
        } else {
            println!(
                "[Dry-Run] 应用 {} 匹配 {} 项 ({} B)。未执行清理，如需执行请加 --confirm。",
                app.name,
                chosen_items.len(),
                total_bytes
            );
            for item in &chosen_items {
                println!(
                    "  [{}] {:>10} B | {} | {}",
                    item.category.as_deref().unwrap_or("-"),
                    item.size,
                    item.owner,
                    item.path
                );
            }
        }
        return Ok(());
    }

    let preview = preview_opt.ok_or("当前应用没有可执行清理的项目或备份目录不可用。")?;
    if chosen_items.is_empty() {
        return Err("所选分类下没有可清理项。".into());
    }
    let backup_dir = preview.backup_dir.clone();
    let mut direct_caches = Vec::new();
    let mut archived_items = Vec::new();
    for item in chosen_items {
        let is_cache = matches!(item.category.as_deref(), Some("cache" | "runtime"));
        if skip_cache_backup && is_cache && item.action_kind.as_deref() != Some("sqlite_delete") {
            direct_caches.push(item);
        } else {
            archived_items.push(item);
        }
    }

    let mut cleaned_items = 0usize;
    let mut cleaned_files = 0u64;
    let mut freed_bytes = 0u64;
    let mut backup_zip: Option<String> = None;

    if !archived_items.is_empty() {
        let mut plan_items = archived_items;
        let plan = clean::Plan::capture_multi(
            1,
            &preview.app_id,
            &preview.app_name,
            &preview.profile,
            backup_dir.clone(),
            &mut plan_items,
        )
        .map_err(|e| e.to_string())?;
        let all_ids = plan.all_group_ids();
        let control = transfer::Control::default();
        let mut progress = control.begin(1, |_| {});
        let res = clean::run_checked(&plan, &all_ids, &mut progress, || Ok(()));
        if !res.ok {
            let msg = res
                .failure
                .map(|f| format!("{}: {}", f.message, f.detail))
                .unwrap_or_else(|| "清理失败".into());
            return Err(msg);
        }
        cleaned_items += res.cleaned_items;
        cleaned_files += res.cleaned_files;
        freed_bytes += res.freed_bytes;
        backup_zip = res.backup.map(|b| b.zip_path);
    }

    if !direct_caches.is_empty() {
        let control = transfer::Control::default();
        let mut progress = control.begin(2, |_| {});
        let res = clean::delete_paths_without_backup(&direct_caches, &backup_dir, &mut progress);
        if !res.ok {
            let msg = res
                .failure
                .map(|f| format!("{}: {}", f.message, f.detail))
                .unwrap_or_else(|| "缓存清理失败".into());
            return Err(msg);
        }
        cleaned_items += res.cleaned_items;
        cleaned_files += res.cleaned_files;
        freed_bytes += res.freed_bytes;
    }

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": true,
                "app": app.name,
                "cleanedItems": cleaned_items,
                "cleanedFiles": cleaned_files,
                "freedBytes": freed_bytes,
                "backupZip": backup_zip
            }))
            .map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "应用内清理完成（{}）：处理 {} 项，清理 {} 个文件，释放 {} B{}",
            app.name,
            cleaned_items,
            cleaned_files,
            freed_bytes,
            backup_zip
                .as_deref()
                .map(|z| format!("\n归档 ZIP: {z}"))
                .unwrap_or_default()
        );
    }
    Ok(())
}

fn cmd_scan_in_app(query: &str, as_json: bool) -> Result<(), String> {
    let catalog = rules::Catalog::baseline();
    let inventory = registry::list_installed(&catalog);
    let app = find_app(&inventory.apps, query)?;
    let (scan_res, _preview) = workflow::scan_in_app(&inventory, &app.id, 1)?;
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&scan_res).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!("应用: {} ({})", app.name, app.id);
    println!(
        "AI Profile: {}  Data Profile: {}  发现内部资产: {} 项",
        app.ai_profile.as_deref().unwrap_or("-"),
        app.data_profile.as_deref().unwrap_or("-"),
        scan_res.items.len()
    );
    if let Some(notice) = &scan_res.notice {
        println!("提示: {notice}");
    }
    for item in &scan_res.items {
        let cat = item.category.as_deref().unwrap_or("-");
        let tag = match item.lineage_tag.as_deref() {
            Some("copied") => "[拷贝]",
            Some("copied_modified") => "[已改]",
            Some("orphan_residue") => "[残留]",
            Some("symlink") => "[软链]",
            _ => "      ",
        };
        let mark = if item.default_selected { "*" } else { " " };
        let src = item
            .lineage_source
            .as_deref()
            .map(|s| format!(" <- {s}"))
            .unwrap_or_default();
        println!(
            "  [{mark}] {:<18} {} {:>5} 文件 {:>10} B | {}{}{}",
            cat, tag, item.file_count, item.size, item.owner, src,
            match (&item.title, &item.subtitle) {
                (Some(t), Some(sub)) => format!(" | {t} ({sub}) | {}", item.path),
                (Some(t), None) => format!(" | {t} | {}", item.path),
                _ => format!(" | {}", item.path),
            }
        );
    }
    Ok(())
}

fn cmd_export_sessions(query: &str, out_path: &Path, stop_first: bool) -> Result<(), String> {
    let catalog = rules::Catalog::baseline();
    let inventory = registry::list_installed(&catalog);
    let app = find_app(&inventory.apps, query)?;
    require_exact(app, query)?;
    #[cfg(not(target_os = "macos"))]
    let _ = stop_first;
    #[cfg(target_os = "macos")]
    if stop_first {
        if let Install::MacApp {
            bundle_id,
            app_path,
        } = &app.install
        {
            println!("正在停止 {} 的进程与后台 launchd 任务以保证库一致性…", app.name);
            ai_cleaner_lib::macos::process::stop_app_ecosystem(bundle_id, app_path)?;
        }
    }
    let cfg = config::load();
    let mut scan_res = leftovers::backup_preview(app, &cfg);
    let profile = app
        .local_backup_profile()
        .or(app.ai_profile.as_deref())
        .unwrap_or("app");
    let dest_dir = out_path
        .parent()
        .ok_or("无效的导出 ZIP 路径。")?
        .to_path_buf();
    let plan = clean::Plan::capture_multi(
        1,
        &app.id,
        &app.name,
        profile,
        dest_dir,
        &mut scan_res.items,
    )
    .map_err(|e| format!("构建会话导出计划失败：{e}"))?;
    let selected = plan.all_group_ids();
    let control = transfer::Control::default();
    let mut progress = control.begin(1, |_| {});
    let info = clean::export_selected_zip(&plan, &selected, out_path, &mut progress)
        .map_err(|e| format!("导出或校验失败：{e}"))?;
    println!("会话归档导出并校验成功：");
    println!("  路径: {}", info.zip_path);
    println!("  文件数: {} 个", info.zip_entries);
    println!("  ZIP 大小: {} bytes", info.zip_size);
    Ok(())
}

fn cmd_uninstall_and_clean(args: &[String]) -> Result<(), String> {
    let mut dry_run = false;
    let mut confirm = false;
    let mut json = false;
    let mut queries = Vec::new();
    let mut expected = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--dry-run" if !dry_run => dry_run = true,
            "--confirm" if !confirm => confirm = true,
            "--json" if !json => json = true,
            "--plan-token" if expected.is_none() => {
                expected = Some(it.next().ok_or("缺少预览令牌。")?);
            }
            q if !q.starts_with('-') && !q.trim().is_empty() => queries.push(q),
            _ => return Err(format!("未知或重复的参数：{arg}")),
        }
    }
    if queries.is_empty()
        || dry_run == confirm
        || (expected.is_some() && (!confirm || queries.len() != 1))
    {
        return Err(
            "请指定应用，并且仅选择 --dry-run 或 --confirm。--plan-token 仅用于单个应用确认。"
                .into(),
        );
    }
    #[cfg(windows)]
    {
        let inv = registry::list_installed(&rules::Catalog::baseline());
        let mut selected = Vec::new();
        for q in queries {
            let app = find_app(&inv.apps, q)?;
            require_exact(app, q)?;
            if !matches!(
                app.install,
                ai_cleaner_lib::model::Install::Managed { .. }
                    | ai_cleaner_lib::model::Install::Npm { .. }
            ) {
                return Err(
                    "此入口仅支持已识别的托管命令行包。其他 Windows 应用请使用桌面端。".into(),
                );
            }
            if selected.iter().any(|a: &&AppEntry| a.id == app.id) {
                return Err("同一安装不能重复指定。".into());
            }
            if confirm
                && (!app.can_uninstall
                    || !inv.complete
                    || expected.is_some_and(|t| t != &app.action_token))
            {
                return Err("清单不完整，管理器未确认或预览已变化。未执行卸载。".into());
            }
            selected.push(app);
        }
        let mut reports = vec![];
        for app in selected {
            if confirm {
                ai_cleaner_lib::uninstall_managed_cli(app)?;
            }
            let ready = app.can_uninstall && inv.complete;
            let row = serde_json::json!({"appId":app.id,"source":app.install_type,"location":app.install_location,
                "planToken":app.action_token,"canUninstall":ready,"dryRun":dry_run,"uninstalled":confirm,"sharedDataRetained":true});
            if !json {
                println!(
                    "{} | {} | {} | 保留用户配置和共享数据",
                    app.install_type,
                    app.install_location,
                    if confirm {
                        "已卸载"
                    } else if ready {
                        "可经包管理器卸载"
                    } else {
                        "只读，未核实管理器或安装范围"
                    }
                );
            }
            reports.push(row);
        }
        if json {
            println!("{}", serde_json::json!({"ok":true,"reports":reports}));
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = json;
        Err("此平台尚未提供一键卸载。".into())
    }
    #[cfg(target_os = "macos")]
    {
        use ai_cleaner_lib::macos::{apps, oneclick, process};
        let inventory = registry::list_installed(&rules::Catalog::baseline());
        let mut batch = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        // Resolve the entire batch before the first mutation.
        for q in queries {
            let app = find_app(&inventory.apps, q)?;
            require_exact(app, q)?;
            let Install::MacApp { bundle_id, .. } = &app.install else {
                return Err("只支持已核实的桌面应用。".into());
            };
            if !app.can_uninstall || !inventory.checked_source(&app.install) || !ids.insert(&app.id)
            {
                return Err(format!("应用受保护、来源不完整或重复：{}", app.name));
            }
            let plan = if apps::bundle_only(bundle_id) {
                if expected.is_some() {
                    return Err("仅移动至废纸篓的应用不接受预览令牌。".into());
                }
                None
            } else {
                let p = oneclick::inspect(app, &inventory)?;
                if confirm {
                    if let Some(reason) = &p.blocked {
                        return Err(reason.clone());
                    }
                    if expected.is_some_and(|t| t != &p.token) {
                        return Err("预览已变化，请重新核对共享状态。".into());
                    }
                }
                Some(p)
            };
            batch.push((app, plan));
        }
        let mut reports = Vec::new();
        let mut failed = None;
        for (app, plan) in batch {
            let result: Result<serde_json::Value, String> = if dry_run {
                Ok(
                    serde_json::json!({"appId": app.id, "dryRun":true,"trashOnly":plan.is_none(),"plan":plan}),
                )
            } else if let Some(p) = plan {
                let control = transfer::Control::default();
                let mut progress = control.begin(1, |_| {});
                oneclick::execute(app, &p.token, &mut progress).map(|r| {
                    if !r.warnings.is_empty() {
                        failed = Some("部分残留未移除，详见报告。".to_owned());
                    }
                    serde_json::json!({"appId": app.id,"uninstalled":true,"receipt":r})
                })
            } else {
                let _lock = ai_cleaner_lib::operation_lock()?;
                let now = registry::list_installed(&rules::Catalog::baseline());
                let fresh = workflow::confirm(&now, &app.id, &app.action_token)?;
                process::uninstall_mac_app(&fresh).map(
                    |_| serde_json::json!({"appId":app.id,"uninstalled":true,"trashOnly":true}),
                )
            };
            match result {
                Ok(row) => reports.push(row),
                Err(e) => {
                    reports.push(serde_json::json!({"appId":app.id,"error":e}));
                    failed = Some(e);
                }
            }
            if failed.is_some() {
                break;
            }
        }
        if json {
            println!(
                "{}",
                serde_json::json!({"reports":reports,"ok":failed.is_none()})
            );
        } else {
            for row in reports {
                println!(
                    "{}  {}",
                    row["appId"].as_str().unwrap_or(""),
                    if dry_run {
                        "只读预览"
                    } else if row["uninstalled"] == true {
                        "已卸载"
                    } else {
                        "未完成"
                    }
                );
                if row["trashOnly"] == true {
                    println!("仅移至废纸篓，保留用户数据。");
                }
                if let Some(entries) = row["plan"]["entries"].as_array() {
                    for item in entries {
                        println!(
                            "  {} | {} | {}",
                            item["kind"].as_str().unwrap_or(""),
                            item["path"].as_str().unwrap_or(""),
                            item["reason"].as_str().unwrap_or("")
                        );
                    }
                    if let Some(why) = row["plan"]["blocked"].as_str() {
                        println!("阻止卸载：{why}");
                    }
                }
                if let Some(dir) = row["receipt"]["quarantine"].as_str() {
                    let r = &row["receipt"];
                    println!(
                        "隔离 {} 项，已清理 {} 个文件，保留 {} 项。隔离位置：{dir}",
                        r["isolated"],
                        r["cleanedFiles"],
                        r["retained"].as_array().map_or(0, Vec::len)
                    );
                    if let Some(path) = r["backup"]["zipPath"].as_str() {
                        println!("已验证归档：{path}");
                    }
                    for v in r["retained"].as_array().into_iter().flatten() {
                        println!("  保留 {}：{}", v[0], v[1]);
                    }
                    for v in r["warnings"].as_array().into_iter().flatten() {
                        println!("  未能移除：{v}");
                    }
                }
            }
        }
        failed.map_or(Ok(()), Err)
    }
}

#[cfg(target_os = "macos")]
fn checked_cleanup(
    scan: ai_cleaner_lib::model::ScanResult,
    mut preview: Option<workflow::Preview>,
) -> Result<Option<clean::Plan>, String> {
    if let Some(plan) = preview.as_ref() {
        let id = plan.id();
        return workflow::Preview::take(&mut preview, id, workflow::Purpose::Cleanup).map(Some);
    }
    if let Some(reason) = scan.notice {
        return Err(format!("未执行残留清理：{reason}"));
    }
    if scan.items.is_empty() {
        println!("未发现可识别的残留，无需清理。");
    } else if scan.items.iter().all(|i| !i.selectable) {
        println!("仅有 {} 项受保护或只读数据，已全部保留。", scan.items.len());
    } else {
        return Err("未生成清理计划，已保留文件。".into());
    }
    Ok(None)
}

fn cmd_scan_leftovers(profile: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let app = ai_cleaner_lib::macos::leftovers::synthetic_uninstalled_app(profile)
            .ok_or_else(|| format!("暂不支持离线残留画像：{profile}"))?;
        let cfg = config::load();
        let scan_res = leftovers::scan(&app, &cfg, true);
        println!("残留扫描 ({profile}) 共 {} 项:", scan_res.items.len());
        for item in &scan_res.items {
            let action = item.action_kind.as_deref().unwrap_or("delete");
            println!(
                "  [{:<14}] {:>5} 文件 {:>10} B | {} | {}",
                action, item.file_count, item.size, item.owner, item.path
            );
        }
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = profile;
        Err("scan-leftovers 当前仅支持 macOS。".into())
    }
}

fn cmd_clean_leftovers(profile: &str, confirm: bool) -> Result<(), String> {
    if !confirm {
        return Err("清理残留必须显式传入 --confirm 参数。".into());
    }
    #[cfg(target_os = "macos")]
    {
        let app = ai_cleaner_lib::macos::leftovers::synthetic_uninstalled_app(profile)
            .ok_or_else(|| format!("暂不支持离线残留画像：{profile}"))?;
        let catalog = rules::Catalog::baseline();
        let inventory = registry::list_installed(&catalog);
        if inventory.apps.iter().any(|a| a.id == app.id) {
            return Err(format!("{} 仍在安装中，请先卸载应用本体。", app.name));
        }
        let (scan_res, maybe_preview) = workflow::scan(&inventory, Some(&app), &app.id, 200)?;
        let Some(plan) = checked_cleanup(scan_res, maybe_preview)? else {
            return Ok(());
        };
        let selected = plan.all_group_ids();
        let control = transfer::Control::default();
        let mut progress = control.begin(201, |_| {});
        let result = clean::run_checked(&plan, &selected, &mut progress, || {
            let fresh = registry::list_installed(&catalog);
            if !workflow::can_clean(&fresh, &app.id, &plan.profile)
                || Path::new(&config::checked()?.backup_dir) != plan.dir
            {
                return Err("安装、共享状态或备份目录已变化，中止清理。".into());
            }
            Ok(())
        });
        if !result.ok {
            let msg = result
                .failure
                .as_ref()
                .map(|f| format!("{}: {}", f.message, f.detail))
                .unwrap_or_else(|| "未知错误".into());
            return Err(format!("残留清理失败：{msg}"));
        }
        println!(
            "残留清理完成: 处理 {} 项, 清理文件 {} 个, 移除软链 {} 个",
            result.cleaned_items, result.cleaned_files, result.links_removed
        );
        if let Some(b) = &result.backup {
            println!("归档 ZIP: {}", b.zip_path);
        }
        for f in &result.retained_files {
            println!("  保留未删: {f}");
        }
        if !result.retained_files.is_empty() {
            return Err("部分残留未清理，请核对上述路径。".into());
        }
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = profile;
        Err("clean-leftovers 当前仅支持 macOS。".into())
    }
}

fn cmd_verify(zip_path: &Path) -> Result<(), String> {
    let verified =
        clean::history::verify_standalone_zip(zip_path).map_err(|e| format!("校验失败：{e}"))?;
    println!("校验通过:");
    println!("  文件数: {} 个", verified.files);
    println!("  还原总大小: {} bytes", verified.bytes);
    println!("  来源标识: {}", verified.source_root);
    Ok(())
}

fn cmd_list_backups(as_json: bool) -> Result<(), String> {
    let cfg = config::load();
    let dir = PathBuf::from(&cfg.backup_dir);
    let history = clean::history::list(&dir).map_err(|e| format!("读取归档目录失败：{e}"))?;
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&history).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!("AI Cleaner 自有归档目录: {} (共 {} 份)", history.directory.display(), history.total);
    for rec in &history.records {
        if let Some(problem) = &rec.problem {
            println!("  [异常] {} -> {}", rec.name, problem);
        } else {
            println!(
                "  {} | 应用: {} | 时间: {} | {} 文件 | ZIP {} B | 还原 {} B",
                rec.name, rec.app, rec.created, rec.files, rec.size, rec.expanded_bytes
            );
        }
    }
    Ok(())
}

fn cmd_restore(
    zip_path: &Path,
    out_dir: Option<&Path>,
    only_filter: Option<&str>,
    in_place: bool,
    confirm: bool,
) -> Result<(), String> {
    if in_place && !confirm {
        return Err("原位覆盖恢复 (--in-place) 必须同时传入 --confirm 参数。".into());
    }
    let default_out = config::app_dir().join("Restored");
    let dest = (!in_place).then(|| out_dir.unwrap_or(&default_out));
    let report = clean::history::restore_standalone_zip(zip_path, dest, only_filter, in_place)
        .map_err(|e| format!("恢复失败：{e}"))?;
    println!("归档恢复成功:");
    println!("  归档文件: {}", report.zip_path);
    println!("  应用标识: {} (schema {})", report.app, report.schema);
    println!(
        "  已逐文件校验 SHA-256: {} 个 | 本次恢复: {} 个 ({} bytes)",
        report.verified_files, report.restored_files, report.restored_bytes
    );
    if let Some(dir) = &report.target_dir {
        println!("  安全输出目录: {dir}");
    } else if report.in_place {
        println!("  恢复方式: 已按 manifest originalPath 原位写回");
    }
    if !report.backups_created.is_empty() {
        println!("  原位覆盖前自动防误删备份 ({} 份):", report.backups_created.len());
        for b in &report.backups_created {
            println!("    - {b}");
        }
    }
    Ok(())
}

fn cmd_helper_status() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let st = ai_cleaner_lib::macos::helper::status();
        println!("installed: {}", st.installed);
        println!("authorized: {}", st.authorized);
        println!("version: {}", st.version.as_deref().unwrap_or("-"));
        println!("message: {}", st.message);
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    Err("helper-status 仅支持 macOS。".into())
}

fn cmd_install_helper() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let src = ai_cleaner_lib::macos::helper::default_helper_source()?;
        println!("正在安装并授权 AI Cleaner 特权助手 ({})…", src.display());
        let st = ai_cleaner_lib::macos::helper::install_from_binary(&src)?;
        println!(
            "授权成功: installed={}, authorized={}, version={}",
            st.installed,
            st.authorized,
            st.version.as_deref().unwrap_or("-")
        );
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    Err("install-helper 仅支持 macOS。".into())
}

fn cmd_uninstall_helper() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        ai_cleaner_lib::macos::helper::uninstall()?;
        println!("已卸载 AI Cleaner 特权助手。");
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    Err("uninstall-helper 仅支持 macOS。".into())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
        return Err("缺少子命令。".into());
    }
    match args[0].as_str() {
        "helper-status" if args.len() == 1 => cmd_helper_status(),
        "install-helper" if args.len() == 1 => cmd_install_helper(),
        "uninstall-helper" if args.len() == 1 => cmd_uninstall_helper(),
        "list-apps" => {
            let only_ai = args[1..].iter().any(|a| a == "--ai");
            let as_json = args[1..].iter().any(|a| a == "--json");
            cmd_list_apps(only_ai, as_json)
        }
        "scan-models" => {
            let as_json = args[1..].iter().any(|a| a == "--json");
            cmd_scan_models(as_json)
        }
        "scan-shared" => {
            let as_json = args[1..].iter().any(|a| a == "--json");
            cmd_scan_shared(as_json)
        }
        "scan" if args.len() == 2 => cmd_scan(&args[1]),
        "scan-in-app" if args.len() >= 2 => {
            let as_json = args[2..].iter().any(|a| a == "--json");
            cmd_scan_in_app(&args[1], as_json)
        }
        "clean-in-app" => {
            if args.len() < 2 {
                usage();
                return Err("缺少应用名称。".into());
            }
            let query = &args[1];
            let mut categories: Option<String> = None;
            let mut skip_cache_backup = false;
            let mut confirm = false;
            let mut as_json = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--categories" => {
                        i += 1;
                        categories = Some(args.get(i).ok_or("--categories 需要分类列表。")?.clone());
                    }
                    "--skip-cache-backup" => skip_cache_backup = true,
                    "--confirm" => confirm = true,
                    "--json" => as_json = true,
                    other => return Err(format!("未知参数：{other}")),
                }
                i += 1;
            }
            cmd_clean_in_app(query, categories.as_deref(), skip_cache_backup, confirm, as_json)
        }
        "scan-leftovers" if args.len() == 2 => cmd_scan_leftovers(&args[1]),
        "clean-leftovers" => {
            if args.len() < 2 {
                usage();
                return Err("缺少应用画像名。".into());
            }
            let confirm = args[2..].iter().any(|a| a == "--confirm");
            cmd_clean_leftovers(&args[1], confirm)
        }
        "export-sessions" => {
            if args.len() < 2 {
                usage();
                return Err("缺少应用名称。".into());
            }
            let query = &args[1];
            let mut out: Option<PathBuf> = None;
            let mut stop_first = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--out" => {
                        i += 1;
                        let p = args.get(i).ok_or("--out 需要路径参数。")?;
                        out = Some(PathBuf::from(p));
                    }
                    "--stop-first" => stop_first = true,
                    other => return Err(format!("未知参数：{other}")),
                }
                i += 1;
            }
            let out_path = out.ok_or("请使用 --out 指定导出 ZIP 路径。")?;
            cmd_export_sessions(query, &out_path, stop_first)
        }
        "uninstall-and-clean" => cmd_uninstall_and_clean(&args[1..]),
        "audit" => {
            let as_json = args[1..].iter().any(|a| a == "--json");
            cmd_audit(as_json)
        }
        "list-backups" => {
            let as_json = args[1..].iter().any(|a| a == "--json");
            cmd_list_backups(as_json)
        }
        "mcp" if args.len() == 1 => mcp_server::run_stdio(),
        "verify" if args.len() == 2 => cmd_verify(Path::new(&args[1])),
        "restore" => {
            if args.len() < 2 {
                usage();
                return Err("缺少归档 ZIP 路径。".into());
            }
            let zip_path = PathBuf::from(&args[1]);
            let mut out_dir: Option<PathBuf> = None;
            let mut only_filter: Option<String> = None;
            let mut in_place = false;
            let mut confirm = false;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--out" => {
                        i += 1;
                        let p = args.get(i).ok_or("--out 需要目录路径参数。")?;
                        out_dir = Some(PathBuf::from(p));
                    }
                    "--only" => {
                        i += 1;
                        let f = args.get(i).ok_or("--only 需要过滤关键词。")?;
                        only_filter = Some(f.clone());
                    }
                    "--in-place" => in_place = true,
                    "--confirm" => confirm = true,
                    other => return Err(format!("未知参数：{other}")),
                }
                i += 1;
            }
            cmd_restore(&zip_path, out_dir.as_deref(), only_filter.as_deref(), in_place, confirm)
        }
        _ => {
            usage();
            Err("命令参数无效。".into())
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("错误: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_cleaner_lib::model::Install;

    fn sample(name: &str, bid: &str) -> AppEntry {
        AppEntry {
            id: format!("macapp|{bid}"),
            name: name.into(),
            publisher: String::new(),
            version: String::new(),
            install_date: String::new(),
            size_kb: 0,
            install_location: format!("/Applications/{name}.app"),
            install_type: "macOS".into(),
            uninstall_string: String::new(),
            icon_source: None,
            action_token: String::new(),
            backup_profile: None,
            ai_profile: None,
            kind: "app".into(),
            has_npm: false,
            can_uninstall: true,
            install: Install::Other,
            data_profile: None,
        }
    }

    #[test]
    fn short_queries_do_not_target_another_application_after_uninstall() {
        let list = [
            sample("OBS Studio", "com.obsproject.obs-studio"),
            sample("Obsidian", "md.obsidian"),
        ];
        let obs = find_app(&list, "OBS").unwrap();
        assert_eq!(obs.name, "OBS Studio");
        assert!(require_exact(obs, "OBS").is_err());
        assert!(require_exact(obs, &obs.id).is_ok());
        assert!(find_app(&list[1..], "OBS").is_err());
        assert!(find_app(&list[1..], "").is_err());
    }

    #[test]
    fn word_match_beats_substrings_but_never_confirms_a_write() {
        let list = [
            sample("DBeaver Community", "org.jkiss"),
            sample("Unity Hub", "com.unity3d.unityhub"),
        ];
        let hub = find_app(&list, "Unity").unwrap();
        assert_eq!(hub.name, "Unity Hub");
        assert!(require_exact(hub, "Unity").is_err());
        assert!(require_exact(hub, "Unity Hub").is_ok());
    }
}
