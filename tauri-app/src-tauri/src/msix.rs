use crate::model::{AppEntry, Install};
use crate::system;
use serde::Deserialize;
use std::time::Duration;

const INVENTORY: &str = r#"
$launchers = @{}
Get-StartApps | ForEach-Object {
    if ($_.AppID -like '*!*') { $launchers[$_.AppID.Split('!')[0]] = $_ }
}
$result = @(Get-AppxPackage -PackageTypeFilter Main | ForEach-Object {
    [pscustomobject]@{
        fullName = [string]$_.PackageFullName; family = [string]$_.PackageFamilyName
        name = [string]$launchers[$_.PackageFamilyName].Name
        appId = [string]$launchers[$_.PackageFamilyName].AppID
        publisher = [string]$_.Publisher; version = [string]$_.Version
        removable = $_.NonRemovable -eq $false -and -not ( $_.IsFramework -or $_.IsResourcePackage -or $_.SignatureKind -eq 'System')
    }
})
ConvertTo-Json -InputObject $result -Compress
"#;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    full_name: String,
    family: String,
    name: String,
    app_id: Option<String>,
    publisher: String,
    version: String,
    removable: bool,
}

// Enumerate only the current user's Main packages. A WinRT iterator may fail in
// the middle. Don't silently accept a partial vector as a complete inventory.
fn native_packages() -> windows::core::Result<Vec<Package>> {
    use windows::ApplicationModel::PackageSignatureKind;
    use windows::Management::Deployment::{PackageManager, PackageTypes};
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }
    // Called on a dedicated worker. Drop the COM objects before the apartment.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let manager = PackageManager::new()?;
    let packages = manager.FindPackagesByUserSecurityIdWithPackageTypes(
        &windows::core::HSTRING::new(),
        PackageTypes::Main,
    )?;
    let iter = packages.First()?;
    let mut rows = Vec::new();
    while iter.HasCurrent()? {
        let p = iter.Current()?;
        let id = p.Id()?;
        let family = id.FamilyName()?.to_string_lossy();
        let version = id.Version()?;
        let mut name = String::new();
        let mut app_id = None;
        let entries = p.GetAppListEntries()?;
        for i in 0..entries.Size()? {
            let item = entries.GetAt(i)?;
            let aumid = item.AppUserModelId()?.to_string_lossy();
            let display = item.DisplayInfo()?.DisplayName()?.to_string_lossy();
            if aumid.starts_with(&format!("{family}!")) && !display.trim().is_empty() {
                name = display;
                app_id = Some(aumid);
                break;
            }
        }
        rows.push(Package {
            name,
            family,
            app_id,
            full_name: id.FullName()?.to_string_lossy(),
            publisher: id.Publisher()?.to_string_lossy(),
            version: format!(
                "{}.{}.{}.{}",
                version.Major, version.Minor, version.Build, version.Revision
            ),
            // Removal always re-reads NonRemovable and the exact identity from AppX.
            removable: p.SignatureKind()? != PackageSignatureKind::System
                && !p.IsFramework()?
                && !p.IsResourcePackage()?,
        });
        iter.MoveNext()?;
    }
    Ok(rows)
}

// WinRT doesn't return the AppX NonRemovable flag. Include protected rows too:
// no permission for a package and no answer from Windows are different states.
// Reading names and checking policy run concurrently. A slow machine can take
// more than six seconds to start Windows PowerShell and enumerate AppX.
const POLICY_TIMEOUT: Duration = Duration::from_secs(15);
const POLICY: &str = r#"
foreach ($p in @(Get-AppxPackage -PackageTypeFilter Main)) {
    if ($p.NonRemovable -eq $false -and -not $p.IsFramework -and -not $p.IsResourcePackage -and $p.SignatureKind -ne 'System') {
        'Y|' + $p.PackageFullName
    } else {
        'N|' + $p.PackageFullName
    }
}
"#;

// Grant removal only when the two enumerations describe the same complete set.
// A timeout, missing version, truncated output or disagreement is retriable.
// The names from WinRT stay searchable, but cannot authorize cleanup.
fn apply_policy(rows: &mut [Package], policy: Option<&str>) -> bool {
    let mut decisions = std::collections::HashMap::with_capacity(rows.len());
    let complete = policy.is_some_and(|text| {
        text.lines().all(|line| {
            let Some((flag, id)) = line.split_once('|') else {
                return false;
            };
            matches!(flag, "Y" | "N") && valid_id(id) && decisions.insert(id, flag == "Y").is_none()
        }) && decisions.len() == rows.len()
    });
    let matched = complete
        && rows.iter_mut().all(|row| {
            let Some(allowed) = decisions.remove(row.full_name.as_str()) else {
                return false;
            };
            row.removable &= allowed;
            true
        });
    if !matched {
        for row in rows {
            row.removable = false;
        }
    }
    matched
}

fn read_policy() -> Result<String, String> {
    system::powershell(POLICY, POLICY_TIMEOUT)
}

// Wait for package identity and OS permission independently. The UI can
// search native names while PowerShell runs, but only resolve() may combine
// the two sources into actionable entries.
pub enum Snapshot {
    Native(
        Vec<Package>,
        std::thread::JoinHandle<Result<String, String>>,
    ),
    Ready(Vec<AppEntry>),
}

impl Snapshot {
    pub fn scan() -> Result<Self, String> {
        let policy = std::thread::spawn(read_policy);
        match native_packages() {
            Ok(rows) => Ok(Self::Native(rows, policy)),
            Err(_) => powershell_inventory().map(Self::Ready),
        }
    }

    pub fn preview(&self) -> Option<Vec<AppEntry>> {
        match self {
            Self::Native(rows, policy) if !rows.is_empty() && !policy.is_finished() => {
                let mut list = rows.clone();
                for p in &mut list {
                    p.removable = false;
                }
                Some(into_apps(list))
            }
            _ => None,
        }
    }

    pub fn resolve(self) -> (Vec<AppEntry>, bool) {
        match self {
            Self::Native(mut packages, policy) => {
                let checked = policy.join().ok().and_then(Result::ok);
                let complete = apply_policy(&mut packages, checked.as_deref());
                (into_apps(packages), complete)
            }
            Self::Ready(apps) => (apps, true),
        }
    }
}

fn powershell_inventory() -> Result<Vec<AppEntry>, String> {
    let data = system::powershell(INVENTORY, Duration::from_secs(12))?;
    let packages: Vec<Package> =
        serde_json::from_str(&data).map_err(|e| format!("无法解析 MSIX 清单：{e}"))?;
    Ok(into_apps(packages))
}

fn into_apps(packages: Vec<Package>) -> Vec<AppEntry> {
    packages
        .into_iter()
        .filter_map(|p| {
            if !valid_id(&p.full_name) || !valid_id(&p.family) {
                return None;
            }
            let data_profile = (p.family.eq_ignore_ascii_case("OpenAI.Codex_2p2nqsd0c76g0"))
                .then(|| "codex".into());
            if p.name.is_empty() && data_profile.is_none() {
                return None;
            }
            let name = if data_profile.is_some() {
                "Codex".to_string()
            } else {
                p.name
            };
            let publisher = if data_profile.is_some() {
                "OpenAI".into()
            } else {
                p.publisher
            };
            Some(AppEntry {
                id: format!("msix|{}", p.family.to_lowercase()),
                name,
                publisher,
                version: p.version,
                install_date: String::new(),
                size_kb: 0,
                install_location: String::new(),
                install_type: "MSIX · 当前用户".into(),
                uninstall_string: String::new(),
                icon_source: p
                    .app_id
                    .filter(|id| id.starts_with(&format!("{}!", p.family))),
                action_token: String::new(),
                backup_profile: None,
                ai_profile: None,
                kind: "msix".into(),
                has_npm: false,
                can_uninstall: p.removable,
                data_profile,
                install: Install::Msix {
                    full_name: p.full_name,
                    family: p.family,
                },
            })
        })
        .collect()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub fn uninstall(full_name: &str, family: &str) -> Result<(), String> {
    let script = removal_script(full_name, family)?;
    system::powershell(&script, Duration::from_secs(120))
        .map(|_| ())
        .map_err(|e| removal_error(&e))
}

fn removal_error(error: &str) -> String {
    if error.contains("MSIX package changed or is protected") {
        return "此应用已变化或受 Windows 保护，未执行卸载。请刷新后确认。".into();
    }
    if error.contains("still registered") {
        return "Windows 仍登记着这个应用，未进入清理。请关闭应用后刷新列表。".into();
    }
    let code = error.split(|c: char| !c.is_ascii_alphanumeric()).find(|s| {
        s.len() == 10 && s.starts_with("0x") && s[2..].bytes().all(|c| c.is_ascii_hexdigit())
    });
    format!(
        "Windows 未能确认 MSIX 卸载完成{}。请退出应用并刷新列表，再到 Windows 设置中核对。",
        code.map(|v| format!("（{v}）")).unwrap_or_default()
    )
}

fn removal_script(full_name: &str, family: &str) -> Result<String, String> {
    if !valid_id(full_name) || !valid_id(family) {
        return Err("MSIX 包标识无效。".into());
    }
    // Recheck the package's OS-owned flags and identity immediately before invoking Windows.
    Ok(format!(
        r#"
$p = Get-AppxPackage -PackageTypeFilter Main | Where-Object {{ $_.PackageFullName -eq '{full_name}' -and $_.PackageFamilyName -eq '{family}' }}
if (-not $p -or $p.NonRemovable -ne $false -or $p.IsFramework -or $p.IsResourcePackage -or $p.SignatureKind -eq 'System') {{
    throw 'MSIX package changed or is protected.'
}}
Remove-AppxPackage -Package $p.PackageFullName
if (Get-AppxPackage -PackageTypeFilter Main | Where-Object PackageFamilyName -eq '{family}') {{
    throw 'MSIX package family is still registered for this user.'
}}
"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(full: &str, removable: bool) -> Package {
        Package {
            full_name: full.into(),
            family: "Test_xyz".into(),
            name: "Example".into(),
            app_id: None,
            publisher: String::new(),
            version: String::new(),
            removable,
        }
    }

    #[test]
    fn package_policy_requires_an_exact_allowlisted_version() {
        let packages = vec![
            sample("Test_1.1.0.0_x64__xyz", true),
            sample("Test_1.2.0.0_x64__xyz", true),
            sample("System_1.1.0.0_x64__xyz", false),
        ];
        let (send, receive) = std::sync::mpsc::channel::<String>();
        let pending = Snapshot::Native(
            packages,
            std::thread::spawn(move || receive.recv().map_err(|e| e.to_string())),
        );
        let preview = pending.preview().unwrap();
        assert_eq!(preview.len(), 3);
        assert!(preview
            .iter()
            .all(|p| !p.can_uninstall && p.action_token.is_empty()));
        send.send(
            "N|Test_1.2.0.0_x64__xyz\r\nY|Test_1.1.0.0_x64__xyz\r\nY|System_1.1.0.0_x64__xyz\r\n"
                .into(),
        )
        .unwrap();
        let (final_rows, complete) = pending.resolve();
        assert!(complete);
        assert!(final_rows[0].can_uninstall);
        assert!(!final_rows[1].can_uninstall && !final_rows[2].can_uninstall);
    }

    #[test]
    fn interrupted_msix_policy_keeps_names_and_blocks_permissions() {
        let probe = Snapshot::Native(
            vec![sample("A_1.0", true)],
            std::thread::spawn(|| Err("系统查询超时。".to_string())),
        );
        let (rows, complete) = probe.resolve();
        assert!(!complete);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Example");
        assert!(!rows[0].can_uninstall);
        for stale in [
            "",
            "Y|A_1.0",
            "Y|A_1.0\nN|B_2.0",
            "Y|A_1.0\nN|B_1.0\nY|C_1.0",
            "Y|A_1.0\nN|B_1.0\nN|A_1.0",
            "Y|A_1.0\n?|B_1.0",
        ] {
            let mut apps = [sample("A_1.0", true), sample("B_1.0", true)];
            assert!(!apply_policy(&mut apps, Some(stale)));
            assert!(apps.iter().all(|row| !row.removable));
        }
        let mut protected = [sample("A_1.0", true)];
        assert!(apply_policy(&mut protected, Some("N|A_1.0\r\n")));
        assert!(!protected[0].removable);
        assert!(!apply_policy(&mut [], None));
        assert!(apply_policy(&mut [], Some("")));
    }

    #[test]
    fn slow_appx_policy_is_applied_without_skipping_nonremovable() {
        // Synthetic read-only responses. A delayed response used to be discarded
        // as a successful but empty allow-list at six seconds.
        let probe = r#"
function Get-AppxPackage {
    Start-Sleep -Milliseconds 6200
    [pscustomobject]@{PackageFullName='A_1';NonRemovable=$false;SignatureKind='Developer'}
    [pscustomobject]@{PackageFullName='B_1';NonRemovable=$true;SignatureKind='Developer'}
    [pscustomobject]@{PackageFullName='C_1';NonRemovable=$false;SignatureKind='System'}
    [pscustomobject]@{PackageFullName='D_1';SignatureKind='Developer'}
}
"#;
        let data = system::powershell(&format!("{probe}{POLICY}"), POLICY_TIMEOUT).unwrap();
        let mut rows = ["A_1", "B_1", "C_1", "D_1"].map(|key| sample(key, true));
        assert!(apply_policy(&mut rows, Some(&data)));
        assert_eq!(rows.map(|p| p.removable), [true, false, false, false]);
    }

    #[test]
    #[ignore = "read-only comparison against this Windows account's current registrations"]
    fn compare_native_inventory() {
        use std::time::Instant;
        let at = Instant::now();
        let scan = Snapshot::scan().unwrap();
        let Snapshot::Native(rows, _) = &scan else {
            panic!("WinRT enumeration failed")
        };
        let all = rows.len();
        let names = at.elapsed();
        let (native, complete) = scan.resolve();
        assert!(complete, "AppX policy incomplete");
        let first = at.elapsed();
        let ps = powershell_inventory().unwrap();
        let only = |a: &[AppEntry], b: &[AppEntry]| {
            a.iter().filter(|x| !b.iter().any(|y| y.id == x.id)).count()
        };
        let diff = |f: fn(&AppEntry, &AppEntry) -> bool| {
            native
                .iter()
                .filter(|x| ps.iter().find(|y| x.id == y.id).is_some_and(|y| f(x, y)))
                .count()
        };
        eprintln!("WinRT {names:?}, with policy {first:?}, PowerShell {:?}, raw {all}, visible {}/{}, extra {}, missing {}, changed labels {}, changed identities {}, changed permissions {}, Codex {}",
            at.elapsed()-first, native.len(), ps.len(), only(&native,&ps),only(&ps,&native),
            diff(|a,b| a.name!=b.name),
            diff(|a,b| a.version!=b.version || a.publisher!=b.publisher || a.fingerprint()!=b.fingerprint()),
            diff(|a,b| a.can_uninstall!=b.can_uninstall),
            native.iter().any(|a| a.local_backup_profile()==Some("codex")));
        assert_eq!(only(&ps, &native), 0);
        assert_eq!(diff(|a, b| a.can_uninstall != b.can_uninstall), 0);
    }

    #[test]
    fn msix_failure_is_reported_and_not_mistaken_for_success() {
        let script = removal_script("Fixture_1.0.0.0_x64__abc", "Fixture_abc").unwrap();
        let stub = r#"
function Get-AppxPackage { [pscustomobject]@{PackageFullName='Fixture_1.0.0.0_x64__abc';PackageFamilyName='Fixture_abc';NonRemovable=$false;SignatureKind='Developer'} }
function Remove-AppxPackage { throw 'Deployment failed: 0x80073CFA' }
"#;
        let err =
            system::powershell(&format!("{stub}\n{script}"), Duration::from_secs(8)).unwrap_err();
        assert!(removal_error(&err).contains("0x80073CFA"));
        assert!(removal_script("invalid value", "Fixture_abc").is_err());
    }

    #[test]
    fn msix_calls_the_exact_package_and_checks_it_was_removed() {
        let adapter = removal_script("Fixture_1.0.0.0_x64__abc", "Fixture_abc").unwrap();
        let functions = r#"
$script:gone = $false
function Get-AppxPackage {
    if (-not $script:gone) {
        [pscustomobject]@{PackageFullName='Fixture_1.0.0.0_x64__abc';PackageFamilyName='Fixture_abc';NonRemovable=$protected;SignatureKind='Developer'}
    }
}
function Remove-AppxPackage {
    param([string]$Package)
    if ($Package -ne 'Fixture_1.0.0.0_x64__abc') { throw 'Wrong identity' }
    if (-not $remain) { $script:gone = $true }
}
"#;
        for (protected, remaining, success) in [
            ("$false", "$false", true),
            ("$false", "$true", false),
            ("$true", "$false", false),
        ] {
            let script =
                format!("$protected = {protected}; $remain = {remaining}; {functions}\n{adapter}");
            assert_eq!(
                system::powershell(&script, Duration::from_secs(8)).is_ok(),
                success
            );
        }
    }
}
