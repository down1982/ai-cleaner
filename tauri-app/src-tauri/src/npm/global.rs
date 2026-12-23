//! Read global package metadata without running tools found on PATH.
//! Shims, version aliases and virtual-store transitive dependencies are not installs.
use super::*;
use std::fs;

pub(super) fn direct_packages(modules: &Path) -> Result<Option<BTreeSet<String>>, ()> {
    let file = modules.parent().ok_or(())?.join("package.json");
    let info = match file.metadata() {
        Ok(m) if m.is_file() && m.len() <= 1024 * 1024 => fs::read(file).map_err(|_| ())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(()),
    };
    let value: serde_json::Value = serde_json::from_slice(&info).map_err(|_| ())?;
    let mut names = BTreeSet::new();
    for group in ["dependencies", "optionalDependencies", "devDependencies"] {
        if let Some(deps) = value.get(group) {
            names.extend(deps.as_object().ok_or(())?.keys().cloned());
        }
    }
    Ok(Some(names))
}

// Only literal global locations are accepted. Never evaluate a shell or
// project config, and never scan the cache, store or global shims as packages.
fn setting(file: &Path, key: &str, section: Option<&str>) -> Option<PathBuf> {
    let m = file.metadata().ok()?;
    if !m.is_file() || m.len() > 128 * 1024 {
        return None;
    }
    let text = fs::read_to_string(file).ok()?;
    let mut selected = section.is_none();
    let mut found = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            selected = section == Some(line);
            continue;
        }
        if !selected {
            continue;
        }
        let Some(rest) = line.strip_prefix(key) else {
            continue;
        };
        if !rest.starts_with([' ', '\t', '=', ':']) {
            continue;
        }
        let value = rest.trim_start_matches([' ', '\t', '=', ':']).trim();
        found = config_path(value.trim_matches('\'')).ok();
    }
    found
}

fn from_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| local_absolute(p))
}

fn roots(home: &Path, local: Option<&Path>) -> Vec<(&'static str, PathBuf)> {
    let mut dirs = Vec::new();
    let mut push = |manager, root: Option<PathBuf>| {
        if let Some(r) = root.filter(|p| local_absolute(p)) {
            dirs.push((manager, r));
        }
    };
    push("pnpm", from_env("PNPM_CONFIG_GLOBAL_DIR"));
    push("pnpm", from_env("NPM_CONFIG_GLOBAL_DIR"));
    push("pnpm", from_env("PNPM_HOME").map(|d| d.join("global")));
    push("pnpm", setting(&home.join(".npmrc"), "global-dir", None));
    if let Some(local) = local {
        let yaml = local.join(r"pnpm\config\config.yaml");
        push("pnpm", setting(&yaml, "globalDir", None));
        push("pnpm", Some(local.join(r"pnpm\global")));
    }
    push("yarn", from_env("YARN_GLOBAL_FOLDER"));
    push(
        "yarn",
        setting(&home.join(".yarnrc"), "global-folder", None),
    );
    push("yarn", local.map(|p| p.join(r"Yarn\Data\global")));
    push("yarn", Some(home.join(r".config\yarn\global")));
    push("bun", from_env("BUN_INSTALL_GLOBAL_DIR"));
    push(
        "bun",
        setting(&home.join(".bunfig.toml"), "globalDir", Some("[install]")),
    );
    push(
        "bun",
        from_env("BUN_INSTALL").map(|p| p.join(r"install\global")),
    );
    push("bun", Some(home.join(r".bun\install\global")));
    dirs
}

fn pnpm_children(base: &Path) -> Result<Vec<PathBuf>, ()> {
    let mut list = Vec::new();
    let entries = match fs::read_dir(base) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(list),
        Err(_) => return Err(()),
    };
    let root = base.canonicalize().map_err(|_| ())?;
    for entry in entries {
        let entry = entry.map_err(|_| ())?;
        let name = entry.file_name();
        let n = name.to_string_lossy();
        let digits = n.strip_prefix('v').unwrap_or(&n);
        if digits.is_empty() || digits.len() > 3 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let path = entry.path();
        let Ok(real) = path.canonicalize() else {
            continue;
        };
        if !real.starts_with(&root) || !real.is_dir() {
            continue;
        }
        list.push(path.clone());
        if n.starts_with('v') && digits.parse::<u32>().unwrap_or(0) >= 11 {
            for group in fs::read_dir(&path).map_err(|_| ())? {
                let d = group.map_err(|_| ())?.path();
                if d.file_name()
                    .is_some_and(|s| s.to_string_lossy().starts_with('.'))
                {
                    continue;
                }
                if !d
                    .canonicalize()
                    .is_ok_and(|p| p.parent() == Some(real.as_path()))
                {
                    continue;
                }
                if d.join("package.json").is_file() && d.join("node_modules").is_dir() {
                    list.push(d);
                }
            }
        }
    }
    list.sort();
    Ok(list)
}

fn scan_roots(
    dirs: Vec<(&str, PathBuf)>,
    out: &mut Vec<AppEntry>,
    seen: &mut BTreeSet<String>,
) -> bool {
    let mut ok = true;
    for (mgr, base) in dirs {
        if !local_absolute(&base) {
            continue;
        }
        let mut groups = vec![base.clone()];
        if mgr == "pnpm" {
            match pnpm_children(&base) {
                Ok(more) => groups.extend(more),
                Err(()) => ok = false,
            }
        }
        for group in groups {
            ok &= add_root(out, seen, &group.join("node_modules"), None, mgr);
        }
    }
    ok
}

pub(super) fn scan(out: &mut Vec<AppEntry>, seen: &mut BTreeSet<String>) -> bool {
    let dirs = roots(&util::home_dir(), util::env_dir("LOCALAPPDATA").as_deref());
    scan_roots(dirs, out, seen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Fixture;
    fn fixture(root: &Path, name: &str, version: &str) {
        let path = root.join("node_modules").join(name.replace('/', "\\"));
        fs::create_dir_all(&path).unwrap();
        fs::write(
            path.join("package.json"),
            serde_json::to_vec(&serde_json::json!({"name":name,"version":version})).unwrap(),
        )
        .unwrap();
    }
    #[test]
    fn recognizes_limited_layouts_without_scanning_transitive_or_cache_subtrees() {
        let f = Fixture::new();
        let base = f.path.join("工具 全局包");
        for (i, path) in ["", "5", "v11/g1", "cache", "v11/.staging"]
            .iter()
            .enumerate()
        {
            let group = base.join(path);
            fixture(&group, "@anthropic-ai/claude-code", &format!("1.0.{i}"));
            fixture(&group, "transitive", "2.0.0");
            fs::write(
                group.join("package.json"),
                r#"{"dependencies":{"@anthropic-ai/claude-code":"*"}} "#,
            )
            .unwrap();
        }
        let mut rows = vec![];
        assert!(scan_roots(
            vec![("pnpm", base.clone()), ("pnpm", base)],
            &mut rows,
            &mut BTreeSet::new()
        ));
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|a| a.name == "@anthropic-ai/claude-code"
            && a.kind == "pnpm"
            && a.local_backup_profile() == Some("claude")));
        assert_eq!(
            rows.into_iter().map(|a| a.version).collect::<BTreeSet<_>>(),
            BTreeSet::from(["1.0.0".into(), "1.0.1".into(), "1.0.2".into()])
        );
    }
    #[test]
    fn yarn_and_bun_same_package_are_distinct_but_a_shim_is_not_an_install() {
        let f = Fixture::new();
        let bun = f.path.join("bun-global");
        let yarn = f.path.join("yarn-global");
        for p in [&bun, &yarn] {
            fixture(p, "@anthropic-ai/claude-code", "2.1.2");
        }
        let mut rows = vec![];
        assert!(scan_roots(
            vec![("yarn", yarn.clone()), ("bun", bun.clone())],
            &mut rows,
            &mut BTreeSet::new()
        ));
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].id, rows[1].id);
        assert!(rows.iter().all(|r| !r.can_uninstall));
        let config = f.path.join("config.toml");
        fs::write(
            &config,
            format!(
                "[install]\nglobalDir = '{}'\n[other]\nglobalDir = 'ignored'",
                bun.display()
            ),
        )
        .unwrap();
        assert_eq!(setting(&config, "globalDir", Some("[install]")), Some(bun));
        fs::write(&config, format!("global-folder \"{}\"", yarn.display())).unwrap();
        assert_eq!(setting(&config, "global-folder", None), Some(yarn));
        fs::write(&config, "global-folder ..\\..\\not-global").unwrap();
        assert!(setting(&config, "global-folder", None).is_none());
    }
}
