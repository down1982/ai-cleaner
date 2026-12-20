use ai_cleaner_lib::{
    audit, clean, config, leftovers,
    model::AppEntry,
    registry, rules, transfer, workflow,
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
         \tai-cleaner-cli audit [--json]\n\
         \tai-cleaner-cli scan <app-query>\n\
         \tai-cleaner-cli scan-in-app <app-query>\n\
         \tai-cleaner-cli scan-leftovers <profile>\n\
         \tai-cleaner-cli clean-leftovers <profile> --confirm\n\
         \tai-cleaner-cli export-sessions <app-query> --out <zip-path> [--stop-first]\n\
         \tai-cleaner-cli uninstall-and-clean <app-query> --confirm\n\
         \tai-cleaner-cli list-backups\n\
         \tai-cleaner-cli verify <zip-path>\n\
         \tai-cleaner-cli restore <zip-path> [--out <dir>] [--only <filter>] [--in-place --confirm]"
    );
}

fn find_app<'a>(apps: &'a [AppEntry], query: &str) -> Result<&'a AppEntry, String> {
    let q = query.trim().to_ascii_lowercase();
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

fn cmd_scan_in_app(query: &str) -> Result<(), String> {
    let catalog = rules::Catalog::baseline();
    let inventory = registry::list_installed(&catalog);
    let app = find_app(&inventory.apps, query)?;
    let (scan_res, _preview) = workflow::scan_in_app(&inventory, &app.id, 1)?;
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

fn cmd_uninstall_and_clean(query: &str, confirm: bool) -> Result<(), String> {
    if !confirm {
        return Err("真实卸载并清理必须显式传入 --confirm 参数。".into());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = query;
        return Err("uninstall-and-clean CLI 当前仅支持 macOS 应用。".into());
    }
    #[cfg(target_os = "macos")]
    {
        let catalog = rules::Catalog::baseline();
        let inventory = registry::list_installed(&catalog);
        let app = find_app(&inventory.apps, query)?.clone();
        if !app.can_uninstall {
            return Err(format!("{} 不可卸载。", app.name));
        }

        println!("1. 正在停止并卸载应用本体: {} ({})", app.name, app.install_location);
        ai_cleaner_lib::macos::process::uninstall_mac_app(&app)?;

        let post_inventory = registry::list_installed(&catalog);
        if post_inventory.apps.iter().any(|entry| entry.id == app.id) {
            return Err("卸载后仍检测到应用本体存在，已停止后续清理。".into());
        }
        println!("   已确认应用本体及进程/launchd 全部移除。");

        let cfg = config::checked()?;
        println!("2. 正在扫描全部残留与注入组件，归档目标: {}", cfg.backup_dir);
        let (scan_res, maybe_preview) =
            workflow::scan(&post_inventory, Some(&app), &app.id, 100)?;
        if let Some(notice) = &scan_res.notice {
            println!("   提示: {notice}");
        }
        let _preview = maybe_preview.ok_or("未能生成多目录归档与清理计划。")?;

        let backup_dir = PathBuf::from(&cfg.backup_dir);
        let mut items = scan_res.items;
        let profile = app
            .data_profile
            .as_deref()
            .or(app.ai_profile.as_deref())
            .unwrap_or("app");
        let plan = clean::Plan::capture_multi(
            101,
            &app.id,
            &app.name,
            profile,
            backup_dir,
            &mut items,
        )
        .map_err(|e| format!("构建归档清理计划失败：{e}"))?;
        let selected = plan.all_group_ids();

        println!("3. 正在归档至 AI Cleaner 自有目录、逐文件校验 SHA-256 并执行清理…");
        let control = transfer::Control::default();
        let mut progress = control.begin(101, |p| {
            if p.done == p.total && p.total > 0 {
                println!("   阶段 [{}] 完成 ({}/{})", p.phase, p.done, p.total);
            }
        });
        let result = clean::run_checked(&plan, &selected, &mut progress, || {
            let fresh = registry::list_installed(&catalog);
            if fresh.apps.iter().any(|entry| entry.id == app.id) {
                return Err("复核时发现应用被重新安装，已中止清理。".into());
            }
            Ok(())
        });
        if !result.ok {
            let msg = result
                .failure
                .as_ref()
                .map(|f| format!("{}: {}", f.message, f.detail))
                .unwrap_or_else(|| "未知错误".into());
            return Err(format!("清理未完成：{msg}"));
        }

        println!("\n=== 卸载与归档清理报告 ===");
        if let Some(b) = &result.backup {
            println!("归档 ZIP (AI Cleaner 自有目录): {}", b.zip_path);
            println!("归档条目数: {} 个, ZIP 大小: {} bytes", b.zip_entries, b.zip_size);
        }
        println!(
            "已处理项目: {} 项 | 已清理文件: {} 个 | 已移除软链: {} 个 | 释放空间: {} bytes",
            result.cleaned_items, result.cleaned_files, result.links_removed, result.freed_bytes
        );
        println!("受保护/只读保留项数量: {}", result.read_only_count);
        if !result.retained_files.is_empty() {
            println!("未删除保留文件 ({}):", result.retained_files.len());
            for f in &result.retained_files {
                println!("  - {f} (若为系统目录软链可执行: sudo rm -f '{f}')");
            }
        }
        Ok(())
    }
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
        let cfg = config::checked()?;
        let (scan_res, maybe_preview) = workflow::scan(&inventory, Some(&app), &app.id, 200)?;
        let _ = maybe_preview.ok_or("未找到可清理的残留项目。")?;
        let mut items = scan_res.items;
        let plan = clean::Plan::capture_multi(
            201,
            &app.id,
            &app.name,
            profile,
            PathBuf::from(&cfg.backup_dir),
            &mut items,
        )
        .map_err(|e| format!("构建残留清理计划失败：{e}"))?;
        let selected = plan.all_group_ids();
        let control = transfer::Control::default();
        let mut progress = control.begin(201, |_| {});
        let result = clean::run_checked(&plan, &selected, &mut progress, || {
            let fresh = registry::list_installed(&catalog);
            if fresh.apps.iter().any(|a| a.id == app.id) {
                return Err("检测到应用已重装，中止清理。".into());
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
            println!("  保留未删: {f} (若为系统目录软链可执行: sudo rm -f '{f}')");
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

fn cmd_list_backups() -> Result<(), String> {
    let cfg = config::load();
    let dir = PathBuf::from(&cfg.backup_dir);
    let history = clean::history::list(&dir).map_err(|e| format!("读取归档目录失败：{e}"))?;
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
        "scan" if args.len() == 2 => cmd_scan(&args[1]),
        "scan-in-app" if args.len() == 2 => cmd_scan_in_app(&args[1]),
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
        "uninstall-and-clean" => {
            if args.len() < 2 {
                usage();
                return Err("缺少应用名称。".into());
            }
            let confirm = args[2..].iter().any(|a| a == "--confirm");
            cmd_uninstall_and_clean(&args[1], confirm)
        }
        "audit" => {
            let as_json = args[1..].iter().any(|a| a == "--json");
            cmd_audit(as_json)
        }
        "list-backups" if args.len() == 1 => cmd_list_backups(),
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
