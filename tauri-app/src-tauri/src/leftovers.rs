use crate::model::{AppEntry, Leftover, ScanResult};
use crate::registry::match_profile;
use crate::util::{backup_dir, env_dir, home_dir, sanitize_file_stem, split_path, stats};
use std::path::{Path, PathBuf};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

fn push_item(items: &mut Vec<Leftover>, path: &Path, owner: String, group: &str, selectable: bool, default_selected: bool) {
    let st = stats(path);
    if st.files == 0 && !path.is_dir() {
        return;
    }
    let (dir_part, name_part) = split_path(path);
    items.push(Leftover {
        id: format!("{}|{}", group, path.to_string_lossy()),
        kind: if path.is_dir() { "dir".into() } else { "file".into() },
        path: path.to_string_lossy().to_string(),
        dir_part,
        name_part,
        owner,
        size: st.bytes,
        file_count: st.files,
        group: group.to_string(),
        selectable,
        default_selected,
    });
}

fn push_reg_item(items: &mut Vec<Leftover>, key_path: &str, owner: &str) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if hkcu.open_subkey(key_path).is_err() {
        return;
    }
    let full = format!("HKEY_CURRENT_USER\\{}", key_path);
    let (dir_part, name_part) = match key_path.rsplit_once('\\') {
        Some((d, n)) => (format!("HKEY_CURRENT_USER\\{d}\\"), n.to_string()),
        None => (String::from("HKEY_CURRENT_USER\\"), key_path.to_string()),
    };
    items.push(Leftover {
        id: format!("reg|{full}"),
        kind: "reg".into(),
        path: full,
        dir_part,
        name_part,
        owner: owner.to_string(),
        size: 0,
        file_count: 0,
        group: "desktop".into(),
        selectable: false,
        default_selected: false,
    });
}

fn name_candidates(app: &AppEntry) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: String| {
        let s = s.trim().to_string();
        if s.len() >= 3 && !out.iter().any(|e| e.eq_ignore_ascii_case(&s)) {
            out.push(s);
        }
    };
    push(app.name.clone());
    let no_paren = app.name.split('(').next().unwrap_or("").trim().to_string();
    push(no_paren.clone());
    if let Some(first) = no_paren.split_whitespace().next() {
        push(first.to_string());
    }
    if !app.publisher.is_empty() {
        push(app.publisher.clone());
        if let Some(first) = app.publisher.split_whitespace().next() {
            push(first.to_string());
        }
    }
    out
}

fn find_shortcuts(root: &Path, names: &[String], items: &mut Vec<Leftover>) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_shortcuts(&path, names, items);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("lnk")) != Some(true) {
            continue;
        }
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if names.iter().any(|n| stem.contains(&n.to_lowercase())) {
            push_item(items, &path, "开始菜单快捷方式".into(), "desktop", false, false);
        }
    }
}

pub fn scan(app: &AppEntry) -> ScanResult {
    let home = home_dir();
    let mut items: Vec<Leftover> = Vec::new();
    let profile = match_profile(&app.name, &app.publisher);

    if let Some(prof) = profile {
        let base = home.join(prof.base);
        for data in prof.items {
            let path = base.join(data.rel);
            if !path.exists() {
                continue;
            }
            push_item(
                &mut items,
                &path,
                format!("{} {}", prof.label, data.owner),
                "ai",
                true,
                data.default_selected,
            );
        }
        // AI 应用的注册表配置同样可备份
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for key in [format!("Software\\{}", prof.label), format!("Software\\{}\\{}", app.publisher, prof.label)] {
            if app.publisher.is_empty() && key.matches('\\').count() > 1 {
                continue;
            }
            if hkcu.open_subkey(&key).is_ok() {
                let full = format!("HKEY_CURRENT_USER\\{key}");
                let (dir_part, name_part) = match key.rsplit_once('\\') {
                    Some((d, n)) => (format!("HKEY_CURRENT_USER\\{d}\\"), n.to_string()),
                    None => (String::from("HKEY_CURRENT_USER\\"), key.clone()),
                };
                items.push(Leftover {
                    id: format!("reg|{full}"),
                    kind: "reg".into(),
                    path: full,
                    dir_part,
                    name_part,
                    owner: format!("{} 注册表配置", prof.label),
                    size: 0,
                    file_count: 0,
                    group: "ai".into(),
                    selectable: true,
                    default_selected: false,
                });
            }
        }
    }

    let names = name_candidates(app);
    let mut seen: Vec<PathBuf> = items.iter().map(|i| PathBuf::from(&i.path)).collect();

    let try_path = |path: PathBuf, owner: &str, items: &mut Vec<Leftover>, seen: &mut Vec<PathBuf>| {
        let lowered = path.to_string_lossy().to_lowercase();
        if !path.exists() || seen.iter().any(|p| p.to_string_lossy().to_lowercase() == lowered) {
            return;
        }
        seen.push(path.clone());
        push_item(items, &path, owner.to_string(), "desktop", false, false);
    };

    if !app.install_location.is_empty() {
        try_path(PathBuf::from(&app.install_location), "安装目录", &mut items, &mut seen);
    }
    for name in &names {
        if let Some(local) = env_dir("LOCALAPPDATA") {
            try_path(local.join(name), "应用数据", &mut items, &mut seen);
            try_path(local.join("Programs").join(name), "安装目录", &mut items, &mut seen);
        }
        if let Some(roaming) = env_dir("APPDATA") {
            try_path(roaming.join(name), "应用数据", &mut items, &mut seen);
        }
        if let Some(program_data) = env_dir("PROGRAMDATA") {
            try_path(program_data.join(name), "应用数据", &mut items, &mut seen);
        }
    }
    for root in [
        env_dir("APPDATA").map(|p| p.join("Microsoft\\Windows\\Start Menu\\Programs")),
        env_dir("PROGRAMDATA").map(|p| p.join("Microsoft\\Windows\\Start Menu\\Programs")),
    ]
    .into_iter()
    .flatten()
    {
        find_shortcuts(&root, &names, &mut items);
    }
    for name in &names {
        push_reg_item(&mut items, &format!("Software\\{name}"), "注册表");
    }

    items.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then(a.owner.cmp(&b.owner))
            .then(a.path.to_lowercase().cmp(&b.path.to_lowercase()))
    });

    let now = chrono::Local::now();
    ScanResult {
        app_name: app.name.clone(),
        ai_supported: profile.is_some(),
        zip_name: format!("{}-{}.zip", sanitize_file_stem(&app.name), now.format("%Y%m%d-%H%M%S")),
        backup_dir: backup_dir().to_string_lossy().to_string(),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codex_app() -> AppEntry {
        AppEntry {
            id: "test".into(),
            name: "Codex".into(),
            publisher: "OpenAI".into(),
            version: String::new(),
            install_date: String::new(),
            size_kb: 0,
            install_location: String::new(),
            install_type: String::new(),
            uninstall_string: String::new(),
            quiet_uninstall_string: String::new(),
            ai_profile: Some("codex".into()),
        }
    }

    #[test]
    fn scans_real_codex_data_as_selectable() {
        let result = scan(&codex_app());
        println!("ai_supported={} items={}", result.ai_supported, result.items.len());
        for item in &result.items {
            println!(
                "[{}] selectable={} default={} size={} files={} owner={} path={}",
                item.group, item.selectable, item.default_selected, item.size, item.file_count, item.owner, item.path
            );
        }
        assert!(result.ai_supported);
        let sessions = result.items.iter().find(|i| i.path.ends_with("sessions") || i.path.ends_with("sessions\\"));
        assert!(sessions.is_some(), "expected ~/.codex/sessions to be found");
        assert!(sessions.unwrap().selectable);
        assert!(result.items.iter().all(|i| i.group == "ai" || !i.selectable));
    }

    #[test]
    fn desktop_apps_are_read_only() {
        let app = AppEntry {
            id: "test2".into(),
            name: "7-Zip 24.08 (x64)".into(),
            publisher: "Igor Pavlov".into(),
            version: String::new(),
            install_date: String::new(),
            size_kb: 0,
            install_location: String::new(),
            install_type: String::new(),
            uninstall_string: String::new(),
            quiet_uninstall_string: String::new(),
            ai_profile: None,
        };
        let result = scan(&app);
        assert!(!result.ai_supported);
        assert!(result.items.iter().all(|i| !i.selectable));
    }
}
