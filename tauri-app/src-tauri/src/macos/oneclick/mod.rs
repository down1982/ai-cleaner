//! One confirmation, one locally-derived plan. No frontend-provided file paths.
mod catalog;
mod evidence;
#[cfg(test)]
mod tests;
mod transaction;

use super::{apps, process};
use crate::{
    clean, config,
    model::{AppEntry, BackupInfo},
    registry, rules, transfer, util,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Bundle,
    Agent,
    Command,
    Runtime,
    Archive,
    Keep,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
struct Identity {
    dev: u64,
    ino: u64,
    /// Directories may be updated while the app is quitting. Never accept
    /// a different directory or a changed wrapper, plist or symlink.
    digest: String,
}

fn identity(p: &Path) -> Result<Identity, String> {
    let meta = fs::symlink_metadata(p).map_err(|e| format!("无法核对 {}：{e}", p.display()))?;
    let digest = if meta.is_symlink() {
        fs::read_link(p)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .into_owned()
    } else if meta.is_file() && meta.len() <= 1_048_576 {
        util::hex(&Sha256::digest(fs::read(p).map_err(|e| e.to_string())?))
    } else if meta.is_dir() {
        String::new()
    } else {
        format!("{}:{}:{}", meta.len(), meta.mtime(), meta.mtime_nsec())
    };
    Ok(Identity {
        dev: meta.dev(),
        ino: meta.ino(),
        digest,
    })
}

#[derive(Clone, Debug, Serialize)]
struct Entry {
    path: PathBuf,
    kind: Kind,
    reason: String,
    #[serde(skip)]
    stamp: Option<Identity>,
    #[serde(skip)]
    job: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub app_id: String,
    pub app_name: String,
    pub token: String,
    pub blocked: Option<String>,
    entries: Vec<Entry>,
    running: usize,
    #[serde(skip)]
    helpers: Vec<(String, PathBuf)>,
    #[serde(skip)]
    loaded: BTreeSet<String>,
    #[serde(skip)]
    package: PathBuf,
    #[serde(skip)]
    bid: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub app_name: String,
    pub quarantine: PathBuf,
    pub backup: Option<BackupInfo>,
    pub cleaned_files: u64,
    pub isolated: usize,
    pub stopped_jobs: usize,
    pub retained: Vec<(PathBuf, String)>,
    pub warnings: Vec<String>,
}

impl Plan {
    fn push(&mut self, path: PathBuf, kind: Kind, reason: &str) {
        if self.entries.iter().any(|x| x.path == path) {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return;
        };
        let mut entry = Entry {
            path: path.clone(),
            kind,
            reason: reason.into(),
            stamp: None,
            job: None,
        };
        if kind != Kind::Keep {
            let safe_parent = path
                .parent()
                .is_some_and(|d| d.canonicalize().as_deref().ok() == Some(d));
            if !safe_parent
                || meta.uid() != unsafe { libc::getuid() } && kind != Kind::Bundle
                || meta.is_symlink() && kind != Kind::Command
                || meta.is_file() && meta.nlink() > 1
            {
                entry.keep("位置、权限或硬链接归属不明确");
            } else if let Ok(stamp) = identity(&path) {
                entry.stamp = Some(stamp);
            } else {
                entry.keep("无法验证文件身份");
            }
        }
        self.entries.push(entry);
    }
    fn stop_paths(&self) -> Vec<&Path> {
        std::iter::once(self.package.as_path())
            .chain(self.helpers.iter().map(|(_, p)| p.as_path()))
            .collect()
    }
    fn token_for(&self, app: &AppEntry, cfg: &config::Config) -> Result<String, String> {
        let info = identity(&self.package.join("Contents/Info.plist"))?;
        let bound = self
            .entries
            .iter()
            .map(|e| (&e.path, e.kind, &e.stamp, &e.job))
            .collect::<Vec<_>>();
        let data = serde_json::to_vec(&(
            app.fingerprint(),
            info,
            bound,
            &self.loaded,
            &self.helpers,
            &self.blocked,
            &cfg.backup_dir,
        ))
        .map_err(|e| e.to_string())?;
        Ok(util::hex(&Sha256::digest(data)))
    }
}

impl Entry {
    fn keep(&mut self, why: &str) {
        self.kind = Kind::Keep;
        self.reason = why.into();
        self.job = None;
        self.stamp = None;
    }
    fn unchanged(&self) -> bool {
        self.path
            .parent()
            .is_some_and(|p| p.canonicalize().as_deref().ok() == Some(p))
            && self
                .stamp
                .as_ref()
                .is_some_and(|stamp| identity(&self.path).as_ref().ok() == Some(stamp))
    }
}

fn apply_guards(
    plan: &mut Plan,
    sources: &evidence::Sources,
    activity: &evidence::Activity,
    home: &Path,
    owned: &BTreeSet<u32>,
) {
    // Recompute the closure when a retained command itself references another
    // candidate. A shared launcher must keep its interpreter, too.
    loop {
        let own: BTreeSet<_> = plan
            .entries
            .iter()
            .filter(|e| matches!(e.kind, Kind::Command | Kind::Agent))
            .map(|e| e.path.clone())
            .collect();
        let mut changed = false;
        for entry in &mut plan.entries {
            if entry.kind == Kind::Keep {
                continue;
            }
            let path = &entry.path;
            let reason = if let Some(source) = sources.external(path, home, &own) {
                Some(format!("其他入口仍在引用：{}", source.display()))
            } else if activity.used(path, owned) {
                Some("其他进程正在使用".to_owned())
            } else if sources.incomplete
                && matches!(entry.kind, Kind::Runtime | Kind::Command | Kind::Agent)
            {
                Some("依赖来源无法完整核对".to_owned())
            } else {
                None
            };
            if let Some(reason) = reason {
                if entry.kind == Kind::Bundle {
                    plan.blocked = Some(format!("应用本体仍被依赖。{reason}"));
                }
                entry.keep(&reason);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    plan.helpers.retain(|(_, p)| {
        plan.entries
            .iter()
            .any(|e| e.path == *p && e.kind == Kind::Runtime)
    });
    plan.loaded
        .retain(|label| plan.entries.iter().any(|e| e.job.as_ref() == Some(label)));
}

pub fn inspect(app: &AppEntry, inventory: &registry::Inventory) -> Result<Plan, String> {
    let (bid, package) = process::verified_bundle(app)?;
    if !app.can_uninstall
        || apps::bundle_only(bid)
        || !inventory.complete
        || !inventory.checked_source(&app.install)
    {
        return Err("当前应用不支持一键卸载，或安装清单不完整。".into());
    }
    if !bid.contains('.')
        || bid.starts_with('.')
        || !bid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("无法核实应用的独立标识。".into());
    }
    let home = util::home_dir();
    if home == Path::new("/")
        || home.canonicalize().as_deref().ok() != Some(home.as_path())
        || home.metadata().map(|m| m.uid()).ok() != Some(unsafe { libc::getuid() })
    {
        return Err("无法确认当前用户主目录。".into());
    }
    let cfg = config::checked()?;
    let mut plan = Plan {
        app_id: app.id.clone(),
        app_name: app.name.clone(),
        bid: bid.into(),
        package: package.into(),
        entries: vec![],
        blocked: None,
        token: String::new(),
        helpers: vec![],
        running: 0,
        loaded: BTreeSet::new(),
    };
    plan.push(package.into(), Kind::Bundle, "应用本体，移至本机隔离区");
    if !plan.entries.iter().any(|e| e.kind == Kind::Bundle) {
        return Err("无法核实应用本体。".into());
    }
    if super::apps::matching_bundles(bid)? != 1 {
        plan.blocked = Some("同一应用有多个安装位置，请先核对。".into());
    }
    catalog::roots(&mut plan, &home);
    let jobs = evidence::jobs()?;
    let sources = evidence::Sources::collect(&mut plan, &home, &jobs);
    let activity = evidence::Activity::read(true)?;
    let owned = activity.owned(
        &plan.stop_paths(),
        plan.loaded.iter().filter_map(|l| jobs.get(l).copied()),
    );
    plan.running = owned.len();
    let mut seen = BTreeSet::new();
    plan.entries.sort_by(|a, b| a.path.cmp(&b.path));
    plan.entries
        .retain(|e| e.stamp.as_ref().is_none_or(|i| seen.insert((i.dev, i.ino))));
    let backup = Path::new(&cfg.backup_dir);
    let private = config::app_dir();
    for e in &mut plan.entries {
        if e.kind == Kind::Keep {
            continue;
        }
        if backup.starts_with(&e.path)
            || private.starts_with(&e.path)
            || e.path.starts_with(&private)
            || e.path.starts_with(backup)
        {
            if e.kind == Kind::Bundle {
                plan.blocked = Some("备份区与应用目录重叠。".into());
            }
            e.keep("与备份或隔离位置重叠");
        } else if matches!(e.kind, Kind::Archive | Kind::Runtime) {
            let checkout = e.path == home.join(".hermes/hermes-agent");
            if let Some(why) = evidence::guard_tree(&e.path, e.kind == Kind::Archive, checkout) {
                e.keep(why);
            }
        }
    }
    apply_guards(&mut plan, &sources, &activity, &home, &owned);
    if plan.entries.iter().any(|e| e.kind == Kind::Archive) {
        clean::validate_destination(backup).map_err(|e| format!("请先核对备份位置。{e}"))?;
    }
    plan.helpers.sort();
    plan.token = plan.token_for(app, &cfg)?;
    Ok(plan)
}

fn quit_apps(plan: &Plan) -> Result<(), String> {
    // Ask AppKit to terminate only running instances at the validated URL.
    // Never launch an app in order to quit it, and honor unsaved-work vetoes.
    const QUIT: &str = r#"ObjC.import('AppKit');
function run(argv) {
 const apps=$.NSRunningApplication.runningApplicationsWithBundleIdentifier(argv[0]);
 for(let i=0;i<Number(apps.count);i++){
   const app=apps.objectAtIndex(i);
   if (ObjC.unwrap(app.bundleURL.path)===argv[1]) app.terminate;
 }
}"#;
    let mut targets = vec![(&plan.bid, &plan.package)];
    targets.extend(plan.helpers.iter().map(|(id, p)| (id, p)));
    for (id, path) in targets {
        if evidence::Activity::read(false)?
            .app_pids(&[path.as_path()])
            .is_empty()
        {
            continue;
        }
        let output = evidence::probe(
            Command::new("/usr/bin/osascript")
                .args(["-l", "JavaScript", "-e", QUIT, "--", id])
                .arg(path),
        )?;
        if !output.status.success() {
            return Err("无法请求应用正常退出。请保存工作并关闭应用。".into());
        }
    }
    Ok(())
}

fn wait_for_exit(plan: &Plan) -> Result<(), String> {
    let until = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let active = evidence::Activity::read(false)?;
        if active.app_pids(&plan.stop_paths()).is_empty() {
            let jobs = evidence::jobs()?;
            if !plan.loaded.iter().any(|l| jobs.contains_key(l)) {
                return Ok(());
            }
        }
        if std::time::Instant::now() >= until {
            return Err("应用、助手或专属服务尚未退出，未强制结束进程。".into());
        }
        std::thread::sleep(Duration::from_millis(160));
    }
}

/// Fresh observations may narrow an approved plan, never expand it.
fn restrict_to(original: &Plan, refreshed: &mut Plan) -> Result<(), String> {
    if let Some(reason) = &refreshed.blocked {
        return Err(reason.clone());
    }
    for e in &mut refreshed.entries {
        let prior = original.entries.iter().find(|x| x.path == e.path);
        if e.kind == Kind::Keep {
            continue;
        }
        if !prior.is_some_and(|p| p.kind == e.kind && p.stamp == e.stamp && p.job == e.job) {
            if e.kind == Kind::Bundle || e.kind == Kind::Agent {
                return Err("应用或启动配置在退出过程中变化，已停止。".into());
            }
            e.keep("预览后新增或变化，暂时保留");
        }
    }
    if !refreshed.loaded.is_empty() || refreshed.running != 0 {
        return Err("应用或专属服务已重新运行。".into());
    }
    Ok(())
}

fn archive_plan(
    app: &AppEntry,
    plan: &Plan,
    cfg: &config::Config,
) -> Result<Option<clean::Plan>, String> {
    let paths = plan
        .entries
        .iter()
        .filter(|e| e.kind == Kind::Archive)
        .map(|e| e.path.clone())
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Ok(None);
    }
    let mut items = super::leftovers::approved_archive(&paths);
    if items.len() != paths.len() {
        return Err("独占数据目录发生变化，未继续。".into());
    }
    clean::Plan::capture_multi(
        1,
        &app.id,
        &app.name,
        &plan.bid,
        PathBuf::from(&cfg.backup_dir),
        &mut items,
    )
    .map(Some)
    .map_err(|e| format!("无法建立可校验的归档。{e}"))
}

fn commit_changes(
    plan: &Plan,
    app: &AppEntry,
    txn: &mut transaction::Pending,
    progress: &mut transfer::Transfer<'_>,
) -> Result<Receipt, String> {
    quit_apps(plan)?;
    txn.stop(plan)?;
    wait_for_exit(plan)?;
    let inventory = registry::list_installed(&rules::Catalog::baseline());
    let fresh = crate::workflow::confirm(&inventory, &app.id, &app.action_token)?;
    let mut adjusted = inspect(&fresh, &inventory)?;
    restrict_to(plan, &mut adjusted)?;
    let cfg = config::checked()?;
    let backup = archive_plan(&fresh, &adjusted, &cfg)?;
    let mut receipt = Receipt {
        app_name: app.name.clone(),
        quarantine: txn.dir.clone(),
        backup: None,
        cleaned_files: 0,
        isolated: 0,
        stopped_jobs: plan.loaded.len(),
        warnings: vec![],
        retained: adjusted
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Keep)
            .map(|e| (e.path.clone(), e.reason.clone()))
            .collect(),
    };
    for kind in [Kind::Agent, Kind::Command, Kind::Runtime, Kind::Bundle] {
        for (i, e) in plan
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.kind == kind)
        {
            if adjusted
                .entries
                .iter()
                .any(|x| x.kind == e.kind && x.path == e.path)
            {
                txn.park(i, e)?;
                receipt.isolated += 1;
            }
        }
    }
    let check = || -> Result<(), String> {
        if apps::matching_bundles(&plan.bid)? != 0 || plan.package.try_exists().unwrap_or(true) {
            return Err("发现应用仍在安装或已重装，已停止清理。".into());
        }
        if config::checked()?.backup_dir != cfg.backup_dir {
            return Err("备份目录已更改。".into());
        }
        let active = evidence::Activity::read(true)?;
        let jobs = evidence::jobs()?;
        let mut probe_plan = adjusted.clone();
        let home = util::home_dir();
        let sources = evidence::Sources::collect(&mut probe_plan, &home, &jobs);
        for e in &adjusted.entries {
            if e.kind == Kind::Keep {
                continue;
            }
            if e.kind == Kind::Archive {
                if !e.unchanged()
                    || active.used(&e.path, &BTreeSet::new())
                    || sources.external(&e.path, &home, &BTreeSet::new()).is_some()
                {
                    return Err(format!("数据正在使用或发生变化：{}", e.path.display()));
                }
            } else {
                if !matches!(fs::symlink_metadata(&e.path), Err(ref err) if err.kind()==std::io::ErrorKind::NotFound)
                    || e.job.as_ref().is_some_and(|j| jobs.contains_key(j))
                {
                    return Err("隔离后发现路径或启动项发生变化，已停止。".into());
                }
                if sources.external(&e.path, &home, &BTreeSet::new()).is_some()
                    || active.used(&e.path, &BTreeSet::new())
                {
                    return Err("隔离过程中出现新的外部依赖，撤回本次移动。".into());
                }
            }
        }
        Ok(())
    };
    if let Some(backup) = backup {
        let result = clean::run_checked(&backup, &backup.all_group_ids(), progress, check);
        if !result.ok {
            return Err(result
                .failure
                .map(|f| format!("{}。{} {}", f.message, f.detail, f.zip_kept))
                .unwrap_or_else(|| "归档未完成。".into()));
        }
        receipt.backup = result.backup;
        receipt.cleaned_files = result.cleaned_files;
        receipt.warnings = result.retained_files;
    } else {
        check()?;
    }
    txn.finish();
    Ok(receipt)
}

pub fn execute(
    app: &AppEntry,
    expected: &str,
    progress: &mut transfer::Transfer<'_>,
) -> Result<Receipt, String> {
    let _writer = crate::operation_lock()?;
    let inventory = registry::list_installed(&rules::Catalog::baseline());
    let app = crate::workflow::confirm(&inventory, &app.id, &app.action_token)?;
    let plan = inspect(&app, &inventory)?;
    if let Some(reason) = &plan.blocked {
        return Err(reason.clone());
    }
    if plan.token != expected {
        return Err("卸载范围或共享状态已变化，请重新预览。".into());
    }
    let mut txn = transaction::Pending::start(&plan)?;
    match commit_changes(&plan, &app, &mut txn, progress) {
        Ok(receipt) => Ok(receipt),
        Err(err) => {
            let issues = txn.rollback();
            if issues.is_empty() {
                Err(format!("{err} 未完成卸载，已撤回本次移动。"))
            } else {
                Err(format!(
                    "{err} 请检查 {}。{}",
                    txn.dir.display(),
                    issues.join("，")
                ))
            }
        }
    }
}
