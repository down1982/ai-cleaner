use crate::model::{BackupInfo, CleanFailure, CleanResult, Leftover};
use crate::transfer::Transfer;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Component, Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetDiskFreeSpaceExW, GetDriveTypeW, GetFileInformationByHandle,
    GetFinalPathNameByHandleW, MoveFileW, SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub mod history;

const REPARSE: u32 = 0x400;
const READ: u32 = 0x8000_0000;
const DELETE: u32 = 0x0001_0000;
const SHARE_READ: u32 = 1;
const SHARE_ALL: u32 = 7;
const BUFFER_SIZE: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    volume: u32,
    index: u64,
    modified: u64,
    bytes: u64,
}

struct Snapshot {
    path: PathBuf,
    entry: String,
    stamp: Stamp,
}

struct Group {
    id: String,
    files: Vec<Snapshot>,
}

pub struct Plan {
    pub id: u64,
    pub app_id: String,
    pub app_name: String,
    pub profile: String,
    pub dir: PathBuf,
    pub zip_name: String,
    pub(crate) root: PathBuf,
    groups: Vec<Group>,
    read_only_count: usize,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn check_path(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid("路径必须为明确的本地绝对路径。"));
    }
    if path.as_os_str().to_string_lossy().starts_with(r"\\") {
        return Err(invalid("路径必须位于本地驱动器。"));
    }
    for ancestor in path.ancestors() {
        let m = fs::symlink_metadata(ancestor)?;
        if m.file_attributes() & REPARSE != 0 {
            return Err(invalid(format!(
                "路径含符号链接或重解析点：{}",
                ancestor.display()
            )));
        }
    }
    Ok(())
}

fn same_path(path: &Path, target: &str) -> bool {
    let text = path.as_os_str().to_string_lossy();
    target
        .strip_prefix(r"\\?\")
        .is_some_and(|target| text.eq_ignore_ascii_case(target))
}

fn ensure_handle_path(file: &File, path: &Path) -> io::Result<()> {
    let mut buffer = vec![0u16; 32768];
    let n = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        )
    } as usize;
    if n == 0 || n >= buffer.len() || !same_path(path, &String::from_utf16_lossy(&buffer[..n])) {
        return Err(invalid(format!("文件位置与预览不一致：{}", path.display())));
    }
    Ok(())
}

fn stamp(file: &File) -> io::Result<Stamp> {
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & (REPARSE | 0x10) != 0 || info.nNumberOfLinks != 1 {
        return Err(invalid("重解析点、目录及硬链接不能作为清理文件。"));
    }
    Ok(Stamp {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        modified: (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
            | u64::from(info.ftLastWriteTime.dwLowDateTime),
        bytes: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
    })
}

fn open_file(path: &Path, share: u32, deleting: bool) -> io::Result<File> {
    check_path(path)?;
    let file = OpenOptions::new()
        .read(true)
        .access_mode(READ | if deleting { DELETE } else { 0 })
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    ensure_handle_path(&file, path)?;
    Ok(file)
}

fn snapshot_files(root: &Path, path: &Path) -> io::Result<Vec<Snapshot>> {
    let mut pending = vec![path.to_owned()];
    let mut files = Vec::new();
    while let Some(path) = pending.pop() {
        check_path(&path)?;
        if fs::symlink_metadata(&path)?.is_dir() {
            for item in fs::read_dir(&path)? {
                pending.push(item?.path());
            }
            continue;
        }
        let entry = path
            .strip_prefix(root)
            .map_err(|_| invalid("文件超出应用数据目录。"))?
            .components()
            .map(|c| {
                c.as_os_str()
                    .to_str()
                    .ok_or_else(|| invalid("文件名无法编码。"))
            })
            .collect::<io::Result<Vec<_>>>()?
            .join("/");
        if !entry.split('/').all(safe_component) {
            return Err(invalid("文件名不适合在 Windows 上安全恢复。"));
        }
        let file = open_file(&path, SHARE_ALL, false)?;
        files.push(Snapshot {
            path,
            entry,
            stamp: stamp(&file)?,
        });
    }
    files.sort_by(|a, b| a.entry.cmp(&b.entry));
    Ok(files)
}

impl Plan {
    pub fn capture(
        id: u64,
        app_id: &str,
        app_name: &str,
        profile: &str,
        root: &Path,
        dir: PathBuf,
        items: &mut [Leftover],
    ) -> io::Result<Self> {
        let mut groups = Vec::new();
        for item in items.iter_mut().filter(|item| item.selectable) {
            let path = Path::new(&item.path);
            let relative = path
                .strip_prefix(root)
                .map_err(|_| invalid("超出应用数据目录。"))?;
            let allowed =
                crate::leftovers::local_items(profile)
                    .iter()
                    .any(|(name, _, supported)| {
                        *supported
                            && relative == Path::new(name)
                            && path.is_dir() == crate::leftovers::is_directory(name)
                    });
            if !allowed {
                return Err(invalid("数据目录结构与支持的范围不符，请核对文件位置。"));
            }
            let files = snapshot_files(root, path)?;
            item.selectable = !files.is_empty();
            item.default_selected &= item.selectable;
            item.backup = item.selectable;
            item.size = files.iter().map(|file| file.stamp.bytes).sum();
            item.file_count = files.len() as u64;
            if item.selectable {
                groups.push(Group {
                    id: item.id.clone(),
                    files,
                });
            }
        }
        if groups.is_empty() {
            return Err(invalid("没有找到可备份的会话或配置文件。"));
        }
        if groups.iter().map(|group| group.files.len()).sum::<usize>() > history::MAX_FILES {
            return Err(invalid("文件数量超出单个备份的上限，请先分批归档。"));
        }
        let name = crate::util::sanitize_file_stem(app_name);
        let zip_name = format!(
            "{}-{}-{}-{id}.zip",
            name.chars().take(64).collect::<String>(),
            chrono::Local::now().format("%Y%m%d-%H%M%S%.3f"),
            std::process::id()
        );
        Ok(Self {
            id,
            app_id: app_id.into(),
            app_name: app_name.into(),
            profile: profile.into(),
            dir,
            zip_name,
            root: root.into(),
            groups,
            read_only_count: items.iter().filter(|item| !item.selectable).count(),
        })
    }

    pub fn check_selection(&self, ids: &[String]) -> Result<BTreeSet<String>, String> {
        let chosen: BTreeSet<_> = ids.iter().cloned().collect();
        if chosen.is_empty()
            || chosen.len() != ids.len()
            || chosen
                .iter()
                .any(|id| !self.groups.iter().any(|g| &g.id == id))
        {
            return Err("选择项不在当前可清理预览中。".into());
        }
        Ok(chosen)
    }
}

fn open_snapshot(file: &Snapshot, deleting: bool) -> io::Result<File> {
    let handle = open_file(&file.path, SHARE_READ, deleting)?;
    if stamp(&handle)? != file.stamp {
        return Err(invalid(format!(
            "文件自预览后已变化：{}",
            file.path.display()
        )));
    }
    Ok(handle)
}

fn copy_digest(
    input: &mut impl Read,
    output: &mut impl Write,
    mut progress: Option<&mut Transfer<'_>>,
) -> io::Result<([u8; 32], u64)> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; BUFFER_SIZE];
    let mut size = 0;
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hash.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
        if let Some(progress) = progress.as_deref_mut() {
            progress.advance(n as u64)?;
        }
    }
    Ok((hash.finalize().into(), size))
}

fn safe_component(value: &str) -> bool {
    if value.is_empty()
        || value.ends_with([' ', '.'])
        || value
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let base = value
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
}

fn within(path: &Path, root: &Path) -> bool {
    let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
    let path = path.to_string_lossy().replace('/', "\\").to_lowercase();
    Path::new(&path).starts_with(Path::new(&root))
}

pub fn validate_destination(dir: &Path) -> io::Result<()> {
    use std::path::Prefix;
    if !dir.is_absolute()
        || !matches!(dir.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || dir.components().any(|component| match component {
            Component::ParentDir => true,
            Component::Normal(name) => !name.to_str().is_some_and(safe_component),
            _ => false,
        })
    {
        return Err(invalid("请使用本地驱动器上的完整文件夹路径。"));
    }
    let drive = dir
        .ancestors()
        .last()
        .ok_or_else(|| invalid("找不到备份驱动器。"))?;
    // Fixed, removable and RAM disks. A mapped network share also has a drive letter.
    if !matches!(
        unsafe { GetDriveTypeW(wide(drive.as_os_str()).as_ptr()) },
        2 | 3 | 6
    ) {
        return Err(invalid("请选择可用的本地驱动器或移动硬盘。"));
    }
    let mut missing = Vec::new();
    let mut ancestor = dir;
    while !ancestor.try_exists()? {
        missing.push(
            ancestor
                .file_name()
                .ok_or_else(|| invalid("备份驱动器不可用。"))?,
        );
        ancestor = ancestor
            .parent()
            .ok_or_else(|| invalid("备份驱动器不可用。"))?;
    }
    check_path(ancestor)?;
    if !ancestor.is_dir() {
        return Err(invalid("备份位置已被同名文件占用。"));
    }
    let mut actual = ancestor.canonicalize()?;
    actual.extend(missing.iter().rev());
    for profile in ["codex", "claude"] {
        let Some(root) = crate::leftovers::data_root(profile) else {
            return Err(invalid("无法确认当前用户的数据目录。"));
        };
        if within(dir, &root) || root.canonicalize().is_ok_and(|root| within(&actual, &root)) {
            return Err(invalid(
                "备份目录必须位于 Codex 和 Claude Code 数据目录之外。",
            ));
        }
    }
    Ok(())
}

// Hold a directory handle that denies rename/delete while copying files.
// The selection itself holds no handle, so a removable drive can be ejected.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DirectoryId(u32, u64);

pub fn guard_directory(dir: &Path) -> io::Result<(File, DirectoryId)> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    validate_destination(dir)?;
    let handle = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    ensure_handle_path(&handle, dir)?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & (REPARSE | 0x10) != 0x10 {
        return Err(invalid("所选文件夹已变化，请重新选择。"));
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((handle, DirectoryId(info.dwVolumeSerialNumber, index)))
}

pub fn prepare_destination(dir: &Path) -> io::Result<()> {
    validate_destination(dir)?;
    fs::create_dir_all(dir)?;
    validate_destination(dir)
}

fn checked_backup_dir(dir: &Path, root: &Path) -> io::Result<()> {
    if within(dir, root) {
        return Err(invalid("备份目录必须位于应用数据目录之外。"));
    }
    prepare_destination(dir)?;
    if within(&dir.canonicalize()?, &root.canonicalize()?) {
        return Err(invalid("备份目录必须位于应用数据目录之外。"));
    }
    Ok(())
}

fn ensure_free_space(dir: &Path, bytes: u64) -> io::Result<()> {
    let mut available = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide(dir.as_os_str()).as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if available < bytes {
        return Err(invalid(format!(
            "备份驱动器空间不足。需要至少 {} MB，可用 {} MB。",
            bytes.div_ceil(1024 * 1024),
            available / (1024 * 1024)
        )));
    }
    Ok(())
}

fn publish(from: &Path, to: &Path) -> io::Result<()> {
    if unsafe {
        MoveFileW(
            wide(from.as_os_str()).as_ptr(),
            wide(to.as_os_str()).as_ptr(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// Only bytes whose length and digest match the signed manifest reach here.
// Stage in a fresh directory, honor Windows' download policy and re-read the
// same file before publication. Never recursively remove a failed staging dir.
pub(crate) fn save_download(
    target: &Path,
    name: &str,
    bytes: &[u8],
    register: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    fn copy(
        target: &Path,
        name: &str,
        bytes: &[u8],
        register: impl FnOnce(&Path) -> Result<(), String>,
    ) -> io::Result<()> {
        let parent = target
            .parent()
            .ok_or_else(|| invalid("无法确定下载目录。"))?;
        if !safe_component(name) || !name.ends_with(".zip") {
            return Err(invalid("无效的 ZIP 名称。"));
        }
        let stage = parent.join(format!(
            ".ai-cleaner-{}-{}.partial",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        ensure_free_space(parent, bytes.len() as u64)?;
        fs::create_dir(&stage)?;
        let path = stage.join(name);
        let mut identity = None;
        let result = (|| {
            let (guard, dir_id) = guard_directory(&stage)?;
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)?;
            ensure_handle_path(&file, &path)?;
            let id = stamp(&file)?;
            identity = Some((dir_id, id.volume, id.index));
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            register(&path).map_err(invalid)?;
            let mut checked = open_file(&path, SHARE_READ, false)?;
            let after = stamp(&checked)?;
            if id.volume != after.volume
                || id.index != after.index
                || after.bytes != bytes.len() as u64
                || copy_digest(&mut checked, &mut io::sink(), None)?
                    != (Sha256::digest(bytes).into(), bytes.len() as u64)
            {
                return Err(invalid("保存的文件发生变化，请重新下载。"));
            }
            drop(checked);
            // Publish without replacing a directory or file selected by another operation.
            drop(guard);
            publish(&stage, target)
        })();
        if result.is_err() {
            if let Some((dir_id, volume, index)) = identity {
                if let Ok((guard, current)) = guard_directory(&stage) {
                    if current == dir_id {
                        if let Ok(mut file) = open_file(&path, 0, true) {
                            if stamp(&file).is_ok_and(|s| s.volume == volume && s.index == index) {
                                let _ = mark_deleted(&mut file);
                            }
                        }
                        drop(guard);
                        let _ = fs::remove_dir(&stage);
                    }
                }
            } else {
                let _ = fs::remove_dir(&stage);
            }
        }
        result
    }
    copy(target, name, bytes, register).map_err(|e| format!("未能保存更新包。{e}"))
}

fn archive_error(err: zip::result::ZipError) -> io::Error {
    invalid(err.to_string())
}

type VerifiedZip = (File, BTreeMap<String, [u8; 32]>, BackupInfo);

fn backup(plan: &Plan, path: &Path, progress: &mut Transfer<'_>) -> io::Result<VerifiedZip> {
    checked_backup_dir(&plan.dir, &plan.root)?;
    let bytes = plan
        .groups
        .iter()
        .flat_map(|g| &g.files)
        .try_fold(0u64, |n, item| {
            n.checked_add(item.stamp.bytes)
                .ok_or_else(|| invalid("文件总大小超出范围。"))
        })?;
    ensure_free_space(&plan.dir, bytes)?;
    progress.phase("backup", bytes)?;
    let partial = plan.dir.join(format!("{}.partial", plan.zip_name));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&partial)?;
    let identity = stamp(&file)?;
    let mut published = false;
    let outcome = (|| {
        ensure_handle_path(&file, &partial)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(true);
        let mut recorded = BTreeMap::new();
        for source in plan.groups.iter().flat_map(|group| &group.files) {
            let mut input = open_snapshot(source, false)?;
            let entry = format!("data/{}", source.entry);
            if recorded.contains_key(&entry) {
                return Err(invalid("备份文件名重复。"));
            }
            zip.start_file(&entry, options).map_err(archive_error)?;
            let (hash, size) = copy_digest(&mut input, &mut zip, Some(progress))?;
            if size != source.stamp.bytes {
                return Err(invalid("备份期间源文件长度变化。"));
            }
            recorded.insert(entry, (hash, size));
        }
        let manifest = serde_json::to_vec_pretty(&serde_json::json!({
            "schema": 1, "profile": plan.profile,
            "app": plan.app_name, "created": chrono::Local::now().to_rfc3339(),
            "files": recorded.iter().map(|(name, (hash, size))| serde_json::json!({
                "entry": name, "size": size, "sha256": crate::util::hex(hash)
            })).collect::<Vec<_>>()
        }))
        .map_err(|err| invalid(err.to_string()))?;
        if manifest.len() as u64 > history::MAX_MANIFEST {
            return Err(invalid("文件清单过大，无法安全校验。"));
        }
        zip.start_file("manifest.json", options)
            .map_err(archive_error)?;
        zip.write_all(&manifest)?;
        let file = zip.finish().map_err(archive_error)?;
        file.sync_all()?;
        drop(file);
        progress.phase("verify", bytes)?;
        // Verify the temporary archive first. Until all entries pass, no .zip is visible.
        let validating = open_file(&partial, SHARE_READ | 4, false)?;
        let signature = stamp(&validating)?;
        if (signature.volume, signature.index) != (identity.volume, identity.index) {
            return Err(invalid("备份临时文件已变化。"));
        }
        let size = signature.bytes;
        let mut archive = ZipArchive::new(validating).map_err(archive_error)?;
        if archive.len() != recorded.len() + 1
            || copy_digest(
                &mut archive
                    .by_name("manifest.json")
                    .map_err(archive_error)?
                    .take(manifest.len() as u64 + 1),
                &mut io::sink(),
                None,
            )?
            .0 != <[u8; 32]>::from(Sha256::digest(&manifest))
        {
            return Err(invalid("ZIP 文件清单不一致。"));
        }
        history::check_restorable(&mut archive, &plan.profile)?;
        let mut hashes = BTreeMap::new();
        for (name, expected) in recorded {
            let mut entry = archive.by_name(&name).map_err(archive_error)?;
            if copy_digest(
                &mut entry.by_ref().take(expected.1.saturating_add(1)),
                &mut io::sink(),
                Some(progress),
            )? != expected
            {
                return Err(invalid(format!("ZIP 条目校验失败：{name}")));
            }
            hashes.insert(name, expected.0);
        }
        progress.commit()?;
        check_path(&plan.dir)?;
        publish(&partial, path)?;
        published = true;
        // Retain a share-read-only handle while cleaning. The verified object must be the one published.
        let pinned = open_file(path, SHARE_READ, false)?;
        if stamp(&pinned)? != signature {
            return Err(invalid("备份位置或内容已变化。"));
        }
        drop(archive);
        let info = BackupInfo {
            zip_name: plan.zip_name.clone(),
            zip_path: path.to_string_lossy().into_owned(),
            zip_size: size,
            zip_entries: hashes.len() as u64,
        };
        Ok((pinned, hashes, info))
    })();
    if outcome.is_err() && !published {
        // Never remove an existing ZIP or a replacement at the temporary path.
        if let Ok(mut handle) = open_file(&partial, SHARE_READ, true) {
            if stamp(&handle)
                .is_ok_and(|s| (s.volume, s.index) == (identity.volume, identity.index))
            {
                let _ = mark_deleted(&mut handle);
            }
        }
    }
    outcome
}

#[cfg(test)]
pub fn save_only(plan: &Plan) -> io::Result<BackupInfo> {
    save_backup(
        plan,
        &mut crate::transfer::Control::default().begin(1, |_| {}),
    )
}

pub fn save_backup(plan: &Plan, progress: &mut Transfer<'_>) -> io::Result<BackupInfo> {
    let (_, _, info) = backup(plan, &plan.dir.join(&plan.zip_name), progress)?;
    Ok(info)
}

fn delete_snapshot(file: &Snapshot, expected: [u8; 32]) -> io::Result<()> {
    let mut handle = open_snapshot(file, true)?;
    if copy_digest(&mut handle, &mut io::sink(), None)? != (expected, file.stamp.bytes) {
        return Err(invalid("文件内容已变化。"));
    }
    mark_deleted(&mut handle)
}

fn mark_deleted(handle: &mut File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    let ok = unsafe {
        SetFileInformationByHandle(
            handle.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
pub fn run(plan: &Plan, selected: &BTreeSet<String>) -> CleanResult {
    run_checked(
        plan,
        selected,
        &mut crate::transfer::Control::default().begin(1, |_| {}),
        || Ok(()),
    )
}

pub fn run_checked(
    plan: &Plan,
    selected: &BTreeSet<String>,
    progress: &mut Transfer<'_>,
    recheck: impl FnOnce() -> Result<(), String>,
) -> CleanResult {
    let path = plan.dir.join(&plan.zip_name);
    let mut result = CleanResult {
        ok: false,
        cleaned_items: 0,
        cleaned_files: 0,
        freed_bytes: 0,
        links_removed: 0,
        backup: None,
        retained_files: Vec::new(),
        backup_dir: plan.dir.to_string_lossy().into_owned(),
        read_only_count: plan.read_only_count,
        unselected_count: plan.groups.len().saturating_sub(selected.len()),
        failure: None,
    };
    let (_verified, hashes, info) = match backup(plan, &path, progress) {
        Ok(verified) => verified,
        Err(error) => {
            result.failure = Some(CleanFailure {
                message: if error.kind() == io::ErrorKind::Interrupted {
                    "操作已取消，原文件已保留"
                } else {
                    "备份校验失败，原文件已保留"
                }
                .into(),
                detail: error.to_string(),
                zip_kept: String::new(),
                next_steps: vec!["请检查备份目录，返回预览并重新扫描。".into()],
            });
            return result;
        }
    };
    result.backup = Some(info);
    let _ = progress.phase("recheck", 0);
    if let Err(error) = recheck() {
        result.failure = Some(CleanFailure {
            message: "备份已校验，清理已停止".into(),
            detail: error,
            zip_kept: path.to_string_lossy().into_owned(),
            next_steps: vec!["请重新核对安装状态。".into()],
        });
        return result;
    }
    let number = plan
        .groups
        .iter()
        .filter(|group| selected.contains(&group.id))
        .map(|g| g.files.len() as u64)
        .sum();
    let _ = progress.phase("clean", number);
    for group in plan
        .groups
        .iter()
        .filter(|group| selected.contains(&group.id))
    {
        let mut complete = true;
        for file in &group.files {
            match delete_snapshot(file, hashes[&format!("data/{}", file.entry)]) {
                Ok(()) => {
                    result.cleaned_files += 1;
                    result.freed_bytes += file.stamp.bytes;
                }
                Err(_) => {
                    complete = false;
                    result
                        .retained_files
                        .push(file.path.to_string_lossy().into_owned());
                }
            }
            let _ = progress.advance(1);
        }
        if complete {
            result.cleaned_items += 1;
        }
    }
    result.ok = true;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_same_size_edit_after_verification_is_retained() {
        let fixture = crate::tests::Fixture::new();
        let path = fixture.path.join("sessions.jsonl");
        fs::write(&path, b"one").unwrap();
        let snapshot = snapshot_files(&fixture.path, &path).unwrap().pop().unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let (expected, _) =
            copy_digest(&mut File::open(&path).unwrap(), &mut io::sink(), None).unwrap();
        fs::write(&path, b"two").unwrap();
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        assert_eq!(
            stamp(&File::open(&path).unwrap()).unwrap().modified,
            snapshot.stamp.modified
        );
        assert!(delete_snapshot(&snapshot, expected).is_err());
        assert_eq!(fs::read(path).unwrap(), b"two");
    }
}
