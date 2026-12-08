use std::path::{Path, PathBuf};

pub fn home_dir() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into()))
}

pub fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var(name).ok().map(PathBuf::from).filter(|p| p.is_dir())
}

pub fn documents_dir() -> PathBuf {
    let home = home_dir();
    let docs = home.join("Documents");
    if docs.is_dir() {
        docs
    } else {
        home
    }
}

pub fn backup_dir() -> PathBuf {
    documents_dir().join("AI Cleaner Backups")
}

/// Windows 超过 MAX_PATH 时改用 \\?\ 前缀，避免深层目录读写失败。
pub fn long_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.len() < 240 || s.starts_with(r"\\?\") {
        return p.to_path_buf();
    }
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        return PathBuf::from(format!(r"\\?\{}", s));
    }
    p.to_path_buf()
}

pub struct DirStats {
    pub bytes: u64,
    pub files: u64,
}

pub fn stats(path: &Path) -> DirStats {
    let mut out = DirStats { bytes: 0, files: 0 };
    collect(path, &mut out);
    out
}

fn collect(path: &Path, out: &mut DirStats) {
    let p = long_path(path);
    let Ok(meta) = std::fs::symlink_metadata(&p) else { return };
    if meta.is_file() {
        out.bytes += meta.len();
        out.files += 1;
        return;
    }
    if !meta.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&p) else { return };
    for entry in entries.flatten() {
        collect(&entry.path(), out);
    }
}

pub fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

fn walk(path: &Path, out: &mut Vec<PathBuf>) {
    let p = long_path(path);
    let Ok(meta) = std::fs::symlink_metadata(&p) else { return };
    if meta.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    if !meta.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(&p) else { return };
    for entry in entries.flatten() {
        walk(&entry.path(), out);
    }
}

pub fn split_path(path: &Path) -> (String, String) {
    let full = path.to_string_lossy().to_string();
    match path.file_name() {
        Some(name) => {
            let name = name.to_string_lossy().to_string();
            let dir = full.strip_suffix(&name).unwrap_or("").to_string();
            (dir, name)
        }
        None => (full, String::new()),
    }
}

pub fn sanitize_file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c => c,
        })
        .collect();
    cleaned.trim().trim_end_matches('.').to_string()
}
