//! Windows package manager evidence. Discovery never runs a manager or shim.
//! Command arguments and package IDs come from this module, never from the UI
//! or the registry UninstallString.
use super::*;
use crate::{
    model::{ManagerCommand, RegistryBranch},
    system, util,
};
use serde_json::Value;
use std::{process::Command, time::Duration};

const WINGET_ID: &str = "Anthropic.ClaudeCode";
const WINGET_KEY: &str = "Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe";
const SCOOP_ID: &str = "claude-code";

pub(crate) fn local(p: &Path) -> bool {
    local_path(p) && !p.components().any(|c| matches!(c, Component::ParentDir))
}
pub(crate) fn winget_key(sub: &str) -> bool {
    sub.eq_ignore_ascii_case(WINGET_KEY)
}

fn home_var(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| local(p))
}
fn key(p: &Path) -> String {
    p.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .trim_end_matches('\\')
        .to_lowercase()
}
fn stamp_key(file: &Path) -> Option<String> {
    let info = stamp(&File::open(file).ok()?)?;
    let Identity(a, b, c) = info.identity;
    Some(format!("{a}:{b}:{c}:{}:{}", info.size, info.modified))
}
fn action(
    program: PathBuf,
    args: Vec<String>,
    cwd: &Path,
    target: &Path,
    proof_files: &[&Path],
) -> Option<Box<ManagerCommand>> {
    if !local(&program)
        || !local(cwd)
        || !local(target)
        || !program.is_file()
        || !cwd.is_dir()
        || !target.is_file()
    {
        return None;
    }
    let mut proof = vec![stamp_key(target)?];
    for file in proof_files {
        proof.push(stamp_key(file)?);
    }
    Some(Box::new(ManagerCommand {
        program,
        args,
        cwd: cwd.into(),
        target: target.into(),
        proof: proof.join("|"),
    }))
}
fn manager_app(
    manager: &str,
    scope: &str,
    exe: &Path,
    version: String,
    removal: Option<Box<ManagerCommand>>,
) -> AppEntry {
    AppEntry {
        id: format!(
            "{}|{}|{CLAUDE_PACKAGE}",
            manager.to_ascii_lowercase(),
            key(exe)
        ),
        name: "Claude Code".into(),
        version,
        publisher: "Anthropic".into(),
        install_date: String::new(),
        size_kb: exe.metadata().map_or(0, |m| m.len() / 1024),
        install_location: exe.to_string_lossy().into_owned(),
        install_type: format!("{manager} · {scope}"),
        uninstall_string: String::new(),
        icon_source: None,
        action_token: String::new(),
        backup_profile: None,
        ai_profile: None,
        kind: manager.to_ascii_lowercase(),
        has_npm: false,
        can_uninstall: removal.is_some(),
        install: Install::Managed {
            package: CLAUDE_PACKAGE.into(),
            removal,
        },
        data_profile: Some("claude".into()),
    }
}
fn winget_program() -> Option<PathBuf> {
    // Resolve the installed App Installer package. A file named winget.exe on
    // PATH (or a replacement for the per-user App Execution Alias) is not proof.
    let output = system::powershell(
        r#"
$apps = @(Get-AppxPackage -Name Microsoft.DesktopAppInstaller | Where-Object {
    $_.PackageFamilyName -eq 'Microsoft.DesktopAppInstaller_8wekyb3d8bbwe' -and
    ($_.SignatureKind -eq 'Store' -or $_.SignatureKind -eq 'System')
})
if ($apps.Count -eq 1) { $apps[0].InstallLocation }
"#,
        Duration::from_secs(8),
    )
    .ok()?;
    let root = PathBuf::from(output.trim());
    let real = canonical_local(&root)?;
    let exe = root.join("winget.exe");
    if !basename_is(real.parent()?, "WindowsApps")
        || canonical_local(&exe)?.parent() != Some(real.as_path())
    {
        return None;
    }
    executable(&exe)?;
    Some(exe)
}

fn merge_winget(apps: &mut Vec<AppEntry>, machine: bool, root: &Path, winget: Option<&Path>) {
    let rows: Vec<_> = apps
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.install {
            Install::Win32 {
                branch,
                subkey,
                msi: false,
            } if winget_key(subkey)
                && matches!(
                    branch,
                    RegistryBranch::Machine32 | RegistryBranch::Machine64
                ) == machine =>
            {
                Some(i)
            }
            _ => None,
        })
        .collect();
    let mut dirs = BTreeMap::new();
    let mut add = |dir: PathBuf| {
        if !local(&dir) || !basename_is(&dir, WINGET_KEY) {
            return;
        }
        let exe = dir.join("claude.exe");
        if let (Some(real), Some(parent)) = (canonical_local(&exe), canonical_local(&dir)) {
            if real.parent() == Some(parent.as_path())
                && basename_is(&real, "claude.exe")
                && executable(&real).is_some()
            {
                dirs.insert(key(&real), exe);
            }
        }
    };
    add(root.join("Packages").join(WINGET_KEY));
    if let Some(dest) = canonical_local(&root.join(r"Links\claude.exe")) {
        if basename_is(&dest, "claude.exe") {
            if let Some(parent) = dest.parent() {
                add(parent.into());
            }
        }
    }
    for &i in &rows {
        let path = PathBuf::from(&apps[i].install_location);
        if local(&path) {
            add(path);
        }
    }
    let only = dirs.len() == 1;
    let scope = if machine { "系统" } else { "用户" };
    let registered = !rows.is_empty();
    let version = rows
        .first()
        .map(|&i| apps[i].version.clone())
        .unwrap_or_default();
    for &i in &rows {
        apps[i].kind = "winget".into();
        apps[i].install_type = format!("WinGet · {scope}");
        apps[i].data_profile = Some("claude".into());
        // An orphan registration is not a verified portable executable.
        if !only {
            apps[i].can_uninstall = false;
            apps[i].uninstall_string.clear();
            apps[i].install = Install::Managed {
                package: CLAUDE_PACKAGE.into(),
                removal: None,
            };
        }
    }
    let mut replacements = vec![];
    for exe in dirs.into_values() {
        let may_remove = only
            && registered
            && rows.iter().all(|&i| {
                let a = &apps[i];
                a.can_uninstall
                    && (a.install_location.is_empty()
                        || Path::new(&a.install_location)
                            .canonicalize()
                            .is_ok_and(|p| Some(p) == exe.parent().and_then(canonical_local)))
            });
        let removal = winget.filter(|_| may_remove).and_then(|cmd| {
            action(
                cmd.into(),
                [
                    "uninstall",
                    "--id",
                    WINGET_ID,
                    "--exact",
                    "--source",
                    "winget",
                    "--scope",
                    if machine { "machine" } else { "user" },
                    "--silent",
                    "--disable-interactivity",
                ]
                .map(str::to_owned)
                .into(),
                &util::home_dir(),
                &exe,
                &[cmd],
            )
        });
        let mut row = manager_app("WinGet", scope, &exe, version.clone(), removal);
        if let Some(&idx) = rows.first() {
            row.install_date = apps[idx].install_date.clone();
        }
        replacements.push(row);
    }
    if only {
        for i in rows.into_iter().rev() {
            apps.remove(i);
        }
    }
    apps.extend(replacements);
}

fn scoop_app(root: &Path, machine: bool, scoop_home: &Path) -> Option<AppEntry> {
    let folder = root.join(r"apps\claude-code");
    let base = canonical_local(&folder)?;
    let current = canonical_local(&folder.join("current"))?;
    if current.parent() != Some(base.as_path()) {
        return None;
    }
    let version = current.file_name()?.to_str()?;
    if !valid_version(version) {
        return None;
    }
    let manifest_path = current.join("manifest.json");
    let info: Value = manifest(&manifest_path)?;
    if info.get("version")?.as_str()? != version || info.get("bin")?.as_str()? != "claude.exe" {
        return None;
    }
    let exe = current.join("claude.exe");
    if canonical_local(&exe)?.parent() != Some(current.as_path()) {
        return None;
    }
    executable(&exe)?;
    let shim = root.join(r"shims\claude.shim");
    let shim_matches = small_file(&shim)
        .and_then(|b| String::from_utf8(b).ok())
        .is_some_and(|text| {
            text.trim_start_matches('\u{feff}').lines().any(|l| {
                l.split_once('=').is_some_and(|(k, v)| {
                    k.trim() == "path"
                        && canonical_local(Path::new(v.trim().trim_matches('"'))).as_deref()
                            == Some(exe.as_path())
                })
            })
        });
    let clean_manifest = ["pre_uninstall", "post_uninstall", "uninstaller"]
        .iter()
        .all(|k| {
            info.get(k).is_none()
                && info
                    .get("architecture")
                    .and_then(|a| a.as_object())
                    .is_none_or(|arches| arches.values().all(|d| d.get(k).is_none()))
        });
    let script = scoop_home.join(r"apps\scoop\current\bin\scoop.ps1");
    let removal = if shim_matches
        && clean_manifest
        && executable(&root.join(r"shims\claude.exe")).is_some()
        && script.is_file()
        && canonical_local(&script)
            .zip(canonical_local(&scoop_home.join(r"apps\scoop")))
            .is_some_and(|(script, root)| script.starts_with(root))
    {
        let ps = system::system_program(r"WindowsPowerShell\v1.0\powershell.exe");
        let mut args = vec![
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-File",
            script.to_str()?,
            "uninstall",
            SCOOP_ID,
        ];
        if machine {
            args.push("--global");
        }
        action(
            ps,
            args.into_iter().map(str::to_owned).collect(),
            &util::home_dir(),
            &exe,
            &[&script, &manifest_path, &shim],
        )
    } else {
        None
    };
    Some(manager_app(
        "Scoop",
        if machine { "系统" } else { "用户" },
        &folder.join("current/claude.exe"),
        version.to_string(),
        removal,
    ))
}

fn manager_node(name: &str, compatible: impl Fn(u32) -> bool) -> Option<(PathBuf, PathBuf)> {
    let mut paths = Vec::new();
    if let Some(p) = home_var("NVM_SYMLINK") {
        paths.push(p);
    }
    if let Some(p) = home_var("ProgramFiles") {
        paths.push(p.join("nodejs"));
    }
    let mut bases = paths.clone();
    if let Some(p) = home_var("APPDATA") {
        bases.push(p.join("npm"));
    }
    if let Some(p) = home_var("NPM_CONFIG_PREFIX") {
        bases.push(p);
    }
    for dir in bases {
        let root = dir.join("node_modules").join(name);
        let Some(pkg) = manifest::<Value>(&root.join("package.json")) else {
            continue;
        };
        if pkg["name"] != name {
            continue;
        }
        let Some(major) = pkg["version"]
            .as_str()
            .and_then(|v| v.split('.').next())
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if !compatible(major) {
            continue;
        }
        let raw = pkg["bin"][name].as_str().unwrap_or("").replace('/', "\\");
        let bin = raw.strip_prefix(".\\").unwrap_or(&raw);
        if !matches!(
            (name, bin),
            ("pnpm", "bin\\pnpm.cjs" | "bin\\pnpm.mjs" | "bin\\pnpm.js") | ("yarn", "bin\\yarn.js")
        ) {
            continue;
        }
        let script = root.join(bin);
        if !script.is_file()
            || !canonical_local(&script)
                .zip(canonical_local(&root))
                .is_some_and(|(a, b)| a.starts_with(b))
        {
            continue;
        }
        if let Some(node) = std::iter::once(&dir)
            .chain(paths.iter())
            .map(|p| p.join("node.exe"))
            .find(|n| executable(n).is_some())
        {
            return Some((node, script));
        }
    }
    None
}

fn global_action(row: &AppEntry) -> Option<Box<ManagerCommand>> {
    let name = &row.name;
    if !crate::npm::valid_name(name) || crate::npm::local_profile(name).is_none() {
        return None;
    }
    let folder = Path::new(&row.install_location);
    let modules = if name.starts_with('@') {
        folder.parent()?.parent()?
    } else {
        folder.parent()?
    };
    if !basename_is(modules, "node_modules") {
        return None;
    }
    let group = modules.parent()?;
    let target = folder.join("package.json");
    let top = group.join("package.json");
    let source: Value = manifest(&top)?;
    source.get("dependencies")?.get(name)?;
    let pkg: Value = manifest(&target)?;
    if pkg["name"] != name.as_str() || pkg["version"] != row.version {
        return None;
    }
    let home = util::home_dir();
    // Do not trust or run package-provided shims. Only a known manager may
    // update its own install state. No projects, cache roots or purge flags.
    match row.kind.as_str() {
        "pnpm" => {
            let versioned = group.parent()?.file_name()?.to_str()? == "v11";
            let (node, script) = manager_node("pnpm", |major| {
                if versioned {
                    major >= 11
                } else if basename_is(group, "5") {
                    (7..=10).contains(&major)
                } else {
                    major < 7
                }
            })?;
            let base = if versioned {
                group.parent()?.parent()?
            } else if basename_is(group, "5") {
                group.parent()?
            } else {
                group
            };
            let expected = home_var("PNPM_CONFIG_GLOBAL_DIR")
                .or_else(|| home_var("NPM_CONFIG_GLOBAL_DIR"))
                .or_else(|| home_var("PNPM_HOME").map(|h| h.join("global")))
                .or_else(|| home_var("LOCALAPPDATA").map(|p| p.join(r"pnpm\global")))?;
            if canonical_local(&expected)? != canonical_local(base)? {
                return None;
            }
            let args = [
                script.to_str()?,
                "remove",
                "--global",
                "--global-dir",
                base.to_str()?,
                name,
            ]
            .map(str::to_owned)
            .into();
            action(node.clone(), args, &home, &target, &[&node, &script, &top])
        }
        "yarn" => {
            let (node, script) = manager_node("yarn", |major| major == 1)?;
            let args = [
                script.to_str()?,
                "global",
                "remove",
                name,
                "--global-folder",
                group.to_str()?,
                "--offline",
                "--ignore-scripts",
                "--non-interactive",
            ]
            .map(str::to_owned)
            .into();
            action(node.clone(), args, &home, &target, &[&node, &script, &top])
        }
        "bun" => {
            let install = home_var("BUN_INSTALL").unwrap_or_else(|| home.join(".bun"));
            let exe = install.join(r"bin\bun.exe");
            executable(&exe)?;
            let expected = home_var("BUN_INSTALL_GLOBAL_DIR")
                .unwrap_or_else(|| install.join(r"install\global"));
            if canonical_local(&expected)? != canonical_local(group)? {
                return None;
            }
            let args = ["remove", "--global", "--ignore-scripts", "--offline", name]
                .map(str::to_owned)
                .into();
            action(exe.clone(), args, &home, &target, &[&exe, &top])
        }
        _ => None,
    }
}

fn node_sources(apps: &mut [AppEntry]) {
    let mut counts = BTreeMap::new();
    for a in apps
        .iter()
        .filter(|a| matches!(a.kind.as_str(), "pnpm" | "bun" | "yarn"))
    {
        *counts
            .entry((a.kind.clone(), a.name.clone()))
            .or_insert(0usize) += 1;
    }
    for app in apps
        .iter_mut()
        .filter(|a| matches!(a.kind.as_str(), "pnpm" | "bun" | "yarn"))
    {
        let removal = if counts[&(app.kind.clone(), app.name.clone())] == 1 {
            global_action(app)
        } else {
            None
        };
        app.can_uninstall = removal.is_some();
        app.install = Install::Managed {
            package: app.name.clone(),
            removal,
        };
    }
}

pub(crate) fn merge(apps: &mut Vec<AppEntry>) {
    let home = util::home_dir();
    let local = home_var("LOCALAPPDATA");
    let alias = apps
        .iter()
        .any(|a| matches!(&a.install,Install::Win32{subkey,msi:false,..} if winget_key(subkey)))
        .then(winget_program)
        .flatten();
    if let Some(base) = &local {
        merge_winget(
            apps,
            false,
            &base.join(r"Microsoft\WinGet"),
            alias.as_deref(),
        );
    }
    if let Some(p) = home_var("ProgramFiles") {
        merge_winget(apps, true, &p.join("WinGet"), alias.as_deref());
    }
    for row in apps.iter_mut() {
        if matches!(&row.install,Install::Win32{subkey,msi:false,..} if winget_key(subkey)) {
            row.can_uninstall = false;
            row.uninstall_string.clear();
        }
    }
    let scoop = home_var("SCOOP").unwrap_or_else(|| home.join("scoop"));
    let global =
        home_var("SCOOP_GLOBAL").or_else(|| home_var("PROGRAMDATA").map(|p| p.join("scoop")));
    if let Some(a) = scoop_app(&scoop, false, &scoop) {
        apps.push(a);
    }
    if let Some(g) = global.filter(|d| key(d) != key(&scoop)) {
        if let Some(a) = scoop_app(&g, true, &scoop) {
            apps.push(a);
        }
    }
    deduplicate_native(apps);
    node_sources(apps);
}

fn deduplicate_native(apps: &mut Vec<AppEntry>) {
    // A second PATH entry or a hard link to a managed binary is not another
    // native installation. An independent copied executable is still distinct.
    let owners: BTreeSet<_> = apps
        .iter()
        .filter(|a| matches!(a.kind.as_str(), "winget" | "scoop"))
        .filter_map(|a| stamp(&executable(Path::new(&a.install_location))?).map(|s| s.identity))
        .collect();
    if !owners.is_empty() {
        apps.retain(|a| {
            !matches!(a.install, Install::StandaloneCli(CliProduct::Claude))
                || File::open(&a.install_location)
                    .ok()
                    .and_then(|f| stamp(&f))
                    .is_none_or(|s| !owners.contains(&s.identity))
        });
    }
}

pub(crate) fn remove(app: &AppEntry) -> Result<(), String> {
    // Only use the freshly enumerated source, including its proof of executable,
    // manager entry point and package metadata. Never parse user command text.
    let current = crate::registry::list_installed(&crate::rules::Catalog::baseline());
    let now = crate::workflow::confirm(&current, &app.id, &app.action_token)?;
    if !current.complete || !now.can_uninstall {
        return Err("管理器清单或卸载权限已变化。".into());
    }
    let app = &now;
    let Install::Managed {
        removal: Some(spec),
        ..
    } = &app.install
    else {
        return Err("管理器或安装范围未确认。".into());
    };
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env("CI", "true")
        .env("NO_UPDATE_NOTIFIER", "1")
        .env("npm_config_ignore_scripts", "true")
        .env("npm_config_offline", "true")
        .env("PNPM_CONFIG_IGNORE_SCRIPTS", "true")
        .env("PNPM_CONFIG_OFFLINE", "true")
        .env("PNPM_CONFIG_MANAGE_PACKAGE_MANAGER_VERSIONS", "false");
    if app.kind == "bun" {
        let folder = Path::new(&app.install_location);
        let modules = if app.name.starts_with('@') {
            folder.parent().and_then(Path::parent)
        } else {
            folder.parent()
        };
        command.env(
            "BUN_INSTALL_GLOBAL_DIR",
            modules.and_then(Path::parent).ok_or("缺少全局目录。")?,
        );
    }
    let result = system::probe(&mut command, Duration::from_secs(120))?;
    if !result.status.success() {
        return Err(format!(
            "{} 未完成卸载（{}）。请核对原安装目录，未执行手动删除。",
            app.install_type, result.status
        ));
    }
    if spec.target.try_exists().unwrap_or(true) {
        return Err("原始软件包仍在，不能确认卸载。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cli::tests::{junction, pe},
        tests::Fixture,
    };

    fn installed_file(root: &Path, name: &str) -> PathBuf {
        let p = root.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, pe(23)).unwrap();
        p
    }
    fn registration(dir: &Path, allowed: bool, branch: RegistryBranch) -> AppEntry {
        let mut app = manager_app("WinGet", "用户", dir, "2.1.107".into(), None);
        app.id = "arp-sample".into();
        app.can_uninstall = allowed;
        app.uninstall_string = "never-execute-from-ARP".into();
        app.install = Install::Win32 {
            branch,
            subkey: WINGET_KEY.into(),
            msi: false,
        };
        app
    }
    #[test]
    fn a_native_alias_is_merged_but_an_independent_copy_stays_visible() {
        let f = Fixture::new();
        let managed = installed_file(&f.path, "claude.exe");
        let alias = f.path.join("linked.exe");
        let separate = f.path.join("separate.exe");
        fs::hard_link(&managed, &alias).unwrap();
        fs::copy(&managed, &separate).unwrap();
        let portable = manager_app("WinGet", "用户", &managed, String::new(), None);
        let native = |path: &Path| {
            let mut entry = manager_app("cli", "用户", path, String::new(), None);
            entry.install = Install::StandaloneCli(CliProduct::Claude);
            entry
        };
        let mut rows = vec![portable, native(&alias), native(&separate)];
        deduplicate_native(&mut rows);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].install_location, separate.to_string_lossy());
    }

    #[test]
    fn winget_unifies_registration_and_portable_without_using_shell_or_purge() {
        let f = Fixture::new();
        let folder = f.path.join("Packages").join(WINGET_KEY);
        let exe = installed_file(&folder, "claude.exe");
        let manager = installed_file(&f.path, "winget.exe");
        let mut rows = vec![registration(&folder, true, RegistryBranch::User)];
        merge_winget(&mut rows, false, &f.path, Some(&manager));
        assert_eq!(rows.len(), 1);
        let app = &rows[0];
        assert_eq!(app.local_backup_profile(), Some("claude"));
        assert_eq!(app.install_location, exe.to_string_lossy());
        assert_eq!(app.kind, "winget");
        assert!(app.uninstall_string.is_empty() && app.can_uninstall);
        let Install::Managed {
            removal: Some(cmd), ..
        } = &app.install
        else {
            panic!("missing source")
        };
        assert_eq!(cmd.program, manager);
        assert_eq!(
            cmd.args,
            [
                "uninstall",
                "--id",
                "Anthropic.ClaudeCode",
                "--exact",
                "--source",
                "winget",
                "--scope",
                "user",
                "--silent",
                "--disable-interactivity"
            ]
        );
        let mut machine = vec![registration(&folder, true, RegistryBranch::Machine64)];
        merge_winget(&mut machine, true, &f.path, Some(&manager));
        let Install::Managed {
            removal: Some(cmd), ..
        } = &machine[0].install
        else {
            panic!("machine")
        };
        assert!(cmd.args.iter().any(|s| s == "machine"));
    }
    #[test]
    fn winget_needs_both_a_portable_binary_and_removal_permission() {
        let f = Fixture::new();
        let folder = f.path.join("Packages").join(WINGET_KEY);
        let exe = installed_file(&folder, "claude.exe");
        let manager = installed_file(&f.path, "winget.exe");
        for mut rows in [
            vec![],
            vec![registration(&folder, false, RegistryBranch::User)],
        ] {
            merge_winget(&mut rows, false, &f.path, Some(&manager));
            assert_eq!(rows.len(), 1);
            assert!(!rows[0].can_uninstall);
        }
        fs::write(exe, b"not a PE").unwrap();
        let mut rows = vec![registration(&folder, true, RegistryBranch::User)];
        merge_winget(&mut rows, false, &f.path, Some(&manager));
        assert!(!rows[0].can_uninstall);
        let mut rows = vec![];
        merge_winget(&mut rows, false, &f.path, Some(&manager));
        assert!(rows.is_empty());
    }
    #[test]
    fn scoop_uses_only_the_current_verified_version_and_matching_shim() {
        let f = Fixture::new();
        let app = f.path.join(r"apps\claude-code");
        let ver = app.join("2.1.355");
        let exe = installed_file(&ver, "claude.exe");
        installed_file(&app.join("2.1.001"), "claude.exe");
        installed_file(&f.path, r"apps\scoop\current\bin\scoop.ps1");
        installed_file(&f.path, r"shims\claude.exe");
        let shim = f.path.join(r"shims\claude.shim");
        fs::write(&shim, format!("path = \"{}\"", exe.display())).unwrap();
        fs::write(
            ver.join("manifest.json"),
            r#"{"version":"2.1.355","bin":"claude.exe"}"#,
        )
        .unwrap();
        assert!(scoop_app(&f.path, false, &f.path).is_none());
        junction(&app.join("current"), &ver);
        let row = scoop_app(&f.path, false, &f.path).unwrap();
        assert_eq!(row.version, "2.1.355");
        let Install::Managed {
            removal: Some(cmd), ..
        } = row.install
        else {
            panic!("incomplete")
        };
        assert!(cmd
            .args
            .ends_with(&["uninstall".into(), "claude-code".into()]));
        assert!(!cmd.args.iter().any(|s| s == "--purge"));
        fs::write(&shim, "path = C:\\unrelated\\claude.exe").unwrap();
        assert!(!scoop_app(&f.path, false, &f.path).unwrap().can_uninstall);
        fs::write(&shim, format!("path = \"{}\"", exe.display())).unwrap();
        fs::write(
            ver.join("manifest.json"),
            r#"{"version":"2.1.355","bin":"claude.exe","pre_uninstall":"unapproved"}"#,
        )
        .unwrap();
        assert!(!scoop_app(&f.path, false, &f.path).unwrap().can_uninstall);
    }
}
