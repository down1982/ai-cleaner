use crate::{clean, model::Leftover};
#[cfg(windows)]
use crate::{npm, registry, rules, system};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
use std::time::Duration;

static SERIAL: AtomicU64 = AtomicU64::new(1);

pub struct Fixture {
    pub path: PathBuf,
    base: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        #[cfg(windows)]
        let base = PathBuf::from(
            base.to_string_lossy()
                .strip_prefix(r"\\?\")
                .unwrap_or(&base.to_string_lossy()),
        );
        let path = base.join(format!(
            "aicleaner-test-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self { path, base }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        #[cfg(windows)]
        let matches_self = self.path.canonicalize().ok().is_some_and(|actual| {
            actual
                .to_string_lossy()
                .strip_prefix(r"\\?\")
                .is_some_and(|p| Path::new(p) == self.path)
        });
        #[cfg(not(windows))]
        let matches_self = self
            .path
            .canonicalize()
            .ok()
            .is_some_and(|actual| actual == self.path);
        if self.path.parent() == Some(&self.base)
            && self
                .path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("aicleaner-test-"))
            && matches_self
        {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

pub(crate) fn row(path: &Path, id: &str, selectable: bool) -> Leftover {
    Leftover {
        id: id.into(),
        kind: "dir".into(),
        path: path.to_string_lossy().into_owned(),
        dir_part: String::new(),
        name_part: String::new(),
        owner: String::new(),
        size: 0,
        file_count: 0,
        group: "ai".into(),
        selectable,
        default_selected: selectable,
        backup: selectable,
        link_target: None,
        action_kind: None,
        category: None,
        archive_bucket: None,
        patch_target: None,
        lineage_tag: None,
        lineage_source: None,
        lineage_detail: None,
        title: None,
        subtitle: None,
        extra_paths: Vec::new(),
        sqlite_adapter: None,
        sqlite_row_id: None,
    }
}

#[test]
fn backup_is_required_and_new_or_unselected_files_survive() {
    let fixture = Fixture::new();
    let root = fixture.path.join("data");
    let sessions = root.join("sessions");
    let config = root.join("config.toml");
    let readonly = root.join("auth.json");
    fs::create_dir_all(&sessions).unwrap();
    fs::write(sessions.join("old"), b"test").unwrap();
    fs::write(&config, b"config").unwrap();
    fs::write(&readonly, b"credential marker").unwrap();
    let plan = clean::Plan::capture(
        1,
        "app",
        "Codex",
        "codex",
        &root,
        fixture.path.join("backups"),
        &mut [
            row(&sessions, "sessions", true),
            row(&config, "config", true),
            row(&readonly, "read-only", false),
        ],
    )
    .unwrap();
    assert!(plan.check_selection(&["read-only".to_string()]).is_err());
    assert!(plan
        .check_selection(&["sessions".to_string(), "sessions".to_string()])
        .is_err());
    assert!(
        serde_json::from_value::<crate::model::CleanRequest>(serde_json::json!({
            "planId": 1, "itemIds": ["sessions"], "backupBeforeDelete": false, "path": "invalid"
        }))
        .is_err()
    );
    fs::write(sessions.join("new"), b"later").unwrap();
    let result = clean::run(
        &plan,
        &plan.check_selection(&["sessions".to_string()]).unwrap(),
    );
    assert!(result.ok, "{:?}", result.failure);
    assert_eq!(result.cleaned_files, 1);
    assert_eq!(result.freed_bytes, 4);
    assert!(!sessions.join("old").exists());
    assert!(sessions.join("new").is_file() && config.is_file() && readonly.is_file());
    let archive = fs::File::open(result.backup.unwrap().zip_path).unwrap();
    let zip = zip::ZipArchive::new(archive).unwrap();
    let names: Vec<_> = zip.file_names().collect();
    for expected in ["data/sessions/old", "data/config.toml", "manifest.json"] {
        assert!(names.contains(&expected));
    }
    assert_eq!(names.len(), 3);
}

#[test]
fn changed_or_unwritable_source_blocks_all_cleanup() {
    let fixture = Fixture::new();
    let data = fixture.path.join("data");
    fs::create_dir(&data).unwrap();
    let a = data.join("config.toml");
    let b = data.join("history.jsonl");
    fs::write(&a, b"same").unwrap();
    fs::write(&b, b"other").unwrap();
    let mut items = [row(&a, "a", true), row(&b, "b", true)];
    let plan = clean::Plan::capture(
        2,
        "app",
        "Codex",
        "codex",
        &data,
        fixture.path.join("backup"),
        &mut items,
    )
    .unwrap();
    let selected = plan.check_selection(&["a".into(), "b".into()]).unwrap();
    fs::write(&b, b"after scanning").unwrap();
    let result = clean::run(&plan, &selected);
    assert!(!result.ok && result.cleaned_files == 0);
    assert!(a.is_file() && b.is_file());
    let bad = clean::Plan::capture(
        3,
        "app",
        "Codex",
        "codex",
        &data,
        data.join("nested"),
        &mut items,
    )
    .unwrap();
    assert!(!clean::run(&bad, &selected).ok);
    assert!(a.is_file() && b.is_file());
}

#[test]
fn hardlinks_cannot_enter_a_cleanup_plan() {
    let fixture = Fixture::new();
    let app_root = fixture.path.join("data");
    fs::create_dir(&app_root).unwrap();
    let outside = fixture.path.join("outside");
    fs::write(&outside, b"linked").unwrap();
    let link = app_root.join("config.toml");
    fs::hard_link(&outside, &link).unwrap();
    assert!(clean::Plan::capture(
        4,
        "app",
        "Codex",
        "codex",
        &app_root,
        fixture.path.join("backup"),
        &mut [row(&link, "link", true)]
    )
    .is_err());
    assert!(outside.is_file() && link.is_file());
}

#[cfg(windows)]
#[test]
#[ignore = "requires installed Node/npm; creates and uninstalls only a temporary package"]
fn npm_uninstall_targets_the_discovered_prefix_and_shims() {
    let fixture = Fixture::new();
    let package = fixture.path.join("package");
    fs::create_dir(&package).unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"name":"aicleaner-fixture","version":"1.0.0","bin":{"aicleaner-fixture":"entry.js"}}"#,
    )
    .unwrap();
    fs::write(package.join("entry.js"), "#!/usr/bin/env node\n").unwrap();
    let inventory = registry::list_installed(&rules::Catalog::baseline());
    let (node, cli) = inventory
        .apps
        .iter()
        .find_map(|app| match &app.install {
            crate::model::Install::Npm { node, cli, .. } => Some((node, cli)),
            _ => None,
        })
        .expect("an npm installation is required");
    let mut prefixes = Vec::new();
    for name in ["first prefix", "second prefix"] {
        let prefix = fixture.path.join(name);
        let output = system::probe(
            Command::new(node)
                .arg(cli)
                .args(["install", "--global", "--prefix"])
                .arg(&prefix)
                .args([
                    "--offline",
                    "--ignore-scripts",
                    "--install-links",
                    "--no-audit",
                    "--no-fund",
                ])
                .arg(&package),
            Duration::from_secs(25),
        )
        .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(prefix.join("aicleaner-fixture.cmd").is_file());
        prefixes.push(prefix);
    }
    npm::uninstall(node, cli, &prefixes[0], "aicleaner-fixture").unwrap();
    assert!(!prefixes[0].join(r"node_modules\aicleaner-fixture").exists());
    assert!(!prefixes[0].join("aicleaner-fixture.cmd").exists());
    assert!(prefixes[1]
        .join(r"node_modules\aicleaner-fixture\package.json")
        .is_file());
    assert!(prefixes[1].join("aicleaner-fixture.cmd").is_file());
}

#[cfg(windows)]
#[test]
#[ignore = "read-only check for the Codex and Claude Code installations on the user's PC"]
fn local_inventory_recognizes_codex_and_claude_code() {
    let inventory = registry::list_installed(&rules::Catalog::baseline());
    assert!(inventory.complete);
    for (name, kind, profile) in [
        ("Codex", "msix", "codex"),
        ("@anthropic-ai/claude-code", "npm", "claude"),
    ] {
        let app = inventory
            .apps
            .iter()
            .find(|a| a.name == name && a.kind == kind)
            .expect(name);
        assert_eq!(app.ai_profile.as_deref(), Some(profile));
        assert!(app.can_uninstall);
        println!(
            "{} {} [{}] => {} (uninstall adapter available)",
            app.name, app.version, app.install_type, profile
        );
    }
    for app in inventory
        .apps
        .iter()
        .filter(|a| a.ai_profile.is_some() && a.kind == "app")
    {
        println!("{} => {}", app.name, app.ai_profile.as_deref().unwrap());
    }
}

#[cfg(windows)]
#[test]
#[ignore = "read-only check for the local PATH Codex launcher"]
fn local_inventory_recognizes_standalone_codex() {
    let inventory = registry::list_installed(&rules::Catalog::baseline());
    let rows: Vec<_> = inventory
        .apps
        .iter()
        .filter(|app| app.kind == "cli" && app.name == "Codex CLI")
        .collect();
    assert_eq!(rows.len(), 1);
    let cli = rows[0];
    assert_eq!(cli.ai_profile.as_deref(), Some("codex"));
    assert!(!cli.version.is_empty() && !cli.can_uninstall);
    assert!(inventory
        .apps
        .iter()
        .any(|app| app.kind == "msix" && app.name == "Codex" && app.id != cli.id));
    let scan = crate::leftovers::scan(cli, &crate::config::Config::default(), false);
    assert!(scan.items.iter().all(|item| !item.selectable));
    println!(
        "{} {} [{}] · read only",
        cli.name, cli.version, cli.install_type
    );
}

#[cfg(windows)]
#[test]
fn windows_gui_preserves_session_groups_and_still_verifies_a_full_backup() {
    for (profile, history, config) in [
        (
            "codex",
            vec!["sessions", "archived_sessions", "history.jsonl"],
            "config.toml",
        ),
        ("claude", vec!["projects", "history.jsonl"], "settings.json"),
    ] {
        let f = Fixture::new();
        let root = f.path.join("data");
        fs::create_dir(&root).unwrap();
        let mut rows = Vec::new();
        let mut kept = Vec::new();
        for &name in history.iter().chain(std::iter::once(&config)) {
            let p = root.join(name);
            let file = if crate::leftovers::is_directory(name) {
                fs::create_dir(&p).unwrap();
                p.join("sample.jsonl")
            } else {
                p.clone()
            };
            fs::write(&file, b"sample").unwrap();
            let mut item = row(&p, name, true);
            item.name_part = name.into();
            item.apply_session_default(profile);
            if name != config {
                assert!(!item.default_selected && item.selectable && item.backup);
                assert_eq!(item.category.as_deref(), Some("session"));
                kept.push(file);
            }
            rows.push(item);
        }
        let plan = clean::Plan::capture(
            19,
            profile,
            if profile == "codex" {
                "Codex"
            } else {
                "Claude Code"
            },
            profile,
            &root,
            f.path.join("out"),
            &mut rows,
        )
        .unwrap();
        let defaults: Vec<_> = rows
            .iter()
            .filter(|i| i.default_selected)
            .map(|i| i.id.clone())
            .collect();
        assert_eq!(defaults, [config]);
        let result = clean::run(&plan, &plan.check_selection(&defaults).unwrap());
        assert!(result.ok, "{:?}", result.failure);
        assert_eq!(result.cleaned_files, 1);
        assert!(!root.join(config).exists());
        assert_eq!(result.backup.unwrap().zip_entries as usize, rows.len());
        for path in kept {
            assert_eq!(fs::read(path).unwrap(), b"sample");
        }
    }
}

#[cfg(windows)]
#[test]
fn cloud_croli_label_cannot_authorize_deep_cleanup() {
    use crate::leftovers::{synthetic_windows_uninstalled_app, windows_deep_profile};
    use crate::model::{Install, RegistryBranch};
    let mut app = synthetic_windows_uninstalled_app("croli").unwrap();
    assert_eq!(windows_deep_profile(&app), Some("croli"));
    app.id = "win32|fixture".into();
    app.install = Install::Win32 {
        branch: RegistryBranch::User,
        subkey: "fixture".into(),
        msi: false,
    };
    app.data_profile = None;
    app.name = "Croli 0.0.24 (所有用户)".into();
    assert_eq!(windows_deep_profile(&app), Some("croli"));
    app.publisher = "Unrelated publisher".into();
    assert_eq!(windows_deep_profile(&app), None);
    app.publisher = "STARRYY PRIVATE LIMITED".into();
    app.name = "Unrelated".into();
    assert_eq!(windows_deep_profile(&app), None);
    app.name = "Croli".into();
    app.install = Install::Other;
    assert_eq!(windows_deep_profile(&app), None);
}
