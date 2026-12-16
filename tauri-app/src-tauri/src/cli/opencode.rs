use super::*;

const BUN_TRAILER: &[u8] = b"\n---- Bun! ----\n";
const OPENCODE_AGENT: &[u8] = b"--user-agent=opencode/";
const SHIM_LIMIT: u64 = 512 * 1024;

fn bun_section(file: &mut File) -> Option<(u64, u64)> {
    // executable() has already validated the PE signature and left us at the COFF header.
    let mut coff = [0_u8; 20];
    file.read_exact(&mut coff).ok()?;
    let count = u16::from_le_bytes(coff[2..4].try_into().ok()?);
    let optional_size = u16::from_le_bytes(coff[16..18].try_into().ok()?);
    if !(1..=96).contains(&count) {
        return None;
    }
    file.seek(SeekFrom::Current(i64::from(optional_size)))
        .ok()?;
    for _ in 0..count {
        let mut section = [0_u8; 40];
        file.read_exact(&mut section).ok()?;
        if !section.starts_with(b".bun\0\0\0\0") {
            continue;
        }
        let size = u32::from_le_bytes(section[8..12].try_into().ok()?);
        let raw_size = u32::from_le_bytes(section[16..20].try_into().ok()?);
        let offset = u32::from_le_bytes(section[20..24].try_into().ok()?);
        if size > raw_size || u64::from(offset) + u64::from(size) > file.metadata().ok()?.len() {
            return None;
        }
        return Some((u64::from(offset), u64::from(size)));
    }
    None
}

fn bundled_version(file: &mut File) -> Option<String> {
    // Bun appends the embedded runtime arguments immediately before the module graph trailer.
    // OpenCode 1 uses opencode/<version>; OpenCode 2 adds the release channel and /cli.
    const OFFSETS_LEN: u64 = 32;
    let (start, size) = bun_section(file)?;
    let graph_size = size.checked_sub(8)?;
    let data_size = graph_size.checked_sub(OFFSETS_LEN + BUN_TRAILER.len() as u64)?;
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut length = [0; 8];
    file.read_exact(&mut length).ok()?;
    if u64::from_le_bytes(length) != graph_size {
        return None;
    }
    file.seek(SeekFrom::Start(start + 8 + data_size)).ok()?;
    let mut offsets = [0; OFFSETS_LEN as usize];
    let mut trailer = [0; BUN_TRAILER.len()];
    file.read_exact(&mut offsets).ok()?;
    file.read_exact(&mut trailer).ok()?;
    if trailer != BUN_TRAILER || u64::from_le_bytes(offsets[..8].try_into().ok()?) != data_size {
        return None;
    }
    let argv_offset = u64::from(u32::from_le_bytes(offsets[20..24].try_into().ok()?));
    let argv_length = u64::from(u32::from_le_bytes(offsets[24..28].try_into().ok()?));
    if argv_length > 4096 || argv_offset + argv_length > data_size {
        return None;
    }
    file.seek(SeekFrom::Start(start + 8 + argv_offset)).ok()?;
    let mut argv = vec![0; argv_length as usize];
    file.read_exact(&mut argv).ok()?;
    let agent = argv
        .split(|byte| *byte == 0 || byte.is_ascii_whitespace())
        .find_map(|argument| argument.strip_prefix(OPENCODE_AGENT))?;
    let agent = std::str::from_utf8(agent).ok()?;
    let version = if let Some(qualified) = agent.strip_suffix("/cli") {
        let (channel, version) = qualified.split_once('/')?;
        if channel.is_empty()
            || !channel
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return None;
        }
        version
    } else {
        agent
    };
    valid_version(version).then(|| version.to_owned())
}

fn scoop_target(shim: &Path) -> Option<PathBuf> {
    let shims = shim.parent()?;
    if !basename_is(shims, "shims") {
        return None;
    }
    let apps = canonical_local(&shims.parent()?.join("apps"))?;
    let sidecar = canonical_local(&shim.with_extension("shim"))?;
    if sidecar.parent() != Some(shims) {
        return None;
    }
    let text = String::from_utf8(small_file(&sidecar)?).ok()?;
    let link = text
        .trim_start_matches('\u{feff}')
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            if key.trim() != "path" {
                return None;
            }
            let value = value.trim();
            Some(PathBuf::from(value.strip_prefix('"')?.strip_suffix('"')?))
        })?;
    if !local_path(&link) {
        return None;
    }
    let target = canonical_local(&link)?;
    let release = target.parent()?;
    let package = release.parent()?;
    ((basename_is(package, "opencode") || basename_is(package, "opencode1"))
        && package.parent() == Some(apps.as_path())
        && release.join("manifest.json").is_file()
        && basename_is(&target, "opencode.exe"))
    .then_some(target)
}

fn chocolatey_target(shim: &Path, file: &mut File) -> Option<PathBuf> {
    let bin = shim.parent()?;
    if !basename_is(bin, "bin") || !basename_is(shim, "opencode.exe") {
        return None;
    }
    let package = bin.parent()?.join(r"lib\opencode");
    if !package.join("opencode.nuspec").is_file() || file.metadata().ok()?.len() > SHIM_LIMIT {
        return None;
    }
    let target = package.join(r"tools\opencode.exe");
    // ShimGen embeds its command as a .NET UTF-16 user string.
    let path = target.to_str()?;
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let needle: Vec<_> = path.to_ascii_lowercase().encode_utf16().collect();
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut bytes = Vec::new();
    file.take(SHIM_LIMIT + 1).read_to_end(&mut bytes).ok()?;
    let has_target = bytes.windows(needle.len() * 2).any(|candidate| {
        candidate
            .chunks_exact(2)
            .zip(&needle)
            .all(|(pair, expected)| {
                let actual = u16::from_le_bytes([pair[0], pair[1]]);
                actual == *expected
                    || actual <= 127 && u16::from((actual as u8).to_ascii_lowercase()) == *expected
            })
    });
    has_target.then(|| canonical_local(&target)).flatten()
}

fn desktop_resource(path: &Path) -> bool {
    path.ancestors().any(|dir| {
        basename_is(dir, "resources")
            && (dir.join("app.asar").is_file() || dir.join("app.asar.unpacked").is_dir())
    })
}

fn source(target: &Path) -> &'static str {
    let Some(parent) = target.parent() else {
        return "独立 CLI · PATH";
    };
    if let Some(package) = parent.parent() {
        if (basename_is(package, "opencode") || basename_is(package, "opencode1"))
            && package.parent().is_some_and(|dir| basename_is(dir, "apps"))
            && parent.join("manifest.json").is_file()
        {
            return "独立 CLI · PATH（Scoop）";
        }
        if basename_is(parent, "tools")
            && basename_is(package, "opencode")
            && package.join("opencode.nuspec").is_file()
            && package.parent().is_some_and(|dir| basename_is(dir, "lib"))
        {
            return "独立 CLI · PATH（Chocolatey）";
        }
        if parent
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.to_ascii_lowercase().starts_with("anomaly.opencode_"))
            && basename_is(package, "Packages")
            && package
                .parent()
                .is_some_and(|dir| basename_is(dir, "WinGet"))
        {
            return "独立 CLI · PATH（WinGet）";
        }
    }
    "独立 CLI · PATH"
}

fn native(target: &Path, file: &mut File, managed: &Managed) -> Option<(Discovery, u64)> {
    if node_packages::in_node_modules(target)
        || managed.owns_executable(target, file)
        || desktop_resource(target)
    {
        return None;
    }
    let version = bundled_version(file)?;
    Some((
        Discovery {
            owner: target.to_path_buf(),
            version,
            install_type: source(target),
            identity: stamp(file).map(|stamp| stamp.identity),
        },
        file.metadata().ok()?.len() / 1024,
    ))
}

pub(super) fn detect(launcher: &Path, managed: &Managed) -> Option<(Discovery, u64)> {
    if !launcher.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    let path = canonical_local(launcher)?;
    let mut file = executable(&path)?;
    if let Some(direct) = native(&path, &mut file, managed) {
        return Some(direct);
    }
    let target = scoop_target(&path).or_else(|| chocolatey_target(&path, &mut file))?;
    native(&target, &mut executable(&target)?, managed)
}
