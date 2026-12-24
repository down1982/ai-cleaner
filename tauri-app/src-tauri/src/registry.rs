use crate::model::{AppEntry, Install};
#[cfg(windows)]
use crate::model::RegistryBranch;
#[cfg(windows)]
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    MsiGetProductInfoW, MsiQueryProductStateW, INSTALLPROPERTY_ASSIGNMENTTYPE,
    INSTALLPROPERTY_INSTALLEDPRODUCTNAME, INSTALLPROPERTY_PUBLISHER, INSTALLSTATE_DEFAULT,
    INSTALLSTATE_UNKNOWN,
};
#[cfg(windows)]
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
#[cfg(windows)]
use winreg::RegKey;

#[cfg(windows)]
struct Hive {
    root: RegKey,
    path: &'static str,
    scope: &'static str,
}

#[cfg(windows)]
fn hive_for(branch: RegistryBranch) -> Hive {
    match branch {
        RegistryBranch::Machine64 => Hive {
            root: RegKey::predef(HKEY_LOCAL_MACHINE),
            path: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            scope: "系统 · 64 位",
        },
        RegistryBranch::Machine32 => Hive {
            root: RegKey::predef(HKEY_LOCAL_MACHINE),
            path: "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            scope: "系统 · 32 位",
        },
        RegistryBranch::User => Hive {
            root: RegKey::predef(HKEY_CURRENT_USER),
            path: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            scope: "当前用户",
        },
    }
}

#[cfg(windows)]
fn string_val(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name)
        .unwrap_or_default()
        .trim()
        .to_string()
}

#[cfg(windows)]
fn raw_date(key: &RegKey) -> String {
    if let Ok(v) = key.get_value::<String, _>("InstallDate") {
        return v;
    }
    key.get_value::<u32, _>("InstallDate")
        .map(|v| v.to_string())
        .unwrap_or_default()
}

#[cfg(windows)]
fn format_date(raw: &str) -> String {
    let d: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if d.len() == 8 {
        format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        String::new()
    }
}

#[cfg(windows)]
fn product_code(value: &str) -> bool {
    value.len() == 38
        && value.bytes().enumerate().all(|(index, ch)| match index {
            0 => ch == b'{',
            37 => ch == b'}',
            9 | 14 | 19 | 24 => ch == b'-',
            _ => ch.is_ascii_hexdigit(),
        })
}

#[cfg(windows)]
fn msi_info(code: &[u16], property: windows_sys::core::PCWSTR) -> Option<String> {
    let mut value = [0u16; 1024];
    let mut len = value.len() as u32;
    let status =
        unsafe { MsiGetProductInfoW(code.as_ptr(), property, value.as_mut_ptr(), &mut len) };
    (status == 0)
        .then(|| String::from_utf16(&value[..len as usize]).ok())
        .flatten()
}

#[cfg(windows)]
fn msi_scope(
    code: &str,
    branch: RegistryBranch,
    name: &str,
    publisher: &str,
) -> Option<&'static str> {
    if !product_code(code) {
        return None;
    }
    // HKLM can hold per-user MSI registrations too. Bind the ARP display
    // identity to the Installer product, never to a raw ARP command.
    let product: Vec<u16> = code.encode_utf16().chain([0]).collect();
    if unsafe { MsiQueryProductStateW(product.as_ptr()) } != INSTALLSTATE_DEFAULT
        || msi_info(&product, INSTALLPROPERTY_INSTALLEDPRODUCTNAME)?.trim() != name
        || (!publisher.is_empty()
            && msi_info(&product, INSTALLPROPERTY_PUBLISHER)?.trim() != publisher)
    {
        return None;
    }
    match msi_info(&product, INSTALLPROPERTY_ASSIGNMENTTYPE)?.as_str() {
        "0" => Some("当前用户 (MSI)"),
        "1" if !matches!(branch, RegistryBranch::User) => Some("所有用户 (MSI)"),
        _ => None,
    }
}

#[cfg(windows)]
fn removal_permitted(key: &RegKey) -> bool {
    match key.get_value::<u32, _>("NoRemove") {
        Ok(value) => value == 0,
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

#[cfg(windows)]
fn registry_apps() -> (Vec<AppEntry>, bool) {
    let mut out = Vec::new();
    let mut complete = true;
    for branch in [
        RegistryBranch::Machine64,
        RegistryBranch::Machine32,
        RegistryBranch::User,
    ] {
        let hive = hive_for(branch);
        let uninstall = match hive.root.open_subkey(hive.path) {
            Ok(uninstall) => uninstall,
            Err(error) => {
                complete &= error.kind() == std::io::ErrorKind::NotFound;
                continue;
            }
        };
        for name in uninstall.enum_keys() {
            let Ok(sub) = name else {
                complete = false;
                continue;
            };
            let key = match uninstall.open_subkey(&sub) {
                Ok(key) => key,
                Err(error) => {
                    complete &= error.kind() == std::io::ErrorKind::NotFound;
                    continue;
                }
            };
            let name = string_val(&key, "DisplayName");
            if name.is_empty() {
                continue;
            }
            if key.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
                continue;
            }
            if name.starts_with("KB") && name.len() < 12 {
                continue;
            }
            let publisher = string_val(&key, "Publisher");
            let is_msi = key.get_value::<u32, _>("WindowsInstaller").unwrap_or(0) == 1;
            let (install_type, mut command) = if is_msi {
                // Never turn a malformed ID or an unverified product into an /x command.
                match msi_scope(&sub, branch, &name, &publisher) {
                    Some(scope) => (scope, format!("msiexec.exe /x {sub}")),
                    None => ("MSI · 身份待核对", String::new()),
                }
            } else {
                (hive.scope, string_val(&key, "UninstallString"))
            };
            let portable = !is_msi && crate::cli::managers::winget_key(&sub);
            let allowed = removal_permitted(&key);
            if portable
                || !allowed
                || (!is_msi && win_uninstall::exe_command(&expand(&command)).is_err())
            {
                command.clear();
            }
            out.push(AppEntry {
                id: format!("{}\\{}\\{}", hive.path, sub, hive.scope),
                name,
                publisher,
                version: string_val(&key, "DisplayVersion"),
                install_date: format_date(&raw_date(&key)),
                size_kb: key.get_value::<u32, _>("EstimatedSize").unwrap_or(0) as u64,
                install_location: string_val(&key, "InstallLocation")
                    .trim_end_matches('\\')
                    .to_string(),
                install_type: install_type.to_string(),
                // A WinGet alias is not an arbitrary Win32 command. The merge
                // step requires separate executable evidence and an exact ID.
                can_uninstall: !command.is_empty() || (portable && allowed),
                uninstall_string: command,
                icon_source: {
                    let icon = string_val(&key, "DisplayIcon");
                    (!icon.is_empty()).then_some(icon)
                },
                action_token: String::new(),
                backup_profile: None,
                ai_profile: None,
                data_profile: None,
                install: Install::Win32 {
                    branch,
                    subkey: sub,
                    msi: is_msi,
                },
                kind: "app".into(),
                has_npm: false,
            });
        }
    }
    (out, complete)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub apps: Vec<AppEntry>,
    pub complete: bool,
    pub win32_complete: bool,
    pub npm_complete: bool,
    pub msix_complete: bool,
}

impl Inventory {
    pub fn checked_source(&self, install: &Install) -> bool {
        match install {
            Install::Win32 { .. } => self.win32_complete,
            Install::Npm { .. } => self.npm_complete,
            #[cfg(windows)]
            Install::Managed { .. } => self.complete,
            Install::Msix { .. } => self.msix_complete,
            Install::MacApp { .. } => self.win32_complete,
            _ => false,
        }
    }
}

fn classify(apps: &mut [AppEntry], rules: &crate::rules::Catalog) {
    let mut npm_profiles = std::collections::BTreeSet::new();
    for app in apps.iter_mut() {
        app.ai_profile = rules.identify(app).map(str::to_string);
        app.backup_profile = app.local_backup_profile().map(str::to_string);
        app.action_token = app.fingerprint();
        app.can_uninstall &= !app.action_token.is_empty();
        if app.kind == "npm" {
            if let Some(profile) = &app.ai_profile {
                if profile != "detected-ai" {
                    npm_profiles.insert(profile.clone());
                }
            }
        }
    }
    for app in apps.iter_mut() {
        app.has_npm = app.kind != "npm"
            && app
                .ai_profile
                .as_ref()
                .is_some_and(|id| npm_profiles.contains(id));
    }
    apps.sort_by_cached_key(|a| a.name.to_lowercase());
}

// Start reading cheap local sources while Windows creates the first window.
// Wait until the WebView is ready to start AppX / WinRT. A later refresh or
// action never reuses these handles, the results, or any unverified policy.
pub struct Scan {
    desktop: std::thread::JoinHandle<(Vec<AppEntry>, bool)>,
    packages: std::thread::JoinHandle<(Vec<AppEntry>, bool)>,
}

impl Scan {
    pub fn start() -> Self {
        #[cfg(windows)]
        let desktop = std::thread::spawn(registry_apps);
        #[cfg(target_os = "macos")]
        let desktop = std::thread::spawn(crate::macos::apps::installed);
        #[cfg(all(not(windows), not(target_os = "macos")))]
        let desktop = std::thread::spawn(crate::linux_apps::installed);

        #[cfg(windows)]
        let packages = std::thread::spawn(|| {
            let (mut npm, complete) = crate::npm::installed();
            npm.extend(crate::cli::installed(&npm));
            (npm, complete)
        });
        #[cfg(not(windows))]
        let packages = std::thread::spawn(|| (Vec::new(), true));

        Self { desktop, packages }
    }

    pub fn finish(
        self,
        rules: &crate::rules::Catalog,
        preview: Option<impl Fn(Vec<AppEntry>)>,
    ) -> Inventory {
        #[cfg(windows)]
        {
            let (sender, msix) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(crate::msix::Snapshot::scan());
            });
            let (mut apps, win32_complete) = self.desktop.join().unwrap_or_default();
            let ready = msix.try_recv().ok();
            let publish = |mut list: Vec<AppEntry>| {
                if let Some(send) = &preview {
                    classify(&mut list, rules);
                    // Previews may include unverified package policies. Never
                    // issue action tokens until the inventory has settled.
                    for app in &mut list {
                        app.action_token.clear();
                    }
                    send(list);
                }
            };
            let show_early = preview.is_some() && !apps.is_empty() && !self.packages.is_finished();
            if show_early {
                publish(apps.clone());
            }
            let (packages, npm_complete) = self.packages.join().unwrap_or_default();
            apps.extend(packages);
            crate::cli::managers::merge(&mut apps);
            if !show_early && preview.is_some() && !apps.is_empty() && ready.is_none() {
                publish(apps.clone());
            }
            let msix = ready
                .or_else(|| msix.recv_timeout(std::time::Duration::from_secs(16)).ok())
                .and_then(Result::ok);
            let mut msix_complete = false;
            if let Some(snapshot) = msix {
                if preview.is_some() {
                    if let Some(rows) = snapshot.preview() {
                        let mut list = apps.clone();
                        list.extend(rows);
                        publish(list);
                    }
                }
                let (rows, checked) = snapshot.resolve();
                msix_complete = checked;
                apps.extend(rows);
            }
            classify(&mut apps, rules);
            Inventory {
                apps,
                complete: npm_complete && msix_complete && win32_complete,
                win32_complete,
                npm_complete,
                msix_complete,
            }
        }
        #[cfg(not(windows))]
        {
            let _ = preview;
            let (mut apps, win32_complete) = self.desktop.join().unwrap_or_default();
            let (packages, npm_complete) = self.packages.join().unwrap_or_default();
            apps.extend(packages);
            classify(&mut apps, rules);
            Inventory {
                apps,
                complete: win32_complete && npm_complete,
                win32_complete,
                npm_complete,
                msix_complete: true,
            }
        }
    }
}

pub fn list_installed(rules: &crate::rules::Catalog) -> Inventory {
    Scan::start().finish(rules, None::<fn(Vec<AppEntry>)>)
}

pub fn shares_data(app: &AppEntry, profile: &str) -> bool {
    if app.data_profile.as_deref() == Some(profile) || app.ai_profile.as_deref() == Some(profile) {
        return true;
    }
    let name = app.name.to_lowercase();
    let terms: &[_] = match profile {
        "codex" => &["codex", "chatgpt"],
        "claude" => &["claude"],
        _ => &[],
    };
    terms.iter().any(|term| name.contains(term))
}

pub fn standalone_cli(profile: &str) -> bool {
    let name = match profile {
        "codex" => "codex",
        "claude" => "claude",
        _ => return false,
    };
    #[cfg(windows)]
    {
        let names = ["exe", "cmd", "ps1"].map(|ext| format!("{name}.{ext}"));
        return std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path)
                .any(|dir| dir.is_absolute() && names.iter().any(|file| dir.join(file).is_file()))
        });
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path)
                .any(|dir| dir.is_absolute() && dir.join(name).is_file())
        })
    }
}

#[cfg(windows)]
mod win_uninstall {
    use super::*;

// A bootstrapper may return success before its child finishes. Only poll the
// original registration. Never start the uninstaller twice, even on timeout.
fn wait_for_absence(
    mut absent: impl FnMut() -> std::io::Result<bool>,
    mut pause: impl FnMut(),
) -> bool {
    for attempt in 0..=32 {
        match absent() {
            Ok(true) => return true,
            Ok(false) if attempt < 32 => pause(),
            _ => return false,
        }
    }
    false
}

pub fn confirm_win32_removal(app: &AppEntry) -> bool {
    let Install::Win32 {
        branch,
        subkey,
        msi,
    } = &app.install
    else {
        return false;
    };
    if subkey.is_empty() || subkey.contains(['\\', '\0']) || (*msi && !product_code(subkey)) {
        return false;
    }
    let hive = hive_for(*branch);
    let key = format!("{}\\{}", hive.path, subkey);
    let product = msi.then(|| subkey.encode_utf16().chain([0]).collect::<Vec<_>>());
    let absent = wait_for_absence(
        || match hive.root.open_subkey(&key) {
            Ok(_) => Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // Do not infer removal from an incomplete or hidden ARP entry.
                Ok(product.as_ref().is_none_or(|code| unsafe {
                    MsiQueryProductStateW(code.as_ptr()) == INSTALLSTATE_UNKNOWN
                }))
            }
            Err(error) => Err(error),
        },
        || std::thread::sleep(std::time::Duration::from_millis(500)),
    );
    if !absent {
        return false;
    }
    // Keep the original full Win32 inventory check after the targeted wait.
    let (remaining, complete) = registry_apps();
    complete && !remaining.iter().any(|entry| entry.id == app.id)
}

pub(super) fn exe_command(command: &str) -> Result<(std::path::PathBuf, &str), String> {
    use std::path::{Component, Path, Prefix};
    let invalid = "无法确认本机卸载程序，请从 Windows 设置卸载。";
    if command.contains(['\0', '\n', '\r']) {
        return Err(invalid.into());
    }
    let (exe, args) = if let Some(quoted) = command.strip_prefix('"') {
        let (exe, rest) = quoted.split_once('"').ok_or(invalid)?;
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return Err(invalid.into());
        }
        (exe, rest.trim_start())
    } else {
        let end = command
            .to_ascii_lowercase()
            .match_indices(".exe")
            .map(|(i, _)| i + 4)
            .find(|&end| {
                command[end..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
            })
            .ok_or(invalid)?;
        (&command[..end], command[end..].trim_start())
    };
    let path = Path::new(exe);
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || exe[2..].contains([':', '"'])
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err(invalid.into());
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if [
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "wscript.exe",
        "cscript.exe",
        "mshta.exe",
        "rundll32.exe",
        "msiexec.exe",
    ]
    .contains(&name.as_str())
    {
        return Err("该软件的卸载命令需要 Windows 设置处理。".into());
    }
    Ok((path.to_owned(), args))
}

fn valid_process_scope(install_location: &str) -> Option<std::path::PathBuf> {
    use std::path::{Component, Path, Prefix};
    if install_location.contains(['\0', '\n', '\r']) {
        return None;
    }
    let trimmed = install_location.trim().trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    // Require at least two normal path segments (e.g. C:\Program Files\App), never C:\ or C:\Program Files.
    let normal_count = path
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if normal_count < 2 {
        return None;
    }
    Some(path.to_path_buf())
}

pub fn find_running_win32_processes(install_location: &str) -> Vec<(u32, String)> {
    let Some(scope) = valid_process_scope(install_location) else {
        return Vec::new();
    };
    let mut cmd = std::process::Command::new(crate::system::system_program(
        r"WindowsPowerShell\v1.0\powershell.exe",
    ));
    cmd.env("AICLEANER_PROC_ROOT", &scope);
    cmd.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        r"[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); $root = ($env:AICLEANER_PROC_ROOT).TrimEnd('\') + '\'; Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { Write-Output ($_.ProcessId.ToString() + '|' + $_.ExecutablePath) }",
    ]);
    let Ok(output) = crate::system::probe(&mut cmd, std::time::Duration::from_secs(10)) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, path) = line.split_once('|')?;
            Some((pid.trim().parse::<u32>().ok()?, path.trim().to_string()))
        })
        .collect()
}

pub fn stop_win32_processes(install_location: &str) -> Result<usize, String> {
    let procs = find_running_win32_processes(install_location);
    if procs.is_empty() {
        return Ok(0);
    }
    let Some(scope) = valid_process_scope(install_location) else {
        return Ok(0);
    };
    let mut cmd = std::process::Command::new(crate::system::system_program(
        r"WindowsPowerShell\v1.0\powershell.exe",
    ));
    cmd.env("AICLEANER_PROC_ROOT", &scope);
    cmd.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        r"$ErrorActionPreference = 'SilentlyContinue'; $root = ($env:AICLEANER_PROC_ROOT).TrimEnd('\') + '\'; $list = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase) }); foreach ($p in $list) { Stop-Process -Id $p.ProcessId -Force }; for ($i = 0; $i -lt 12; $i++) { Start-Sleep -Milliseconds 250; $left = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase) }); if ($left.Count -eq 0) { break } }",
    ]);
    let _ = crate::system::probe(&mut cmd, std::time::Duration::from_secs(12))?;
    let remaining = find_running_win32_processes(install_location);
    if !remaining.is_empty() {
        return Err(format!(
            "仍有 {} 个应用进程未退出，请先手动关闭应用后再试。",
            remaining.len()
        ));
    }
    Ok(procs.len())
}

fn uninstall_elevated(exe: &std::path::Path, args: &str) -> Result<i32, String> {
    let mut cmd = std::process::Command::new(crate::system::system_program(
        r"WindowsPowerShell\v1.0\powershell.exe",
    ));
    cmd.env("AICLEANER_UNINSTALL_EXE", exe);
    cmd.env("AICLEANER_UNINSTALL_ARGS", args);
    cmd.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        r"[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); $ErrorActionPreference = 'Stop'; $exe = $env:AICLEANER_UNINSTALL_EXE; $arg = $env:AICLEANER_UNINSTALL_ARGS; try { $p = if ([string]::IsNullOrWhiteSpace($arg)) { Start-Process -FilePath $exe -Verb RunAs -Wait -PassThru } else { Start-Process -FilePath $exe -ArgumentList $arg -Verb RunAs -Wait -PassThru }; Write-Output ('EXIT:' + $p.ExitCode) } catch { $msg = $_.Exception.Message; if ($msg -match '1223|canceled|cancelled|取消') { Write-Output 'CANCELLED' } else { throw } }",
    ]);
    let output = crate::system::probe(&mut cmd, std::time::Duration::from_secs(300))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines().rev() {
        if line.trim() == "CANCELLED" {
            return Err("卸载已取消。".into());
        }
        if let Some(code) = line.trim().strip_prefix("EXIT:") {
            if let Ok(n) = code.trim().parse::<i32>() {
                return Ok(n);
            }
        }
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        Err("管理员权限卸载未能正常完成。".into())
    } else {
        Err(stderr.chars().take(400).collect())
    }
}

fn quiet_args_for_same_exe(
    branch: RegistryBranch,
    subkey: &str,
    expected_exe: &std::path::Path,
) -> Option<String> {
    let hive = hive_for(branch);
    let key = hive
        .root
        .open_subkey(format!("{}\\{}", hive.path, subkey))
        .ok()?;
    let quiet = string_val(&key, "QuietUninstallString");
    if quiet.is_empty() {
        return None;
    }
    let expanded = expand(&quiet);
    let (quiet_exe, quiet_args) = exe_command(&expanded).ok()?;
    if quiet_exe
        .to_string_lossy()
        .eq_ignore_ascii_case(&expected_exe.to_string_lossy())
        && !quiet_args.is_empty()
    {
        Some(quiet_args.to_string())
    } else {
        None
    }
}

pub fn uninstall_win32(app: &AppEntry) -> Result<i32, String> {
    uninstall_win32_inner(app, false)
}

fn uninstall_win32_inner(app: &AppEntry, prefer_quiet: bool) -> Result<i32, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let Install::Win32 {
        branch,
        subkey,
        msi,
    } = &app.install
    else {
        return Err("安装来源已变化。".into());
    };
    let mut elevated_target: Option<(std::path::PathBuf, String)> = None;
    let mut command = if *msi {
        if msi_scope(subkey, *branch, &app.name, &app.publisher) != Some(app.install_type.as_str())
            || app.uninstall_string != format!("msiexec.exe /x {subkey}")
        {
            return Err("Windows Installer 信息已变化，请刷新后重新确认。".into());
        }
        let mut cmd = Command::new(crate::system::system_program("msiexec.exe"));
        cmd.args(["/x", subkey]);
        cmd
    } else {
        let expanded = expand(&app.uninstall_string);
        let (exe, default_args) = exe_command(&expanded)?;
        let effective_args = if prefer_quiet {
            quiet_args_for_same_exe(*branch, subkey, &exe)
                .unwrap_or_else(|| default_args.to_string())
        } else {
            default_args.to_string()
        };
        let root = exe.ancestors().last().ok_or("无法确认卸载程序位置。")?;
        use std::os::windows::ffi::OsStrExt;
        let drive: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
        if !matches!(
            unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) },
            2 | 3 | 6
        ) || !exe.is_file()
        {
            return Err("找不到本机卸载程序，请从 Windows 设置核对。".into());
        }
        elevated_target = Some((exe.clone(), effective_args.clone()));
        let mut cmd = Command::new(exe);
        cmd.raw_arg(&effective_args);
        cmd
    };
    match command.status() {
        Ok(status) => Ok(status.code().unwrap_or(-1)),
        Err(e) => match e.raw_os_error() {
            Some(1223) => Err("卸载已取消。".into()),
            Some(740) => {
                if let Some((exe, args)) = elevated_target {
                    uninstall_elevated(&exe, &args)
                } else {
                    Err("此卸载程序需要管理员权限。请从 Windows 设置卸载。".into())
                }
            }
            _ => Err(e.to_string()),
        },
    }
}

pub fn uninstall_windows_app(app: &AppEntry) -> Result<(), String> {
    match &app.install {
        Install::Win32 { .. } => {
            let code = uninstall_win32_inner(app, true)?;
            if !confirm_win32_removal(app) {
                return Err(format!(
                    "卸载程序已退出 (code={code})，但仍检测到应用注册表项存在，已停止后续清理。"
                ));
            }
            Ok(())
        }
        Install::Npm {
            node,
            cli,
            prefix,
            package,
        } => crate::npm::uninstall(node, cli, prefix, package).map(|_| ()),
        Install::Managed { .. } => crate::cli::managers::remove(app),
        Install::Msix { full_name, family } => crate::msix::uninstall(full_name, family),
        _ => Err(format!("暂不支持通过 CLI 卸载该来源：{}", app.install_type)),
    }
}

pub fn expand(value: &str) -> String {
    let mut result = String::new();
    for (i, part) in value.trim().split('%').enumerate() {
        if i % 2 == 0 {
            result.push_str(part);
        } else if let Ok(val) = std::env::var(part) {
            result.push_str(&val);
        } else {
            result.push('%');
            result.push_str(part);
            result.push('%');
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_requires_a_local_executable_and_an_unambiguous_command() {
        for invalid in [
            r"msiexec.exe /x {code}",
            r"C:\Windows\System32\msiexec.exe /x {code}",
            r"\\server\share\remove.exe",
            r"\\?\C:\dir\remove.exe",
            r"C:remove.exe",
            r"C:\Temp\..\a.exe",
            r"C:\a.txt:remove.exe",
            r"C:\Windows\System32\cmd.exe /c exit",
            "\"C:\\dir\\remove.exe\"other",
            "C:\\dir\\remove.exe\nwhich",
        ] {
            assert!(exe_command(invalid).is_err());
        }
        for command in [
            r#""C:\Program Files\软件\卸载.exe" /test"#,
            r"C:\Program Files\软件\卸载.exe /test",
        ] {
            let (bin, args) = exe_command(command).unwrap();
            assert_eq!(bin, std::path::Path::new(r"C:\Program Files\软件\卸载.exe"));
            assert_eq!(args, "/test");
        }
    }

    #[test]
    fn msi_requires_the_complete_product_code() {
        assert!(product_code("{12345678-ABCD-ABCD-ABCD-1234567890ab}"));
        for bad in [
            "{12345678-ABCD-ABCD-ABCD-1234567890az}",
            "{1234-5678ABCD-ABCD-ABCD-1234567890ab}",
            "{------------------------------------}",
            "{12345678-ABCD-ABCD-ABCD-1234567890ab} /q",
            "12345678-ABCD-ABCD-ABCD-1234567890ab",
        ] {
            assert!(!product_code(bad));
        }
    }

    #[test]
    fn removal_waits_for_a_child_but_never_guesses_on_timeout_or_read_error() {
        use std::io::{Error, ErrorKind};
        let mut retries = 0;
        assert!(wait_for_absence(|| Ok(true), || panic!("unexpected wait")));
        let mut delayed = (0..=24).map(|n| Ok(n == 24));
        assert!(wait_for_absence(
            || delayed.next().unwrap(),
            || retries += 1
        ));
        assert_eq!(retries, 24);
        retries = 0;
        assert!(!wait_for_absence(|| Ok(false), || retries += 1));
        assert_eq!(retries, 32);
        assert!(!wait_for_absence(
            || Err(Error::from(ErrorKind::PermissionDenied)),
            || panic!("read error must stop polling")
        ));
    }

    #[test]
    fn process_scope_rejects_shallow_or_invalid_roots() {
        for bad in [
            "",
            r"C:\",
            r"C:\Program Files",
            r"\\server\share\Croli",
            r"C:\Program Files\..\Croli",
            "C:\\Program Files\\Croli\n",
            "C:\\Program Files\\Croli\nfoo",
        ] {
            assert!(valid_process_scope(bad).is_none(), "should reject {bad:?}");
        }
        assert_eq!(
            valid_process_scope(r"C:\Program Files\Croli\"),
            Some(std::path::PathBuf::from(r"C:\Program Files\Croli"))
        );
    }
}
}

#[cfg(windows)]
pub use win_uninstall::{
    confirm_win32_removal, expand, find_running_win32_processes, stop_win32_processes,
    uninstall_win32, uninstall_windows_app,
};
