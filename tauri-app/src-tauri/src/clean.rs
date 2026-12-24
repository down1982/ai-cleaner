use crate::model::{BackupInfo, CleanFailure, CleanResult, Leftover};
use crate::transfer::Transfer;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

#[cfg(windows)]
use std::os::windows::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetDiskFreeSpaceExW, GetDriveTypeW, GetFileInformationByHandle,
    GetFinalPathNameByHandleW, MoveFileW, SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
};

#[cfg(unix)]
use std::os::unix::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
};

pub mod history;

#[cfg(windows)]
const REPARSE: u32 = 0x400;
#[cfg(windows)]
const READ: u32 = 0x8000_0000;
#[cfg(windows)]
const DELETE: u32 = 0x0001_0000;
const SHARE_READ: u32 = 1;
const SHARE_ALL: u32 = 7;
const BUFFER_SIZE: usize = 256 * 1024;
const STORED_THRESHOLD_BYTES: u64 = 64 * 1024 * 1024;
const PARALLEL_VERIFY_MIN_ENTRIES: usize = 8;

fn is_incompressible_ext(entry: &str) -> bool {
    let Some(ext) = Path::new(entry).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "zip"
            | "gz"
            | "tgz"
            | "bz2"
            | "xz"
            | "zst"
            | "7z"
            | "rar"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "avif"
            | "ico"
            | "mp4"
            | "mov"
            | "webm"
            | "mp3"
            | "m4a"
            | "ogg"
            | "flac"
            | "pdf"
            | "woff"
            | "woff2"
            | "dmg"
            | "pkg"
            | "asar"
            | "pak"
            | "wasm"
            | "gguf"
            | "bin"
            | "safetensors"
            | "onnx"
    )
}

fn zip_options_for(entry: &str, bytes: u64) -> SimpleFileOptions {
    let method = if bytes >= STORED_THRESHOLD_BYTES || is_incompressible_ext(entry) {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    };
    SimpleFileOptions::default()
        .compression_method(method)
        .large_file(true)
}

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    volume: u32,
    index: u64,
    modified: u64,
    bytes: u64,
}

#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    dev: u64,
    ino: u64,
    modified_sec: i64,
    modified_nsec: i64,
    bytes: u64,
}

impl Stamp {
    #[cfg(windows)]
    fn identity_pair(&self) -> (u64, u64) {
        (u64::from(self.volume), self.index)
    }

    #[cfg(not(windows))]
    fn identity_pair(&self) -> (u64, u64) {
        (self.dev, self.ino)
    }

    #[cfg(windows)]
    fn write_token_bytes(&self, hash: &mut Sha256) {
        hash.update(self.volume.to_le_bytes());
        hash.update(self.index.to_le_bytes());
        hash.update(self.modified.to_le_bytes());
        hash.update(self.bytes.to_le_bytes());
    }

    #[cfg(not(windows))]
    fn write_token_bytes(&self, hash: &mut Sha256) {
        hash.update(self.dev.to_le_bytes());
        hash.update(self.ino.to_le_bytes());
        hash.update(self.modified_sec.to_le_bytes());
        hash.update(self.modified_nsec.to_le_bytes());
        hash.update(self.bytes.to_le_bytes());
    }
}

#[derive(Clone)]
struct Snapshot {
    path: PathBuf,
    entry: String,
    original_path: PathBuf,
    owner: String,
    category: String,
    stamp: Stamp,
}

#[derive(Clone)]
pub(crate) enum GroupAction {
    Delete,
    UnlinkSymlink {
        path: PathBuf,
        target: PathBuf,
        owner: String,
        category: String,
    },
    SurgicalPatch {
        path: PathBuf,
        patch_id: String,
        backup_entry: String,
        owner: String,
    },
    SqliteDelete {
        path: PathBuf,
        adapter: String,
        row_id: String,
    },
}

struct Group {
    id: String,
    action: GroupAction,
    files: Vec<Snapshot>,
    internal_symlinks: Vec<(PathBuf, PathBuf)>,
    ephemeral_specials: Vec<PathBuf>,
    cleanup_dirs: Vec<PathBuf>,
    cleanup_container: Option<PathBuf>,
}

pub struct Plan {
    pub id: u64,
    pub schema: u32,
    pub app_id: String,
    pub app_name: String,
    pub profile: String,
    pub dir: PathBuf,
    pub zip_name: String,
    pub(crate) root: Option<PathBuf>,
    groups: Vec<Group>,
    read_only_count: usize,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn is_link_meta(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        meta.file_type().is_symlink() || (meta.file_attributes() & REPARSE != 0)
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn remove_link_path(path: &Path, meta: &fs::Metadata) -> io::Result<()> {
    #[cfg(windows)]
    if meta.is_dir() || (meta.file_attributes() & 0x10 != 0) {
        return fs::remove_dir(path);
    }
    #[cfg(not(windows))]
    let _ = meta;
    fs::remove_file(path)
}

#[cfg(windows)]
fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn check_path(path: &Path) -> io::Result<()> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid("路径必须为明确的本地绝对路径。"));
    }
    #[cfg(windows)]
    {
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
    }
    #[cfg(not(windows))]
    {
        for ancestor in path.ancestors() {
            let m = fs::symlink_metadata(ancestor)?;
            if m.file_type().is_symlink() {
                return Err(invalid(format!(
                    "路径含符号链接：{}",
                    ancestor.display()
                )));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn same_path(path: &Path, target: &str) -> bool {
    let text = path.as_os_str().to_string_lossy();
    target
        .strip_prefix(r"\\?\")
        .is_some_and(|target| text.eq_ignore_ascii_case(target))
}

#[cfg(windows)]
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

#[cfg(not(windows))]
fn ensure_handle_path(_file: &File, _path: &Path) -> io::Result<()> {
    Ok(())
}

fn stamp(file: &File) -> io::Result<Stamp> {
    #[cfg(windows)]
    {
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
    #[cfg(not(windows))]
    {
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(invalid("符号链接、目录及硬链接不能作为清理文件。"));
        }
        Ok(Stamp {
            dev: meta.dev(),
            ino: meta.ino(),
            modified_sec: meta.mtime(),
            modified_nsec: meta.mtime_nsec(),
            bytes: meta.size(),
        })
    }
}

fn open_file(path: &Path, share: u32, deleting: bool) -> io::Result<File> {
    check_path(path)?;
    #[cfg(windows)]
    let file = OpenOptions::new()
        .read(true)
        .access_mode(READ | if deleting { DELETE } else { 0 })
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    #[cfg(not(windows))]
    let file = {
        let _ = (share, deleting);
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?
    };
    ensure_handle_path(&file, path)?;
    Ok(file)
}

pub(crate) fn open_create_new_pinned(path: &Path) -> io::Result<File> {
    #[cfg(windows)]
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    #[cfg(not(windows))]
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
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
        let rel = path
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
        if !rel.split('/').all(safe_component) {
            return Err(invalid("文件名不适合安全恢复。"));
        }
        let entry = format!("data/{rel}");
        let file = open_file(&path, SHARE_ALL, false)?;
        files.push(Snapshot {
            original_path: path.clone(),
            path,
            entry,
            owner: String::new(),
            category: String::new(),
            stamp: stamp(&file)?,
        });
    }
    files.sort_by(|a, b| a.entry.cmp(&b.entry));
    Ok(files)
}

struct MultiWalk {
    files: Vec<Snapshot>,
    internal_symlinks: Vec<(PathBuf, PathBuf)>,
    ephemeral_specials: Vec<PathBuf>,
    cleanup_dirs: Vec<PathBuf>,
}

fn snapshot_multi_target(
    target: &Path,
    bucket: &str,
    owner: &str,
    category: &str,
    used_entries: &mut BTreeSet<String>,
) -> io::Result<MultiWalk> {
    check_path(target)?;
    let top_meta = fs::symlink_metadata(target)?;
    let mut walk = MultiWalk {
        files: Vec::new(),
        internal_symlinks: Vec::new(),
        ephemeral_specials: Vec::new(),
        cleanup_dirs: Vec::new(),
    };

    let make_unique_entry = |rel: &str, used: &mut BTreeSet<String>| -> io::Result<String> {
        let base = format!("files/{bucket}/{rel}");
        if used.insert(base.to_ascii_lowercase()) {
            return Ok(base);
        }
        for idx in 2..10_000 {
            let candidate = format!("files/{bucket}/part-{idx}/{rel}");
            if used.insert(candidate.to_ascii_lowercase()) {
                return Ok(candidate);
            }
        }
        Err(invalid("归档条目名称冲突过多。"))
    };

    if is_link_meta(&top_meta) {
        let link_target = fs::read_link(target)?;
        walk.internal_symlinks.push((target.to_path_buf(), link_target));
        return Ok(walk);
    }

    if top_meta.is_file() {
        let fname = target
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid("文件名无法编码。"))?;
        if !safe_component(fname) {
            return Err(invalid(format!("文件名不适合安全归档：{fname}")));
        }
        let entry = make_unique_entry(fname, used_entries)?;
        let file = open_file(target, SHARE_ALL, false)?;
        walk.files.push(Snapshot {
            path: target.to_path_buf(),
            entry,
            original_path: target.to_path_buf(),
            owner: owner.into(),
            category: category.into(),
            stamp: stamp(&file)?,
        });
        return Ok(walk);
    }

    if !top_meta.is_dir() {
        walk.ephemeral_specials.push(target.to_path_buf());
        return Ok(walk);
    }

    let root_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("目录名无法编码。"))?
        .to_string();
    let mut prefix_slot = format!("{bucket}/{root_name}");
    if used_entries
        .iter()
        .any(|existing| existing.starts_with(&format!("files/{}/", prefix_slot.to_ascii_lowercase())))
    {
        if let Some(parent_name) = target.parent().and_then(|p| p.file_name()).and_then(|s| s.to_str()) {
            prefix_slot = format!("{bucket}/{parent_name}/{root_name}");
        }
    }

    let mut pending = vec![target.to_path_buf()];
    while let Some(cur) = pending.pop() {
        let meta = fs::symlink_metadata(&cur)?;
        if is_link_meta(&meta) {
            let link_target = fs::read_link(&cur)?;
            walk.internal_symlinks.push((cur, link_target));
            continue;
        }
        if meta.is_dir() {
            walk.cleanup_dirs.push(cur.clone());
            for item in fs::read_dir(&cur)? {
                pending.push(item?.path());
            }
            continue;
        }
        if !meta.is_file() {
            walk.ephemeral_specials.push(cur);
            continue;
        }
        let rel = cur
            .strip_prefix(target)
            .map_err(|_| invalid("文件超出归档目录范围。"))?
            .components()
            .map(|c| {
                c.as_os_str()
                    .to_str()
                    .ok_or_else(|| invalid("文件名无法编码。"))
            })
            .collect::<io::Result<Vec<_>>>()?
            .join("/");
        if !rel.split('/').all(safe_component) {
            return Err(invalid(format!("文件名不适合安全归档：{rel}")));
        }
        let entry = format!("files/{prefix_slot}/{rel}");
        if !used_entries.insert(entry.to_ascii_lowercase()) {
            return Err(invalid(format!("归档条目名称重复：{entry}")));
        }
        #[cfg(not(windows))]
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&cur)?;
        #[cfg(windows)]
        let file = open_file(&cur, SHARE_ALL, false)?;
        walk.files.push(Snapshot {
            original_path: cur.clone(),
            path: cur,
            entry,
            owner: owner.into(),
            category: category.into(),
            stamp: stamp(&file)?,
        });
    }
    walk.files.sort_by(|a, b| a.entry.cmp(&b.entry));
    // Deepest subdirectories first for bottom-up cleanup.
    walk.cleanup_dirs
        .sort_by(|a, b| b.components().count().cmp(&a.components().count()));
    Ok(walk)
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
                    action: GroupAction::Delete,
                    files,
                    internal_symlinks: Vec::new(),
                    ephemeral_specials: Vec::new(),
                    cleanup_dirs: Vec::new(),
                    cleanup_container: None,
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
            schema: 1,
            app_id: app_id.into(),
            app_name: app_name.into(),
            profile: profile.into(),
            dir,
            zip_name,
            root: Some(root.into()),
            groups,
            read_only_count: items.iter().filter(|item| !item.selectable).count(),
        })
    }

    pub fn capture_multi(
        id: u64,
        app_id: &str,
        app_name: &str,
        profile: &str,
        dir: PathBuf,
        items: &mut [Leftover],
    ) -> io::Result<Self> {
        let mut groups = Vec::new();
        let mut used_entries = BTreeSet::new();
        let mut db_snapshots: BTreeMap<PathBuf, Vec<Snapshot>> = BTreeMap::new();
        for item in items.iter_mut().filter(|item| item.selectable) {
            let path = PathBuf::from(&item.path);
            let bucket = item
                .archive_bucket
                .as_deref()
                .unwrap_or("misc")
                .trim_matches('/');
            let category = item
                .category
                .as_deref()
                .unwrap_or("app_data")
                .to_string();
            let action_kind = item.action_kind.as_deref().unwrap_or("delete");

            match action_kind {
                "unlink_symlink" => {
                    let parent = path
                        .parent()
                        .ok_or_else(|| invalid("无效的软链路径。"))?;
                    check_path(parent)?;
                    let meta = fs::symlink_metadata(&path)?;
                    if !is_link_meta(&meta) {
                        item.selectable = false;
                        item.default_selected = false;
                        item.backup = false;
                        continue;
                    }
                    let target = fs::read_link(&path)?;
                    item.backup = true;
                    item.file_count = 1;
                    item.size = 0;
                    groups.push(Group {
                        id: item.id.clone(),
                        action: GroupAction::UnlinkSymlink {
                            path,
                            target,
                            owner: item.owner.clone(),
                            category,
                        },
                        files: Vec::new(),
                        internal_symlinks: Vec::new(),
                        ephemeral_specials: Vec::new(),
                        cleanup_dirs: Vec::new(),
                        cleanup_container: None,
                    });
                }
                "sqlite_delete" => {
                    let adapter = item
                        .sqlite_adapter
                        .clone()
                        .ok_or_else(|| invalid("缺少数据库适配器标识。"))?;
                    let row_id = item
                        .sqlite_row_id
                        .clone()
                        .ok_or_else(|| invalid("缺少会话行标识。"))?;
                    let files = if let Some(cached) = db_snapshots.get(&path) {
                        cached.clone()
                    } else {
                        let mut collected = snapshot_multi_target(
                            &path,
                            bucket,
                            &item.owner,
                            &category,
                            &mut used_entries,
                        )?
                        .files;
                        for suffix in ["-wal", "-shm"] {
                            let sidecar =
                                PathBuf::from(format!("{}{suffix}", path.to_string_lossy()));
                            if fs::symlink_metadata(&sidecar).is_ok() {
                                if let Ok(more) = snapshot_multi_target(
                                    &sidecar,
                                    bucket,
                                    &item.owner,
                                    &category,
                                    &mut used_entries,
                                ) {
                                    collected.extend(more.files);
                                }
                            }
                        }
                        db_snapshots.insert(path.clone(), collected.clone());
                        collected
                    };
                    item.backup = true;
                    groups.push(Group {
                        id: item.id.clone(),
                        action: GroupAction::SqliteDelete {
                            path,
                            adapter,
                            row_id,
                        },
                        files,
                        internal_symlinks: Vec::new(),
                        ephemeral_specials: Vec::new(),
                        cleanup_dirs: Vec::new(),
                        cleanup_container: None,
                    });
                }
                "surgical_patch" => {
                    let patch_id = item
                        .patch_target
                        .clone()
                        .ok_or_else(|| invalid("缺少配置文件修补目标标识。"))?;
                    let walk = snapshot_multi_target(
                        &path,
                        bucket,
                        &item.owner,
                        &category,
                        &mut used_entries,
                    )?;
                    if walk.files.len() != 1 {
                        return Err(invalid("待修补的配置目标不是常规文件。"));
                    }
                    let backup_entry = walk.files[0].entry.clone();
                    item.backup = true;
                    item.size = walk.files[0].stamp.bytes;
                    item.file_count = 1;
                    groups.push(Group {
                        id: item.id.clone(),
                        action: GroupAction::SurgicalPatch {
                            path,
                            patch_id,
                            backup_entry,
                            owner: item.owner.clone(),
                        },
                        files: walk.files,
                        internal_symlinks: Vec::new(),
                        ephemeral_specials: Vec::new(),
                        cleanup_dirs: Vec::new(),
                        cleanup_container: None,
                    });
                }
                _ => {
                    let mut walk = snapshot_multi_target(
                        &path,
                        bucket,
                        &item.owner,
                        &category,
                        &mut used_entries,
                    )?;
                    for extra in &item.extra_paths {
                        let extra_path = PathBuf::from(extra);
                        if fs::symlink_metadata(&extra_path).is_err() {
                            continue;
                        }
                        let more = snapshot_multi_target(
                            &extra_path,
                            bucket,
                            &item.owner,
                            &category,
                            &mut used_entries,
                        )?;
                        walk.files.extend(more.files);
                        walk.internal_symlinks.extend(more.internal_symlinks);
                        walk.ephemeral_specials.extend(more.ephemeral_specials);
                        walk.cleanup_dirs.extend(more.cleanup_dirs);
                    }
                    walk.files.sort_by(|a, b| a.entry.cmp(&b.entry));
                    walk.cleanup_dirs
                        .sort_by(|a, b| b.components().count().cmp(&a.components().count()));
                    let total_objects = walk.files.len()
                        + walk.internal_symlinks.len()
                        + walk.ephemeral_specials.len()
                        + walk.cleanup_dirs.len();
                    if total_objects == 0 {
                        item.selectable = false;
                        item.default_selected = false;
                        item.backup = false;
                        continue;
                    }
                    item.backup = !walk.files.is_empty();
                    item.size = walk.files.iter().map(|f| f.stamp.bytes).sum();
                    item.file_count = walk.files.len() as u64;
                    let cleanup_container = path.parent().and_then(|p| {
                        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        if (name == "orca"
                            && p.parent()
                                .and_then(|pp| pp.file_name())
                                .and_then(|n| n.to_str())
                                == Some("Application Support"))
                            || name == ".orca"
                        {
                            Some(p.to_path_buf())
                        } else {
                            None
                        }
                    });
                    groups.push(Group {
                        id: item.id.clone(),
                        action: GroupAction::Delete,
                        files: walk.files,
                        internal_symlinks: walk.internal_symlinks,
                        ephemeral_specials: walk.ephemeral_specials,
                        cleanup_dirs: walk.cleanup_dirs,
                        cleanup_container,
                    });
                }
            }
        }
        if groups.is_empty() {
            return Err(invalid("没有找到可归档或清理的项目。"));
        }
        if groups.iter().map(|group| group.files.len()).sum::<usize>() > history::MAX_FILES {
            return Err(invalid("文件数量超出单个归档的上限，请先分批归档。"));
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
            schema: 2,
            app_id: app_id.into(),
            app_name: app_name.into(),
            profile: profile.into(),
            dir,
            zip_name,
            root: None,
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

    pub fn all_group_ids(&self) -> BTreeSet<String> {
        self.groups.iter().map(|g| g.id.clone()).collect()
    }
}

fn open_snapshot(file: &Snapshot, deleting: bool, allow_internal_dir_tree: bool) -> io::Result<File> {
    let handle = if allow_internal_dir_tree {
        #[cfg(not(windows))]
        {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&file.path)?
        }
        #[cfg(windows)]
        {
            open_file(&file.path, SHARE_READ, deleting)?
        }
    } else {
        open_file(&file.path, SHARE_READ, deleting)?
    };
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
    if value.is_empty() || value == "." || value == ".." {
        return false;
    }
    #[cfg(windows)]
    {
        if value.ends_with([' ', '.'])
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
    #[cfg(not(windows))]
    {
        !value.chars().any(|c| c.is_control() || c == '/' || c == '\0')
    }
}

fn within(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
        let path = path.to_string_lossy().replace('/', "\\").to_lowercase();
        Path::new(&path).starts_with(Path::new(&root))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

pub fn validate_destination(dir: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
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
        if !matches!(
            unsafe { GetDriveTypeW(wide(drive.as_os_str()).as_ptr()) },
            2 | 3 | 6
        ) {
            return Err(invalid("请选择可用的本地驱动器或移动硬盘。"));
        }
    }
    #[cfg(not(windows))]
    {
        if !dir.is_absolute()
            || dir.components().any(|component| match component {
                Component::ParentDir => true,
                Component::Normal(name) => !name.to_str().is_some_and(safe_component),
                _ => false,
            })
        {
            return Err(invalid("请使用本地文件系统上的完整绝对目录路径。"));
        }
    }

    let mut missing = Vec::new();
    let mut ancestor = dir;
    while !ancestor.try_exists()? {
        missing.push(
            ancestor
                .file_name()
                .ok_or_else(|| invalid("备份位置不可用。"))?,
        );
        ancestor = ancestor
            .parent()
            .ok_or_else(|| invalid("备份位置不可用。"))?;
    }
    check_path(ancestor)?;
    if !ancestor.is_dir() {
        return Err(invalid("备份位置已被同名文件占用。"));
    }
    let mut actual = ancestor.canonicalize()?;
    actual.extend(missing.iter().rev());
    for profile in ["codex", "claude"] {
        if let Some(root) = crate::leftovers::data_root(profile) {
            if within(dir, &root) || root.canonicalize().is_ok_and(|root| within(&actual, &root)) {
                return Err(invalid(
                    "备份目录必须位于 Codex 和 Claude Code 数据目录之外。",
                ));
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let home = crate::util::home_dir();
        for forbidden in [
            home.join(".orca"),
            home.join("Library").join("Application Support").join("orca"),
        ] {
            if within(dir, &forbidden)
                || forbidden
                    .canonicalize()
                    .is_ok_and(|f| within(&actual, &f))
            {
                return Err(invalid("备份目录必须位于被清理应用的数据目录之外。"));
            }
        }
    }
    Ok(())
}

// Hold a directory handle that denies rename/delete while copying files on Windows,
// or verifies dev+ino on Unix.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DirectoryId(u32, u64);

#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DirectoryId(u64, u64);

pub fn guard_directory(dir: &Path) -> io::Result<(File, DirectoryId)> {
    validate_destination(dir)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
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
    #[cfg(not(windows))]
    {
        let handle = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir)?;
        let meta = handle.metadata()?;
        if !meta.is_dir() {
            return Err(invalid("所选文件夹已变化，请重新选择。"));
        }
        Ok((handle, DirectoryId(meta.dev(), meta.ino())))
    }
}

pub fn prepare_destination(dir: &Path) -> io::Result<()> {
    validate_destination(dir)?;
    fs::create_dir_all(dir)?;
    validate_destination(dir)
}

fn checked_backup_dir(plan: &Plan) -> io::Result<()> {
    if let Some(root) = plan.root.as_ref() {
        if within(&plan.dir, root) {
            return Err(invalid("备份目录必须位于应用数据目录之外。"));
        }
        prepare_destination(&plan.dir)?;
        if within(&plan.dir.canonicalize()?, &root.canonicalize()?) {
            return Err(invalid("备份目录必须位于应用数据目录之外。"));
        }
    } else {
        prepare_destination(&plan.dir)?;
        let canon_dir = plan.dir.canonicalize()?;
        for group in &plan.groups {
            for file in &group.files {
                if within(&plan.dir, &file.path) || within(&canon_dir, &file.path) {
                    return Err(invalid("备份目录不可位于待清理源文件目录内部。"));
                }
            }
        }
    }
    Ok(())
}

fn ensure_free_space(dir: &Path, bytes: u64) -> io::Result<()> {
    #[cfg(windows)]
    let available = {
        let mut avail = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide(dir.as_os_str()).as_ptr(),
                &mut avail,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        avail
    };
    #[cfg(not(windows))]
    let available = {
        let c_path = std::ffi::CString::new(dir.as_os_str().as_bytes())
            .map_err(|_| invalid("目录路径包含非法字符。"))?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
            return Err(io::Error::last_os_error());
        }
        (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64)
    };

    if available < bytes {
        return Err(invalid(format!(
            "备份磁盘空间不足。需要至少 {} MB，可用 {} MB。",
            bytes.div_ceil(1024 * 1024),
            available / (1024 * 1024)
        )));
    }
    Ok(())
}

fn publish(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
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
    #[cfg(not(windows))]
    {
        if to.try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "目标文件已存在。",
            ));
        }
        fs::rename(from, to)
    }
}

#[cfg(windows)]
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

#[cfg(not(windows))]
pub(crate) fn save_download(
    _target: &Path,
    _name: &str,
    _bytes: &[u8],
    _register: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    Err("当前平台暂不支持在线下载保存。".into())
}

fn archive_error(err: zip::result::ZipError) -> io::Error {
    invalid(err.to_string())
}

type VerifiedZip = (File, BTreeMap<String, [u8; 32]>, BackupInfo);

fn backup_filtered(
    plan: &Plan,
    dest_dir: &Path,
    zip_name: &str,
    filter: Option<&BTreeSet<String>>,
    progress: &mut Transfer<'_>,
) -> io::Result<VerifiedZip> {
    if plan.schema == 1 {
        checked_backup_dir(plan)?;
    } else {
        prepare_destination(dest_dir)?;
    }
    let selected_groups: Vec<&Group> = plan
        .groups
        .iter()
        .filter(|g| filter.is_none_or(|f| f.contains(&g.id)))
        .collect();
    let mut seen_db_files: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut selected_files: Vec<&Snapshot> = Vec::new();
    for group in &selected_groups {
        let is_sqlite = matches!(group.action, GroupAction::SqliteDelete { .. });
        for source in &group.files {
            if is_sqlite {
                if let Some(prev) = seen_db_files.get(&source.entry) {
                    if *prev == source.original_path {
                        continue;
                    }
                }
                seen_db_files.insert(source.entry.clone(), source.original_path.clone());
            }
            selected_files.push(source);
        }
    }
    let bytes = selected_files
        .iter()
        .try_fold(0u64, |n, item| {
            n.checked_add(item.stamp.bytes)
                .ok_or_else(|| invalid("文件总大小超出范围。"))
        })?;
    ensure_free_space(dest_dir, bytes)?;
    progress.phase("backup", bytes)?;
    let path = dest_dir.join(zip_name);
    let partial = dest_dir.join(format!("{zip_name}.partial"));
    let mut partial_opts = OpenOptions::new();
    partial_opts.write(true).create_new(true);
    #[cfg(windows)]
    partial_opts.share_mode(0);
    #[cfg(unix)]
    partial_opts.mode(0o600);
    let file = partial_opts.open(&partial)?;
    let identity = stamp(&file)?;
    let mut published = false;
    let allow_internal_tree = plan.schema == 2;
    let outcome = (|| {
        ensure_handle_path(&file, &partial)?;
        let mut zip = ZipWriter::new(file);
        let manifest_options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(true);
        let mut recorded: BTreeMap<String, ([u8; 32], u64, &Snapshot)> = BTreeMap::new();
        for source in selected_files {
            let mut input = open_snapshot(source, false, allow_internal_tree)?;
            let entry = source.entry.clone();
            if recorded.contains_key(&entry) {
                return Err(invalid("备份文件名重复。"));
            }
            zip.start_file(&entry, zip_options_for(&entry, source.stamp.bytes))
                .map_err(archive_error)?;
            let (hash, size) = copy_digest(&mut input, &mut zip, Some(progress))?;
            if size != source.stamp.bytes {
                return Err(invalid("备份期间源文件长度变化。"));
            }
            recorded.insert(entry, (hash, size, source));
        }

        let manifest = if plan.schema == 1 {
            serde_json::to_vec_pretty(&serde_json::json!({
                "schema": 1,
                "profile": plan.profile,
                "app": plan.app_name,
                "created": chrono::Local::now().to_rfc3339(),
                "files": recorded.iter().map(|(name, (hash, size, _))| serde_json::json!({
                    "entry": name, "size": size, "sha256": crate::util::hex(hash)
                })).collect::<Vec<_>>()
            }))
        } else {
            let symlinks: Vec<_> = selected_groups
                .iter()
                .filter_map(|g| match &g.action {
                    GroupAction::UnlinkSymlink {
                        path,
                        target,
                        owner,
                        category,
                    } => Some(serde_json::json!({
                        "originalPath": path.to_string_lossy(),
                        "linkTarget": target.to_string_lossy(),
                        "group": owner,
                        "category": category,
                    })),
                    _ => None,
                })
                .collect();
            let patches: Vec<_> = selected_groups
                .iter()
                .filter_map(|g| match &g.action {
                    GroupAction::SurgicalPatch {
                        path,
                        patch_id,
                        backup_entry,
                        owner,
                    } => Some(serde_json::json!({
                        "originalPath": path.to_string_lossy(),
                        "backupEntry": backup_entry,
                        "patchId": patch_id,
                        "group": owner,
                    })),
                    _ => None,
                })
                .collect();
            serde_json::to_vec_pretty(&serde_json::json!({
                "schema": 2,
                "profile": plan.profile,
                "app": plan.app_name,
                "appId": plan.app_id,
                "platform": std::env::consts::OS,
                "archiveDir": dest_dir.to_string_lossy(),
                "created": chrono::Local::now().to_rfc3339(),
                "files": recorded.iter().map(|(name, (hash, size, snap))| serde_json::json!({
                    "entry": name,
                    "originalPath": snap.original_path.to_string_lossy(),
                    "group": snap.owner,
                    "category": snap.category,
                    "size": size,
                    "sha256": crate::util::hex(hash),
                })).collect::<Vec<_>>(),
                "symlinks": symlinks,
                "patches": patches,
            }))
        }
        .map_err(|err| invalid(err.to_string()))?;

        if manifest.len() as u64 > history::MAX_MANIFEST {
            return Err(invalid("文件清单过大，无法安全校验。"));
        }
        zip.start_file("manifest.json", manifest_options)
            .map_err(archive_error)?;
        zip.write_all(&manifest)?;
        let file = zip.finish().map_err(archive_error)?;
        file.sync_all()?;
        drop(file);
        progress.phase("verify", bytes)?;
        // Verify the temporary archive first. Until all entries pass, no .zip is visible.
        let validating = open_file(&partial, SHARE_READ | 4, false)?;
        let signature = stamp(&validating)?;
        if signature.identity_pair() != identity.identity_pair() {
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
        if plan.schema == 1 {
            history::check_restorable(&mut archive, &plan.profile)?;
        } else {
            history::check_universal(&mut archive)?;
        }
        let mut hashes = BTreeMap::new();
        if recorded.len() < PARALLEL_VERIFY_MIN_ENTRIES {
            for (name, (expected_hash, expected_size, _)) in recorded {
                let mut entry = archive.by_name(&name).map_err(archive_error)?;
                if copy_digest(
                    &mut entry.by_ref().take(expected_size.saturating_add(1)),
                    &mut io::sink(),
                    Some(progress),
                )? != (expected_hash, expected_size)
                {
                    return Err(invalid(format!("ZIP 条目校验失败：{name}")));
                }
                hashes.insert(name, expected_hash);
            }
        } else {
            let entries: Vec<(String, [u8; 32], u64)> = recorded
                .into_iter()
                .map(|(name, (hash, size, _))| (name, hash, size))
                .collect();
            let total = entries
                .iter()
                .fold(0u64, |n, e| n.saturating_add(e.2));
            let workers = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(2)
                .clamp(2, 4)
                .min(entries.len());
            let chunk = entries.len().div_ceil(workers);
            let control = progress.control();
            let partial_ref = &partial;
            let identity_pair = identity.identity_pair();
            std::thread::scope(|scope| -> io::Result<()> {
                let handles: Vec<_> = entries
                    .chunks(chunk)
                    .map(|part| {
                        scope.spawn(move || -> io::Result<()> {
                            let f = open_file(partial_ref, SHARE_READ | 4, false)?;
                            if stamp(&f)?.identity_pair() != identity_pair {
                                return Err(invalid("备份临时文件已变化。"));
                            }
                            let mut worker_archive = ZipArchive::new(f).map_err(archive_error)?;
                            for (name, expected_hash, expected_size) in part {
                                if control.is_cancelled() {
                                    return Err(io::Error::new(
                                        io::ErrorKind::Interrupted,
                                        "操作已取消，原文件未修改。",
                                    ));
                                }
                                let mut entry =
                                    worker_archive.by_name(name).map_err(archive_error)?;
                                if copy_digest(
                                    &mut entry.by_ref().take(expected_size.saturating_add(1)),
                                    &mut io::sink(),
                                    None,
                                )? != (*expected_hash, *expected_size)
                                {
                                    return Err(invalid(format!("ZIP 条目校验失败：{name}")));
                                }
                            }
                            Ok(())
                        })
                    })
                    .collect();
                let mut first: Option<io::Error> = None;
                for handle in handles {
                    match handle.join() {
                        Ok(Ok(())) => {}
                        Ok(Err(err)) => {
                            first.get_or_insert(err);
                        }
                        Err(_) => {
                            first.get_or_insert(invalid("校验线程异常终止。"));
                        }
                    }
                }
                first.map_or(Ok(()), Err)
            })?;
            progress.advance(total)?;
            for (name, hash, _) in entries {
                hashes.insert(name, hash);
            }
        }
        progress.commit()?;
        check_path(dest_dir)?;
        publish(&partial, &path)?;
        published = true;
        let pinned = open_file(&path, SHARE_READ, false)?;
        if stamp(&pinned)? != signature {
            return Err(invalid("备份位置或内容已变化。"));
        }
        drop(archive);
        let info = BackupInfo {
            zip_name: zip_name.to_string(),
            zip_path: path.to_string_lossy().into_owned(),
            zip_size: size,
            zip_entries: hashes.len() as u64,
        };
        Ok((pinned, hashes, info))
    })();
    if outcome.is_err() && !published {
        #[cfg(windows)]
        if let Ok(mut handle) = open_file(&partial, SHARE_READ, true) {
            if stamp(&handle).is_ok_and(|s| s.identity_pair() == identity.identity_pair()) {
                let _ = mark_deleted(&mut handle);
            }
        }
        #[cfg(not(windows))]
        if let Ok(handle) = open_file(&partial, SHARE_READ, true) {
            if stamp(&handle).is_ok_and(|s| s.identity_pair() == identity.identity_pair()) {
                let _ = fs::remove_file(&partial);
            }
        }
    }
    outcome
}

fn backup(plan: &Plan, path: &Path, progress: &mut Transfer<'_>) -> io::Result<VerifiedZip> {
    let dest_dir = path.parent().unwrap_or(&plan.dir);
    let zip_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&plan.zip_name);
    backup_filtered(plan, dest_dir, zip_name, None, progress)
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

pub fn export_selected_zip(
    plan: &Plan,
    selected: &BTreeSet<String>,
    dest_zip: &Path,
    progress: &mut Transfer<'_>,
) -> io::Result<BackupInfo> {
    let dest_dir = dest_zip
        .parent()
        .ok_or_else(|| invalid("无法确定导出目录。"))?;
    let zip_name = dest_zip
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|n| safe_component(n) && n.ends_with(".zip"))
        .ok_or_else(|| invalid("无效的导出 ZIP 文件名。"))?;
    let (_, _, info) = backup_filtered(plan, dest_dir, zip_name, Some(selected), progress)?;
    Ok(info)
}

fn delete_snapshot(file: &Snapshot, expected: [u8; 32], allow_internal_tree: bool) -> io::Result<()> {
    let mut handle = open_snapshot(file, true, allow_internal_tree)?;
    if copy_digest(&mut handle, &mut io::sink(), None)? != (expected, file.stamp.bytes) {
        return Err(invalid("文件内容已变化。"));
    }
    #[cfg(windows)]
    {
        mark_deleted(&mut handle)
    }
    #[cfg(not(windows))]
    {
        drop(handle);
        fs::remove_file(&file.path)
    }
}

#[cfg(windows)]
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

#[cfg(target_os = "macos")]
fn apply_surgical_patch(path: &Path, patch_id: &str, snap: &Snapshot, expected: [u8; 32]) -> io::Result<()> {
    let mut handle = open_snapshot(snap, false, false)?;
    let mut raw = Vec::new();
    let (hash, size) = copy_digest(&mut handle, &mut raw, None)?;
    if (hash, size) != (expected, snap.stamp.bytes) {
        return Err(invalid("配置文件内容已变化。"));
    }
    drop(handle);
    let text = String::from_utf8(raw).map_err(|_| invalid("配置文件不是有效 UTF-8 文本。"))?;
    let patched = crate::macos::patch::apply_patch(patch_id, &text).map_err(invalid)?;
    let parent = path
        .parent()
        .ok_or_else(|| invalid("无法确定配置文件父目录。"))?;
    let tmp = parent.join(format!(
        ".ai-cleaner-patch-{}-{}.tmp",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)?;
    let write_res = out.write_all(patched.as_bytes()).and_then(|_| out.sync_all());
    drop(out);
    if let Err(err) = write_res.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn apply_surgical_patch(_path: &Path, _patch_id: &str, _snap: &Snapshot, _expected: [u8; 32]) -> io::Result<()> {
    Err(invalid("当前系统不支持配置文件修补。"))
}

#[cfg(windows)]
fn apply_surgical_patch(_path: &Path, _patch_id: &str, _snap: &Snapshot, _expected: [u8; 32]) -> io::Result<()> {
    Err(invalid("Windows 版本不支持此修补操作。"))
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
    let number: u64 = plan
        .groups
        .iter()
        .filter(|group| selected.contains(&group.id))
        .map(|g| g.files.len().max(1) as u64)
        .sum();
    let _ = progress.phase("clean", number);
    let allow_internal_tree = plan.schema == 2;
    let mut containers_to_prune = BTreeSet::new();
    let mut sqlite_batches: BTreeMap<(PathBuf, String), Vec<String>> = BTreeMap::new();

    for group in plan
        .groups
        .iter()
        .filter(|group| selected.contains(&group.id))
    {
        match &group.action {
            GroupAction::Delete => {
                let mut complete = true;
                for file in &group.files {
                    let expected = hashes[&file.entry];
                    match delete_snapshot(file, expected, allow_internal_tree) {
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
                for (link_path, expected_target) in &group.internal_symlinks {
                    let ok = fs::symlink_metadata(link_path).ok().is_some_and(|m| {
                        is_link_meta(&m)
                            && fs::read_link(link_path).is_ok_and(|t| t == *expected_target)
                            && remove_link_path(link_path, &m).is_ok()
                    });
                    if ok {
                        result.links_removed += 1;
                    } else {
                        complete = false;
                        result
                            .retained_files
                            .push(link_path.to_string_lossy().into_owned());
                    }
                }
                for special_path in &group.ephemeral_specials {
                    let ok = fs::symlink_metadata(special_path)
                        .is_ok_and(|m| !m.is_file() && !m.is_dir())
                        && fs::remove_file(special_path).is_ok();
                    if !ok && special_path.exists() {
                        complete = false;
                        result
                            .retained_files
                            .push(special_path.to_string_lossy().into_owned());
                    }
                }
                if complete {
                    for dir in &group.cleanup_dirs {
                        if let Err(err) = fs::remove_dir(dir) {
                            if err.kind() != io::ErrorKind::NotFound {
                                complete = false;
                                result
                                    .retained_files
                                    .push(dir.to_string_lossy().into_owned());
                            }
                        }
                    }
                }
                if complete {
                    if let Some(container) = &group.cleanup_container {
                        containers_to_prune.insert(container.clone());
                    }
                    result.cleaned_items += 1;
                }
            }
            GroupAction::UnlinkSymlink { path, target, .. } => {
                let parent_ok = path.parent().is_some_and(|p| check_path(p).is_ok());
                let meta = fs::symlink_metadata(path).ok();
                let meta_ok = meta.as_ref().is_some_and(is_link_meta);
                let target_ok = fs::read_link(path).is_ok_and(|t| t == *target);
                let removed = if parent_ok && meta_ok && target_ok {
                    match remove_link_path(path, meta.as_ref().unwrap()) {
                        Ok(()) => true,
                        #[cfg(target_os = "macos")]
                        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                            crate::macos::helper::unlink_cli_symlink(path, target).is_ok()
                        }
                        Err(_) => false,
                    }
                } else {
                    false
                };
                if removed {
                    result.links_removed += 1;
                    result.cleaned_items += 1;
                } else {
                    result
                        .retained_files
                        .push(path.to_string_lossy().into_owned());
                }
                let _ = progress.advance(1);
            }
            GroupAction::SurgicalPatch {
                path,
                patch_id,
                backup_entry,
                ..
            } => {
                let expected = hashes[backup_entry];
                match apply_surgical_patch(path, patch_id, &group.files[0], expected) {
                    Ok(()) => {
                        result.cleaned_items += 1;
                        result.cleaned_files += 1;
                    }
                    Err(_) => {
                        result
                            .retained_files
                            .push(path.to_string_lossy().into_owned());
                    }
                }
                let _ = progress.advance(1);
            }
            GroupAction::SqliteDelete {
                path,
                adapter,
                row_id,
                ..
            } => {
                sqlite_batches
                    .entry((path.clone(), adapter.clone()))
                    .or_default()
                    .push(row_id.clone());
            }
        }
    }

    for ((db_path, adapter), row_ids) in sqlite_batches {
        let count = row_ids.len();
        match crate::sqlite_sessions::delete_sessions(&db_path, &adapter, &row_ids) {
            Ok(reclaimed) => {
                result.cleaned_items += count;
                result.cleaned_files += count as u64;
                result.freed_bytes += reclaimed;
            }
            Err(_) => {
                result
                    .retained_files
                    .push(db_path.to_string_lossy().into_owned());
            }
        }
        let _ = progress.advance(count as u64);
    }

    for container in containers_to_prune {
        if check_path(&container).is_ok() {
            let _ = fs::remove_dir(&container);
        }
    }

    result.ok = true;
    result
}

/// Safely remove already-approved cache/runtime items without archiving them first.
/// Refuses symlinks and non-cache/non-runtime categories.
pub fn delete_paths_without_backup(
    items: &[Leftover],
    backup_dir: &Path,
    progress: &mut Transfer<'_>,
) -> CleanResult {
    let mut result = CleanResult {
        ok: true,
        cleaned_items: 0,
        cleaned_files: 0,
        freed_bytes: 0,
        links_removed: 0,
        backup: None,
        retained_files: Vec::new(),
        backup_dir: backup_dir.to_string_lossy().into_owned(),
        read_only_count: 0,
        unselected_count: 0,
        failure: None,
    };

    if progress.phase("clean", items.len().max(1) as u64).is_err() {
        result.ok = false;
        result.failure = Some(CleanFailure {
            message: "操作已取消，未处理文件已保留".into(),
            detail: "操作已取消。".into(),
            zip_kept: String::new(),
            next_steps: vec!["可随时重新扫描。".into()],
        });
        return result;
    }
    for item in items {
        let allowed_cat = matches!(item.category.as_deref(), Some("cache" | "runtime"));
        if !allowed_cat || !item.selectable {
            result.retained_files.push(item.path.clone());
            let _ = progress.advance(1);
            continue;
        }
        if progress.advance(0).is_err() {
            result.ok = false;
            result.failure = Some(CleanFailure {
                message: "操作已取消，未处理文件已保留".into(),
                detail: "操作已取消。".into(),
                zip_kept: String::new(),
                next_steps: vec!["可随时重新扫描。".into()],
            });
            return result;
        }

        let target = Path::new(&item.path);
        if target
            .parent()
            .is_none_or(|p| check_path(p).is_err())
        {
            result.retained_files.push(item.path.clone());
            let _ = progress.advance(1);
            continue;
        }

        let Ok(meta) = fs::symlink_metadata(target) else {
            let _ = progress.advance(1);
            continue;
        };
        if is_link_meta(&meta) {
            result.retained_files.push(item.path.clone());
            let _ = progress.advance(1);
            continue;
        }

        if meta.is_file() {
            let bytes = meta.len();
            if fs::remove_file(target).is_ok() {
                result.cleaned_items += 1;
                result.cleaned_files += 1;
                result.freed_bytes = result.freed_bytes.saturating_add(bytes);
            } else {
                result.retained_files.push(item.path.clone());
            }
            let _ = progress.advance(1);
            continue;
        }

        if meta.is_dir() {
            let (removed_files, freed, ok) = remove_dir_no_symlinks(target, &mut result.retained_files);
            result.cleaned_files = result.cleaned_files.saturating_add(removed_files);
            result.freed_bytes = result.freed_bytes.saturating_add(freed);
            if ok {
                result.cleaned_items += 1;
            }
        }
        let _ = progress.advance(1);
    }

    result
}

fn remove_dir_no_symlinks(root: &Path, retained: &mut Vec<String>) -> (u64, u64, bool) {
    let mut stack = vec![root.to_path_buf()];
    let mut post_dirs = Vec::new();
    let mut cleaned_files = 0u64;
    let mut freed_bytes = 0u64;
    let mut all_clean = true;

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            all_clean = false;
            continue;
        };
        post_dirs.push(dir);
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                all_clean = false;
                continue;
            };
            if is_link_meta(&m) {
                all_clean = false;
                retained.push(p.to_string_lossy().into_owned());
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else {
                let bytes = if m.is_file() { m.len() } else { 0 };
                if fs::remove_file(&p).is_ok() {
                    if m.is_file() {
                        cleaned_files = cleaned_files.saturating_add(1);
                        freed_bytes = freed_bytes.saturating_add(bytes);
                    }
                } else {
                    all_clean = false;
                    retained.push(p.to_string_lossy().into_owned());
                }
            }
        }
    }

    for dir in post_dirs.into_iter().rev() {
        if fs::remove_dir(&dir).is_err() {
            all_clean = false;
        }
    }

    (cleaned_files, freed_bytes, all_clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn private_backup_reports_a_directory_that_changed_during_cleanup() {
        let f = crate::tests::Fixture::new();
        let source = f.path.join("app_data");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("old.txt"), b"old").unwrap();
        let mut items = [crate::tests::row(&source, "cache", true)];
        let plan = Plan::capture_multi(
            17,
            "sample",
            "Sample",
            "sample",
            f.path.join("backups"),
            &mut items,
        )
        .unwrap();
        let control = crate::transfer::Control::default();
        let res = run_checked(
            &plan,
            &plan.all_group_ids(),
            &mut control.begin(17, |_| {}),
            || {
                fs::write(source.join("new.txt"), b"new").unwrap();
                Ok(())
            },
        );
        assert!(res.ok);
        assert_eq!(res.cleaned_items, 0);
        assert_eq!(res.cleaned_files, 1);
        assert_eq!(res.retained_files, [source.to_string_lossy()]);
        assert_eq!(fs::read(source.join("new.txt")).unwrap(), b"new");
        assert_eq!(
            fs::metadata(res.backup.unwrap().zip_path).unwrap().mode() & 0o077,
            0
        );
    }

    #[test]
    fn zip_options_uses_stored_for_compressed_or_large_files() {
        let stored = |entry: &str, bytes: u64| {
            format!("{:?}", zip_options_for(entry, bytes)) == format!("{:?}", zip_options_for("x.png", 1))
        };
        assert!(stored("files/a/logo.png", 10));
        assert!(stored("files/a/pack.zip", 10));
        assert!(stored("files/a/model.GGUF", 10));
        assert!(stored("files/a/blob.dat", STORED_THRESHOLD_BYTES));
        assert!(!stored("files/a/log.jsonl", 10));
        assert!(!stored("files/a/state.sqlite", 10));
        assert!(!stored("files/a/config.json", 10));
    }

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
        #[cfg(windows)]
        assert_eq!(
            stamp(&File::open(&path).unwrap()).unwrap().modified,
            snapshot.stamp.modified
        );
        #[cfg(not(windows))]
        {
            let st = stamp(&File::open(&path).unwrap()).unwrap();
            assert_eq!(st.modified_sec, snapshot.stamp.modified_sec);
        }
        assert!(delete_snapshot(&snapshot, expected, false).is_err());
        assert_eq!(fs::read(path).unwrap(), b"two");
    }

    #[cfg(windows)]
    #[test]
    fn windows_junctions_are_unlinked_without_touching_targets() {
        let f = crate::tests::Fixture::new();
        let protected = f.path.join("protected-codex");
        fs::create_dir(&protected).unwrap();
        let secret = protected.join("sessions.jsonl");
        fs::write(&secret, b"keep-me").unwrap();

        let app_data = f.path.join("croli-data");
        fs::create_dir_all(app_data.join("nested")).unwrap();
        fs::write(app_data.join("state.json"), b"ok").unwrap();
        let nested_junction = app_data.join("nested").join("codex-link");
        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &nested_junction.to_string_lossy(),
                &protected.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success());

        let injected_dir = f.path.join("agent-skills");
        fs::create_dir(&injected_dir).unwrap();
        let injected_junction = injected_dir.join("create-image");
        let status2 = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &injected_junction.to_string_lossy(),
                &protected.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status2.success());

        let mut dir_row = crate::tests::row(&app_data, "data", true);
        dir_row.action_kind = Some("delete".into());
        dir_row.archive_bucket = Some("croli".into());
        let mut link_row = crate::tests::row(&injected_junction, "link", true);
        link_row.kind = "link".into();
        link_row.action_kind = Some("unlink_symlink".into());
        link_row.category = Some("injection".into());

        let mut items = [dir_row, link_row];
        let plan = Plan::capture_multi(
            88,
            "croli",
            "Croli",
            "croli",
            f.path.join("backups"),
            &mut items,
        )
        .unwrap();
        let res = run(&plan, &plan.all_group_ids());
        assert!(res.ok, "cleanup failed: {:?}", res.failure);
        assert!(res.retained_files.is_empty(), "retained: {:?}", res.retained_files);
        assert!(!app_data.exists());
        assert!(fs::symlink_metadata(&injected_junction).is_err());
        assert_eq!(res.links_removed, 2);
        assert_eq!(fs::read(&secret).unwrap(), b"keep-me");
    }
}
