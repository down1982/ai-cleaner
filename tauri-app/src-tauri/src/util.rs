use std::path::{Path, PathBuf};

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into()))
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
    }
}

pub fn downloads_dir() -> PathBuf {
    let home = home_dir();
    let dl = home.join("Downloads");
    if dl.is_dir() {
        dl
    } else {
        home
    }
}

pub fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var(name)
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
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

pub fn from_hex<const N: usize>(hex: &str) -> Result<[u8; N], String> {
    if hex.len() != N * 2 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("签名或摘要格式无效。".into());
    }
    let mut out = [0; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| "签名或摘要格式无效。")?;
    }
    Ok(out)
}
