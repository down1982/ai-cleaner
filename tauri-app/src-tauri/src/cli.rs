use crate::model::{AppEntry, CliProduct, Install};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
};

mod antigravity;
pub(crate) mod managers;
mod node_packages;
mod opencode;

const CODEX_PACKAGE: &str = "@openai/codex";
const CLAUDE_PACKAGE: &str = "@anthropic-ai/claude-code";
const PRIVATE_PACKAGE: &str = r"share\codex-cli\node_modules\@openai\codex";
const PLATFORM_PACKAGE: &str = r"node_modules\@openai\codex-win32-x64";
const NATIVE_TARGET: &str = r"vendor\x86_64-pc-windows-msvc\bin\codex.exe";
const LAUNCHER_TARGET: &str = r"..\share\codex-cli\node_modules\@openai\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe";
const CODEX_TARGETS: &[(&str, &str)] = &[
    ("x86_64-pc-windows-msvc", "x64"),
    ("aarch64-pc-windows-msvc", "arm64"),
];
const LEGACY_CODEX_RESOURCES: &[&str] = &[
    r"codex-resources\codex-command-runner.exe",
    r"codex-resources\codex-windows-sandbox-setup.exe",
    r"codex-resources\rg.exe",
];
const SMALL_LIMIT: u64 = 64 * 1024;

#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    #[serde(default, rename = "optionalDependencies")]
    optional_dependencies: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct CodexRelease {
    version: String,
    target: String,
    variant: String,
    entrypoint: String,
}

struct Discovery {
    owner: PathBuf,
    version: String,
    install_type: &'static str,
    identity: Option<Identity>,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Identity(u32, u32, u32);

#[derive(Clone, Copy, Eq, PartialEq)]
struct Stamp {
    identity: Identity,
    size: u64,
    modified: u64,
}

// A Windows Claude launcher can be a full executable copy. Avoid re-reading it on each refresh.
static COPY_MATCHES: Mutex<Vec<(Stamp, Stamp, bool)>> = Mutex::new(Vec::new());

fn stamp(file: &File) -> Option<Stamp> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    Some(Stamp {
        identity: Identity(
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ),
        size: u64::from(info.nFileSizeHigh) << 32 | u64::from(info.nFileSizeLow),
        modified: u64::from(info.ftLastWriteTime.dwHighDateTime) << 32
            | u64::from(info.ftLastWriteTime.dwLowDateTime),
    })
}

fn local_path(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

fn canonical_local(path: &Path) -> Option<PathBuf> {
    if !local_path(path) {
        return None;
    }
    let path = path.canonicalize().ok()?;
    local_path(&path).then_some(path)
}

fn basename_is(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(name))
}

fn small_file(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > SMALL_LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(SMALL_LIMIT + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= SMALL_LIMIT).then_some(bytes)
}

fn manifest<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&small_file(path)?).ok()
}

fn valid_version(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-+.".contains(&b))
    {
        return false;
    }
    let mut parts = value
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.');
    (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    }) && parts.next().is_none()
}

fn executable(path: &Path) -> Option<File> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 64];
    file.read_exact(&mut header).ok()?;
    if !header.starts_with(b"MZ") {
        return None;
    }
    let offset = u32::from_le_bytes(header[60..64].try_into().ok()?);
    file.seek(SeekFrom::Start(u64::from(offset))).ok()?;
    let mut signature = [0_u8; 4];
    file.read_exact(&mut signature).ok()?;
    (signature == *b"PE\0\0").then_some(file)
}

#[derive(Default)]
struct Managed {
    roots: Vec<PathBuf>,
    binaries: BTreeSet<Identity>,
}

impl Managed {
    fn from_packages(apps: &[AppEntry]) -> Self {
        let mut managed = Self::default();
        for app in apps {
            let Some(root) = canonical_local(Path::new(&app.install_location)) else {
                continue;
            };
            let mut paths = Vec::new();
            match app.name.as_str() {
                CODEX_PACKAGE | "@openai/codex-cli" => {
                    paths.push(root.join(r"bin\codex.exe"));
                    for &(arch, platform) in CODEX_TARGETS {
                        let vendor = root.join(format!(
                            r"node_modules\@openai\codex-win32-{platform}\vendor\{arch}"
                        ));
                        paths.push(vendor.join(r"bin\codex.exe"));
                        paths.push(vendor.join(r"codex\codex.exe"));
                    }
                }
                CLAUDE_PACKAGE => paths.push(root.join(r"bin\claude.exe")),
                name if node_packages::OPENCODE_PACKAGES.contains(&name) => {
                    paths =
                        node_packages::opencode_binaries(name, Path::new(&app.install_location));
                }
                name if node_packages::GEMINI_PACKAGES.contains(&name) => {}
                _ => continue,
            }
            managed.roots.push(root);
            managed
                .binaries
                .extend(paths.into_iter().filter_map(|path| {
                    let path = canonical_local(&path)?;
                    Some(stamp(&File::open(path).ok()?)?.identity)
                }));
        }
        managed
    }

    fn owns_path(&self, path: &Path) -> bool {
        self.roots.iter().any(|root| path.starts_with(root))
    }

    fn owns_executable(&self, path: &Path, file: &File) -> bool {
        self.owns_path(path)
            || stamp(file).is_some_and(|stamp| self.binaries.contains(&stamp.identity))
    }
}

fn native_codex(path: &Path) -> Option<Discovery> {
    let parent = path.parent()?;
    let (release, entry) = if basename_is(parent, "bin") {
        (parent.parent()?, "bin/codex.exe")
    } else {
        (parent, "codex.exe")
    };
    let releases = release.parent()?;
    let owner = releases.parent()?;
    if !basename_is(releases, "releases")
        || !basename_is(owner, "standalone")
        || !basename_is(owner.parent()?, "packages")
        || canonical_local(&owner.join("current").join(entry))? != path
    {
        return None;
    }

    let release_name = release.file_name()?.to_str()?;
    let (version, target) = CODEX_TARGETS.iter().find_map(|&(target, _)| {
        let version = release_name.strip_suffix(target)?.strip_suffix('-')?;
        valid_version(version).then_some((version, target))
    })?;
    if entry == "bin/codex.exe" {
        let metadata: CodexRelease = manifest(&release.join("codex-package.json"))?;
        if metadata.version != version
            || metadata.target != target
            || metadata.variant != "codex"
            || metadata.entrypoint != entry
        {
            return None;
        }
    } else if !LEGACY_CODEX_RESOURCES
        .iter()
        .all(|file| release.join(file).is_file())
    {
        return None;
    }
    Some(Discovery {
        owner: owner.into(),
        version: version.into(),
        install_type: "独立 CLI · PATH（官方安装器）",
        identity: None,
    })
}

fn private_codex(launcher: &Path, marker: &[u8], managed: &Managed) -> Option<(Discovery, u64)> {
    let payload = small_file(launcher)?;
    // This is the package-backed launcher previously supported by AI Cleaner.
    if !payload.starts_with(b"MZ")
        || !payload
            .windows(b"CodexCliLauncher".len())
            .any(|w| w == b"CodexCliLauncher")
        || !payload.windows(marker.len()).any(|w| w == marker)
    {
        return None;
    }
    let root = launcher.parent()?.parent()?;
    let package = canonical_local(&root.join(PRIVATE_PACKAGE))?;
    let platform = canonical_local(&package.join(PLATFORM_PACKAGE))?;
    let target = canonical_local(&platform.join(NATIVE_TARGET))?;
    let binary = executable(&target)?;
    if managed.owns_path(&package) || managed.owns_executable(&target, &binary) {
        return None;
    }
    let data: Package = manifest(&package.join("package.json"))?;
    let native: Package = manifest(&platform.join("package.json"))?;
    let version = data.version;
    let platform_version = format!("{version}-win32-x64");
    if data.name != CODEX_PACKAGE
        || !valid_version(&version)
        || native.name != CODEX_PACKAGE
        || native.version != platform_version
        || !data
            .optional_dependencies
            .get("@openai/codex-win32-x64")
            .is_some_and(|alias| alias == &format!("npm:{CODEX_PACKAGE}@{platform_version}"))
    {
        return None;
    }
    let discovery = Discovery {
        owner: package,
        version,
        install_type: "独立 CLI · PATH",
        identity: None,
    };
    Some((discovery, binary.metadata().ok()?.len() / 1024))
}

fn copied_binary_matches(left: &mut File, right: &mut File) -> Option<bool> {
    let a = stamp(left)?;
    let b = stamp(right)?;
    if a.size != b.size {
        return Some(false);
    }
    if a.identity == b.identity {
        return Some(true);
    }
    if let Some(result) = COPY_MATCHES.lock().ok().and_then(|cache| {
        cache
            .iter()
            .find(|(x, y, _)| *x == a && *y == b)
            .map(|(_, _, result)| *result)
    }) {
        return Some(result);
    }

    left.seek(SeekFrom::Start(0)).ok()?;
    right.seek(SeekFrom::Start(0)).ok()?;
    let mut a_bytes = vec![0; 128 * 1024];
    let mut b_bytes = vec![0; 128 * 1024];
    let mut remaining = a.size;
    let mut result = true;
    while remaining > 0 {
        let length = remaining.min(a_bytes.len() as u64) as usize;
        left.read_exact(&mut a_bytes[..length]).ok()?;
        right.read_exact(&mut b_bytes[..length]).ok()?;
        if a_bytes[..length] != b_bytes[..length] {
            result = false;
            break;
        }
        remaining -= length as u64;
    }
    if stamp(left)? != a || stamp(right)? != b {
        return None;
    }
    if let Ok(mut cache) = COPY_MATCHES.lock() {
        if cache.len() == 32 {
            cache.remove(0);
        }
        cache.push((a, b, result));
    }
    Some(result)
}

fn native_claude(
    launcher: &Path,
    target: &Path,
    binary: &mut File,
    managed: &Managed,
) -> Option<Discovery> {
    let bin = canonical_local(launcher.parent()?)?;
    let local = bin.parent()?;
    if !basename_is(&bin, "bin") || !basename_is(local, ".local") {
        return None;
    }
    let versions = canonical_local(&local.join(r"share\claude\versions"))?;
    let version = if target.parent() == Some(versions.as_path()) {
        let version = target.file_name()?.to_str()?;
        valid_version(version).then(|| version.to_owned())?
    } else {
        if target.parent() != Some(bin.as_path()) {
            return None;
        }
        // Windows may copy the active version into .local\bin instead of linking it.
        let installed_size = binary.metadata().ok()?.len();
        let mut matched = None;
        for item in fs::read_dir(&versions).ok()?.flatten() {
            let name = item.file_name();
            let Some(version) = name.to_str().filter(|version| valid_version(version)) else {
                continue;
            };
            let Some(candidate) = canonical_local(&item.path()) else {
                continue;
            };
            if candidate.parent() != Some(versions.as_path())
                || !candidate
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.len() == installed_size)
            {
                continue;
            }
            let Some(mut other) = executable(&candidate) else {
                continue;
            };
            if managed.owns_executable(&candidate, &other)
                || copied_binary_matches(binary, &mut other) != Some(true)
            {
                continue;
            }
            if matched.replace(version.to_owned()).is_some() {
                return None;
            }
        }
        matched?
    };
    Some(Discovery {
        owner: versions.parent()?.into(),
        version,
        install_type: "独立 CLI · PATH（官方安装器）",
        identity: None,
    })
}

fn detect_existing(
    launcher: &Path,
    product: CliProduct,
    marker: &[u8],
    managed: &Managed,
) -> Option<(Discovery, u64)> {
    let target = canonical_local(launcher)?;
    let mut binary = executable(&target)?;
    if managed.owns_executable(&target, &binary) {
        return None;
    }
    let size_kb = binary.metadata().ok()?.len() / 1024;
    let discovery = match product {
        CliProduct::Codex => native_codex(&target)
            .map(|d| (d, size_kb))
            .or_else(|| private_codex(&target, marker, managed))?,
        CliProduct::Claude => (
            native_claude(launcher, &target, &mut binary, managed)?,
            size_kb,
        ),
        CliProduct::Gemini | CliProduct::OpenCode | CliProduct::Antigravity => return None,
    };
    Some(discovery)
}

fn detect(
    launcher: &Path,
    product: CliProduct,
    marker: &[u8],
    managed: &Managed,
) -> Option<AppEntry> {
    let (discovery, size_kb) = match product {
        CliProduct::Codex | CliProduct::Claude => {
            detect_existing(launcher, product, marker, managed)
        }
        CliProduct::Antigravity => antigravity::detect(launcher, managed),
        CliProduct::Gemini => {
            node_packages::detect(launcher, "gemini", node_packages::GEMINI_PACKAGES, managed)
        }
        CliProduct::OpenCode => {
            let command = launcher.file_stem()?.to_str()?;
            node_packages::detect(launcher, command, node_packages::OPENCODE_PACKAGES, managed)
                .or_else(|| opencode::detect(launcher, managed))
        }
    }?;
    let (name, publisher) = match product {
        CliProduct::Codex => ("Codex CLI", "OpenAI"),
        CliProduct::Claude => ("Claude Code", "Anthropic"),
        CliProduct::Gemini => ("Gemini CLI", "Google"),
        CliProduct::OpenCode => ("OpenCode CLI", "Anomaly"),
        CliProduct::Antigravity => ("Antigravity CLI", "Google"),
    };
    let owner = match discovery.identity {
        Some(Identity(volume, high, low)) => format!("{volume:08x}:{high:08x}:{low:08x}"),
        None => discovery.owner.to_string_lossy().to_lowercase(),
    };
    Some(AppEntry {
        id: format!("cli|{}|{owner}", product.profile()),
        name: name.into(),
        publisher: publisher.into(),
        version: discovery.version,
        install_date: String::new(),
        size_kb,
        install_location: launcher.to_string_lossy().into_owned(),
        install_type: discovery.install_type.into(),
        uninstall_string: String::new(),
        icon_source: None,
        action_token: String::new(),
        backup_profile: None,
        ai_profile: None,
        kind: "cli".into(),
        has_npm: false,
        can_uninstall: false,
        install: Install::StandaloneCli(product),
        data_profile: None,
    })
}

fn scan(dirs: impl IntoIterator<Item = PathBuf>, package_apps: &[AppEntry]) -> Vec<AppEntry> {
    let managed = Managed::from_packages(package_apps);
    let marker: Vec<_> = LAUNCHER_TARGET
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let managed = &managed;
    let marker = &marker;
    let mut seen = BTreeSet::new();
    dirs.into_iter()
        .filter(|dir| local_path(dir))
        .flat_map(|dir| {
            [
                ("codex.exe", CliProduct::Codex),
                ("agy.exe", CliProduct::Antigravity),
                ("claude.exe", CliProduct::Claude),
                ("gemini.cmd", CliProduct::Gemini),
                ("gemini.ps1", CliProduct::Gemini),
                ("opencode.exe", CliProduct::OpenCode),
                ("opencode.cmd", CliProduct::OpenCode),
                ("opencode.ps1", CliProduct::OpenCode),
                ("opencode2.exe", CliProduct::OpenCode),
                ("opencode2.cmd", CliProduct::OpenCode),
                ("opencode2.ps1", CliProduct::OpenCode),
            ]
            .into_iter()
            .filter_map(move |(name, product)| detect(&dir.join(name), product, marker, managed))
        })
        .filter(|app| seen.insert(app.id.clone()))
        .collect()
}

pub fn installed(package_apps: &[AppEntry]) -> Vec<AppEntry> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::env::split_paths(&path)
        .chain(std::iter::once(crate::util::home_dir().join(r".local\bin")));
    scan(dirs, package_apps)
}

#[cfg(test)]
mod tests;
