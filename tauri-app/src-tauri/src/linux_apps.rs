//! Linux application discovery from XDG `.desktop` files plus well-known AI tool home directories.
//! Pure parsing code so it can be unit-tested on every platform.
use crate::model::{AppEntry, Install};
use crate::util;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: String,
    pub exec: String,
    pub comment: String,
}

/// Parse the `[Desktop Entry]` group. Returns `None` for hidden or nameless entries.
pub fn parse_desktop(text: &str) -> Option<DesktopEntry> {
    let mut in_entry = false;
    let (mut name, mut exec, mut comment) = (String::new(), String::new(), String::new());
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => name = value.to_string(),
            "Exec" => exec = value.to_string(),
            "Comment" => comment = value.to_string(),
            "NoDisplay" | "Hidden" if value.eq_ignore_ascii_case("true") => return None,
            "Type" if value != "Application" => return None,
            _ => {}
        }
    }
    (!name.is_empty()).then_some(DesktopEntry {
        name,
        exec,
        comment,
    })
}

const AI_HOME_DIRS: &[(&str, &str, Option<&str>)] = &[
    (".codex", "Codex CLI", Some("codex")),
    (".claude", "Claude Code", Some("claude")),
    (".gemini", "Gemini CLI", None),
    (".hermes", "Hermes", None),
    (".openbot", "OpenBot", None),
    (".openclaw", "OpenClaw", None),
    (".ollama", "Ollama", None),
];

fn entry(id: String, name: String, publisher: String, location: String, kind: &str) -> AppEntry {
    AppEntry {
        id,
        name,
        publisher,
        version: String::new(),
        install_date: String::new(),
        size_kb: 0,
        install_location: location,
        install_type: "Linux".into(),
        uninstall_string: String::new(),
        icon_source: None,
        action_token: String::new(),
        backup_profile: None,
        ai_profile: None,
        kind: kind.into(),
        has_npm: false,
        can_uninstall: false,
        install: Install::Other,
        data_profile: None,
    }
}

fn desktop_dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        home.join(".local/share/applications"),
    ]
}

pub fn scan(home: &Path, dirs: &[PathBuf]) -> Vec<AppEntry> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(read) = fs::read_dir(dir) else {
            continue;
        };
        for item in read.flatten() {
            let path = item.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(desktop) = parse_desktop(&text) else {
                continue;
            };
            if !seen.insert(desktop.name.to_lowercase()) {
                continue;
            }
            let location = desktop
                .exec
                .split_whitespace()
                .next()
                .filter(|s| s.starts_with('/'))
                .map(str::to_string)
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            out.push(entry(
                format!("linux|{}", path.to_string_lossy()),
                desktop.name,
                desktop.comment,
                location,
                "app",
            ));
        }
    }
    for (dir, name, profile) in AI_HOME_DIRS {
        let path = home.join(dir);
        if path.is_dir() && seen.insert(name.to_lowercase()) {
            let mut app = entry(
                format!("linux-home|{dir}"),
                (*name).to_string(),
                String::new(),
                path.to_string_lossy().into_owned(),
                "app",
            );
            app.data_profile = profile.map(str::to_string);
            out.push(app);
        }
    }
    out.sort_by_cached_key(|a| a.name.to_lowercase());
    out
}

pub fn installed() -> (Vec<AppEntry>, bool) {
    let home = util::home_dir();
    let dirs = desktop_dirs(&home);
    (scan(&home, &dirs), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_visible_applications_and_skips_hidden_ones() {
        let ok = "[Desktop Entry]\nType=Application\nName=Demo AI\nExec=/opt/demo/bin/demo %U\nComment=Chat\n";
        let parsed = parse_desktop(ok).unwrap();
        assert_eq!(parsed.name, "Demo AI");
        assert_eq!(parsed.exec, "/opt/demo/bin/demo %U");
        assert!(parse_desktop("[Desktop Entry]\nName=X\nNoDisplay=true\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nName=X\nHidden=true\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nType=Link\nName=X\n").is_none());
        assert!(parse_desktop("[Desktop Entry]\nExec=foo\n").is_none());
        assert!(parse_desktop("[Other]\nName=X\n").is_none());
    }

    #[test]
    fn scans_desktop_files_and_ai_home_directories() {
        let base = std::env::temp_dir().join(format!("aicleaner-linux-{}", std::process::id()));
        let apps = base.join("apps");
        let home = base.join("home");
        fs::create_dir_all(&apps).unwrap();
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::write(
            apps.join("demo.desktop"),
            "[Desktop Entry]\nType=Application\nName=Demo\nExec=/usr/bin/demo\n",
        )
        .unwrap();
        fs::write(
            apps.join("hidden.desktop"),
            "[Desktop Entry]\nName=Hidden\nNoDisplay=true\n",
        )
        .unwrap();
        let found = scan(&home, &[apps]);
        let names: Vec<_> = found.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Codex CLI", "Demo"]);
        assert_eq!(found[0].data_profile.as_deref(), Some("codex"));
        let _ = fs::remove_dir_all(&base);
    }
}
