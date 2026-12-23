use crate::model::{AppEntry, Install};
use crate::util;
use plist::Value;
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

fn plist_string(dict: &plist::Dictionary, key: &str) -> String {
    dict.get(key)
        .and_then(Value::as_string)
        .map(str::trim)
        .unwrap_or_default()
        .to_string()
}

fn format_modified(path: &Path) -> String {
    let Ok(meta) = fs::metadata(path) else {
        return String::new();
    };
    let Ok(modified) = meta.modified() else {
        return String::new();
    };
    let dt: chrono::DateTime<chrono::Local> = modified.into();
    dt.format("%Y-%m-%d").to_string()
}

fn bundle_size_kb(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        if visited > 15_000 {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.size());
            }
        }
    }
    total / 1024
}

fn resolve_icon(contents: &Path, dict: &plist::Dictionary) -> Option<String> {
    let raw = plist_string(dict, "CFBundleIconFile");
    let resources = contents.join("Resources");
    if !raw.is_empty() {
        let candidate = resources.join(&raw);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
        let with_icns = resources.join(format!("{raw}.icns"));
        if with_icns.is_file() {
            return Some(with_icns.to_string_lossy().into_owned());
        }
    }
    for fallback in ["AppIcon.icns", "electron.icns", "icon.icns"] {
        let candidate = resources.join(fallback);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

fn infer_publisher(bundle_id: &str, dict: &plist::Dictionary) -> String {
    let copyright = plist_string(dict, "NSHumanReadableCopyright");
    if !copyright.is_empty() && copyright.len() <= 120 {
        return copyright;
    }
    let parts: Vec<&str> = bundle_id.split('.').collect();
    if parts.len() >= 2 {
        return parts[1].to_string();
    }
    String::new()
}

// Optional products may be moved to Trash, never passed to the privileged
// remover. Keep the identifier AND the installation layout in the allowlist.
pub fn optional_apple_app(bundle_id: &str, path: &Path) -> bool {
    bundle_id.eq_ignore_ascii_case("com.apple.garageband10")
        && (path == Path::new("/Applications/GarageBand.app")
            || path == util::home_dir().join("Applications/GarageBand.app"))
}

pub fn is_protected_system_app(bundle_id: &str, app_path: &Path) -> bool {
    let lower = bundle_id.to_ascii_lowercase();
    app_path.starts_with("/System")
        || lower == "com.eyelocal.aicleaner"
        || (lower == UNITY_EDITOR && trash_target(bundle_id, app_path).is_none())
        || (lower.starts_with("com.apple.") && !optional_apple_app(bundle_id, app_path))
}

pub const UNITY_EDITOR: &str = "com.unity3d.unityeditor5.x";

/// Only a Hub-managed version, never the editor collection or the Hub itself.
fn editor_root(path: &Path, base: &Path) -> Option<PathBuf> {
    let root = path.parent()?;
    let version = root.file_name()?.to_str()?;
    if root.parent()? != base
        || path.file_name()? != "Unity.app"
        || !version.as_bytes().first()?.is_ascii_digit()
        || !version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.')
        || !root.join("metadata.hub.json").is_file()
        || !root.join("modules.json").is_file()
    {
        return None;
    }
    for entry in fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        match entry.file_name().to_str()? {
            "Unity.app" | "Documentation" | "PlaybackEngines"
                if entry.file_type().ok()?.is_dir() => {}
            "modules.json" | "metadata.hub.json" | ".DS_Store"
                if entry.file_type().ok()?.is_file() => {}
            "Unity Bug Reporter.app"
                if entry.file_type().ok()?.is_symlink()
                    && fs::read_link(entry.path()).ok()?
                        == Path::new("Unity.app/Contents/Helpers/Unity Bug Reporter.app") => {}
            _ => return None,
        }
    }
    Some(root.to_path_buf())
}

fn editor_base() -> PathBuf {
    util::home_dir().join("Applications/UnityEditors")
}

pub fn trash_target(bundle_id: &str, path: &Path) -> Option<PathBuf> {
    if optional_apple_app(bundle_id, path) {
        return Some(path.to_path_buf());
    }
    if bundle_id.eq_ignore_ascii_case(UNITY_EDITOR) {
        return editor_root(path, &editor_base());
    }
    None
}

pub fn bundle_only(bundle_id: &str) -> bool {
    bundle_id.to_ascii_lowercase().starts_with("com.apple.")
        || bundle_id.eq_ignore_ascii_case(UNITY_EDITOR)
        || bundle_id.eq_ignore_ascii_case("com.eyelocal.aicleaner")
}

pub fn data_profile_for(bundle_id: &str, name: &str) -> Option<&'static str> {
    let bid = bundle_id.to_ascii_lowercase();
    let lower_name = name.to_ascii_lowercase();
    if bid == "com.stablyai.orca" || lower_name == "orca" {
        return Some("orca");
    }
    if bid.contains("openai.codex") || lower_name == "codex" {
        return Some("codex");
    }
    if bid.contains("anthropic.claude") || lower_name == "claude" {
        return Some("claude");
    }
    if bid == "com.todesktop.230313mzl4w4u92" || lower_name == "cursor" {
        return Some("cursor");
    }
    if bid.contains("exafunction.windsurf") || lower_name == "windsurf" {
        return Some("windsurf");
    }
    if bid == "bot.molt.mac" || bid == "ai.openclaw.mac" || lower_name == "openclaw" {
        return Some("openclaw");
    }
    if bid.contains("opencode") || lower_name == "opencode" {
        return Some("opencode");
    }
    if bid.contains("google.antigravity") || lower_name == "antigravity" {
        return Some("antigravity");
    }
    None
}

fn scan_bundle(app_path: &Path) -> Option<AppEntry> {
    let meta = fs::symlink_metadata(app_path).ok()?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return None;
    }
    let contents = app_path.join("Contents");
    let info_plist = contents.join("Info.plist");
    let value = Value::from_file(&info_plist).ok()?;
    let dict = value.as_dictionary()?;
    let bundle_id = plist_string(dict, "CFBundleIdentifier");
    // The ID is also used as a single filename under Library.
    if bundle_id.is_empty()
        || bundle_id == "."
        || bundle_id == ".."
        || bundle_id.contains(['/', '\\', '\0'])
    {
        return None;
    }
    let display = plist_string(dict, "CFBundleDisplayName");
    let bundle_name = plist_string(dict, "CFBundleName");
    let fallback_stem = app_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    let name = if !display.is_empty() {
        display
    } else if !bundle_name.is_empty() {
        bundle_name
    } else {
        fallback_stem
    };
    let short_ver = plist_string(dict, "CFBundleShortVersionString");
    let build_ver = plist_string(dict, "CFBundleVersion");
    let version = if !short_ver.is_empty() {
        short_ver
    } else {
        build_ver
    };
    let data_profile = data_profile_for(&bundle_id, &name).map(str::to_string);
    let can_uninstall = !is_protected_system_app(&bundle_id, app_path);
    let canonical_path = app_path.to_path_buf();
    Some(AppEntry {
        id: format!("macapp|{}", bundle_id.to_ascii_lowercase()),
        name,
        publisher: infer_publisher(&bundle_id, dict),
        version,
        install_date: format_modified(app_path),
        size_kb: bundle_size_kb(app_path),
        install_location: canonical_path.to_string_lossy().into_owned(),
        install_type: "macOS 应用 (.app)".into(),
        uninstall_string: String::new(),
        icon_source: resolve_icon(&contents, dict),
        action_token: String::new(),
        backup_profile: None,
        ai_profile: None,
        kind: "app".into(),
        has_npm: false,
        can_uninstall,
        install: Install::MacApp {
            bundle_id,
            app_path: canonical_path,
        },
        data_profile,
    })
}

// Inventory deliberately coalesces identical bundle IDs. Never assume that
// one visible row proves a shared profile has only one installation.
pub(super) fn matching_bundles(id: &str) -> Result<usize, String> {
    let mut count = 0;
    for root in [
        PathBuf::from("/Applications"),
        util::home_dir().join("Applications"),
    ] {
        let entries = match fs::read_dir(root) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        };
        for dir in entries {
            let path = dir.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|s| s != "app") {
                continue;
            }
            if let Ok(info) = Value::from_file(path.join("Contents/Info.plist")) {
                if info
                    .as_dictionary()
                    .is_some_and(|d| plist_string(d, "CFBundleIdentifier").eq_ignore_ascii_case(id))
                {
                    count += 1;
                }
            }
        }
    }
    Ok(count)
}

pub fn installed() -> (Vec<AppEntry>, bool) {
    let roots = [
        PathBuf::from("/Applications"),
        util::home_dir().join("Applications"),
    ];
    let mut apps = Vec::new();
    let mut seen = BTreeSet::new();
    let mut complete = true;
    for root in roots {
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                complete = false;
                continue;
            };
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("app") {
                if let Some(app) = scan_bundle(&path) {
                    if seen.insert(app.id.clone()) {
                        apps.push(app);
                    }
                }
            }
        }
    }
    let base = editor_base();
    if fs::canonicalize(&base).is_ok_and(|real| real == base) {
        if let Ok(versions) = fs::read_dir(&base) {
            for version in versions.flatten() {
                let path = version.path().join("Unity.app");
                if !version.file_type().is_ok_and(|t| t.is_dir())
                    || editor_root(&path, &base).is_none()
                {
                    continue;
                }
                if let Some(mut app) = scan_bundle(&path) {
                    if app.id != format!("macapp|{UNITY_EDITOR}") {
                        continue;
                    }
                    let ver = version.file_name().to_string_lossy().into_owned();
                    app.id = format!("{}|{ver}", app.id);
                    app.name = "Unity Editor".into();
                    app.version = ver;
                    app.install_location = version.path().to_string_lossy().into_owned();
                    if seen.insert(app.id.clone()) {
                        apps.push(app);
                    }
                }
            }
        }
    }
    (apps, complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_apps_do_not_allow_apple_or_system_wildcards() {
        let gb = "com.apple.garageband10";
        let path = Path::new("/Applications/GarageBand.app");
        assert!(!is_protected_system_app(gb, path));
        assert_eq!(trash_target(gb, path).as_deref(), Some(path));
        for other in [
            "/Applications/Notes.app",
            "/System/Applications/GarageBand.app",
            "/Applications/Tools/GarageBand.app",
            "/Applications/../GarageBand.app",
        ] {
            assert!(is_protected_system_app(gb, Path::new(other)));
        }
        for id in [
            "com.apple.Safari",
            "com.apple.garageband10.helper",
            "com.eyelocal.aicleaner",
        ] {
            assert!(is_protected_system_app(id, path));
            assert!(trash_target(id, path).is_none());
        }
    }

    #[test]
    fn bundle_identity_must_be_one_filename() {
        let f = crate::tests::Fixture::new();
        let path = f.path.join("Sample.app");
        fs::create_dir_all(path.join("Contents")).unwrap();
        for id in [
            "..",
            ".",
            "/tmp",
            "../Other",
            "other/app",
            "com.example.Sample",
        ] {
            let mut dict = plist::Dictionary::new();
            dict.insert("CFBundleIdentifier".into(), Value::String(id.into()));
            Value::Dictionary(dict)
                .to_file_xml(path.join("Contents/Info.plist"))
                .unwrap();
            assert_eq!(scan_bundle(&path).is_some(), id == "com.example.Sample");
        }
    }

    #[test]
    fn editor_requires_a_single_dedicated_version_directory() {
        let f = crate::tests::Fixture::new();
        let root = f.path.join("6000.6.11f1");
        let path = root.join("Unity.app");
        fs::create_dir_all(&path).unwrap();
        assert!(editor_root(&path, &f.path).is_none());
        for file in ["metadata.hub.json", "modules.json"] {
            fs::write(root.join(file), b"{}").unwrap();
        }
        assert_eq!(editor_root(&path, &f.path), Some(root.clone()));
        assert!(editor_root(&path, &root).is_none());
        fs::create_dir(root.join("MyProject")).unwrap();
        assert!(editor_root(&path, &f.path).is_none());
    }
}
