use super::*;

pub(super) const GEMINI_PACKAGES: &[&str] = &["@google/gemini-cli"];
pub(super) const OPENCODE_PACKAGES: &[&str] = &["opencode-ai", "@opencode/cli", "@opencode-ai/cli"];
const OPENCODE_TARGETS: &[&str] = &["windows-x64", "windows-x64-baseline", "windows-arm64"];

#[derive(Deserialize)]
#[serde(untagged)]
enum Bin {
    Named(BTreeMap<String, String>),
    Default(String),
}

impl Bin {
    fn entry(&self, package: &str, command: &str) -> Option<&str> {
        match self {
            Self::Named(bins) => bins.get(command).map(String::as_str),
            Self::Default(entry) if package.rsplit('/').next() == Some(command) => Some(entry),
            Self::Default(_) => None,
        }
    }
}

#[derive(Deserialize)]
struct CommandPackage {
    name: String,
    version: String,
    bin: Bin,
}

fn relative_path(path: &Path) -> bool {
    path.components().all(|component| {
        matches!(
            component,
            Component::CurDir | Component::ParentDir | Component::Normal(_)
        )
    })
}

pub(super) fn in_node_modules(path: &Path) -> bool {
    path.ancestors()
        .any(|part| basename_is(part, "node_modules"))
}

fn short_lived(path: &Path) -> bool {
    path.ancestors().any(|part| basename_is(part, "_npx"))
}

fn package_root(path: &Path, names: &[&str]) -> Option<(PathBuf, CommandPackage)> {
    for parent in path
        .ancestors()
        .skip(1)
        .take_while(|p| !basename_is(p, "node_modules"))
    {
        for name in names {
            let suffix = Path::new("node_modules").join(name);
            if !parent.ends_with(&suffix) {
                continue;
            }
            let root = canonical_local(parent)?;
            if short_lived(&root) {
                return None;
            }
            let package: CommandPackage = manifest(&root.join("package.json"))?;
            if package.name == *name && valid_version(&package.version) {
                return Some((root, package));
            }
        }
    }
    None
}

fn package_command(
    entry: &Path,
    command: &str,
    names: &[&str],
    managed: &Managed,
) -> Option<(Discovery, u64)> {
    if short_lived(entry) {
        return None;
    }
    let target = canonical_local(entry)?;
    if short_lived(&target) {
        return None;
    }
    let (owner, package) = package_root(entry, names).or_else(|| package_root(&target, names))?;
    if managed.owns_path(&owner) || managed.owns_path(&target) || !target.starts_with(&owner) {
        return None;
    }
    let bin = Path::new(package.bin.entry(&package.name, command)?);
    if !relative_path(bin) || canonical_local(&owner.join(bin))? != target {
        return None;
    }
    let metadata = target.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    if target
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && managed.owns_executable(&target, &executable(&target)?)
    {
        return None;
    }
    Some((
        Discovery {
            owner,
            version: package.version,
            install_type: "Node.js 软件包 · PATH",
            identity: None,
        },
        metadata.len() / 1024,
    ))
}

fn shim_target<'a>(line: &'a str, extension: &str) -> Option<&'a str> {
    let line = line.trim();
    let invocation = match extension {
        "cmd" => line.strip_suffix("%*")?,
        "ps1" => line.strip_suffix("$args")?,
        _ => return None,
    };
    // cmd-shim can either invoke the entry directly or give its path to Node.
    let (command, target) = invocation.trim_end().strip_suffix('"')?.rsplit_once('"')?;
    match extension {
        "cmd" if command.is_empty() || command.ends_with(' ') => target
            .strip_prefix(r"%dp0%\")
            .or_else(|| target.strip_prefix("%~dp0\\"))
            .or_else(|| target.strip_prefix("%~dp0")),
        "ps1" if command.contains("& \"") || command.trim_end() == "&" => target
            .strip_prefix("$basedir/")
            .or_else(|| target.strip_prefix("$basedir\\")),
        _ => None,
    }
}

pub(super) fn detect(
    launcher: &Path,
    command: &str,
    names: &[&str],
    managed: &Managed,
) -> Option<(Discovery, u64)> {
    match launcher.extension()?.to_str()? {
        "exe" => package_command(launcher, command, names, managed),
        extension => {
            let path = canonical_local(launcher)?;
            let text = small_file(&path)?;
            let directory = path.parent()?;
            std::str::from_utf8(&text).ok()?.lines().find_map(|line| {
                let relative = Path::new(shim_target(line, extension)?);
                if !relative_path(relative) {
                    return None;
                }
                package_command(&directory.join(relative), command, names, managed)
            })
        }
    }
}

pub(super) fn opencode_binaries(name: &str, location: &Path) -> Vec<PathBuf> {
    let mut paths = vec![
        location.join(r"bin\opencode.exe"),
        location.join(r"bin\opencode2.exe"),
    ];
    let prefix = match name {
        "opencode-ai" => "opencode-",
        "@opencode/cli" => "@opencode/cli-",
        "@opencode-ai/cli" => "@opencode-ai/cli-",
        _ => return paths,
    };
    // npm can hoist the platform package beside the main package.
    let roots = [
        Some(location.join("node_modules")),
        location
            .ancestors()
            .find(|part| basename_is(part, "node_modules"))
            .map(Path::to_path_buf),
    ];
    for root in roots.into_iter().flatten() {
        for platform in OPENCODE_TARGETS {
            let bin = root.join(format!("{prefix}{platform}")).join("bin");
            paths.push(bin.join("opencode.exe"));
            paths.push(bin.join("opencode2.exe"));
        }
    }
    paths
}
