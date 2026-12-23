pub mod audit;
pub mod clean;
pub mod export_md;
pub mod mcp_server;
pub mod models;
pub mod shared_layer;
#[cfg(windows)]
mod cli;
mod client;
pub mod config;
mod folders;
pub mod leftovers;
pub mod lineage;
pub mod metadata;
pub mod linux_apps;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod model;
#[cfg(windows)]
mod msix;
mod npm;
pub mod platform;
pub mod registry;
pub mod rules;
pub mod sqlite_sessions;
pub mod system;
#[cfg(test)]
mod tests;
pub mod transfer;
pub mod util;
pub mod workflow;

use config::Config;
use model::{
    AppEntry, BackupInfo, CleanRequest, CleanResult, Install, ScanResult, UninstallResult,
};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
#[cfg(unix)]
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{Emitter, State};
use workflow::{Preview, Purpose};

const BUSY: &str = "正在处理上一项操作，请完成后重试。";

#[cfg(windows)]
pub fn uninstall_managed_cli(app: &AppEntry) -> Result<(), String> {
    let _lock = operation_lock()?;
    if matches!(&app.install, Install::Npm { .. }) {
        let inventory = registry::list_installed(&rules::Catalog::baseline());
        let current = workflow::confirm(&inventory, &app.id, &app.action_token)?;
        let Install::Npm {
            node,
            cli,
            prefix,
            package,
        } = &current.install
        else {
            return Err("安装来源已变化。".into());
        };
        if !inventory.complete || !current.can_uninstall {
            return Err("无法确认 npm 安装范围。".into());
        }
        npm::uninstall(node, cli, prefix, package)?;
    } else {
        cli::managers::remove(app)?;
    }
    let after = registry::list_installed(&rules::Catalog::baseline());
    if !after.complete || after.apps.iter().any(|a| a.id == app.id) {
        return Err("未确认该管理器中的安装已经移除。".into());
    }
    Ok(())
}

#[derive(Default)]
struct Session {
    preview: Option<Preview>,
    in_app_preview: Option<workflow::InAppPreview>,
    removed: HashMap<String, AppEntry>,
    restored: Option<PathBuf>,
    folders: folders::Choices,
    latest: Option<client::Release>,
    download: Option<PathBuf>,
}

struct Backend {
    startup: Mutex<Option<registry::Scan>>,
    session: Mutex<Session>,
    icons: Mutex<HashMap<String, String>>,
    next_id: AtomicU64,
    updates: Option<rules::Updates>,
    refresh: Mutex<()>,
    transfer: transfer::Control,
}

impl Backend {
    fn new() -> Self {
        Self {
            startup: Mutex::new(Some(registry::Scan::start())),
            session: Mutex::new(Session::default()),
            icons: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            updates: rules::Updates::configured(),
            refresh: Mutex::new(()),
            transfer: transfer::Control::default(),
        }
    }

    fn transfer(&self, window: tauri::Window) -> transfer::Transfer<'_> {
        self.transfer.begin(
            self.next_id.fetch_add(1, Ordering::Relaxed),
            move |progress| {
                let _ = window.emit("transfer-progress", progress);
            },
        )
    }

    fn begin(&self) -> Result<MutexGuard<'_, Session>, String> {
        self.session.try_lock().map_err(|_| BUSY.into())
    }

    // OS releases the lock if a second instance crashes. An old lock file is harmless.
    fn writer(&self) -> Result<File, String> {
        operation_lock()
    }
}

// Share one process lock between the desktop and CLI before touching a bundle.
pub fn operation_lock() -> Result<File, String> {
    let dir = config::app_dir();
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        let home = util::home_dir();
        if home == Path::new("/")
            || home.metadata().map(|m| m.uid()).ok() != Some(unsafe { libc::getuid() })
            || dir
                .ancestors()
                .any(|p| p.exists() && p.canonicalize().as_deref().ok() != Some(p))
        {
            return Err("无法确认当前账户的本机操作目录。".into());
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法访问设置目录。{e}"))?;
    let mut opts = OpenOptions::new();
    opts.create(true).truncate(false).write(true);
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .mode(0o600);
    }
    #[cfg(windows)]
    opts.share_mode(0);
    let file = opts
        .open(dir.join("operation.lock"))
        .map_err(|e| format!("无法独占操作，请关闭其他正在操作的 AI Cleaner 窗口后重试。{e}"))?;
    #[cfg(unix)]
    {
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            return Err("无法独占操作，请关闭其他正在操作的 AI Cleaner 窗口后重试。".into());
        }
    }
    Ok(file)
}

impl Backend {
    fn catalog(&self) -> rules::Catalog {
        self.updates
            .as_ref()
            .map(|u| u.offline().0)
            .unwrap_or_else(rules::Catalog::baseline)
    }

    fn inventory(&self) -> registry::Inventory {
        registry::list_installed(&self.catalog())
    }

    fn remember_icons(&self, apps: &[AppEntry]) {
        if let Ok(mut icons) = self.icons.lock() {
            if icons.len() > 8000 {
                icons.clear();
            }
            for app in apps {
                if let Some(source) = app.icon_source.as_ref() {
                    let spec = if matches!(app.install, Install::Msix { .. }) {
                        format!(r"shell:AppsFolder\{source}")
                    } else {
                        source.clone()
                    };
                    icons.insert(app.id.clone(), spec);
                }
            }
        }
    }

    fn start_rule_worker(self: &Arc<Self>, handle: tauri::AppHandle) {
        if self.updates.is_none() {
            return;
        }
        let background = self.clone();
        std::thread::spawn(move || loop {
            if config::load().auto_update_rules {
                let before = background.catalog();
                if let Ok(Some(_)) = background.refresh_rules() {
                    // Renewals and a first download identical to the baseline only change the status bar.
                    let _ = handle.emit("rules-updated", background.catalog() != before);
                }
            }
            std::thread::sleep(Duration::from_secs(3600));
        });
    }

    fn refresh_rules(&self) -> Result<Option<u64>, String> {
        let _guard = self
            .refresh
            .try_lock()
            .map_err(|_| "正在检查规则，请稍后重试。")?;
        self.updates.as_ref().ok_or("未配置规则服务。")?.refresh()
    }
}

#[tauri::command(async)]
fn list_inventory(
    preview: tauri::ipc::Channel<Vec<AppEntry>>,
    show_preview: bool,
    handle: tauri::AppHandle,
    state: State<'_, Arc<Backend>>,
) -> registry::Inventory {
    let prepared = state.startup.lock().ok().and_then(|mut slot| slot.take());
    let first = prepared.is_some();
    let scan = prepared.unwrap_or_else(registry::Scan::start);
    let inventory = scan.finish(
        &state.catalog(),
        show_preview.then_some(|apps: Vec<AppEntry>| {
            state.remember_icons(&apps);
            let _ = preview.send(apps);
        }),
    );
    state.remember_icons(&inventory.apps);
    if let Ok(mut session) = state.session.try_lock() {
        for app in &inventory.apps {
            session.removed.remove(&app.id);
        }
    }
    // Network activity cannot hold up the first local list.
    if first {
        state.inner().start_rule_worker(handle);
    }
    inventory
}

#[tauri::command(async)]
fn list_apps(state: State<'_, Arc<Backend>>) -> Vec<AppEntry> {
    let inventory = state.inventory();
    state.remember_icons(&inventory.apps);
    inventory.apps
}

#[tauri::command(async)]
fn app_icons(ids: Vec<String>, state: State<'_, Arc<Backend>>) -> HashMap<String, String> {
    let Ok(sources) = state.icons.lock() else {
        return HashMap::new();
    };
    let batch: Vec<_> = ids
        .into_iter()
        .take(32)
        .filter_map(|id| Some((id.clone(), sources.get(&id)?.clone())))
        .collect();
    drop(sources);
    platform::icons(batch)
}

#[tauri::command(async)]
fn prepare_backup(
    app_id: String,
    action_token: String,
    state: State<'_, Arc<Backend>>,
) -> Result<ScanResult, String> {
    let mut session = state.begin()?;
    session.preview = None;
    let app = workflow::confirm(&state.inventory(), &app_id, &action_token)?;
    let (result, preview) = workflow::backup(&app, state.next_id.fetch_add(1, Ordering::Relaxed))?;
    session.preview = Some(preview);
    Ok(result)
}

#[tauri::command]
fn cancel_transfer(id: u64, state: State<'_, Arc<Backend>>) -> bool {
    state.transfer.cancel(id)
}

#[tauri::command(async)]
fn save_backup(
    plan_id: u64,
    window: tauri::Window,
    state: State<'_, Arc<Backend>>,
) -> Result<BackupInfo, String> {
    let mut session = state.begin()?;
    let _writer = state.writer()?;
    let plan = Preview::take(&mut session.preview, plan_id, Purpose::Backup)?;
    clean::save_backup(&plan, &mut state.transfer(window)).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn scan_leftovers(app_id: String, state: State<'_, Arc<Backend>>) -> Result<ScanResult, String> {
    let mut session = state.begin()?;
    session.preview = None;
    let (result, preview) = workflow::scan(
        &state.inventory(),
        session.removed.get(&app_id),
        &app_id,
        state.next_id.fetch_add(1, Ordering::Relaxed),
    )?;
    session.preview = preview;
    session.in_app_preview = None;
    Ok(result)
}

#[tauri::command(async)]
fn scan_in_app(app_id: String, state: State<'_, Arc<Backend>>) -> Result<ScanResult, String> {
    let mut session = state.begin()?;
    session.preview = None;
    session.in_app_preview = None;
    let (result, preview) = workflow::scan_in_app(
        &state.inventory(),
        &app_id,
        state.next_id.fetch_add(1, Ordering::Relaxed),
    )?;
    session.in_app_preview = preview;
    Ok(result)
}

#[tauri::command(async)]
fn clean_in_app(
    request: CleanRequest,
    window: tauri::Window,
    state: State<'_, Arc<Backend>>,
) -> Result<CleanResult, String> {
    let mut session = state.begin()?;
    let _writer = state.writer()?;
    let preview = session
        .in_app_preview
        .as_ref()
        .ok_or("应用内预览已失效，请重新扫描。")?;
    preview.validate(request.plan_id)?;
    let chosen = preview.select_items(&request.item_ids)?;
    let total_selectable = preview.items.iter().filter(|i| i.selectable).count();
    let read_only_count = preview.items.iter().filter(|i| !i.selectable).count();
    let unselected_count = total_selectable.saturating_sub(chosen.len());
    let app_id = preview.app_id.clone();
    let app_name = preview.app_name.clone();
    let profile = preview.profile.clone();
    let backup_dir = preview.backup_dir.clone();
    session.in_app_preview = None;

    let mut to_archive = Vec::new();
    let mut direct_caches = Vec::new();
    for item in chosen {
        let is_fast_cache = request.skip_backup_for_caches
            && matches!(item.category.as_deref(), Some("cache" | "runtime"));
        if is_fast_cache {
            direct_caches.push(item);
        } else {
            to_archive.push(item);
        }
    }

    let mut final_result = CleanResult {
        ok: true,
        cleaned_items: 0,
        cleaned_files: 0,
        freed_bytes: 0,
        links_removed: 0,
        retained_files: Vec::new(),
        backup: None,
        backup_dir: backup_dir.to_string_lossy().into_owned(),
        read_only_count,
        unselected_count,
        failure: None,
    };

    if !to_archive.is_empty() {
        let plan = clean::Plan::capture_multi(
            request.plan_id,
            &app_id,
            &app_name,
            &profile,
            backup_dir.clone(),
            &mut to_archive,
        )
        .map_err(|e| e.to_string())?;
        let all_ids = plan.all_group_ids();
        let archived_res =
            clean::run_checked(&plan, &all_ids, &mut state.transfer(window.clone()), || Ok(()));
        if !archived_res.ok {
            return Ok(archived_res);
        }
        final_result.cleaned_items += archived_res.cleaned_items;
        final_result.cleaned_files += archived_res.cleaned_files;
        final_result.freed_bytes += archived_res.freed_bytes;
        final_result.links_removed += archived_res.links_removed;
        final_result.retained_files.extend(archived_res.retained_files);
        final_result.backup = archived_res.backup;
    }

    if !direct_caches.is_empty() {
        let cache_res = clean::delete_paths_without_backup(
            &direct_caches,
            &backup_dir,
            &mut state.transfer(window),
        );
        final_result.cleaned_items += cache_res.cleaned_items;
        final_result.cleaned_files += cache_res.cleaned_files;
        final_result.freed_bytes += cache_res.freed_bytes;
        final_result.retained_files.extend(cache_res.retained_files);
        if !cache_res.ok {
            final_result.ok = false;
            final_result.failure = cache_res.failure;
        }
    }

    Ok(final_result)
}

#[tauri::command(async)]
fn export_in_app_markdown(
    plan_id: u64,
    item_ids: Vec<String>,
    destination_id: Option<u64>,
    state: State<'_, Arc<Backend>>,
) -> Result<export_md::MarkdownExportReport, String> {
    let mut session = state.begin()?;
    let _writer = state.writer()?;
    let preview = session
        .in_app_preview
        .as_ref()
        .ok_or("预览已失效，请重新扫描。")?;
    preview.validate(plan_id)?;
    let chosen = preview.select_items(&item_ids)?;
    let sessions: Vec<_> = chosen
        .into_iter()
        .filter(|i| i.category.as_deref() == Some("session"))
        .collect();
    if sessions.is_empty() {
        return Err("所选项目中不包含可导出的会话。".into());
    }
    let app_name = preview.app_name.clone();
    let default_parent = preview.backup_dir.clone();
    let target = session.folders.target(destination_id)?;
    let dest_parent = target
        .as_ref()
        .map_or(default_parent.as_path(), |d| d.path.as_path());
    let report = export_md::export_sessions_markdown(&sessions, &app_name, dest_parent)?;
    session.restored = Some(PathBuf::from(&report.output_dir));
    Ok(report)
}

#[tauri::command(async)]
fn discard_preview(plan_id: u64, state: State<'_, Arc<Backend>>) -> Result<(), String> {
    let mut session = state.begin()?;
    if session
        .preview
        .as_ref()
        .is_some_and(|preview| preview.id() == plan_id)
    {
        session.preview = None;
    }
    if session
        .in_app_preview
        .as_ref()
        .is_some_and(|preview| preview.id() == plan_id)
    {
        session.in_app_preview = None;
    }
    Ok(())
}

#[tauri::command(async)]
fn one_click_uninstall(
    app_id: String,
    action_token: String,
    preview_token: Option<String>,
    window: tauri::Window,
    state: State<'_, Arc<Backend>>,
) -> Result<serde_json::Value, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app_id, action_token, preview_token, window, state);
        Err("当前系统使用原生卸载流程。".into())
    }
    #[cfg(target_os = "macos")]
    {
        let mut session = state.begin()?;
        let inventory = state.inventory();
        let app = workflow::confirm(&inventory, &app_id, &action_token)?;
        if let Some(token) = preview_token {
            session.preview = None;
            session.in_app_preview = None;
            let receipt = macos::oneclick::execute(&app, &token, &mut state.transfer(window))?;
            session.restored = Some(receipt.quarantine.clone());
            session.removed.insert(app.id.clone(), app);
            serde_json::to_value(receipt).map_err(|e| e.to_string())
        } else {
            serde_json::to_value(macos::oneclick::inspect(&app, &inventory)?)
                .map_err(|e| e.to_string())
        }
    }
}

#[tauri::command(async)]
#[cfg_attr(all(not(windows), not(target_os = "macos")), allow(unreachable_code))]
fn run_uninstall(
    app_id: String,
    action_token: String,
    state: State<'_, Arc<Backend>>,
) -> Result<UninstallResult, String> {
    let mut session = state.begin()?;
    let _writer = state.writer()?;
    session.preview = None;
    session.removed.remove(&app_id);
    let inventory = state.inventory();
    let app = workflow::confirm(&inventory, &app_id, &action_token)?;
    if !inventory.checked_source(&app.install) {
        return Err("无法完整核对此安装来源，请先刷新软件列表。".into());
    }
    if !app.can_uninstall {
        return Err("此安装实例仅供查看。".into());
    }
    let exit_code = match &app.install {
        #[cfg(windows)]
        Install::Msix { full_name, family } => {
            msix::uninstall(full_name, family)?;
            0
        }
        #[cfg(windows)]
        Install::Npm {
            node,
            cli,
            prefix,
            package,
        } => {
            npm::uninstall(node, cli, prefix, package)?;
            0
        }
        #[cfg(windows)]
        Install::Managed { .. } => {
            cli::managers::remove(&app)?;
            0
        }
        #[cfg(windows)]
        Install::Win32 { .. } => registry::uninstall_win32(&app)?,
        #[cfg(target_os = "macos")]
        Install::MacApp { .. } => macos::process::uninstall_mac_app(&app)?,
        _ => return Err("此安装来源仅供查看。".into()),
    };
    match exit_code {
        0 => {}
        1602 | 1223 => return Err("卸载已取消。".into()),
        1603 => {
            return Err(
                "卸载程序报告失败（1603）。请关闭应用并在 Windows 设置中核对，未进入清理。".into(),
            )
        }
        1641 | 3010 => return Err("请按 Windows 提示重启后刷新清单。".into()),
        code => return Err(format!("卸载程序返回 {code}，请确认卸载状态。")),
    }

    #[cfg(windows)]
    let removed = if matches!(app.install, Install::Win32 { .. }) {
        registry::confirm_win32_removal(&app)
    } else {
        let inventory = state.inventory();
        inventory.checked_source(&app.install)
            && !inventory.apps.iter().any(|entry| entry.id == app.id)
    };
    #[cfg(not(windows))]
    let removed = {
        let inventory = state.inventory();
        inventory.checked_source(&app.install)
            && !inventory.apps.iter().any(|entry| entry.id == app.id)
    };
    if !removed {
        return Err("尚未确认卸载完成。请等待卸载窗口关闭后刷新列表，核对安装状态。".into());
    }
    session.removed.insert(app.id.clone(), app);
    Ok(UninstallResult {
        exit_code,
        command: String::new(),
    })
}

#[tauri::command(async)]
fn clean_items(
    request: CleanRequest,
    window: tauri::Window,
    state: State<'_, Arc<Backend>>,
) -> Result<CleanResult, String> {
    let mut session = state.begin()?;
    let _writer = state.writer()?;
    // Only an explicitly scanned offline profile may clean up an application
    // that was absent before this session. Never take that flag from JS.
    let orphan = session
        .preview
        .as_ref()
        .is_some_and(Preview::is_orphan_cleanup);
    let purpose = if orphan {
        Purpose::OrphanCleanup
    } else {
        Purpose::Cleanup
    };
    let plan = Preview::take(&mut session.preview, request.plan_id, purpose)?;
    let selected = plan.check_selection(&request.item_ids)?;
    if (!orphan && !session.removed.contains_key(&plan.app_id))
        || !workflow::can_clean(&state.inventory(), &plan.app_id, &plan.profile)
    {
        return Err("无法确认卸载状态或发现共享数据。原文件已保留，请重新扫描。".into());
    }
    Ok(clean::run_checked(
        &plan,
        &selected,
        &mut state.transfer(window),
        || {
            if !workflow::can_clean(&state.inventory(), &plan.app_id, &plan.profile)
                || Path::new(&config::checked()?.backup_dir) != plan.dir
            {
                return Err(
                    "核对时发现安装状态、共享数据或备份目录发生变化，原文件已保留。".into(),
                );
            }
            Ok(())
        },
    ))
}

#[tauri::command(async)]
fn choose_backup_folder(
    purpose: folders::Purpose,
    window: tauri::Window,
    state: State<'_, Arc<Backend>>,
) -> Result<Option<folders::Selection>, String> {
    let mut session = state.begin()?;
    #[cfg(windows)]
    let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
    #[cfg(not(windows))]
    let parent = {
        let _ = window;
        0usize
    };
    session.folders.choose(
        parent,
        purpose,
        state.next_id.fetch_add(1, Ordering::Relaxed),
    )
}

#[tauri::command(async)]
fn audit_ecosystem(state: State<'_, Arc<Backend>>) -> Result<audit::AuditReport, String> {
    let _session = state.begin()?;
    let inventory = state.inventory();
    Ok(audit::run_audit(&inventory))
}

#[tauri::command(async)]
fn scan_global_safe_caches(state: State<'_, Arc<Backend>>) -> Result<ScanResult, String> {
    let mut session = state.begin()?;
    let inventory = state.inventory();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed);
    let (result, preview) = audit::scan_global_safe_caches(&inventory, id)?;
    session.preview = None;
    session.in_app_preview = preview;
    Ok(result)
}

#[tauri::command(async)]
fn scan_orphan_profile(
    profile: String,
    state: State<'_, Arc<Backend>>,
) -> Result<ScanResult, String> {
    let mut session = state.begin()?;
    let inventory = state.inventory();
    let id = state.next_id.fetch_add(1, Ordering::Relaxed);
    let (result, preview) = audit::scan_orphan_profile(&inventory, &profile, id)?;
    session.in_app_preview = None;
    session.preview = preview;
    Ok(result)
}

#[tauri::command(async)]
fn scan_local_models(state: State<'_, Arc<Backend>>) -> Result<models::ModelScanReport, String> {
    let _session = state.begin()?;
    Ok(models::scan_local_models())
}

#[tauri::command(async)]
fn delete_local_models(
    paths: Vec<String>,
    state: State<'_, Arc<Backend>>,
) -> Result<models::ModelDeleteReport, String> {
    let _session = state.begin()?;
    let _writer = state.writer()?;
    models::delete_local_models(&paths)
}

#[tauri::command(async)]
fn scan_shared_layer(
    state: State<'_, Arc<Backend>>,
) -> Result<shared_layer::SharedLayerReport, String> {
    let _session = state.begin()?;
    Ok(shared_layer::scan_shared_layer())
}

#[tauri::command(async)]
fn clean_dangling_symlinks(
    paths: Vec<String>,
    state: State<'_, Arc<Backend>>,
) -> Result<shared_layer::SharedFixReport, String> {
    let _session = state.begin()?;
    let _writer = state.writer()?;
    shared_layer::clean_dangling_symlinks(&paths)
}

#[tauri::command(async)]
fn deduplicate_skill_copy(
    duplicate_path: String,
    canonical_path: String,
    state: State<'_, Arc<Backend>>,
) -> Result<shared_layer::SharedFixReport, String> {
    let _session = state.begin()?;
    let _writer = state.writer()?;
    shared_layer::deduplicate_skill_copy(&duplicate_path, &canonical_path)
}

#[tauri::command(async)]
fn list_backups(
    source_id: Option<u64>,
    state: State<'_, Arc<Backend>>,
) -> Result<clean::history::History, String> {
    // Authorized owns the open folder guard. Reading a ZIP must not keep the
    // UI session mutex locked against Back, Close, or the next filter.
    let source = state.begin()?.folders.source(source_id)?;
    clean::history::list(&source.path).map_err(|e| format!("无法读取备份目录。{e}"))
}

#[tauri::command(async)]
fn inspect_backup(
    name: String,
    token: String,
    recover: bool,
    source_id: Option<u64>,
    destination_id: Option<u64>,
    window: tauri::Window,
    state: State<'_, Arc<Backend>>,
) -> Result<clean::history::Verified, String> {
    let mut session = state.begin()?;
    let _writer = if recover { Some(state.writer()?) } else { None };
    let source = session.folders.source(source_id)?;
    let target = session.folders.target(destination_id)?;
    let destination = target
        .as_ref()
        .map_or(source.path.as_path(), |d| d.path.as_path());
    let checked = clean::history::inspect_with_progress(
        &source.path,
        &name,
        &token,
        recover.then_some(destination),
        &mut state.transfer(window),
    )
    .map_err(|e| {
        if e.kind() == std::io::ErrorKind::Interrupted {
            return e.to_string();
        }
        format!(
            "{} 原文件未修改。{e}",
            if recover {
                "未能恢复副本。"
            } else {
                "校验未通过。"
            }
        )
    })?;
    if let Some(dir) = checked.recovered_dir.as_ref() {
        session.restored = Some(dir.into());
    }
    Ok(checked)
}

#[tauri::command(async)]
fn list_backup_entries(
    name: String,
    token: String,
    source_id: Option<u64>,
    filter: Option<String>,
    state: State<'_, Arc<Backend>>,
) -> Result<clean::history::ArchiveContents, String> {
    let source = state.begin()?.folders.source(source_id)?;
    clean::history::list_entries(&source.path, &name, &token, filter.as_deref())
        .map_err(|e| format!("无法读取备份清单。{e}"))
}

#[tauri::command(async)]
fn restore_backup(
    name: String,
    token: String,
    source_id: Option<u64>,
    destination_id: Option<u64>,
    filter: Option<String>,
    in_place: bool,
    state: State<'_, Arc<Backend>>,
) -> Result<clean::history::RestoreReport, String> {
    let mut session = state.begin()?;
    let _writer = state.writer()?;
    let source = session.folders.source(source_id)?;
    let target = if in_place {
        None
    } else {
        session.folders.target(destination_id)?
    };
    let destination = if in_place {
        None
    } else {
        Some(
            target
                .as_ref()
                .map_or(source.path.as_path(), |d| d.path.as_path()),
        )
    };
    let report = clean::history::restore_record(
        &source.path,
        &name,
        &token,
        destination,
        filter.as_deref(),
        in_place,
    )
    .map_err(|e| format!("未能恢复备份。{e}"))?;
    if let Some(dir) = report.target_dir.as_ref() {
        session.restored = Some(dir.into());
    }
    Ok(report)
}

#[tauri::command]
fn get_config() -> Config {
    config::load()
}

#[tauri::command]
fn config_warning() -> Option<String> {
    config::checked().err()
}

#[tauri::command(async)]
fn save_config(config: Config, state: State<'_, Arc<Backend>>) -> Result<Config, String> {
    let mut session = state.begin()?;
    let _writer = state.writer()?;
    let saved = config::save(config)?;
    session.preview = None;
    session.restored = None;
    session.folders = folders::Choices::default();
    Ok(saved)
}

#[tauri::command(async)]
fn choose_directory(window: tauri::Window) -> Result<Option<String>, String> {
    #[cfg(windows)]
    let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
    #[cfg(not(windows))]
    let parent = {
        let _ = window;
        0usize
    };
    platform::choose_directory(parent, "选择 AI Cleaner 备份目录")
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RuleStatus {
    revision: Option<u64>,
    expires_at: Option<i64>,
    configured: bool,
}

#[tauri::command]
fn rule_revision(state: State<'_, Arc<Backend>>) -> Option<u64> {
    state.updates.as_ref().and_then(|u| u.offline().1)
}

#[tauri::command(async)]
fn rule_status(state: State<'_, Arc<Backend>>) -> RuleStatus {
    RuleStatus {
        configured: state.updates.is_some(),
        revision: state.updates.as_ref().and_then(|u| u.offline().1),
        expires_at: state.updates.as_ref().and_then(|u| u.expires_at()),
    }
}

#[tauri::command(async)]
fn check_rules(state: State<'_, Arc<Backend>>) -> Result<RuleStatus, String> {
    state.refresh_rules()?;
    Ok(rule_status(state))
}

#[tauri::command(async)]
fn check_client(state: State<'_, Arc<Backend>>) -> Result<Option<client::Release>, String> {
    let mut session = state.begin()?;
    let release = client::Channel::production()?.check(session.latest.as_ref())?;
    session.latest = release.clone();
    Ok(release)
}

#[tauri::command(async)]
fn download_client(
    version: String,
    sha256: String,
    window: tauri::Window,
    state: State<'_, Arc<Backend>>,
) -> Result<Option<PathBuf>, String> {
    let mut session = state.begin()?;
    let info = session
        .latest
        .as_ref()
        .filter(|r| r.version == version && r.sha256 == sha256)
        .ok_or("更新清单已变化，请重新检查。")?;
    #[cfg(windows)]
    let parent = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
    #[cfg(not(windows))]
    let parent = 0usize;
    let Some(dir) =
        platform::choose_directory(parent, "选择位置，将在此新建文件夹保存已验证的 ZIP")?
    else {
        return Ok(None);
    };
    let _writer = state.writer()?;
    let folder = client::Channel::production()?.download(
        info,
        Path::new(&dir),
        &mut state.transfer(window),
    )?;
    session.download = Some(folder.clone());
    Ok(Some(folder))
}

#[tauri::command(async)]
fn open_path(path: String, state: State<'_, Arc<Backend>>) -> Result<(), String> {
    let session = state.begin()?;
    let directory = Path::new(&path);
    let chosen = session.folders.open_history(directory)?;
    if chosen.is_some()
        || ((session.restored.as_deref() == Some(directory)
            || session.download.as_deref() == Some(directory))
            && directory.is_dir())
    {
        clean::validate_destination(directory).map_err(|e| e.to_string())?;
    } else if directory == Path::new(&config::checked()?.backup_dir) {
        clean::prepare_destination(directory).map_err(|e| format!("无法访问备份目录。{e}"))?;
    } else {
        return Err("目录已变化，请重新打开备份记录。".into());
    }
    #[cfg(windows)]
    Command::new(system::system_program(r"..\explorer.exe"))
        .arg(directory)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    platform::open_directory(directory)?;
    Ok(())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HelperStatusDto {
    installed: bool,
    authorized: bool,
    version: Option<String>,
    message: String,
}

#[tauri::command]
fn helper_status() -> HelperStatusDto {
    #[cfg(target_os = "macos")]
    {
        let st = macos::helper::status();
        HelperStatusDto {
            installed: st.installed,
            authorized: st.authorized,
            version: st.version,
            message: st.message,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        HelperStatusDto {
            installed: true,
            authorized: true,
            version: None,
            message: String::new(),
        }
    }
}

#[tauri::command(async)]
fn install_helper() -> Result<HelperStatusDto, String> {
    #[cfg(target_os = "macos")]
    {
        let src = macos::helper::default_helper_source()?;
        let st = macos::helper::install_from_binary(&src)?;
        return Ok(HelperStatusDto {
            installed: st.installed,
            authorized: st.authorized,
            version: st.version,
            message: st.message,
        });
    }
    #[cfg(not(target_os = "macos"))]
    Err("仅 macOS 支持安装特权授权助手。".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(message) = platform::check_runtime() {
        platform::startup_error(message);
        std::process::exit(1);
    }
    let state = Arc::new(Backend::new());
    let closing = state.clone();
    let result = tauri::Builder::default()
        .manage(state)
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if matches!(
                    closing.session.try_lock(),
                    Err(std::sync::TryLockError::WouldBlock)
                ) {
                    api.prevent_close();
                    let _ = window.emit("operation-active", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_apps,
            list_inventory,
            app_icons,
            prepare_backup,
            save_backup,
            cancel_transfer,
            scan_leftovers,
            scan_in_app,
            clean_in_app,
            audit_ecosystem,
            scan_global_safe_caches,
            scan_orphan_profile,
            export_in_app_markdown,
            scan_local_models,
            delete_local_models,
            scan_shared_layer,
            clean_dangling_symlinks,
            deduplicate_skill_copy,
            discard_preview,
            one_click_uninstall,
            run_uninstall,
            clean_items,
            choose_backup_folder,
            list_backups,
            inspect_backup,
            list_backup_entries,
            restore_backup,
            get_config,
            config_warning,
            save_config,
            choose_directory,
            rule_revision,
            rule_status,
            check_rules,
            check_client,
            download_client,
            open_path,
            helper_status,
            install_helper
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        platform::startup_error(&format!(
            "请先完整解压便携包，并检查 Microsoft Edge WebView2 运行时。详情请参阅包内的使用说明。\n\n{error}"
        ));
        std::process::exit(1);
    }
}
