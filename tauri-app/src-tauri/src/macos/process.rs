use crate::model::{AppEntry, Install};
use crate::system;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct RunningProcess {
    pub pid: u32,
    pub command: String,
}

fn ancestor_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();
    let mut cur = std::process::id();
    pids.insert(cur);
    for _ in 0..16 {
        let Ok(out) = system::probe(
            Command::new("/bin/ps").args(["-o", "ppid=", "-p", &cur.to_string()]),
            Duration::from_secs(2),
        ) else {
            break;
        };
        let Ok(ppid) = String::from_utf8_lossy(&out.stdout).trim().parse::<u32>() else {
            break;
        };
        if ppid <= 1 || !pids.insert(ppid) {
            break;
        }
        cur = ppid;
    }
    pids
}

fn command_matches_app(cmd: &str, bundle_id: &str, app_path: &Path) -> bool {
    let cmd_lower = cmd.to_ascii_lowercase();
    let app_str = app_path.to_string_lossy().to_ascii_lowercase();
    // Never match unrelated proxy scripts or AI Cleaner itself.
    if cmd_lower.contains("orca-agy-proxy.py")
        || cmd_lower.contains("ai-cleaner")
        || cmd_lower.contains("ai_cleaner")
    {
        return false;
    }
    // Arguments may mention another app (backup utilities, editors, shells).
    // Only a process actually launched from this bundle belongs to it.
    if !app_str.is_empty()
        && cmd_lower
            .strip_prefix(&app_str)
            .is_some_and(|tail| tail.starts_with('/'))
    {
        return true;
    }
    if bundle_id.eq_ignore_ascii_case("com.stablyai.orca") {
        return cmd_lower.contains("/library/application support/orca/")
            || cmd_lower.contains("orca-tcc-login")
            || cmd_lower.contains("orca-sidecar")
            || cmd_lower.contains("orca-computer-use")
            || cmd_lower.contains("orca-menu-bar")
            || cmd_lower.contains("orca agents.app")
            || cmd_lower.contains("orca helper");
    }
    false
}

pub fn find_running_processes(
    bundle_id: &str,
    app_path: &Path,
) -> Result<Vec<RunningProcess>, String> {
    let output = system::probe(
        Command::new("/bin/ps").args(["-axww", "-o", "pid=,comm="]),
        Duration::from_secs(5),
    )?;
    if !output.status.success() {
        return Err("无法枚举正在运行的进程。".into());
    }
    let protected = ancestor_pids();
    let mut matched = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let trimmed = line.trim_start();
        let Some((pid_str, cmd)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(pid) = pid_str.trim().parse::<u32>() else {
            continue;
        };
        if pid <= 1 || protected.contains(&pid) {
            continue;
        }
        let cmd = cmd.trim();
        if command_matches_app(cmd, bundle_id, app_path) {
            matched.push(RunningProcess {
                pid,
                command: cmd.to_string(),
            });
        }
    }
    Ok(matched)
}

pub fn find_launchd_jobs(bundle_id: &str) -> Result<Vec<String>, String> {
    let output = system::probe(
        Command::new("/bin/launchctl").arg("list"),
        Duration::from_secs(5),
    )?;
    if !output.status.success() {
        return Err("无法列出 launchd 服务。".into());
    }
    let bid_lower = bundle_id.to_ascii_lowercase();
    let app_prefix = format!("application.{bid_lower}");
    let mut labels = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some(label) = line.split_whitespace().last() else {
            continue;
        };
        let lower = label.to_ascii_lowercase();
        if lower == bid_lower
            || lower.starts_with(&format!("{bid_lower}."))
            || lower == app_prefix
            || lower.starts_with(&format!("{app_prefix}."))
        {
            labels.push(label.to_string());
        }
    }
    Ok(labels)
}

fn stop_launchd_jobs(bundle_id: &str) -> Result<(), String> {
    let uid = unsafe { libc::getuid() };
    let labels = find_launchd_jobs(bundle_id)?;
    for label in labels {
        let _ = system::probe(
            Command::new("/bin/launchctl").args(["bootout", &format!("gui/{uid}/{label}")]),
            Duration::from_secs(5),
        );
        let _ = system::probe(
            Command::new("/bin/launchctl").args(["remove", &label]),
            Duration::from_secs(5),
        );
    }
    Ok(())
}

fn kill_processes(bundle_id: &str, app_path: &Path) -> Result<(), String> {
    // 1. Try graceful AppleScript quit first if bundle still exists.
    if app_path.exists() && !find_running_processes(bundle_id, app_path)?.is_empty() {
        let escaped = bundle_id.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = system::probe(
            Command::new("/usr/bin/osascript")
                .args(["-e", &format!("tell application id \"{escaped}\" to quit")]),
            Duration::from_secs(3),
        );
        std::thread::sleep(Duration::from_millis(400));
    }

    // 2. Remove launchd agents/daemons so launchd does not respawn terminated workers.
    stop_launchd_jobs(bundle_id)?;

    // 3. SIGTERM all remaining matching processes.
    let procs = find_running_processes(bundle_id, app_path)?;
    for proc in &procs {
        unsafe {
            libc::kill(proc.pid as libc::pid_t, libc::SIGTERM);
        }
    }
    for _ in 0..12 {
        if find_running_processes(bundle_id, app_path)?.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    // 4. SIGKILL any stubborn survivors (e.g. old detached daemon or login shell).
    let survivors = find_running_processes(bundle_id, app_path)?;
    for proc in &survivors {
        unsafe {
            libc::kill(proc.pid as libc::pid_t, libc::SIGKILL);
        }
    }
    for _ in 0..8 {
        if find_running_processes(bundle_id, app_path)?.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    // 5. Re-sweep launchd in case anything re-registered during teardown.
    stop_launchd_jobs(bundle_id)?;

    let still_running = find_running_processes(bundle_id, app_path)?;
    if !still_running.is_empty() {
        return Err(format!(
            "仍有 {} 个相关进程未退出（PID {}），请先手动退出后重试。",
            still_running.len(),
            still_running[0].pid
        ));
    }
    Ok(())
}

pub fn stop_app_ecosystem(bundle_id: &str, app_path: &Path) -> Result<(), String> {
    kill_processes(bundle_id, app_path)
}

// Only for allowlisted standalone products. Never stop a Hub, licensing
// daemon or shared service, and never escalate if moving to Trash fails.
fn trash_standalone(bundle_id: &str, app_path: &Path) -> Result<i32, String> {
    let target = super::apps::trash_target(bundle_id, app_path)
        .ok_or("应用位置或版本目录不符合安全条件，已保留。")?;
    if !find_running_processes(bundle_id, &target)?.is_empty()
        || !find_launchd_jobs(bundle_id)?.is_empty()
    {
        return Err("应用或相关任务仍在运行，请先退出再试。".into());
    }
    let trash = crate::util::home_dir().join(".Trash");
    if fs::canonicalize(&trash).as_deref().ok() != Some(trash.as_path())
        || fs::canonicalize(app_path).as_deref().ok() != Some(app_path)
    {
        return Err("无法核实应用或废纸篓的真实位置。".into());
    }
    let folder = trash.join(format!(
        "AI Cleaner-{}-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S%.3f"),
        std::process::id()
    ));
    fs::create_dir(&folder).map_err(|e| format!("无法创建废纸篓子目录：{e}"))?;
    let dest = folder.join(target.file_name().ok_or("无效的应用路径。")?);
    if let Err(err) = fs::rename(&target, &dest) {
        let _ = fs::remove_dir(&folder);
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            return Err("macOS 拒绝移动此应用。请在访达中选择“移到废纸篓”，按系统提示授权。应用及数据均已保留。".into());
        }
        return Err(format!("无法移入废纸篓，未请求提权或尝试永久删除。{err}"));
    }
    Ok(0)
}

pub(super) fn verified_bundle(app: &AppEntry) -> Result<(&str, &Path), String> {
    let Install::MacApp {
        bundle_id,
        app_path,
    } = &app.install
    else {
        return Err("安装来源不是 macOS 应用。".into());
    };
    if super::apps::is_protected_system_app(bundle_id, app_path) {
        return Err("受保护的系统应用或 AI Cleaner 自身不可卸载。".into());
    }
    if fs::canonicalize(app_path).as_deref().ok() != Some(app_path.as_path()) {
        return Err("应用位置已变化，请刷新列表。".into());
    }
    let info = app_path.join("Contents/Info.plist");
    let plist = plist::Value::from_file(&info).map_err(|_| "无法核对应用标识。")?;
    if fs::canonicalize(&info).as_deref().ok() != Some(info.as_path())
        || plist
            .as_dictionary()
            .and_then(|d| d.get("CFBundleIdentifier"))
            .and_then(plist::Value::as_string)
            != Some(bundle_id.as_str())
    {
        return Err("应用标识或路径已变化，请刷新列表。".into());
    }
    if super::apps::bundle_only(bundle_id) {
        return Ok((bundle_id, app_path));
    }
    if !app_path.is_absolute()
        || app_path.extension().and_then(|e| e.to_str()) != Some("app")
        || !(app_path.parent() == Some(Path::new("/Applications"))
            || app_path.parent() == Some(crate::util::home_dir().join("Applications").as_path()))
    {
        return Err("应用路径不在受支持的 Applications 目录中。".into());
    }
    let meta =
        fs::symlink_metadata(app_path).map_err(|_| "应用包已不存在，请刷新列表。".to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("应用路径不是有效的 .app 目录。".into());
    }

    Ok((bundle_id, app_path))
}

/// Ordinary apps must go through the dependency-aware preview and writer.
pub fn uninstall_mac_app(app: &AppEntry) -> Result<i32, String> {
    let (id, path) = verified_bundle(app)?;
    if !super::apps::bundle_only(id) {
        return Err("请重新打开一键卸载，先核对应用和共享依赖。".into());
    }
    trash_standalone(id, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_matching_rejects_arguments_and_similar_bundle_names() {
        let target = Path::new("/Applications/OBS.app");
        let matches = |s| command_matches_app(s, "com.obsproject.obs-studio", target);
        assert!(matches("/Applications/OBS.app/Contents/MacOS/OBS"));
        assert!(!matches(
            "/usr/bin/rsync /Applications/OBS.app/Contents/ /tmp/copy"
        ));
        assert!(!matches("/Applications/OBS.app.old/Contents/MacOS/OBS"));
        assert!(!matches(
            "/Applications/Obsidian.app/Contents/MacOS/Obsidian"
        ));
    }
}
