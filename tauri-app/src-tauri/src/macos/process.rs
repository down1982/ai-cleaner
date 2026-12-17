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
    if cmd_lower.contains(&app_str) {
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

pub fn find_running_processes(bundle_id: &str, app_path: &Path) -> Result<Vec<RunningProcess>, String> {
    let output = system::probe(
        Command::new("/bin/ps").args(["-axo", "pid=,command="]),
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
    if app_path.exists() {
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

pub fn uninstall_mac_app(app: &AppEntry) -> Result<i32, String> {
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
    if !app_path.is_absolute()
        || app_path.extension().and_then(|e| e.to_str()) != Some("app")
        || !(app_path.starts_with("/Applications")
            || app_path.starts_with(crate::util::home_dir().join("Applications")))
    {
        return Err("应用路径不在受支持的 Applications 目录中。".into());
    }
    let meta = fs::symlink_metadata(app_path).map_err(|_| "应用包已不存在，请刷新列表。".to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("应用路径不是有效的 .app 目录。".into());
    }

    kill_processes(bundle_id, app_path)?;

    if let Err(err) = fs::remove_dir_all(app_path) {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            super::helper::remove_app_bundle(app_path)?;
        } else {
            return Err(format!("无法移除应用包：{}。{err}", app_path.display()));
        }
    }
    if app_path.exists() {
        return Err("应用包依然存在，未能确认卸载完成。".into());
    }
    Ok(0)
}
