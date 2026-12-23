#[cfg(windows)]
use crate::model::{AppEntry, Install};
#[cfg(windows)]
use crate::{system, util};
#[cfg(windows)]
use serde::Deserialize;
#[cfg(windows)]
use std::collections::BTreeSet;
#[cfg(windows)]
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::{Command, ExitStatus};
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
mod global;

#[cfg(windows)]
#[derive(Clone)]
struct Npm {
    node: PathBuf,
    cli: PathBuf,
}

#[cfg(windows)]
fn providers() -> Vec<Npm> {
    let mut paths = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    paths.extend(
        [
            std::env::var_os("NVM_SYMLINK").map(PathBuf::from),
            std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("nodejs")),
        ]
        .into_iter()
        .flatten(),
    );
    let mut seen = BTreeSet::new();
    paths
        .into_iter()
        .filter_map(|root| {
            let node = root.join("node.exe");
            let cli = root.join(r"node_modules\npm\bin\npm-cli.js");
            if !local_absolute(&root) || !node.is_file() || !cli.is_file() {
                return None;
            }
            let metadata = read_package(&root.join(r"node_modules\npm"))?.ok()?;
            if metadata.name != "npm" {
                return None;
            }
            let canonical = cli.canonicalize().ok()?;
            seen.insert(canonical.to_string_lossy().to_lowercase())
                .then_some(Npm { node, cli })
        })
        .collect()
}

#[cfg(windows)]
fn local_absolute(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && !path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
}

#[cfg(windows)]
fn config_path(value: &str) -> Result<PathBuf, ()> {
    let value = value.trim();
    let value = if value.starts_with('"') && value.ends_with('"') {
        serde_json::from_str::<String>(value).unwrap_or_else(|_| value.trim_matches('"').to_owned())
    } else {
        value
            .split([';', '#'])
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches('\'')
            .to_owned()
    };
    let mut path = String::new();
    let mut rest = value.as_str();
    while let Some((before, expression)) = rest.split_once(SUBST_OPEN) {
        let (key, after) = expression.split_once('}').ok_or(())?;
        if !matches!(
            key.to_ascii_uppercase().as_str(),
            "HOME"
                | "USERPROFILE"
                | "APPDATA"
                | "LOCALAPPDATA"
                | "PROGRAMFILES"
                | "NVM_HOME"
                | "NVM_SYMLINK"
        ) {
            return Err(());
        }
        path.push_str(before);
        path.push_str(&std::env::var(key).map_err(|_| ())?);
        rest = after;
    }
    path.push_str(rest);
    let resolved =
        if let Some(relative) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
            util::home_dir().join(relative)
        } else {
            PathBuf::from(path)
        };
    local_absolute(&resolved).then_some(resolved).ok_or(())
}

#[cfg(windows)]
const SUBST_OPEN: &str = "${";

#[cfg(windows)]
#[derive(Default)]
struct Locations {
    prefix: Option<PathBuf>,
    global: Option<PathBuf>,
}

#[cfg(windows)]
fn read_locations(file: &Path) -> Result<Locations, ()> {
    use std::io::Read;
    if !local_absolute(file) {
        return Err(());
    }
    let mut result = Locations::default();
    let input = match std::fs::File::open(file) {
        Ok(input) => input,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(result),
        Err(_) => return Err(()),
    };
    let mut text = String::new();
    input
        .take(256 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| ())?;
    if text.len() > 256 * 1024 {
        return Err(());
    }
    // Only paths are relevant. Never return or log unrelated .npmrc entries.
    for line in text.trim_start_matches('\u{feff}').lines() {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "prefix" => result.prefix = Some(config_path(value)?),
            "globalconfig" => result.global = Some(config_path(value)?),
            _ => {}
        }
    }
    Ok(result)
}

#[cfg(windows)]
fn environment_path(name: &str) -> Result<Option<PathBuf>, ()> {
    std::env::var_os(name)
        .filter(|s| !s.is_empty())
        .map(|p| config_path(p.to_str().ok_or(())?))
        .transpose()
}

#[cfg(windows)]
// Resolve Windows npm global paths as data. Inventory must not execute PATH programs or scripts.
fn prefix(npm: &Npm) -> Result<PathBuf, ()> {
    if let Some(prefix) = environment_path("NPM_CONFIG_PREFIX")? {
        return Ok(prefix);
    }
    let user_file = environment_path("NPM_CONFIG_USERCONFIG")?
        .unwrap_or_else(|| util::home_dir().join(".npmrc"));
    let user = read_locations(&user_file)?;
    if let Some(prefix) = user.prefix {
        return Ok(prefix);
    }
    let folder = npm.node.parent().ok_or(())?;
    let builtin = read_locations(&folder.join(r"node_modules\npm\npmrc"))?;
    let default = builtin
        .prefix
        .or(environment_path("PREFIX")?)
        .unwrap_or_else(|| folder.to_path_buf());
    let global_file = environment_path("NPM_CONFIG_GLOBALCONFIG")?
        .or(user.global)
        .or(builtin.global)
        .unwrap_or_else(|| default.join(r"etc\npmrc"));
    Ok(read_locations(&global_file)?.prefix.unwrap_or(default))
}

#[cfg(windows)]
#[derive(Deserialize)]
struct Package {
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: serde_json::Value,
}

#[cfg(windows)]
// Package author fields may contain a contact address or URL. Only expose the display name.
fn publisher(author: &serde_json::Value) -> String {
    let name = author
        .get("name")
        .unwrap_or(author)
        .as_str()
        .unwrap_or_default()
        .split(['<', '('])
        .next()
        .unwrap_or_default()
        .trim();
    if name.contains(['@', ':', '/', '\\'])
        || name.chars().any(char::is_control)
        || name.len() > 200
    {
        return String::new();
    }
    name.into()
}

fn valid_part(part: &str) -> bool {
    part.as_bytes()
        .first()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
}

pub fn valid_name(name: &str) -> bool {
    if let Some(scope) = name.strip_prefix('@') {
        return scope
            .split_once('/')
            .is_some_and(|(scope, package)| valid_part(scope) && valid_part(package));
    }
    valid_part(name)
}

#[cfg(windows)]
fn read_package(dir: &Path) -> Option<Result<Package, ()>> {
    use std::io::Read;
    let file = match std::fs::File::open(dir.join("package.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(Err(())),
    };
    let mut data = Vec::new();
    let read = file.take(1024 * 1024 + 1).read_to_end(&mut data);
    if read.is_err() || data.len() > 1024 * 1024 {
        return Some(Err(()));
    }
    Some(serde_json::from_slice(&data).map_err(|_| ()))
}

#[cfg(windows)]
fn packages(root: &Path) -> (Vec<(PathBuf, Package)>, bool) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return (vec![], false);
    };
    let mut result = vec![];
    let mut complete = true;
    let mut candidates = vec![];
    for entry in entries {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        if entry.file_name().to_string_lossy().starts_with('@') {
            let Ok(scoped) = std::fs::read_dir(entry.path()) else {
                complete = false;
                continue;
            };
            for package in scoped {
                match package {
                    Ok(dir) => candidates.push(dir.path()),
                    Err(_) => complete = false,
                }
            }
        } else if entry.file_type().is_ok_and(|t| !t.is_file()) {
            candidates.push(entry.path());
        }
    }
    for dir in candidates {
        match read_package(&dir) {
            Some(Ok(pkg))
                if valid_name(&pkg.name) && root.join(pkg.name.replace('/', "\\")).eq(&dir) =>
            {
                result.push((dir, pkg));
            }
            Some(Err(_)) => complete = false,
            _ => {}
        }
    }
    (result, complete)
}

#[cfg(windows)]
pub fn installed() -> (Vec<AppEntry>, bool) {
    let mut output = vec![];
    let mut seen = BTreeSet::new();
    let mut complete = true;
    let providers = providers();
    for npm in &providers {
        let Ok(prefix) = prefix(npm) else {
            complete = false;
            continue;
        };
        complete &= add_root(
            &mut output,
            &mut seen,
            &prefix.join("node_modules"),
            Some((npm, &prefix)),
            "npm",
        );
    }
    if let Some(appdata) = util::env_dir("APPDATA") {
        let prefix = appdata.join("npm");
        complete &= add_root(
            &mut output,
            &mut seen,
            &prefix.join("node_modules"),
            providers.first().map(|npm| (npm, prefix.as_path())),
            "npm",
        );
    }
    if let Some(local) = util::env_dir("LOCALAPPDATA") {
        let prefix = local.join("npm");
        complete &= add_root(
            &mut output,
            &mut seen,
            &prefix.join("node_modules"),
            providers.first().map(|npm| (npm, prefix.as_path())),
            "npm",
        );
    }
    complete &= global::scan(&mut output, &mut seen);
    (output, complete)
}

#[cfg(windows)]
fn add_root(
    output: &mut Vec<AppEntry>,
    seen: &mut BTreeSet<String>,
    root: &Path,
    provider: Option<(&Npm, &Path)>,
    manager: &str,
) -> bool {
    let canonical = match root.canonicalize() {
        Ok(path) => path,
        Err(error) => return error.kind() == std::io::ErrorKind::NotFound,
    };
    if !crate::cli::managers::local(&canonical) {
        return false;
    }
    if !seen.insert(canonical.to_string_lossy().to_lowercase()) {
        return true;
    }
    let (packages, complete) = packages(root);
    let direct = if manager == "npm" {
        None
    } else {
        match global::direct_packages(root) {
            Ok(names) => names,
            Err(()) => return false,
        }
    };
    for (path, pkg) in packages {
        if manager != "npm"
            && !direct.as_ref().map_or_else(
                || local_profile(&pkg.name).is_some(),
                |declared| declared.contains(&pkg.name),
            )
        {
            continue;
        }
        if manager != "npm"
            && !path
                .canonicalize()
                .is_ok_and(|p| crate::cli::managers::local(&p))
        {
            continue;
        }
        let can_uninstall = provider.is_some();
        let install = provider
            .map(|(npm, prefix)| Install::Npm {
                node: npm.node.clone(),
                cli: npm.cli.clone(),
                prefix: prefix.to_path_buf(),
                package: pkg.name.clone(),
            })
            .unwrap_or(Install::Other);
        let data_profile = local_profile(&pkg.name).map(str::to_string);
        output.push(AppEntry {
            id: format!(
                "{manager}|{}|{}",
                canonical.to_string_lossy().to_lowercase(),
                pkg.name
            ),
            name: pkg.name,
            version: pkg.version,
            publisher: publisher(&pkg.author),
            install_date: String::new(),
            size_kb: 0,
            install_location: path.to_string_lossy().into_owned(),
            install_type: format!("{manager} 全局包"),
            uninstall_string: String::new(),
            icon_source: None,
            action_token: String::new(),
            backup_profile: None,
            ai_profile: None,
            kind: manager.into(),
            has_npm: false,
            can_uninstall,
            install,
            data_profile,
        });
    }
    complete
}

#[cfg(windows)]
pub fn local_profile(name: &str) -> Option<&'static str> {
    match name {
        "@openai/codex" => Some("codex"),
        "@anthropic-ai/claude-code" => Some("claude"),
        _ => None,
    }
}

#[cfg(windows)]
pub fn uninstall(
    node: &Path,
    cli: &Path,
    prefix: &Path,
    package: &str,
) -> Result<ExitStatus, String> {
    if !valid_name(package) || !node.is_file() || !cli.is_file() || !prefix.is_absolute() {
        return Err("npm 安装实例已变化，请刷新清单。".into());
    }
    let path = prefix.join("node_modules").join(package.replace('/', "\\"));
    if !packages(&prefix.join("node_modules"))
        .0
        .iter()
        .any(|(dir, pkg)| dir == &path && pkg.name == package)
    {
        return Err("原 npm prefix 中未找到匹配的软件包。".into());
    }
    let output = system::probe(
        Command::new(node)
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .current_dir(prefix)
            .arg(cli)
            .args(["uninstall", "--global", "--prefix"])
            .arg(prefix)
            .args([
                "--offline",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
                "--",
                package,
            ]),
        Duration::from_secs(120),
    )?;
    if !output.status.success() {
        return Err(format!(
            "npm 卸载失败：{}",
            String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(500)
                .collect::<String>()
        ));
    }
    if path.exists() {
        return Err("npm 尚未从原 prefix 移除软件包。".into());
    }
    Ok(output.status)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::tests::Fixture;

    #[test]
    fn author_names_exclude_private_contact_data_and_manager_labels() {
        assert_eq!(
            publisher(&serde_json::json!("Example (https://example.org)")),
            "Example"
        );
        assert_eq!(
            publisher(&serde_json::json!({"name":"Example","email":"private@example.org"})),
            "Example"
        );
        assert_eq!(publisher(&serde_json::json!("private@example.org")), "");
        assert_eq!(publisher(&serde_json::Value::Null), "");
    }

    #[test]
    fn resolves_quoted_custom_directories_without_launching_node() {
        let fixture = Fixture::new();
        let settings = fixture.path.join("user.npmrc");
        let prefix = fixture.path.join("npm 工作目录");
        std::fs::write(
            &settings,
            format!(
                "# prefix=X\nregistry=https://invalid.example\nprefix = \"{}\"\n",
                prefix.display()
            ),
        )
        .unwrap();
        assert_eq!(read_locations(&settings).unwrap().prefix, Some(prefix));
        assert!(config_path("../project").is_err());
        assert!(config_path(r"\\server\share").is_err());
        assert!(config_path(r"C:\folder\..\other").is_err());
    }

    #[test]
    fn invalid_package_metadata_marks_inventory_incomplete() {
        let fixture = Fixture::new();
        let root = fixture.path.join("node_modules");
        let dir = root.join("@test").join("fake");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), "{").unwrap();
        assert!(!packages(&root).1);
        std::fs::write(
            dir.join("package.json"),
            r#"{"name":"@test/fake","version":"1.0.0"}"#,
        )
        .unwrap();
        let (result, complete) = packages(&root);
        assert!(complete);
        assert_eq!(result.len(), 1);
    }
}
