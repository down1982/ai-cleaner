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
struct Entry {
    entry: String,
    size: u64,
    sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    name: String,
    token: String,
    app: String,
    created: String,
    size: u64,
    files: usize,
    groups: Vec<String>,
    expanded_bytes: u64,
    problem: Option<String>,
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

fn record_name(name: &str) -> bool {
    // Restrict discovery to AI Cleaner's generated names, including the original 0.3.x format.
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
    hash.update(stamp.volume.to_le_bytes());
    hash.update(stamp.index.to_le_bytes());
    hash.update(stamp.modified.to_le_bytes());
    hash.update(stamp.bytes.to_le_bytes());
    let token = crate::util::hex(&hash.finalize());
    Ok((file, token, stamp.bytes))
}

fn read_manifest(archive: &mut ZipArchive<File>) -> io::Result<Manifest> {
    if !(2..=MAX_FILES + 1).contains(&archive.len()) {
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
    if manifest.schema.is_some_and(|v| v != 1)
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
        record.app = manifest.app;
        record.created = manifest.created;
        record.files = manifest.files.len();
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
        let metadata = entry.metadata()?;
        if !metadata.is_file() || metadata.file_attributes() & REPARSE != 0 {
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
    // v0.3.x recorded the original application name but had no explicit profile.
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
        return Err(invalid("备份包含无效的 Windows 相对路径。"));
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

fn validate_entries(
    archive: &mut ZipArchive<File>,
    manifest: &Manifest,
    profile: &str,
) -> io::Result<u64> {
    let mut paths = BTreeSet::new();
    let mut total = 0u64;
    for item in &manifest.files {
        let relative = relative_entry(&item.entry, profile)?;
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
    validate_entries(archive, &manifest, owner)?;
    Ok(())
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
    profile: &str,
    total: u64,
    progress: &mut Transfer<'_>,
) -> io::Result<String> {
    let (_guard, _) = guard_directory(dir)?;
    ensure_free_space(dir, total)?;
    progress.phase("restore", total)?;
    let folder = format!(
        "恢复副本-{}-{}-{}",
        profile,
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
            let relative = relative_entry(&item.entry, profile)?;
            let output = stage.join(relative.replace('/', "\\"));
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
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&output)?;
            ensure_handle_path(&file, &output)?;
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
        // Only roll back files this operation created. Never recurse into an unexpected directory.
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
    let profile = profile(&manifest)?;
    let bytes = validate_entries(&mut archive, &manifest, profile)?;
    progress.phase("verify", bytes)?;
    for item in &manifest.files {
        check_contents(&mut archive, item, &mut io::sink(), progress)?;
    }
    let source_root = crate::leftovers::data_root(profile)
        .ok_or_else(|| invalid("无法确定应用的默认数据目录。"))?;
    let recovered_dir = if let Some(destination) = destination {
        Some(extract_copy(
            destination,
            &mut archive,
            &manifest,
            profile,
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
        source_root: source_root.to_string_lossy().into_owned(),
        recovered_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{row, Fixture};
    use serde_json::json;

    fn fixture_backup(base: &Path) -> (Plan, PathBuf) {
        let root = base.join("profile");
        let sessions = root.join(r"sessions\2026\12");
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
            fs::read_to_string(folder.join(r"sessions\2026\12\会话记录.jsonl")).unwrap(),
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
            "data/projects/C:evil",
            "data/projects/CON.txt",
            r"data/projects/..\other",
            "data/auth.json",
            "data/settings.json/other.txt",
            "data/projects",
            "data/projects/xx.",
            "data/projects//abc",
            "data/projects/test:$DATA",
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
            fs::read(restored.join(r"projects\example\a.jsonl")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn backup_location_and_archives_reject_links_and_clashes() {
        let fixture = Fixture::new();
        let (plan, original) = fixture_backup(&fixture.path);
        assert!(validate_destination(Path::new("backups")).is_err());
        assert!(validate_destination(Path::new(r"\\server\share")).is_err());
        assert!(validate_destination(&fixture.path.join(r"folder\..\other")).is_err());
        let link = fixture.path.join("junction");
        let quote = |path: &Path| path.to_string_lossy().replace('\'', "''");
        let script = format!(
            "New-Item -ItemType Junction -Path '{}' -Target '{}' | Out-Null",
            quote(&link),
            quote(original.parent().unwrap())
        );
        crate::system::powershell(&script, std::time::Duration::from_secs(10)).unwrap();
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
}
