use super::*;
use crate::tests::Fixture;

pub(super) fn pe(marker: u8) -> Vec<u8> {
    let mut bytes = vec![0; 69];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = 64;
    bytes[64..68].copy_from_slice(b"PE\0\0");
    bytes[68] = marker;
    bytes
}

pub(super) fn junction(path: &Path, target: &Path) {
    let ps = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "New-Item -ItemType Junction -Path '{}' -Target '{}' | Out-Null",
        ps(path),
        ps(target)
    );
    crate::system::powershell(&script, std::time::Duration::from_secs(8)).unwrap();
}

fn private_fixture(root: &Path) -> (PathBuf, PathBuf) {
    let dir = root.join("bin");
    let package = root.join(PRIVATE_PACKAGE);
    let platform = package.join(PLATFORM_PACKAGE);
    let target = platform.join(NATIVE_TARGET);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::create_dir_all(&dir).unwrap();
    let mut exe = pe(0);
    fs::write(target, &exe).unwrap();
    exe.extend_from_slice(b"CodexCliLauncher");
    exe.extend(LAUNCHER_TARGET.encode_utf16().flat_map(u16::to_le_bytes));
    fs::write(dir.join("codex.exe"), exe).unwrap();
    fs::write(package.join("package.json"), serde_json::to_vec(&serde_json::json!({
        "name":CODEX_PACKAGE,"version":"0.173.0","optionalDependencies":{"@openai/codex-win32-x64":"npm:@openai/codex@0.173.0-win32-x64"}
    })).unwrap()).unwrap();
    fs::write(
        platform.join("package.json"),
        r#"{"name":"@openai/codex","version":"0.173.0-win32-x64"}"#,
    )
    .unwrap();
    (dir, package)
}

fn codex_fixture(home: &Path, legacy: bool, target: &str) -> (PathBuf, PathBuf, PathBuf) {
    let owner = home.join(r"custom-codex-home\packages\standalone");
    let release = owner.join("releases").join(format!("0.173.0-{target}"));
    let entry_dir = if legacy {
        release.clone()
    } else {
        release.join("bin")
    };
    fs::create_dir_all(&entry_dir).unwrap();
    fs::write(entry_dir.join("codex.exe"), pe(9)).unwrap();
    if legacy {
        fs::create_dir_all(release.join("codex-resources")).unwrap();
        for resource in LEGACY_CODEX_RESOURCES {
            fs::write(release.join(resource), pe(7)).unwrap();
        }
    } else {
        fs::write(release.join("codex-package.json"), serde_json::to_vec(&serde_json::json!({
            "layoutVersion":1,"version":"0.173.0","variant":"codex","target":target,"entrypoint":"bin/codex.exe"
        })).unwrap()).unwrap();
    }
    junction(&owner.join("current"), &release);
    let visible = home.join("windows-path");
    let current = if legacy {
        owner.join("current")
    } else {
        owner.join(r"current\bin")
    };
    junction(&visible, &current);
    (visible, entry_dir, release)
}

fn claude_fixture(home: &Path) -> (PathBuf, PathBuf) {
    let local = home.join(".local");
    let bin = local.join("bin");
    let versions = local.join(r"share\claude\versions");
    fs::create_dir_all(&versions).unwrap();
    fs::create_dir_all(&bin).unwrap();
    fs::write(versions.join("2.1.316"), pe(3)).unwrap();
    fs::write(versions.join("2.1.317"), pe(4)).unwrap();
    fs::copy(versions.join("2.1.316"), bin.join("claude.exe")).unwrap();
    (bin, versions)
}

fn managed_from(row: &AppEntry, name: &str, path: &Path) -> AppEntry {
    let mut managed = row.clone();
    managed.name = name.into();
    managed.kind = "npm".into();
    managed.install_location = path.to_string_lossy().into_owned();
    managed.install = Install::Other;
    managed
}

#[test]
fn reads_the_existing_private_codex_install_without_executing_it() {
    let fixture = Fixture::new();
    let (dir, _) = private_fixture(&fixture.path);
    let result = scan([dir.clone(), dir], &[]);
    assert_eq!(result.len(), 1);
    let app = &result[0];
    assert_eq!(
        (app.name.as_str(), app.version.as_str(), app.kind.as_str()),
        ("Codex CLI", "0.173.0", "cli")
    );
    assert_eq!(
        crate::rules::Catalog::baseline().identify(app),
        Some("codex")
    );
    assert!(!app.can_uninstall);
}

#[test]
fn reads_both_official_codex_layouts_and_counts_each_selected_install_once() {
    let fixture = Fixture::new();
    let (modern, release_bin, release) =
        codex_fixture(&fixture.path.join("modern"), false, CODEX_TARGETS[0].0);
    let (legacy, legacy_bin, _) =
        codex_fixture(&fixture.path.join("legacy"), true, CODEX_TARGETS[1].0);
    let result = scan(
        [modern.clone(), release_bin.clone(), legacy, legacy_bin],
        &[],
    );
    assert_eq!(result.len(), 2);
    assert!(result
        .iter()
        .all(|app| app.name == "Codex CLI" && app.version == "0.173.0" && !app.can_uninstall));
    fs::write(release.join("codex-package.json"), r#"{"version":"0.174.0","target":"x86_64-pc-windows-msvc","variant":"codex","entrypoint":"bin/codex.exe"}"#).unwrap();
    assert!(scan([modern, release_bin], &[]).is_empty());
}

#[test]
fn reads_the_active_official_claude_copy_instead_of_a_newer_unselected_release() {
    let fixture = Fixture::new();
    let (bin, _versions) = claude_fixture(&fixture.path);
    let result = scan([bin.clone(), bin], &[]);
    assert_eq!(result.len(), 1);
    let app = &result[0];
    assert_eq!(
        (app.name.as_str(), app.version.as_str()),
        ("Claude Code", "2.1.316")
    );
    assert_eq!(
        crate::rules::Catalog::baseline().identify(app),
        Some("claude")
    );
    assert!(!app.can_uninstall);
}

#[test]
fn deduplicates_an_npm_owned_codex_package_but_keeps_a_separate_install() {
    let fixture = Fixture::new();
    let (dir, package) = private_fixture(&fixture.path.join("first"));
    let (second, _, _) = codex_fixture(&fixture.path.join("separate"), false, CODEX_TARGETS[0].0);
    let standalone = scan([dir.clone()], &[]).pop().unwrap();
    let managed = managed_from(&standalone, CODEX_PACKAGE, &package);
    let result = scan([dir, second.clone()], &[managed]);
    assert_eq!(result.len(), 1);
    assert_eq!(
        Path::new(&result[0].install_location),
        second.join("codex.exe")
    );
}

#[test]
fn deduplicates_a_claude_hardlink_to_npm_but_keeps_an_independent_native_copy() {
    let fixture = Fixture::new();
    let (native, _) = claude_fixture(&fixture.path.join("native"));
    let (alias, _) = claude_fixture(&fixture.path.join("alias"));
    let npm = fixture
        .path
        .join(r"npm\node_modules\@anthropic-ai\claude-code");
    fs::create_dir_all(npm.join("bin")).unwrap();
    let npm_exe = npm.join(r"bin\claude.exe");
    fs::write(&npm_exe, pe(3)).unwrap();
    let alias_exe = alias.join("claude.exe");
    fs::remove_file(&alias_exe).unwrap();
    fs::hard_link(&npm_exe, &alias_exe).unwrap();

    let independent = scan([native.clone()], &[]).pop().unwrap();
    let managed = managed_from(&independent, CLAUDE_PACKAGE, &npm);
    let result = scan([alias, native.clone(), npm.join("bin")], &[managed]);
    assert_eq!(result.len(), 1);
    assert_eq!(
        Path::new(&result[0].install_location),
        native.join("claude.exe")
    );
}

#[test]
fn ignores_npm_shims_desktop_binaries_and_a_claude_launcher_that_matches_no_version() {
    let fixture = Fixture::new();
    let (dir, package) = private_fixture(&fixture.path.join("private"));
    let (claude, _) = claude_fixture(&fixture.path.join("claude"));
    let shims = fixture.path.join("npm");
    let desktop = fixture.path.join(r"desktop\app\resources");
    fs::create_dir_all(&shims).unwrap();
    fs::create_dir_all(&desktop).unwrap();
    for shim in ["codex.cmd", "codex.ps1", "claude.cmd", "claude.ps1"] {
        fs::write(shims.join(shim), "npm launcher").unwrap();
    }
    fs::write(desktop.join("codex.exe"), pe(0)).unwrap();
    fs::write(desktop.join("claude.exe"), pe(0)).unwrap();
    fs::write(claude.join("claude.exe"), pe(8)).unwrap();
    fs::write(
        package.join(PLATFORM_PACKAGE).join("package.json"),
        r#"{"name":"@openai/codex","version":"0.180.0-win32-x64"}"#,
    )
    .unwrap();
    assert!(scan([shims, desktop, dir, claude], &[]).is_empty());
}

fn node_cli_fixture(
    prefix: &Path,
    package: &str,
    command: &str,
    bin: &str,
    version: &str,
) -> PathBuf {
    let root = prefix.join("node_modules").join(package);
    let entry = root.join(bin);
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(
        root.join("package.json"),
        serde_json::to_vec(&serde_json::json!({
            "name": package,
            "version": version,
            "bin": { (command): bin }
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(&entry, pe(3)).unwrap();
    let shim_path = format!(
        r"node_modules\{}\{}",
        package.replace('/', "\\"),
        bin.replace('/', "\\")
    );
    let invocation = if bin.ends_with(".exe") {
        format!(r#""%dp0%\{shim_path}"  %*"#)
    } else {
        format!(
            r#"endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\{shim_path}" %*"#
        )
    };
    fs::write(
        prefix.join(format!("{command}.cmd")),
        format!("@ECHO off\r\n{invocation}\r\n"),
    )
    .unwrap();
    fs::write(
        prefix.join(format!("{command}.ps1")),
        format!("& \"node$exe\" \"$basedir/node_modules/{package}/{bin}\" $args\n"),
    )
    .unwrap();
    root
}

fn bun_cli(agent: &str) -> Vec<u8> {
    let mut bytes = pe(0);
    bytes.resize(512, 0);
    bytes[68..70].copy_from_slice(&0x8664_u16.to_le_bytes());
    bytes[70..72].copy_from_slice(&1_u16.to_le_bytes());
    let argv = format!("--user-agent=opencode/{agent} --use-system-ca --\0");
    let mut section = vec![0; 8];
    section.extend(argv.as_bytes());
    let mut offsets = [0; 32];
    offsets[..8].copy_from_slice(&(argv.len() as u64).to_le_bytes());
    offsets[24..28].copy_from_slice(&(argv.len() as u32).to_le_bytes());
    section.extend(offsets);
    section.extend(b"\n---- Bun! ----\n");
    let virtual_size = section.len() as u32;
    section[..8].copy_from_slice(&(u64::from(virtual_size) - 8).to_le_bytes());
    bytes[88..92].copy_from_slice(b".bun");
    bytes[96..100].copy_from_slice(&virtual_size.to_le_bytes());
    bytes[104..108].copy_from_slice(&512_u32.to_le_bytes());
    bytes[108..112].copy_from_slice(&512_u32.to_le_bytes());
    section.resize(512, 0);
    bytes.extend(section);
    bytes
}

#[test]
fn reads_gemini_npm_targets_from_path_and_ignores_npx_name_only_and_broken_shims() {
    let fixture = Fixture::new();
    let global = fixture.path.join("npm-global");
    let extra = fixture.path.join("conda-env");
    let temporary = fixture.path.join(r"npm-cache\_npx\hash");
    let unrelated = fixture.path.join("unrelated");
    let broken = fixture.path.join("broken");
    let pkg = "@google/gemini-cli";
    let bin = "bundle/gemini.js";
    let managed_root = node_cli_fixture(&global, pkg, "gemini", bin, "0.73.0");
    node_cli_fixture(&extra, pkg, "gemini", bin, "0.73.0");
    node_cli_fixture(&temporary, pkg, "gemini", bin, "0.73.0");
    let missing = node_cli_fixture(&broken, pkg, "gemini", bin, "0.73.0");
    fs::remove_file(missing.join(bin)).unwrap();
    fs::create_dir_all(&unrelated).unwrap();
    fs::write(unrelated.join("gemini.exe"), pe(7)).unwrap();
    fs::write(unrelated.join("gemini.cmd"), "rem @google/gemini-cli").unwrap();
    // Test PowerShell-only availability at the separate prefix.
    fs::remove_file(extra.join("gemini.cmd")).unwrap();
    let managed = managed_from(&scan([global.clone()], &[])[0], pkg, &managed_root);
    let rows = scan(
        [global, extra.clone(), temporary, unrelated, broken],
        &[managed],
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Gemini CLI");
    assert_eq!(rows[0].version, "0.73.0");
    assert_eq!(
        Path::new(&rows[0].install_location),
        extra.join("gemini.ps1")
    );
    assert_eq!(
        crate::rules::Catalog::baseline().identify(&rows[0]),
        Some("gemini-cli")
    );
    assert!(!rows[0].can_uninstall);
}

#[test]
fn opencode_keeps_separate_zip_copy_and_deduplicates_managed_packages_and_hardlinks() {
    let fixture = Fixture::new();
    let first = fixture.path.join("npm-v1");
    let second = fixture.path.join("npm-v2");
    let v1 = node_cli_fixture(
        &first,
        "opencode-ai",
        "opencode",
        "bin/opencode.exe",
        "1.19.6",
    );
    let v2 = node_cli_fixture(
        &second,
        "@opencode/cli",
        "opencode2",
        "bin/opencode.exe",
        "2.5.0",
    );
    let binary = bun_cli("latest/2.5.0/cli");
    let platform = second.join(r"node_modules\@opencode\cli-windows-x64\bin");
    fs::create_dir_all(&platform).unwrap();
    fs::write(platform.join("opencode.exe"), &binary).unwrap();
    fs::write(v2.join(r"bin\opencode.exe"), &binary).unwrap();
    let alias = fixture.path.join("npm-binary-alias");
    let independent = fixture.path.join("portable");
    let independent_alias = fixture.path.join("portable-alias");
    let impostor = fixture.path.join("impostor");
    let desktop = fixture.path.join(r"desktop\resources");
    for dir in [
        &alias,
        &independent,
        &independent_alias,
        &impostor,
        &desktop,
    ] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::hard_link(platform.join("opencode.exe"), alias.join("opencode.exe")).unwrap();
    fs::write(independent.join("opencode.exe"), &binary).unwrap();
    fs::hard_link(
        independent.join("opencode.exe"),
        independent_alias.join("opencode2.exe"),
    )
    .unwrap();
    fs::write(impostor.join("opencode.exe"), pe(2)).unwrap();
    fs::write(desktop.join("opencode.exe"), &binary).unwrap();
    fs::write(desktop.join("app.asar"), []).unwrap();
    let path_rows = scan([first.clone(), second.clone()], &[]);
    assert_eq!(path_rows.len(), 2);
    let managed = [
        managed_from(&path_rows[0], "opencode-ai", &v1),
        managed_from(&path_rows[1], "@opencode/cli", &v2),
    ];
    assert!(managed
        .iter()
        .all(|row| crate::rules::Catalog::baseline().identify(row) == Some("opencode")));
    let rows = scan(
        [
            first,
            second,
            alias,
            independent.clone(),
            independent_alias,
            desktop,
            impostor,
        ],
        &managed,
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "OpenCode CLI");
    assert_eq!(rows[0].version, "2.5.0");
    assert_eq!(
        Path::new(&rows[0].install_location),
        independent.join("opencode.exe")
    );
    assert!(!rows[0].can_uninstall);
}

#[test]
fn resolves_scoop_chocolatey_and_winget_path_entries() {
    let fixture = Fixture::new();
    let scoop = fixture.path.join("scoop");
    let scoop_release = scoop.join(r"apps\opencode\2.5.0");
    let scoop_shims = scoop.join("shims");
    let choco = fixture.path.join("choco");
    let choco_tools = choco.join(r"lib\opencode\tools");
    let choco_bin = choco.join("bin");
    let winget = fixture.path.join("WinGet");
    let winget_parent =
        winget.join(r"Packages\Anomaly.OpenCode_Microsoft.Winget.Source_8wekyb3d8bbwe");
    for dir in [
        &scoop_release,
        &scoop_shims,
        &choco_tools,
        &choco_bin,
        &winget_parent,
    ] {
        fs::create_dir_all(dir).unwrap();
    }
    let scoop_exe = scoop_release.join("opencode.exe");
    fs::write(&scoop_exe, bun_cli("latest/2.5.0/cli")).unwrap();
    fs::write(
        scoop_release.join("manifest.json"),
        r#"{"version":"2.5.0","bin":"opencode.exe"}"#,
    )
    .unwrap();
    fs::write(scoop_shims.join("opencode.exe"), pe(2)).unwrap();
    fs::write(
        scoop_shims.join("opencode.shim"),
        format!("path = \"{}\"\r\n", scoop_exe.display()),
    )
    .unwrap();
    let choco_exe = choco_tools.join("opencode.exe");
    fs::write(&choco_exe, bun_cli("1.19.6")).unwrap();
    fs::write(choco.join(r"lib\opencode\opencode.nuspec"), "<package/>").unwrap();
    let mut shim = pe(3);
    shim.extend(
        choco_exe
            .to_str()
            .unwrap()
            .encode_utf16()
            .flat_map(u16::to_le_bytes),
    );
    fs::write(choco_bin.join("opencode.exe"), shim).unwrap();
    fs::write(
        winget_parent.join("opencode.exe"),
        bun_cli("latest/2.5.0/cli"),
    )
    .unwrap();
    let winget_link = fixture.path.join("winget-path");
    junction(&winget_link, &winget_parent);
    let rows = scan(
        [
            scoop_shims,
            scoop_release,
            choco_bin,
            choco_tools,
            winget_link,
        ],
        &[],
    );
    assert_eq!(rows.len(), 3);
    assert!(rows[0].install_type.contains("Scoop"));
    assert!(rows[1].install_type.contains("Chocolatey"));
    assert_eq!(rows[1].version, "1.19.6");
    assert!(rows[2].install_type.contains("WinGet"));
}

fn agy_marker_fixture(path: &Path) {
    let mut bytes = vec![0u8; 256];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = 64;
    bytes[64..68].copy_from_slice(b"PE\0\0");
    bytes[70] = 1;
    bytes[88..96].copy_from_slice(b".rdata\0\0");
    bytes[104..108].copy_from_slice(&128u32.to_le_bytes());
    bytes[108..112].copy_from_slice(&128u32.to_le_bytes());
    bytes[128..143].copy_from_slice(b"Antigravity CLI");
    bytes[152..167].copy_from_slice(b"antigravity-cli");
    fs::write(path, bytes).unwrap();
}

#[test]
fn agy_requires_both_cli_metadata_and_verified_publisher() {
    let fixture = Fixture::new();
    let fake = fixture.path.join("agy.exe");
    fs::write(&fake, pe(0)).unwrap();
    assert!(
        antigravity::detect_checked(&fake, &Managed::default(), |_, _| {
            panic!("ordinary PE should not reach signature verification");
        })
        .is_none()
    );
    agy_marker_fixture(&fake);
    assert!(antigravity::detect_checked(&fake, &Managed::default(), |_, _| false).is_none());
    assert!(scan([fixture.path.clone()], &[]).is_empty());
}

#[test]
fn agy_checks_command_name_and_preserves_stable_identity() {
    let fixture = Fixture::new();
    let desktop = fixture.path.join("Antigravity.exe");
    agy_marker_fixture(&desktop);
    assert!(scan([fixture.path.clone()], &[]).is_empty());
    let launcher = fixture.path.join("agy.exe");
    agy_marker_fixture(&launcher);
    let (first, _) =
        antigravity::detect_checked(&launcher, &Managed::default(), |_, _| true).unwrap();
    let (second, _) = antigravity::detect_checked(&launcher, &Managed::default(), |_, _| {
        panic!("unchanged identity should use cached signature result");
    })
    .unwrap();
    assert!(first.identity == second.identity);
    let rows = scan([fixture.path.clone(), fixture.path.clone()], &[]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Antigravity CLI");
    assert_eq!(rows[0].publisher, "Google");
    assert_eq!(rows[0].kind, "cli");
    assert!(rows[0].version.is_empty());
    assert_eq!(
        crate::rules::Catalog::baseline().identify(&rows[0]),
        Some("antigravity-cli")
    );
    assert!(!rows[0].can_uninstall);
    assert!(rows[0].local_backup_profile().is_none());
    assert!(rows[0].data_profile.is_none());
}

#[test]
fn agy_directory_is_not_an_installation() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.path.join("agy.exe")).unwrap();
    assert!(scan([fixture.path.clone()], &[]).is_empty());
}

#[test]
fn agy_optional_live_install_is_detected_without_executing_it() {
    let Some(dir) = std::env::var_os("AI_CLEANER_AGY_TEST_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let results = scan([dir.clone(), dir], &[]);
    let rows: Vec<_> = results
        .iter()
        .filter(|r| r.name == "Antigravity CLI")
        .collect();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].can_uninstall);
    assert!(rows[0].local_backup_profile().is_none());
    println!(
        "Antigravity CLI | standalone PATH | {} KiB | Google signature verified",
        rows[0].size_kb
    );
}
