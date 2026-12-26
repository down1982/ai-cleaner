use super::*;
use serde::{Deserialize, Serialize};
use std::time::SystemTime;

pub(super) const MAX_MANIFEST: u64 = 64 * 1024 * 1024;
pub(super) const MAX_FILES: usize = 200_000;
const DISPLAY_LIMIT: usize = 200;

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    schema: Option<u32>,
    #[serde(default)]
    profile: Option<String>,
    app: String,
    created: String,
    files: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    entry: String,
    size: u64,
    sha256: String,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    original_path: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub name: String,
    token: String,
    pub app: String,
    pub created: String,
    pub size: u64,
    pub files: usize,
    pub schema: u32,
    pub groups: Vec<String>,
    pub expanded_bytes: u64,
    pub problem: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub entry: String,
    pub original_path: Option<String>,
    pub group: Option<String>,
    pub size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveContents {
    pub schema: u32,
    pub total: usize,
    pub matched: usize,
    pub matched_bytes: u64,
    pub entries: Vec<ArchiveEntry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub directory: PathBuf,
    pub records: Vec<Record>,
    pub total: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verified {
    pub files: usize,
    pub bytes: u64,
    pub source_root: String,
    pub recovered_dir: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub zip_path: String,
    pub app: String,
    pub schema: u32,
    pub verified_files: usize,
    pub restored_files: usize,
    pub restored_bytes: u64,
    pub target_dir: Option<String>,
    pub in_place: bool,
    pub backups_created: Vec<String>,
    pub skipped_files: Vec<String>,
}

fn record_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".zip").filter(|_| safe_component(name)) else {
        return false;
    };
    let mut parts = stem.rsplitn(5, '-');
    let numeric = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    parts.next().is_some_and(numeric)
        && parts.next().is_some_and(numeric)
        && parts
            .next()
            .and_then(|v| v.split_once('.'))
            .is_some_and(|(clock, millis)| {
                clock.len() == 6 && millis.len() == 3 && numeric(clock) && numeric(millis)
            })
        && parts
            .next()
            .is_some_and(|date| date.len() == 8 && numeric(date))
        && parts.next().is_some_and(|app| !app.is_empty())
}

fn open_record(dir: &Path, name: &str) -> io::Result<(File, String, u64)> {
    if !record_name(name) {
        return Err(invalid("请选择当前备份目录中的 AI Cleaner 备份。"));
    }
    let path = dir.join(name);
    let file = open_file(&path, SHARE_READ, false)?;
    let stamp = stamp(&file)?;
    let mut hash = Sha256::new();
    hash.update(path.as_os_str().as_encoded_bytes());
    stamp.write_token_bytes(&mut hash);
    let token = crate::util::hex(&hash.finalize());
    Ok((file, token, stamp.bytes))
}

fn read_manifest(archive: &mut ZipArchive<File>) -> io::Result<Manifest> {
    if !(1..=MAX_FILES + 1).contains(&archive.len()) {
        return Err(invalid("ZIP 文件数量超出支持范围。"));
    }
    let mut data = Vec::new();
    {
        let entry = archive.by_name("manifest.json").map_err(archive_error)?;
        if entry.size() > MAX_MANIFEST || entry.is_symlink() || entry.encrypted() {
            return Err(invalid("备份清单格式无效。"));
        }
        entry.take(MAX_MANIFEST + 1).read_to_end(&mut data)?;
    }
    if data.len() as u64 > MAX_MANIFEST {
        return Err(invalid("备份清单超出大小上限。"));
    }
    let manifest: Manifest =
        serde_json::from_slice(&data).map_err(|_| invalid("备份清单无法解析。"))?;
    let schema = manifest.schema.unwrap_or(1);
    if !(1..=2).contains(&schema)
        || (schema == 1 && manifest.files.is_empty())
        || manifest.files.len() + 1 != archive.len()
        || manifest.app.is_empty()
        || manifest.app.len() > 300
        || manifest.app.chars().any(char::is_control)
        || chrono::DateTime::parse_from_rfc3339(&manifest.created).is_err()
    {
        return Err(invalid("备份清单与 ZIP 内容不一致。"));
    }
    Ok(manifest)
}

fn describe(dir: &Path, name: String) -> Record {
    let mut record = Record {
        name,
        token: String::new(),
        app: String::new(),
        created: String::new(),
        size: 0,
        files: 0,
        schema: 1,
        groups: Vec::new(),
        expanded_bytes: 0,
        problem: None,
    };
    let result: io::Result<()> = (|| {
        let (file, token, bytes) = open_record(dir, &record.name)?;
        record.token = token;
        record.size = bytes;
        let mut archive = ZipArchive::new(file).map_err(archive_error)?;
        let manifest = read_manifest(&mut archive)?;
        if manifest.schema == Some(2) {
            let mut group_counts: BTreeMap<String, usize> = BTreeMap::new();
            for entry in &manifest.files {
                let _ = relative_entry_v2(&entry.entry)?;
                let label = entry.group.as_deref().unwrap_or("归档文件").to_string();
                *group_counts.entry(label).or_insert(0) += 1;
                record.expanded_bytes = record
                    .expanded_bytes
                    .checked_add(entry.size)
                    .ok_or_else(|| invalid("备份总大小超出范围。"))?;
            }
            record.groups = group_counts
                .into_iter()
                .map(|(label, count)| format!("{label} {count}"))
                .collect();
        } else {
            let owner = profile(&manifest)?;
            let groups = crate::leftovers::local_items(owner);
            let mut counts = vec![0; groups.len()];
            for entry in &manifest.files {
                let relative = relative_entry(&entry.entry, owner)?;
                let first = relative.split('/').next().unwrap_or_default();
                if let Some(i) = groups.iter().position(|(name, _, _)| first == *name) {
                    counts[i] += 1;
                }
                record.expanded_bytes = record
                    .expanded_bytes
                    .checked_add(entry.size)
                    .ok_or_else(|| invalid("备份总大小超出范围。"))?;
            }
            record.groups = groups
                .iter()
                .zip(counts)
                .filter(|(_, count)| *count > 0)
                .map(|((_, label, _), count)| format!("{label} {count}"))
                .collect();
        }
        record.app = manifest.app;
        record.created = manifest.created;
        record.files = manifest.files.len();
        record.schema = manifest.schema.unwrap_or(1);
        Ok(())
    })();
    if let Err(error) = result {
        record.problem = Some(format!("无法读取备份，{}", error));
    }
    record
}

pub fn list(dir: &Path) -> io::Result<History> {
    validate_destination(dir)?;
    if !dir.try_exists()? {
        return Ok(History {
            directory: dir.to_owned(),
            records: vec![],
            total: 0,
        });
    }
    let mut candidates = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !record_name(&name) {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())?;
        #[cfg(windows)]
        if !metadata.is_file() || metadata.file_attributes() & REPARSE != 0 {
            continue;
        }
        #[cfg(not(windows))]
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        candidates.push((modified, name));
    }
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    let total = candidates.len();
    let records = candidates
        .into_iter()
        .take(DISPLAY_LIMIT)
        .map(|(_, name)| describe(dir, name))
        .collect();
    Ok(History {
        directory: dir.to_owned(),
        records,
        total,
    })
}

fn profile(manifest: &Manifest) -> io::Result<&'static str> {
    let profile = match manifest.app.as_str() {
        "Codex" | "Codex CLI" | "@openai/codex" => "codex",
        "Claude Code" | "@anthropic-ai/claude-code" => "claude",
        _ => return Err(invalid("无法确认这份备份所属的应用。")),
    };
    if manifest.profile.as_deref().is_some_and(|id| id != profile) {
        return Err(invalid("备份中的应用标识不一致。"));
    }
    Ok(profile)
}

fn relative_entry<'a>(entry: &'a str, profile: &str) -> io::Result<&'a str> {
    let relative = entry
        .strip_prefix("data/")
        .ok_or_else(|| invalid("备份条目不在 data 目录中。"))?;
    if !relative.split('/').all(safe_component) || relative.len() > 32_000 {
        return Err(invalid("备份包含无效的相对路径。"));
    }
    let top = relative.split('/').next().unwrap_or_default();
    if relative.contains('/') != crate::leftovers::is_directory(top)
        || !crate::leftovers::local_items(profile)
            .iter()
            .any(|(name, _, backup)| *backup && top == *name)
    {
        return Err(invalid("备份包含未获支持的数据路径。"));
    }
    Ok(relative)
}

fn relative_entry_v2(entry: &str) -> io::Result<&str> {
    let relative = entry
        .strip_prefix("files/")
        .ok_or_else(|| invalid("归档条目不在 files 目录中。"))?;
    if relative.is_empty() || !relative.split('/').all(safe_component) || relative.len() > 32_000 {
        return Err(invalid("归档包含无效的相对路径。"));
    }
    Ok(relative)
}

fn validate_entries(
    archive: &mut ZipArchive<File>,
    manifest: &Manifest,
    profile_hint: Option<&str>,
) -> io::Result<u64> {
    let mut paths = BTreeSet::new();
    let mut total = 0u64;
    for item in &manifest.files {
        let relative = if manifest.schema == Some(2) {
            relative_entry_v2(&item.entry)?
        } else {
            let p = profile_hint.ok_or_else(|| invalid("缺少应用标识。"))?;
            relative_entry(&item.entry, p)?
        };
        if !paths.insert(relative.to_lowercase())
            || item.sha256.len() != 64
            || !item.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid("备份清单含重复路径或无效摘要。"));
        }
        let entry = archive.by_name(&item.entry).map_err(archive_error)?;
        if entry.name_raw() != item.entry.as_bytes()
            || !entry.is_file()
            || entry.is_symlink()
            || entry.encrypted()
            || entry.size() != item.size
        {
            return Err(invalid("备份文件类型或长度与清单不一致。"));
        }
        total = total
            .checked_add(item.size)
            .ok_or_else(|| invalid("备份总大小超出范围。"))?;
    }
    for path in &paths {
        if Path::new(path)
            .ancestors()
            .skip(1)
            .any(|p| p.to_str().is_some_and(|name| paths.contains(name)))
        {
            return Err(invalid("备份中的文件与目录重名。"));
        }
    }
    Ok(total)
}

pub(super) fn check_restorable(archive: &mut ZipArchive<File>, expected: &str) -> io::Result<()> {
    let manifest = read_manifest(archive)?;
    let owner = profile(&manifest)?;
    if owner != expected {
        return Err(invalid("无法验证备份中的应用标识。"));
    }
    validate_entries(archive, &manifest, Some(owner))?;
    Ok(())
}

pub(super) fn check_universal(archive: &mut ZipArchive<File>) -> io::Result<()> {
    let manifest = read_manifest(archive)?;
    if manifest.schema != Some(2) {
        return Err(invalid("归档格式版本与多目录清单不匹配。"));
    }
    validate_entries(archive, &manifest, None)?;
    Ok(())
}

pub fn verify_standalone_zip(zip_path: &Path) -> io::Result<Verified> {
    check_path(zip_path)?;
    let file = open_file(zip_path, SHARE_READ, false)?;
    let mut archive = ZipArchive::new(file).map_err(archive_error)?;
    let manifest = read_manifest(&mut archive)?;
    let hint = if manifest.schema == Some(2) {
        None
    } else {
        Some(profile(&manifest)?)
    };
    let bytes = validate_entries(&mut archive, &manifest, hint)?;
    let control = crate::transfer::Control::default();
    let mut dummy = control.begin(1, |_| {});
    dummy.phase("verify", bytes)?;
    for item in &manifest.files {
        check_contents(&mut archive, item, &mut io::sink(), &mut dummy)?;
    }
    dummy.commit()?;
    Ok(Verified {
        files: manifest.files.len(),
        bytes,
        source_root: manifest.profile.unwrap_or(manifest.app),
        recovered_dir: None,
    })
}

fn check_contents(
    archive: &mut ZipArchive<File>,
    item: &Entry,
    output: &mut impl Write,
    progress: &mut Transfer<'_>,
) -> io::Result<()> {
    let entry = archive.by_name(&item.entry).map_err(archive_error)?;
    let (hash, length) = copy_digest(
        &mut entry.take(item.size.saturating_add(1)),
        output,
        Some(progress),
    )?;
    if item.size != length || !crate::util::hex(&hash).eq_ignore_ascii_case(&item.sha256) {
        return Err(invalid(format!("文件内容校验失败，{}", item.entry)));
    }
    Ok(())
}

fn extract_copy(
    dir: &Path,
    archive: &mut ZipArchive<File>,
    manifest: &Manifest,
    profile_label: &str,
    schema: u32,
    total: u64,
    progress: &mut Transfer<'_>,
) -> io::Result<String> {
    let (_guard, _) = guard_directory(dir)?;
    ensure_free_space(dir, total)?;
    progress.phase("restore", total)?;
    let folder = format!(
        "恢复副本-{}-{}-{}",
        crate::util::sanitize_file_stem(profile_label),
        chrono::Local::now().format("%Y%m%d-%H%M%S%.3f"),
        std::process::id()
    );
    let target = dir.join(&folder);
    let stage = dir.join(format!(".{folder}.partial"));
    fs::create_dir(&stage)?;
    let mut created = Vec::new();
    let mut directories = BTreeSet::new();
    let result = (|| {
        for item in &manifest.files {
            let relative = if schema == 2 {
                relative_entry_v2(&item.entry)?
            } else {
                relative_entry(&item.entry, profile_label)?
            };
            let mut output = stage.clone();
            for part in relative.split('/') {
                output.push(part);
            }
            let parent = output
                .parent()
                .ok_or_else(|| invalid("无法确定恢复目录。"))?;
            let mut tree = stage.clone();
            for component in parent
                .strip_prefix(&stage)
                .map_err(|_| invalid("文件越过恢复目录。"))?
            {
                tree.push(component);
                if !directories.contains(&tree) {
                    fs::create_dir(&tree)?;
                    directories.insert(tree.clone());
                }
                check_path(&tree)?;
            }
            let mut file = open_create_new_pinned(&output)?;
            created.push(output);
            check_contents(archive, item, &mut file, progress)?;
            file.sync_all()?;
        }
        check_path(&stage)?;
        progress.commit()?;
        publish(&stage, &target)?;
        Ok(target.to_string_lossy().into_owned())
    })();
    if result.is_err() {
        for path in created {
            if check_path(&path).is_ok() {
                let _ = fs::remove_file(path);
            }
        }
        for path in directories.into_iter().rev() {
            if check_path(&path).is_ok() {
                let _ = fs::remove_dir(path);
            }
        }
        let _ = fs::remove_dir(&stage);
    }
    result
}

#[cfg(test)]
pub fn inspect(dir: &Path, name: &str, token: &str, recover: bool) -> io::Result<Verified> {
    inspect_with_progress(
        dir,
        name,
        token,
        recover.then_some(dir),
        &mut crate::transfer::Control::default().begin(1, |_| {}),
    )
}

pub fn inspect_with_progress(
    dir: &Path,
    name: &str,
    token: &str,
    destination: Option<&Path>,
    progress: &mut Transfer<'_>,
) -> io::Result<Verified> {
    validate_destination(dir)?;
    let (file, actual, _) = open_record(dir, name)?;
    if token.is_empty() || token != actual {
        return Err(invalid("备份文件已变化，请刷新备份记录。"));
    }
    let mut archive = ZipArchive::new(file).map_err(archive_error)?;
    let manifest = read_manifest(&mut archive)?;
    let schema = manifest.schema.unwrap_or(1);
    let (profile_label, source_root) = if schema == 2 {
        let label = manifest
            .profile
            .clone()
            .unwrap_or_else(|| manifest.app.clone());
        let src = format!("AI Cleaner 自有归档（{} 多目录映射）", manifest.app);
        (label, src)
    } else {
        let p = profile(&manifest)?;
        let root = crate::leftovers::data_root(p)
            .ok_or_else(|| invalid("无法确定应用的默认数据目录。"))?;
        (p.to_string(), root.to_string_lossy().into_owned())
    };
    let hint = (schema == 1).then_some(profile_label.as_str());
    let bytes = validate_entries(&mut archive, &manifest, hint)?;
    progress.phase("verify", bytes)?;
    for item in &manifest.files {
        check_contents(&mut archive, item, &mut io::sink(), progress)?;
    }
    let recovered_dir = if let Some(destination) = destination {
        Some(extract_copy(
            destination,
            &mut archive,
            &manifest,
            &profile_label,
            schema,
            bytes,
            progress,
        )?)
    } else {
        progress.commit()?;
        None
    };
    Ok(Verified {
        files: manifest.files.len(),
        bytes,
        source_root,
        recovered_dir,
    })
}

fn ensure_safe_ancestors(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid("路径必须为明确的本地绝对路径。"));
    }
    #[cfg(windows)]
    if path.as_os_str().to_string_lossy().starts_with(r"\\") {
        return Err(invalid("路径必须位于本地驱动器。"));
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(m) => {
                #[cfg(windows)]
                if m.file_attributes() & REPARSE != 0 {
                    return Err(invalid(format!(
                        "路径含符号链接或重解析点：{}",
                        ancestor.display()
                    )));
                }
                #[cfg(not(windows))]
                if m.file_type().is_symlink() {
                    return Err(invalid(format!("路径含符号链接：{}", ancestor.display())));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn entry_matches_filter(item: &Entry, filter_lower: Option<&str>) -> bool {
    let Some(needle) = filter_lower else {
        return true;
    };
    item.entry.to_ascii_lowercase().contains(needle)
        || item
            .original_path
            .as_deref()
            .is_some_and(|p| p.to_ascii_lowercase().contains(needle))
}

fn extract_matched_copy(
    dir: &Path,
    archive: &mut ZipArchive<File>,
    items: &[&Entry],
    profile_label: &str,
    schema: u32,
    total: u64,
    progress: &mut Transfer<'_>,
) -> io::Result<String> {
    let (_guard, _) = guard_directory(dir)?;
    ensure_free_space(dir, total)?;
    progress.phase("restore", total)?;
    let folder = format!(
        "恢复-{}-{}-{}",
        crate::util::sanitize_file_stem(profile_label),
        chrono::Local::now().format("%Y%m%d-%H%M%S%.3f"),
        std::process::id()
    );
    let target = dir.join(&folder);
    let stage = dir.join(format!(".{folder}.partial"));
    fs::create_dir(&stage)?;
    let mut created = Vec::new();
    let mut directories = BTreeSet::new();
    let result = (|| {
        for item in items {
            let relative = if schema == 2 {
                relative_entry_v2(&item.entry)?
            } else {
                relative_entry(&item.entry, profile_label)?
            };
            let mut output = stage.clone();
            for part in relative.split('/') {
                output.push(part);
            }
            let parent = output
                .parent()
                .ok_or_else(|| invalid("无法确定恢复目录。"))?;
            let mut tree = stage.clone();
            for component in parent
                .strip_prefix(&stage)
                .map_err(|_| invalid("文件越过恢复目录。"))?
            {
                tree.push(component);
                if !directories.contains(&tree) {
                    fs::create_dir(&tree)?;
                    directories.insert(tree.clone());
                }
                check_path(&tree)?;
            }
            let mut file = open_create_new_pinned(&output)?;
            created.push(output);
            check_contents(archive, item, &mut file, progress)?;
            file.sync_all()?;
        }
        check_path(&stage)?;
        progress.commit()?;
        publish(&stage, &target)?;
        Ok(target.to_string_lossy().into_owned())
    })();
    if result.is_err() {
        for path in created {
            if check_path(&path).is_ok() {
                let _ = fs::remove_file(path);
            }
        }
        for path in directories.into_iter().rev() {
            if check_path(&path).is_ok() {
                let _ = fs::remove_dir(path);
            }
        }
        let _ = fs::remove_dir(&stage);
    }
    result
}

fn next_pre_restore_backup_path(orig_path: &Path) -> io::Result<PathBuf> {
    let parent = orig_path
        .parent()
        .ok_or_else(|| invalid("无法定位原文件父目录。"))?;
    let name = orig_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("原文件名无效。"))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    for idx in 0..1000u32 {
        let candidate = if idx == 0 {
            parent.join(format!("{name}.pre-restore.{stamp}"))
        } else {
            parent.join(format!("{name}.pre-restore.{stamp}.{idx}"))
        };
        if !candidate.try_exists()? {
            return Ok(candidate);
        }
    }
    Err(invalid("无法生成原位恢复前的防覆盖备份文件名。"))
}

pub fn restore_standalone_zip(
    zip_path: &Path,
    dest_dir: Option<&Path>,
    filter_substr: Option<&str>,
    in_place: bool,
) -> io::Result<RestoreReport> {
    check_path(zip_path)?;
    let file = open_file(zip_path, SHARE_READ, false)?;
    let mut archive = ZipArchive::new(file).map_err(archive_error)?;
    let manifest = read_manifest(&mut archive)?;
    let schema = manifest.schema.unwrap_or(1);
    let hint = if schema == 2 {
        None
    } else {
        Some(profile(&manifest)?)
    };
    let total_bytes = validate_entries(&mut archive, &manifest, hint)?;

    // Fail-closed: verify every archived file's SHA-256 before writing anything to disk.
    let control = crate::transfer::Control::default();
    let mut verify_progress = control.begin(1, |_| {});
    verify_progress.phase("verify", total_bytes)?;
    for item in &manifest.files {
        check_contents(&mut archive, item, &mut io::sink(), &mut verify_progress)?;
    }
    verify_progress.commit()?;

    let filter_lower = filter_substr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let mut matched = Vec::new();
    let mut skipped_files = Vec::new();
    let mut matched_bytes = 0u64;
    for item in &manifest.files {
        if entry_matches_filter(item, filter_lower.as_deref()) {
            matched_bytes = matched_bytes
                .checked_add(item.size)
                .ok_or_else(|| invalid("恢复总大小超出范围。"))?;
            matched.push(item);
        } else {
            skipped_files.push(item.entry.clone());
        }
    }
    if matched.is_empty() {
        return Err(invalid("归档中没有匹配过滤条件的条目。"));
    }

    let profile_label = manifest
        .profile
        .clone()
        .unwrap_or_else(|| manifest.app.clone());
    let mut backups_created = Vec::new();
    let target_dir = if in_place {
        if schema != 2 {
            return Err(invalid("仅支持从 schema 2 归档执行 --in-place 原位恢复。"));
        }
        let mut restore_progress = control.begin(2, |_| {});
        restore_progress.phase("restore", matched_bytes)?;
        for item in &matched {
            let orig_str = item
                .original_path
                .as_deref()
                .ok_or_else(|| invalid(format!("归档条目 {} 缺少 originalPath。", item.entry)))?;
            let orig_path = Path::new(orig_str);
            ensure_safe_ancestors(orig_path)?;
            let parent = orig_path
                .parent()
                .ok_or_else(|| invalid("原路径缺少父目录。"))?;
            fs::create_dir_all(parent)?;
            check_path(parent)?;

            if let Ok(meta) = fs::symlink_metadata(orig_path) {
                #[cfg(windows)]
                let is_link = meta.file_attributes() & REPARSE != 0;
                #[cfg(not(windows))]
                let is_link = meta.file_type().is_symlink();
                if is_link || meta.is_dir() {
                    return Err(invalid(format!(
                        "原位恢复目标已存在且为符号链接或目录：{}",
                        orig_path.display()
                    )));
                }
                let backup_copy = next_pre_restore_backup_path(orig_path)?;
                fs::rename(orig_path, &backup_copy)?;
                backups_created.push(backup_copy.to_string_lossy().into_owned());
            }

            let file_name = orig_path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| invalid("原文件名无效。"))?;
            let temp_path = parent.join(format!(
                ".{file_name}.ai-cleaner-restore.{}",
                std::process::id()
            ));
            if temp_path.try_exists()? {
                let _ = fs::remove_file(&temp_path);
            }
            let write_res = (|| -> io::Result<()> {
                let mut out_file = open_create_new_pinned(&temp_path)?;
                check_contents(&mut archive, item, &mut out_file, &mut restore_progress)?;
                out_file.sync_all()?;
                Ok(())
            })();
            if let Err(err) = write_res {
                let _ = fs::remove_file(&temp_path);
                return Err(err);
            }
            if let Err(err) = publish(&temp_path, orig_path) {
                let _ = fs::remove_file(&temp_path);
                return Err(err);
            }
        }
        restore_progress.commit()?;
        None
    } else {
        let dest = dest_dir.ok_or_else(|| invalid("未指定恢复输出目录。"))?;
        ensure_safe_ancestors(dest)?;
        fs::create_dir_all(dest)?;
        validate_destination(dest)?;
        let mut restore_progress = control.begin(2, |_| {});
        let restored_path = extract_matched_copy(
            dest,
            &mut archive,
            &matched,
            &profile_label,
            schema,
            matched_bytes,
            &mut restore_progress,
        )?;
        Some(restored_path)
    };

    Ok(RestoreReport {
        zip_path: zip_path.to_string_lossy().into_owned(),
        app: manifest.app,
        schema,
        verified_files: manifest.files.len(),
        restored_files: matched.len(),
        restored_bytes: matched_bytes,
        target_dir,
        in_place,
        backups_created,
        skipped_files,
    })
}

pub fn list_entries(
    dir: &Path,
    name: &str,
    token: &str,
    filter_substr: Option<&str>,
) -> io::Result<ArchiveContents> {
    validate_destination(dir)?;
    let (file, actual, _) = open_record(dir, name)?;
    if token.is_empty() || actual != token {
        return Err(invalid("备份文件已变化，请刷新备份记录。"));
    }
    let mut archive = ZipArchive::new(file).map_err(archive_error)?;
    let manifest = read_manifest(&mut archive)?;
    let schema = manifest.schema.unwrap_or(1);
    let filter_lower = filter_substr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let mut matched = 0usize;
    let mut matched_bytes = 0u64;
    let mut entries = Vec::new();
    const MAX_PREVIEW_ENTRIES: usize = 300;
    for item in &manifest.files {
        if entry_matches_filter(item, filter_lower.as_deref()) {
            matched += 1;
            matched_bytes = matched_bytes.saturating_add(item.size);
            if entries.len() < MAX_PREVIEW_ENTRIES {
                entries.push(ArchiveEntry {
                    entry: item.entry.clone(),
                    original_path: item.original_path.clone(),
                    group: item.group.clone(),
                    size: item.size,
                });
            }
        }
    }
    Ok(ArchiveContents {
        schema,
        total: manifest.files.len(),
        matched,
        matched_bytes,
        entries,
    })
}

pub fn restore_record(
    dir: &Path,
    name: &str,
    token: &str,
    dest_dir: Option<&Path>,
    filter_substr: Option<&str>,
    in_place: bool,
) -> io::Result<RestoreReport> {
    validate_destination(dir)?;
    let (_file, actual, _) = open_record(dir, name)?;
    if token.is_empty() || actual != token {
        return Err(invalid("备份文件已变化，请刷新备份记录。"));
    }
    restore_standalone_zip(&dir.join(name), dest_dir, filter_substr, in_place)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{row, Fixture};
    use serde_json::json;

    fn fixture_backup(base: &Path) -> (Plan, PathBuf) {
        let root = base.join("profile");
        let sessions = root.join("sessions").join("2026").join("12");
        fs::create_dir_all(&sessions).unwrap();
        let original = sessions.join("会话记录.jsonl");
        fs::write(&original, "示例内容").unwrap();
        fs::write(root.join("config.toml"), b"test = true").unwrap();
        fs::write(root.join("auth.json"), b"excluded").unwrap();
        let plan = Plan::capture(
            41,
            "codex-id",
            "Codex CLI",
            "codex",
            &root,
            base.join("backups"),
            &mut [
                row(&root.join("sessions"), "sessions", true),
                row(&root.join("config.toml"), "config", true),
                row(&root.join("auth.json"), "auth", false),
            ],
        )
        .unwrap();
        (plan, original)
    }

    #[test]
    fn backup_verifies_parallel_mixed_compression_archive() {
        let fixture = Fixture::new();
        let root = fixture.path.join("profile");
        let sessions = root.join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        for i in 0..12 {
            let ext = if i % 2 == 0 { "jsonl" } else { "png" };
            fs::write(
                sessions.join(format!("item-{i}.{ext}")),
                format!("payload-{i}-").repeat(2000),
            )
            .unwrap();
        }
        let plan = Plan::capture(
            42,
            "codex-id",
            "Codex CLI",
            "codex",
            &root,
            fixture.path.join("backups"),
            &mut [row(&root.join("sessions"), "sessions", true)],
        )
        .unwrap();
        let info = save_only(&plan).unwrap();
        assert_eq!(info.zip_entries, 12);
        let mut archive =
            ZipArchive::new(File::open(plan.dir.join(&info.zip_name)).unwrap()).unwrap();
        let mut stored = 0;
        let mut deflated = 0;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).unwrap();
            if entry.name().ends_with(".png") {
                assert_eq!(entry.compression(), CompressionMethod::Stored);
                stored += 1;
            } else if entry.name().ends_with(".jsonl") {
                assert_eq!(entry.compression(), CompressionMethod::Deflated);
                deflated += 1;
            }
        }
        assert_eq!((stored, deflated), (6, 6));
    }

    #[test]
    fn backup_only_verifies_and_recovers_a_copy_without_touching_current_data() {
        let fixture = Fixture::new();
        let (plan, original) = fixture_backup(&fixture.path);
        let info = save_only(&plan).unwrap();
        assert_eq!(fs::read_to_string(&original).unwrap(), "示例内容");
        assert!(original.exists());
        fs::write(&original, b"more recent").unwrap();
        let history = list(&plan.dir).unwrap();
        assert_eq!(history.total, 1);
        let record = &history.records[0];
        assert_eq!(record.name, info.zip_name);
        assert_eq!(record.files, 2);
        let verified = inspect(&plan.dir, &record.name, &record.token, false).unwrap();
        assert!(verified.recovered_dir.is_none());
        assert_eq!(verified.files, 2);
        let recovered = inspect(&plan.dir, &record.name, &record.token, true).unwrap();
        let folder = PathBuf::from(recovered.recovered_dir.unwrap());
        assert!(folder.starts_with(&plan.dir));
        assert_eq!(
            fs::read_to_string(
                folder
                    .join("sessions")
                    .join("2026")
                    .join("12")
                    .join("会话记录.jsonl")
            )
            .unwrap(),
            "示例内容"
        );
        assert_eq!(
            fs::read(folder.join("config.toml")).unwrap(),
            b"test = true"
        );
        assert!(!folder.join("auth.json").exists());
        assert_eq!(fs::read(&original).unwrap(), b"more recent");
        assert!(inspect(&plan.dir, &record.name, "old-token", true).is_err());
        assert!(inspect(
            &plan.dir,
            &format!("../{}", record.name),
            &record.token,
            true
        )
        .is_err());
    }

    #[test]
    fn restore_to_another_folder_leaves_archive_and_existing_files_intact() {
        let fixture = Fixture::new();
        let (plan, original) = fixture_backup(&fixture.path);
        save_only(&plan).unwrap();
        let source = fixture.path.join("旧电脑");
        let dest = fixture.path.join("恢复位置");
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("config.toml"), "untouched").unwrap();
        let record = &list(&plan.dir).unwrap().records[0];
        fs::create_dir(&source).unwrap();
        fs::copy(plan.dir.join(&record.name), source.join(&record.name)).unwrap();
        let copy = &list(&source).unwrap().records[0];
        assert_eq!(copy.groups, ["会话 1", "配置 1"]);
        assert_eq!(copy.expanded_bytes, "示例内容".len() as u64 + 11);
        let control = crate::transfer::Control::default();
        assert!(inspect_with_progress(
            &source,
            &copy.name,
            &record.token,
            Some(&dest),
            &mut control.begin(1, |_| {})
        )
        .is_err());
        let recovered = inspect_with_progress(
            &source,
            &copy.name,
            &copy.token,
            Some(&dest),
            &mut control.begin(2, |_| {}),
        )
        .unwrap();
        let folder = PathBuf::from(recovered.recovered_dir.unwrap());
        assert_eq!(folder.parent(), Some(dest.as_path()));
        assert_eq!(
            fs::read(folder.join("config.toml")).unwrap(),
            b"test = true"
        );
        assert_eq!(fs::read(dest.join("config.toml")).unwrap(), b"untouched");
        assert!(original.exists());
        assert_eq!(fs::read_dir(source).unwrap().count(), 1);
    }

    fn write_legacy(dir: &Path, name: &str, entries: &[(&str, &str)], valid_hash: bool) {
        let mut zip = ZipWriter::new(File::create(dir.join(name)).unwrap());
        let options = SimpleFileOptions::default();
        let mut files = vec![];
        for &(entry, content) in entries {
            zip.start_file(entry, options).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
            let hash = if valid_hash {
                crate::util::hex(&Sha256::digest(content.as_bytes()))
            } else {
                "0".repeat(64)
            };
            files.push(json!({"entry":entry,"sha256":hash,"size":content.len()}));
        }
        zip.start_file("manifest.json", options).unwrap();
        let manifest = json!({"app":"@anthropic-ai/claude-code","created":"2026-12-01T11:22:33+08:00","files":files});
        zip.write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn old_manifests_work_but_damaged_unsafe_and_ambiguous_archives_never_extract() {
        let fixture = Fixture::new();
        let dir = &fixture.path;
        let name = "@anthropic-ai-claude-code-20261201-112233.123-100-9.zip";
        let read = || {
            let record = describe(dir, name.into());
            inspect(dir, name, &record.token, true)
        };
        let valid = [("data/projects/example/a.jsonl", "original")];
        write_legacy(dir, name, &valid, false);
        assert!(read().is_err());
        for invalid in [
            "../stolen.txt",
            "data/../stolen.txt",
            "data/projects/../../stolen.txt",
            "data/projects/..",
            "data/auth.json",
            "data/settings.json/other.txt",
            "data/projects",
            "data/projects//abc",
        ] {
            write_legacy(dir, name, &[(invalid, "test")], true);
            assert!(read().is_err(), "{invalid}");
        }
        write_legacy(
            dir,
            name,
            &[("data/projects/AbC", "a"), ("data/projects/abc", "b")],
            true,
        );
        assert!(read().is_err());
        fs::write(dir.join(name), b"not a zip").unwrap();
        let invalid = list(dir).unwrap();
        assert!(invalid.records[0].problem.is_some());
        assert!(read().is_err());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        write_legacy(dir, name, &valid, true);
        let restored = PathBuf::from(read().unwrap().recovered_dir.unwrap());
        assert_eq!(
            fs::read(restored.join("projects").join("example").join("a.jsonl")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn backup_location_and_archives_reject_links_and_clashes() {
        let fixture = Fixture::new();
        let (plan, original) = fixture_backup(&fixture.path);
        assert!(validate_destination(Path::new("backups")).is_err());
        assert!(
            validate_destination(&fixture.path.join("folder").join("..").join("other")).is_err()
        );
        let link = fixture.path.join("junction");
        #[cfg(windows)]
        {
            let quote = |path: &Path| path.to_string_lossy().replace('\'', "''");
            let script = format!(
                "New-Item -ItemType Junction -Path '{}' -Target '{}' | Out-Null",
                quote(&link),
                quote(original.parent().unwrap())
            );
            crate::system::powershell(&script, std::time::Duration::from_secs(10)).unwrap();
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(original.parent().unwrap(), &link).unwrap();
        }
        assert!(prepare_destination(&link.join("backups")).is_err());
        assert!(!original.parent().unwrap().join("backups").exists());
        let info = save_only(&plan).unwrap();
        let previous = fs::read(&info.zip_path).unwrap();
        assert!(save_only(&plan).is_err());
        assert_eq!(fs::read(&info.zip_path).unwrap(), previous);
        assert!(original.exists());
    }

    #[test]
    fn cancelled_writes_and_restores_keep_originals_without_partial_archives() {
        let fixture = Fixture::new();
        let (plan, original) = fixture_backup(&fixture.path);
        let control = crate::transfer::Control::default();
        for phase in ["backup", "verify"] {
            let mut progress = control.begin(22, |status| {
                if status.phase == phase && status.done > 0 {
                    control.cancel(status.id);
                }
            });
            let failure = save_backup(&plan, &mut progress).unwrap_err();
            assert_eq!(failure.kind(), io::ErrorKind::Interrupted);
            assert_eq!(fs::read_dir(&plan.dir).unwrap().count(), 0);
            assert!(original.exists());
        }
        let mut stop_before_delete = control.begin(23, |status| {
            if status.phase == "verify" && status.done == status.total {
                control.cancel(status.id);
            }
        });
        let chosen = plan.check_selection(&["sessions".into()]).unwrap();
        let result = run_checked(&plan, &chosen, &mut stop_before_delete, || {
            panic!("must not begin cleanup")
        });
        assert!(!result.ok && result.backup.is_none());
        assert!(original.is_file());
        drop(stop_before_delete);
        let mut reinstalled = control.begin(24, |_| {});
        let result = run_checked(
            &plan,
            &chosen,
            &mut reinstalled,
            || Err("应用已重装".into()),
        );
        assert!(!result.ok && result.backup.is_some() && result.cleaned_files == 0);
        assert!(original.is_file());
        drop(reinstalled);
        let record = &list(&plan.dir).unwrap().records[0];
        let mut restore = control.begin(25, |status| {
            if status.phase == "restore" && status.done > 0 {
                control.cancel(status.id);
            }
        });
        let result = inspect_with_progress(
            &plan.dir,
            &record.name,
            &record.token,
            Some(&plan.dir),
            &mut restore,
        );
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read_dir(&plan.dir).unwrap().count(), 1);
        assert!(original.is_file());
    }

    #[test]
    fn a_folder_masquerading_as_config_and_credential_files_are_never_actionable() {
        let fixture = Fixture::new();
        let config = fixture.path.join("config.toml");
        fs::create_dir(&config).unwrap();
        fs::write(config.join("private.txt"), b"other files").unwrap();
        let auth = fixture.path.join("auth.json");
        fs::write(&auth, b"must stay").unwrap();
        for path in [config, auth] {
            assert!(Plan::capture(
                40,
                "id",
                "Codex",
                "codex",
                &fixture.path,
                fixture.path.join("backups"),
                &mut [row(&path, "test", true)]
            )
            .is_err());
            assert!(path.exists());
        }
    }

    #[test]
    fn universal_multi_root_archiving_handles_arbitrary_locations_symlinks_and_patches() {
        let fixture = Fixture::new();
        let home_sim = fixture.path.join("home");
        let app_support = home_sim
            .join("Library")
            .join("Application Support")
            .join("orca");
        let dot_orca_bots = home_sim.join(".orca").join("bots").join("bot");
        let skills_dir = home_sim.join(".agents").join("skills").join("orca-cli");
        let codex_hooks = home_sim.join(".codex").join("hooks.json");
        let bin_dir = fixture.path.join("usr-local-bin");
        let target_bin = fixture
            .path
            .join("Applications")
            .join("Orca.app")
            .join("orca");
        let backups_dir = home_sim
            .join("Library")
            .join("Application Support")
            .join("AI Cleaner")
            .join("Backups");

        fs::create_dir_all(&app_support).unwrap();
        fs::create_dir_all(&dot_orca_bots).unwrap();
        fs::create_dir_all(&skills_dir).unwrap();
        fs::create_dir_all(codex_hooks.parent().unwrap()).unwrap();
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(target_bin.parent().unwrap()).unwrap();

        let db_file = app_support.join("agent-session-domain.db");
        fs::write(&db_file, b"sqlite-session-bytes").unwrap();
        let bot_mem = dot_orca_bots.join("MEMORY.md");
        fs::write(&bot_mem, b"bot memory").unwrap();
        let skill_md = skills_dir.join("SKILL.md");
        fs::write(&skill_md, b"orca cli skill").unwrap();
        fs::write(
            &codex_hooks,
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":": orca-agent-hook-form=2; /bin/sh ~/.orca/agent-hooks/codex-hook.sh"},{"type":"command","command":"/usr/bin/true"}]}]}}"#,
        )
        .unwrap();
        fs::write(&target_bin, b"binary-must-stay-if-not-app").unwrap();
        #[cfg(unix)]
        let cli_link = bin_dir.join("orca");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target_bin, &cli_link).unwrap();

        let mut item_db = row(&db_file, "item-0", true);
        item_db.kind = "file".into();
        item_db.owner = "本地会话库".into();
        item_db.category = Some("session".into());
        item_db.archive_bucket = Some("sessions/app-support".into());

        let mut item_bots = row(&home_sim.join(".orca").join("bots"), "item-1", true);
        item_bots.owner = "Bot 记忆".into();
        item_bots.category = Some("session".into());
        item_bots.archive_bucket = Some("sessions/dot-orca-bots".into());

        let mut item_skill = row(&skills_dir, "item-2", true);
        item_skill.owner = "注入技能".into();
        item_skill.category = Some("injected_skill".into());
        item_skill.archive_bucket = Some("injected/skills".into());

        let mut item_patch = row(&codex_hooks, "item-3", true);
        item_patch.kind = "file".into();
        item_patch.owner = "Codex Hooks 注入".into();
        item_patch.action_kind = Some("surgical_patch".into());
        item_patch.category = Some("injected_hook".into());
        item_patch.archive_bucket = Some("injected/config-backups/codex".into());
        item_patch.patch_target = Some("codex_hooks_orca".into());

        let mut items = vec![item_db, item_bots, item_skill, item_patch];
        #[cfg(unix)]
        {
            let mut item_link = row(&cli_link, "item-4", true);
            item_link.kind = "link".into();
            item_link.owner = "CLI 软链".into();
            item_link.action_kind = Some("unlink_symlink".into());
            item_link.category = Some("cli_symlink".into());
            item_link.archive_bucket = Some("cli-symlinks".into());
            items.push(item_link);
        }

        let plan = Plan::capture_multi(
            99,
            "macapp|com.stablyai.orca",
            "Orca",
            "orca",
            backups_dir.clone(),
            &mut items,
        )
        .unwrap();

        let selected = plan.all_group_ids();
        let res = run(&plan, &selected);
        assert!(res.ok, "{:?}", res.failure);
        assert!(!db_file.exists());
        assert!(!bot_mem.exists());
        assert!(!skills_dir.exists());
        assert!(target_bin.exists());
        #[cfg(unix)]
        assert!(fs::symlink_metadata(&cli_link).is_err());

        // hooks.json surgical patch runs on macOS; non-macOS archives the original intact
        #[cfg(target_os = "macos")]
        {
            let patched_hooks = fs::read_to_string(&codex_hooks).unwrap();
            assert!(!patched_hooks.contains("orca"));
            assert!(patched_hooks.contains("/usr/bin/true"));
        }

        // Verify archive exists in AI Cleaner's own Backups dir and restores cleanly
        let info = res.backup.unwrap();
        assert!(Path::new(&info.zip_path).starts_with(&backups_dir));
        let hist = list(&backups_dir).unwrap();
        assert_eq!(hist.total, 1);
        let rec = &hist.records[0];
        let verified = inspect(&backups_dir, &rec.name, &rec.token, false).unwrap();
        assert_eq!(verified.files, 4);
        let restored = inspect(&backups_dir, &rec.name, &rec.token, true).unwrap();
        let restored_dir = PathBuf::from(restored.recovered_dir.unwrap());
        assert!(restored_dir
            .join("sessions/app-support/agent-session-domain.db")
            .is_file());
        assert!(restored_dir
            .join("injected/config-backups/codex/hooks.json")
            .is_file());
    }

    fn build_sample_v2_archive(fixture: &Fixture) -> (PathBuf, PathBuf, PathBuf) {
        let root = fixture.path.join("sample-app");
        let hooks = fixture.path.join("codex").join("hooks.json");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(hooks.parent().unwrap()).unwrap();
        let db = root.join("session.db");
        fs::write(&db, b"session-db-v2").unwrap();
        fs::write(&hooks, br#"{"hooks":{"orca":true}}"#).unwrap();

        let mut item1 = row(&db, "item-0", true);
        item1.kind = "file".into();
        item1.owner = "会话库".into();
        item1.category = Some("session".into());
        item1.archive_bucket = Some("sessions/app".into());

        let mut item2 = row(&hooks, "item-1", true);
        item2.kind = "file".into();
        item2.owner = "Hooks".into();
        item2.category = Some("injected_hook".into());
        item2.archive_bucket = Some("injected/codex".into());

        let backups_dir = fixture.path.join("backups");
        let mut items = vec![item1, item2];
        let plan = Plan::capture_multi(
            88,
            "app|test",
            "TestApp",
            "testapp",
            backups_dir,
            &mut items,
        )
        .unwrap();
        let info = save_only(&plan).unwrap();
        (PathBuf::from(info.zip_path), db, hooks)
    }

    #[test]
    fn restore_standalone_zip_extracts_verified_v2_archive() {
        let fixture = Fixture::new();
        let (zip_path, _, _) = build_sample_v2_archive(&fixture);
        let out_dir = fixture.path.join("restored");
        let report = restore_standalone_zip(&zip_path, Some(&out_dir), None, false).unwrap();
        assert_eq!(report.schema, 2);
        assert_eq!(report.verified_files, 2);
        assert_eq!(report.restored_files, 2);
        assert!(!report.in_place);
        let target = PathBuf::from(report.target_dir.unwrap());
        assert_eq!(
            fs::read(target.join("sessions/app/session.db")).unwrap(),
            b"session-db-v2"
        );
        assert_eq!(
            fs::read(target.join("injected/codex/hooks.json")).unwrap(),
            br#"{"hooks":{"orca":true}}"#
        );
    }

    #[test]
    fn restore_standalone_zip_filters_by_substring() {
        let fixture = Fixture::new();
        let (zip_path, _, _) = build_sample_v2_archive(&fixture);
        let out_dir = fixture.path.join("restored-only");
        let report =
            restore_standalone_zip(&zip_path, Some(&out_dir), Some("hooks.json"), false).unwrap();
        assert_eq!(report.verified_files, 2);
        assert_eq!(report.restored_files, 1);
        assert_eq!(report.skipped_files.len(), 1);
        let target = PathBuf::from(report.target_dir.unwrap());
        assert!(target.join("injected/codex/hooks.json").is_file());
        assert!(!target.join("sessions/app/session.db").exists());
    }

    #[test]
    fn restore_standalone_zip_in_place_backs_up_existing_file() {
        let fixture = Fixture::new();
        let (zip_path, db_path, hooks_path) = build_sample_v2_archive(&fixture);
        fs::remove_file(&db_path).unwrap();
        fs::write(&hooks_path, br#"{"hooks":{}}"#).unwrap();

        let report = restore_standalone_zip(&zip_path, None, None, true).unwrap();
        assert!(report.in_place);
        assert_eq!(report.restored_files, 2);
        assert_eq!(report.backups_created.len(), 1);
        assert_eq!(fs::read(&db_path).unwrap(), b"session-db-v2");
        assert_eq!(
            fs::read(&hooks_path).unwrap(),
            br#"{"hooks":{"orca":true}}"#
        );
        let backup_file = PathBuf::from(&report.backups_created[0]);
        assert_eq!(fs::read(backup_file).unwrap(), br#"{"hooks":{}}"#);
    }

    #[test]
    fn restore_standalone_zip_rejects_tampered_sha256_without_writing() {
        let fixture = Fixture::new();
        let zip_path = fixture.path.join("tampered.zip");
        let mut zip = ZipWriter::new(File::create(&zip_path).unwrap());
        let opts = SimpleFileOptions::default();
        zip.start_file("files/a.txt", opts).unwrap();
        zip.write_all(b"tampered").unwrap();
        zip.start_file("manifest.json", opts).unwrap();
        let manifest = json!({
            "schema": 2,
            "app": "Orca",
            "profile": "orca",
            "created": "2026-12-16T10:00:00+08:00",
            "files": [{"entry": "files/a.txt", "size": 8, "sha256": "0".repeat(64), "originalPath": fixture.path.join("out.txt")}]
        });
        zip.write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        zip.finish().unwrap();

        let out_dir = fixture.path.join("out");
        assert!(restore_standalone_zip(&zip_path, Some(&out_dir), None, false).is_err());
        assert!(!out_dir.exists());
    }

    #[test]
    fn list_entries_and_restore_record_enforce_token() {
        let fixture = Fixture::new();
        let (raw_zip, db_path, hooks_path) = build_sample_v2_archive(&fixture);
        let backup_dir = fixture.path.join("named-backups");
        fs::create_dir_all(&backup_dir).unwrap();
        let valid_name = "Orca-20261220-220000.123-42-1.zip";
        fs::copy(&raw_zip, backup_dir.join(valid_name)).unwrap();

        let listed = list(&backup_dir).unwrap();
        assert_eq!(listed.records.len(), 1);
        let rec = &listed.records[0];
        assert_eq!(rec.schema, 2);

        let all = list_entries(&backup_dir, &rec.name, &rec.token, None).unwrap();
        assert_eq!(all.schema, 2);
        assert_eq!(all.total, 2);
        assert_eq!(all.matched, 2);

        let filtered =
            list_entries(&backup_dir, &rec.name, &rec.token, Some("hooks.json")).unwrap();
        assert_eq!(filtered.matched, 1);
        assert!(filtered.entries[0].entry.contains("hooks.json"));

        // Wrong token rejected
        assert!(list_entries(&backup_dir, &rec.name, "wrong-token", None).is_err());
        assert!(restore_record(&backup_dir, &rec.name, "wrong-token", None, None, true).is_err());

        // Valid token restores filtered entry in-place with pre-restore backup
        fs::write(&hooks_path, br#"{"hooks":{"changed":true}}"#).unwrap();
        let report = restore_record(
            &backup_dir,
            &rec.name,
            &rec.token,
            None,
            Some("hooks.json"),
            true,
        )
        .unwrap();
        assert_eq!(report.restored_files, 1);
        assert_eq!(report.backups_created.len(), 1);
        assert_eq!(
            fs::read(&hooks_path).unwrap(),
            br#"{"hooks":{"orca":true}}"#
        );
        assert!(db_path.is_file());
    }
}
