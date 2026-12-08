use crate::model::{CleanFailure, CleanRequest, CleanResult};
use crate::util::{backup_dir, long_path, sanitize_file_stem, walk_files};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

struct Entry {
    zip_name: String,
    source: PathBuf,
    size: u64,
    crc: u32,
    reg_key: Option<String>,
}

fn zip_entry_name(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    let stripped = if s.len() > 2 && s.as_bytes()[1] == b':' { &s[2..] } else { &s };
    stripped.trim_start_matches('\\').replace('\\', "/")
}

fn reg_key_from_path(path: &str) -> Option<String> {
    path.strip_prefix("HKEY_CURRENT_USER\\").map(|k| k.to_string())
}

fn export_reg(key: &str, dest: &Path) -> Result<(), String> {
    let full = format!("HKEY_CURRENT_USER\\{key}");
    let out = Command::new("reg.exe")
        .args(["export", &full, &dest.to_string_lossy(), "/y"])
        .output()
        .map_err(|e| format!("无法调用 reg.exe：{e}"))?;
    if !out.status.success() {
        return Err(format!(
            "导出注册表 {} 失败：{}",
            full,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn delete_reg(key: &str) -> Result<(), String> {
    let full = format!("HKEY_CURRENT_USER\\{key}");
    let out = Command::new("reg.exe")
        .args(["delete", &full, "/f"])
        .output()
        .map_err(|e| format!("无法调用 reg.exe：{e}"))?;
    if !out.status.success() {
        return Err(format!(
            "删除注册表 {} 失败：{}",
            full,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn write_entry(zw: &mut ZipWriter<File>, name: &str, data: &[u8], opts: SimpleFileOptions) -> Result<(), String> {
    zw.start_file(name.to_string(), opts)
        .map_err(|e| format!("写入 ZIP 失败：{e}"))?;
    zw.write_all(data).map_err(|e| format!("写入 ZIP 失败：{e}"))
}

fn failure(dir: &Path, message: &str, detail: String, zip_path: &Path, hint_dir: &str) -> CleanResult {
    CleanResult {
        ok: false,
        cleaned_items: 0,
        cleaned_files: 0,
        freed_bytes: 0,
        zip_name: zip_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        zip_path: zip_path.to_string_lossy().to_string(),
        zip_size: std::fs::metadata(zip_path).map(|m| m.len()).unwrap_or(0),
        zip_entries: 0,
        backup_dir: dir.to_string_lossy().to_string(),
        read_only_count: 0,
        unselected_count: 0,
        failure: Some(CleanFailure {
            message: message.to_string(),
            detail,
            zip_kept: zip_path.to_string_lossy().to_string(),
            next_steps: vec![
                "确认目标磁盘剩余空间大于备份体积的 2 倍".to_string(),
                format!("关闭正在使用 {hint_dir} 的程序，然后点击“重新备份”"),
            ],
        }),
    }
}

pub fn run(req: &CleanRequest) -> CleanResult {
    run_in(&backup_dir(), req)
}

pub fn run_in(dir: &Path, req: &CleanRequest) -> CleanResult {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return failure(
            &dir,
            "备份未完成，原文件已保留",
            format!("无法创建备份目录 {}：{e}", dir.display()),
            &dir.join(&req.zip_name),
            "",
        );
    }
    let zip_path = dir.join(&req.zip_name);

    let mut entries: Vec<Entry> = Vec::new();
    let mut seen_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut temp_files: Vec<PathBuf> = Vec::new();

    for item in &req.items {
        if item.kind == "reg" {
            let Some(key) = reg_key_from_path(&item.path) else { continue };
            let tmp = dir.join(format!(".tmp-{}.reg", sanitize_file_stem(&key)));
            if let Err(e) = export_reg(&key, &tmp) {
                for t in &temp_files {
                    let _ = std::fs::remove_file(t);
                }
                return failure(&dir, "备份未完成，原文件已保留", e, &zip_path, &item.path);
            }
            temp_files.push(tmp.clone());
            let zip_name = format!("registry/{}.reg", sanitize_file_stem(&key));
            if seen_names.insert(zip_name.clone()) {
                entries.push(Entry {
                    zip_name,
                    source: tmp,
                    size: 0,
                    crc: 0,
                    reg_key: Some(key),
                });
            }
            continue;
        }
        let path = PathBuf::from(&item.path);
        let files = if path.is_file() {
            vec![path.clone()]
        } else if path.is_dir() {
            walk_files(&path)
        } else {
            Vec::new()
        };
        for f in files {
            let zip_name = zip_entry_name(&f);
            if !seen_names.insert(zip_name.clone()) {
                continue;
            }
            entries.push(Entry {
                zip_name,
                source: f,
                size: 0,
                crc: 0,
                reg_key: None,
            });
        }
    }

    if entries.is_empty() {
        for t in &temp_files {
            let _ = std::fs::remove_file(t);
        }
        return failure(
            &dir,
            "备份未完成，原文件已保留",
            "所选项目没有可备份的文件。".to_string(),
            &zip_path,
            "",
        );
    }

    let manifest = serde_json::json!({
        "app": req.app_name,
        "created": chrono::Local::now().to_rfc3339(),
        "entries": entries.iter().map(|e| serde_json::json!({
            "zip": e.zip_name,
            "source": e.source.to_string_lossy(),
            "registryKey": e.reg_key,
        })).collect::<Vec<_>>(),
    });

    // ---- 写入 ZIP ----
    let file = match File::create(&zip_path) {
        Ok(f) => f,
        Err(e) => {
            for t in &temp_files {
                let _ = std::fs::remove_file(t);
            }
            return failure(
            &dir,
                "备份未完成，原文件已保留",
                format!("无法创建 {}：{e}", zip_path.display()),
                &zip_path,
                "",
            );
        }
    };
    let mut zw = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut buf = Vec::new();
    for entry in entries.iter_mut() {
        let mut f = match File::open(long_path(&entry.source)) {
            Ok(f) => f,
            Err(e) => {
                for t in &temp_files {
                    let _ = std::fs::remove_file(t);
                }
                return failure(
                    &dir,
                    "备份未完成，原文件已保留",
                    format!("无法读取 {}：{e}", entry.source.display()),
                    &zip_path,
                    "",
                );
            }
        };
        buf.clear();
        if let Err(e) = f.read_to_end(&mut buf) {
            for t in &temp_files {
                let _ = std::fs::remove_file(t);
            }
            return failure(
            &dir,
                "备份未完成，原文件已保留",
                format!("读取 {} 失败：{e}", entry.source.display()),
                &zip_path,
                "",
            );
        }
        entry.size = buf.len() as u64;
        entry.crc = crc32fast::hash(&buf);
        if let Err(msg) = write_entry(&mut zw, &entry.zip_name, &buf, opts) {
            for t in &temp_files {
                let _ = std::fs::remove_file(t);
            }
            return failure(&dir, "备份未完成，原文件已保留", msg, &zip_path, "");
        }
    }
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).unwrap_or_default();
    if let Err(msg) = write_entry(&mut zw, "manifest.json", &manifest_bytes, opts) {
        return failure(&dir, "备份未完成，原文件已保留", msg, &zip_path, "");
    }
    if let Err(e) = zw.finish() {
        return failure(&dir, "备份未完成，原文件已保留", format!("保存 ZIP 失败：{e}"), &zip_path, "");
    }
    for t in &temp_files {
        let _ = std::fs::remove_file(t);
    }

    // ---- 校验 ZIP ----
    let hint_dir = req
        .items
        .first()
        .map(|i| i.path.clone())
        .unwrap_or_default();
    let zip_file = match File::open(&zip_path) {
        Ok(f) => f,
        Err(e) => {
            return failure(
            &dir,
                "备份校验失败，原文件已保留",
                format!("无法重新打开 ZIP：{e}"),
                &zip_path,
                &hint_dir,
            )
        }
    };
    let mut archive = match ZipArchive::new(zip_file) {
        Ok(a) => a,
        Err(e) => {
            return failure(
            &dir,
                "备份校验失败，原文件已保留",
                format!("ZIP 结构损坏：{e}"),
                &zip_path,
                &hint_dir,
            )
        }
    };
    let mut verify_buf = Vec::new();
    for entry in &entries {
        let mut zf = match archive.by_name(&entry.zip_name) {
            Ok(f) => f,
            Err(_) => {
                return failure(
                    &dir,
                    "备份校验失败，原文件已保留",
                    format!("ZIP 中缺少条目 {}。", entry.zip_name),
                    &zip_path,
                    &hint_dir,
                )
            }
        };
        verify_buf.clear();
        if let Err(e) = zf.read_to_end(&mut verify_buf) {
            return failure(
            &dir,
                "备份校验失败，原文件已保留",
                format!("读取条目 {} 失败：{e}", entry.zip_name),
                &zip_path,
                &hint_dir,
            );
        }
        let crc = crc32fast::hash(&verify_buf);
        if crc != entry.crc || verify_buf.len() as u64 != entry.size {
            return failure(
            &dir,
                "备份校验失败，原文件已保留",
                format!("条目 {} 的 CRC 不一致。", entry.zip_name),
                &zip_path,
                &hint_dir,
            );
        }
    }
    let zip_entries = entries.len() as u64;

    // ---- 校验源文件未被改动 ----
    for entry in &entries {
        if entry.reg_key.is_some() {
            continue;
        }
        let current = std::fs::metadata(long_path(&entry.source)).map(|m| m.len()).unwrap_or(0);
        if current != entry.size {
            return failure(
            &dir,
                "备份校验失败，原文件已保留",
                format!("源文件 {} 在备份期间发生变化。", entry.source.display()),
                &zip_path,
                &hint_dir,
            );
        }
    }

    // ---- 清理 ----
    let mut cleaned_files = 0u64;
    let mut freed_bytes = 0u64;
    let mut cleaned_items = 0usize;
    let mut ordered: Vec<&crate::model::CleanItem> = req.items.iter().collect();
    ordered.sort_by_key(|i| match i.kind.as_str() {
        "file" => 0,
        "reg" => 1,
        _ => 2,
    });
    ordered.sort_by_key(|i| std::cmp::Reverse(i.path.len()));
    for item in ordered {
        if item.kind == "reg" {
            if let Some(key) = reg_key_from_path(&item.path) {
                if let Err(e) = delete_reg(&key) {
                    return failure(&dir, "清理未完成", e, &zip_path, &hint_dir);
                }
                cleaned_items += 1;
            }
            continue;
        }
        let path = PathBuf::from(&item.path);
        let target = long_path(&path);
        let result = if path.is_dir() {
            std::fs::remove_dir_all(&target)
        } else {
            std::fs::remove_file(&target)
        };
        if let Err(e) = result {
            return failure(
            &dir,
                "清理未完成",
                format!("无法删除 {}：{e}。备份 ZIP 已保留。", path.display()),
                &zip_path,
                &hint_dir,
            );
        }
        cleaned_items += 1;
    }
    for entry in &entries {
        if entry.reg_key.is_none() {
            cleaned_files += 1;
            freed_bytes += entry.size;
        }
    }

    CleanResult {
        ok: true,
        cleaned_items,
        cleaned_files,
        freed_bytes,
        zip_name: req.zip_name.clone(),
        zip_path: zip_path.to_string_lossy().to_string(),
        zip_size: std::fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0),
        zip_entries,
        backup_dir: dir.to_string_lossy().to_string(),
        read_only_count: req.read_only_count,
        unselected_count: req.unselected_count,
        failure: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CleanItem;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ai-cleaner-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn backs_up_verifies_then_deletes() {
        let root = temp_dir("ok");
        let data = root.join("sessions");
        std::fs::create_dir_all(data.join("2026")).unwrap();
        std::fs::write(data.join("2026").join("a.jsonl"), b"{\"hello\":\"world\"}").unwrap();
        std::fs::write(data.join("config.toml"), b"model = \"x\"\n").unwrap();
        let backups = root.join("backups");

        let req = CleanRequest {
            app_name: "Codex".into(),
            zip_name: "Codex-test.zip".into(),
            items: vec![
                CleanItem { kind: "dir".into(), path: data.to_string_lossy().to_string() },
                CleanItem { kind: "file".into(), path: data.join("config.toml").to_string_lossy().to_string() },
            ],
            read_only_count: 4,
            unselected_count: 1,
        };

        let res = run_in(&backups, &req);
        assert!(res.ok, "expected success, got {:?}", res.failure);
        assert_eq!(res.cleaned_items, 2);
        assert_eq!(res.cleaned_files, 2);
        assert!(res.freed_bytes > 0);
        assert!(!data.exists(), "source directory should be removed");

        let zip = backups.join("Codex-test.zip");
        assert!(zip.exists());
        let mut archive = ZipArchive::new(File::open(&zip).unwrap()).unwrap();
        let mut names: Vec<String> = (0..archive.len()).map(|i| archive.by_index(i).unwrap().name().to_string()).collect();
        names.sort();
        assert!(names.contains(&"manifest.json".to_string()));
        assert!(names.iter().any(|n| n.ends_with("sessions/2026/a.jsonl")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_originals_when_nothing_to_back_up() {
        let root = temp_dir("empty");
        let backups = root.join("backups");
        let req = CleanRequest {
            app_name: "Codex".into(),
            zip_name: "Codex-empty.zip".into(),
            items: vec![CleanItem { kind: "dir".into(), path: root.join("missing").to_string_lossy().to_string() }],
            read_only_count: 0,
            unselected_count: 0,
        };
        let res = run_in(&backups, &req);
        assert!(!res.ok);
        assert!(res.failure.is_some());
        assert_eq!(res.cleaned_files, 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
