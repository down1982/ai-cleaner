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

pub fn is_protected_system_app(bundle_id: &str, app_path: &Path) -> bool {
    let lower = bundle_id.to_ascii_lowercase();
    lower.starts_with("com.apple.")
        || app_path.starts_with("/System/")
        || lower == "com.eyelocal.aicleaner"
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
    if bundle_id.is_empty() {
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
        for entry in entries.flatten() {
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
    (apps, complete)
}
