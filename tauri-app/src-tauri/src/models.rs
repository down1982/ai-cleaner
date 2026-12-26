//! Local LLM model weight discovery & safe direct release (Ollama, LM Studio, HuggingFace, Jan, AnythingLLM, ModelScope).
//! Model weights are typically 2–200 GB and reproducible from registries, so they are released directly
//! without creating massive ZIP archives, while strictly validating every path stays inside verified model roots.
use crate::util::home_dir;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelEntry {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub quantization: String,
    pub size_bytes: u64,
    pub modified_ts: u64,
    pub path: String,
    pub extra_paths: Vec<String>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelScanReport {
    pub total_models: usize,
    pub total_bytes: u64,
    pub providers: BTreeMap<String, u64>,
    pub models: Vec<LocalModelEntry>,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDeleteReport {
    pub deleted_models: usize,
    pub freed_bytes: u64,
    pub deleted_paths: Vec<String>,
    pub failed: Vec<String>,
}

fn dir_size_and_mtime(path: &Path) -> (u64, u64) {
    let mut total = 0u64;
    let mut latest = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut visited = 0usize;
    while let Some(cur) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&cur) else {
            continue;
        };
        if let Ok(m) = meta.modified() {
            if let Ok(d) = m.duration_since(UNIX_EPOCH) {
                latest = latest.max(d.as_secs());
            }
        }
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            total = total.saturating_add(meta.len());
            continue;
        }
        if meta.is_dir() {
            let Ok(rd) = fs::read_dir(&cur) else {
                continue;
            };
            for entry in rd.flatten() {
                visited += 1;
                if visited > 25_000 {
                    return (total, latest);
                }
                stack.push(entry.path());
            }
        }
    }
    (total, latest)
}

fn file_mtime(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn guess_quantization(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    for token in [
        "IQ1_S", "IQ2_XXS", "IQ2_XS", "IQ2_S", "IQ2_M", "IQ3_XXS", "IQ3_XS", "IQ3_S", "IQ3_M",
        "IQ4_XS", "IQ4_NL", "Q2_K", "Q3_K_S", "Q3_K_M", "Q3_K_L", "Q4_0", "Q4_1", "Q4_K_S",
        "Q4_K_M", "Q5_0", "Q5_1", "Q5_K_S", "Q5_K_M", "Q6_K", "Q8_0", "FP16", "BF16", "FP32",
        "F16", "F32", "4BIT", "6BIT", "8BIT", "INT4", "INT8", "AWQ", "GPTQ", "MLX",
    ] {
        if upper.contains(token) {
            return token.to_string();
        }
    }
    String::new()
}

fn digest_to_blob_name(digest: &str) -> Option<String> {
    let clean = digest.trim();
    if let Some(hex) = clean.strip_prefix("sha256:") {
        if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(format!("sha256-{hex}"));
        }
    }
    None
}

fn scan_ollama_root(root: &Path, out: &mut Vec<LocalModelEntry>) {
    let manifests_root = root.join("manifests");
    let blobs_root = root.join("blobs");
    if !manifests_root.is_dir() {
        return;
    }

    // Collect every manifest file and which blob digests each manifest references
    let mut manifest_entries: Vec<(PathBuf, String, Vec<String>, u64)> = Vec::new();
    let mut blob_ref_counts: BTreeMap<String, usize> = BTreeMap::new();

    let mut stack = vec![manifests_root.clone()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(p);
                continue;
            }
            if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
                continue;
            }
            let Ok(rel) = p.strip_prefix(&manifests_root) else {
                continue;
            };
            let parts: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            if parts.len() < 2 {
                continue;
            }
            let tag = parts.last().cloned().unwrap_or_default();
            let model_name = if parts.len() >= 4 && parts[1] == "library" {
                format!("{}:{tag}", parts[2])
            } else if parts.len() >= 3 {
                format!("{}:{tag}", parts[1..parts.len() - 1].join("/"))
            } else {
                format!("{}:{tag}", parts[0])
            };

            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let mut digests = BTreeSet::new();
            if let Some(d) = val
                .get("config")
                .and_then(|c| c.get("digest"))
                .and_then(Value::as_str)
            {
                if let Some(b) = digest_to_blob_name(d) {
                    digests.insert(b);
                }
            }
            if let Some(layers) = val.get("layers").and_then(Value::as_array) {
                for layer in layers {
                    if let Some(d) = layer.get("digest").and_then(Value::as_str) {
                        if let Some(b) = digest_to_blob_name(d) {
                            digests.insert(b);
                        }
                    }
                }
            }
            let digest_list: Vec<String> = digests.into_iter().collect();
            for b in &digest_list {
                *blob_ref_counts.entry(b.clone()).or_insert(0) += 1;
            }
            manifest_entries.push((p, model_name, digest_list, file_mtime(&meta)));
        }
    }

    for (manifest_path, model_name, digests, mtime) in manifest_entries {
        let mut total_bytes = 0u64;
        let mut unique_blobs = Vec::new();
        let mut shared_blobs = 0usize;
        for blob_name in &digests {
            let blob_path = blobs_root.join(blob_name);
            let Ok(bmeta) = fs::symlink_metadata(&blob_path) else {
                continue;
            };
            if bmeta.is_file() && !bmeta.file_type().is_symlink() {
                total_bytes = total_bytes.saturating_add(bmeta.len());
                if blob_ref_counts.get(blob_name).copied().unwrap_or(0) <= 1 {
                    unique_blobs.push(blob_path.to_string_lossy().into_owned());
                } else {
                    shared_blobs += 1;
                }
            }
        }
        let detail = if shared_blobs > 0 {
            format!(
                "含 {} 个独占权重层，{} 个共享层（删除时保留共享层）",
                unique_blobs.len(),
                shared_blobs
            )
        } else {
            format!("含 {} 个权重 blob", unique_blobs.len())
        };
        out.push(LocalModelEntry {
            id: String::new(),
            provider: "Ollama".into(),
            quantization: guess_quantization(&model_name),
            name: model_name,
            size_bytes: total_bytes,
            modified_ts: mtime,
            path: manifest_path.to_string_lossy().into_owned(),
            extra_paths: unique_blobs,
            detail,
        });
    }
}

fn scan_hf_hub_root(hub_dir: &Path, provider: &str, out: &mut Vec<LocalModelEntry>) {
    let Ok(rd) = fs::read_dir(hub_dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(stripped) = fname.strip_prefix("models--") else {
            continue;
        };
        let display_name = stripped.replace("--", "/");
        let (size, mtime) = dir_size_and_mtime(&p);
        if size == 0 {
            continue;
        }
        out.push(LocalModelEntry {
            id: String::new(),
            provider: provider.into(),
            quantization: guess_quantization(&display_name),
            name: display_name,
            size_bytes: size,
            modified_ts: mtime,
            path: p.to_string_lossy().into_owned(),
            extra_paths: Vec::new(),
            detail: "HuggingFace Hub 缓存目录".into(),
        });
    }
}

fn scan_gguf_tree(root: &Path, provider: &str, out: &mut Vec<LocalModelEntry>) {
    if !root.is_dir() {
        return;
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((cur, depth)) = stack.pop() {
        if depth > 5 {
            continue;
        }
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        let mut safetensors_bytes = 0u64;
        let mut safetensors_count = 0usize;
        let mut latest_mtime = 0u64;
        let mut subdirs = Vec::new();
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if !p.join(".git").exists() {
                    subdirs.push(p);
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let mt = file_mtime(&meta);
            if matches!(ext.as_str(), "gguf" | "bin" | "mlx") && meta.len() >= 10 * 1024 * 1024 {
                let rel = p
                    .strip_prefix(root)
                    .map(|r| r.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| p.to_string_lossy().into_owned());
                out.push(LocalModelEntry {
                    id: String::new(),
                    provider: provider.into(),
                    quantization: guess_quantization(&rel),
                    name: rel,
                    size_bytes: meta.len(),
                    modified_ts: mt,
                    path: p.to_string_lossy().into_owned(),
                    extra_paths: Vec::new(),
                    detail: format!("{provider} 本地权重文件"),
                });
            } else if ext == "safetensors" {
                safetensors_bytes = safetensors_bytes.saturating_add(meta.len());
                safetensors_count += 1;
                latest_mtime = latest_mtime.max(mt);
            }
        }
        if safetensors_count > 0 && safetensors_bytes >= 10 * 1024 * 1024 && cur != root {
            let rel = cur
                .strip_prefix(root)
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_else(|_| cur.to_string_lossy().into_owned());
            let (full_size, full_mtime) = dir_size_and_mtime(&cur);
            out.push(LocalModelEntry {
                id: String::new(),
                provider: provider.into(),
                quantization: guess_quantization(&rel),
                name: rel,
                size_bytes: full_size.max(safetensors_bytes),
                modified_ts: full_mtime.max(latest_mtime),
                path: cur.to_string_lossy().into_owned(),
                extra_paths: Vec::new(),
                detail: format!("{provider} Safetensors 模型目录（{safetensors_count} 个分片）"),
            });
        } else {
            for sub in subdirs {
                stack.push((sub, depth + 1));
            }
        }
    }
}

pub fn discover_model_roots(home: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut roots = Vec::new();
    if let Some(custom) = std::env::var_os("OLLAMA_MODELS").filter(|v| !v.is_empty()) {
        roots.push(("Ollama", PathBuf::from(custom)));
    }
    roots.push(("Ollama", home.join(".ollama/models")));

    if let Some(custom) = std::env::var_os("HF_HUB_CACHE").filter(|v| !v.is_empty()) {
        roots.push(("HuggingFace", PathBuf::from(custom)));
    } else if let Some(custom) = std::env::var_os("HF_HOME").filter(|v| !v.is_empty()) {
        roots.push(("HuggingFace", PathBuf::from(custom).join("hub")));
    }
    roots.push(("HuggingFace", home.join(".cache/huggingface/hub")));

    roots.push(("LM Studio", home.join(".lmstudio/models")));
    roots.push(("LM Studio", home.join(".cache/lm-studio/models")));
    roots.push(("Jan", home.join("jan/models")));
    roots.push(("ModelScope", home.join(".cache/modelscope/hub/models")));

    #[cfg(target_os = "macos")]
    {
        roots.push((
            "Jan",
            home.join("Library/Application Support/Jan/data/models"),
        ));
        roots.push((
            "AnythingLLM",
            home.join("Library/Application Support/anythingllm-desktop/storage/models"),
        ));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = crate::util::env_dir("APPDATA") {
            roots.push(("Jan", appdata.join("Jan").join("data").join("models")));
            roots.push((
                "AnythingLLM",
                appdata
                    .join("anythingllm-desktop")
                    .join("storage")
                    .join("models"),
            ));
        }
    }

    let mut seen = BTreeSet::new();
    roots
        .into_iter()
        .filter(|(_, p)| seen.insert(p.to_string_lossy().to_ascii_lowercase()))
        .collect()
}

pub fn scan_local_models_in(home: &Path) -> ModelScanReport {
    let started = Instant::now();
    let roots = discover_model_roots(home);
    let mut models = Vec::new();

    for (provider, root) in roots {
        if !root.is_dir() {
            continue;
        }
        match provider {
            "Ollama" => scan_ollama_root(&root, &mut models),
            "HuggingFace" => scan_hf_hub_root(&root, provider, &mut models),
            _ => scan_gguf_tree(&root, provider, &mut models),
        }
    }

    models.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.provider.cmp(&b.provider))
            .then_with(|| a.name.cmp(&b.name))
    });
    for (idx, model) in models.iter_mut().enumerate() {
        model.id = format!("model-{idx}");
    }

    let mut providers: BTreeMap<String, u64> = BTreeMap::new();
    let mut total_bytes = 0u64;
    for m in &models {
        total_bytes = total_bytes.saturating_add(m.size_bytes);
        *providers.entry(m.provider.clone()).or_insert(0) += m.size_bytes;
    }

    ModelScanReport {
        total_models: models.len(),
        total_bytes,
        providers,
        models,
        duration_ms: started.elapsed().as_millis() as u64,
    }
}

pub fn scan_local_models() -> ModelScanReport {
    scan_local_models_in(&home_dir())
}

fn is_under_verified_root(target: &Path, roots: &[PathBuf]) -> bool {
    let Ok(canon_target) = fs::canonicalize(target) else {
        return false;
    };
    for root in roots {
        if let Ok(canon_root) = fs::canonicalize(root) {
            if canon_target.starts_with(&canon_root) && canon_target != canon_root {
                return true;
            }
        }
    }
    false
}

/// Safely release selected local model weights directly (verifying every path belongs to a known model root
/// and is never a symlink or git repository).
pub fn delete_local_models_in(
    home: &Path,
    target_paths: &[String],
) -> Result<ModelDeleteReport, String> {
    if target_paths.is_empty() {
        return Err("请至少选择一个本地模型。".into());
    }
    let current = scan_local_models_in(home);
    let wanted: BTreeSet<&str> = target_paths.iter().map(String::as_str).collect();
    let matched: Vec<&LocalModelEntry> = current
        .models
        .iter()
        .filter(|m| wanted.contains(m.path.as_str()))
        .collect();
    if matched.is_empty() {
        return Err("未找到匹配的本地模型，请重新扫描。".into());
    }

    let allowed_roots: Vec<PathBuf> = discover_model_roots(home)
        .into_iter()
        .map(|(_, p)| p)
        .filter(|p| p.is_dir())
        .collect();

    let mut deleted_models = 0usize;
    let mut freed_bytes = 0u64;
    let mut deleted_paths = Vec::new();
    let mut failed = Vec::new();

    for model in matched {
        let mut model_paths = vec![PathBuf::from(&model.path)];
        for extra in &model.extra_paths {
            model_paths.push(PathBuf::from(extra));
        }

        let mut ok_all = true;
        for path in model_paths {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                failed.push(format!("跳过符号链接：{}", path.display()));
                ok_all = false;
                continue;
            }
            if !is_under_verified_root(&path, &allowed_roots) {
                failed.push(format!("路径不在已核验模型目录内：{}", path.display()));
                ok_all = false;
                continue;
            }
            if meta.is_dir() && path.join(".git").exists() {
                failed.push(format!("跳过受保护 Git 仓库：{}", path.display()));
                ok_all = false;
                continue;
            }
            let res = if meta.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            match res {
                Ok(()) => deleted_paths.push(path.to_string_lossy().into_owned()),
                Err(err) => {
                    failed.push(format!("{}：{err}", path.display()));
                    ok_all = false;
                }
            }
        }
        if ok_all {
            deleted_models += 1;
            freed_bytes = freed_bytes.saturating_add(model.size_bytes);
        }
    }

    let _ = SystemTime::now();
    Ok(ModelDeleteReport {
        deleted_models,
        freed_bytes,
        deleted_paths,
        failed,
    })
}

pub fn delete_local_models(target_paths: &[String]) -> Result<ModelDeleteReport, String> {
    delete_local_models_in(&home_dir(), target_paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Fixture;
    use serde_json::json;

    #[test]
    fn scans_and_deletes_ollama_and_hf_models_preserving_shared_blobs() {
        let fixture = Fixture::new();
        let home = &fixture.path;

        // 1. Ollama two models sharing one blob + one unique blob each
        let blobs = home.join(".ollama/models/blobs");
        let manifests = home.join(".ollama/models/manifests/registry.ollama.ai/library");
        fs::create_dir_all(&blobs).unwrap();
        fs::create_dir_all(manifests.join("qwen2.5")).unwrap();
        fs::create_dir_all(manifests.join("llama3")).unwrap();

        let shared_hex = "a".repeat(64);
        let qwen_hex = "b".repeat(64);
        let llama_hex = "c".repeat(64);
        fs::write(blobs.join(format!("sha256-{shared_hex}")), vec![1u8; 1024]).unwrap();
        fs::write(blobs.join(format!("sha256-{qwen_hex}")), vec![2u8; 4096]).unwrap();
        fs::write(blobs.join(format!("sha256-{llama_hex}")), vec![3u8; 2048]).unwrap();

        let m_qwen = manifests.join("qwen2.5/7b-q4_k_m");
        fs::write(
            &m_qwen,
            serde_json::to_vec(&json!({
                "layers": [
                    {"digest": format!("sha256:{shared_hex}")},
                    {"digest": format!("sha256:{qwen_hex}")}
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        let m_llama = manifests.join("llama3/8b");
        fs::write(
            &m_llama,
            serde_json::to_vec(&json!({
                "layers": [
                    {"digest": format!("sha256:{shared_hex}")},
                    {"digest": format!("sha256:{llama_hex}")}
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        // 2. HuggingFace hub model
        let hf_model = home.join(".cache/huggingface/hub/models--Qwen--Qwen2.5-7B-Instruct-GGUF");
        fs::create_dir_all(&hf_model).unwrap();
        fs::write(hf_model.join("weights.bin"), vec![4u8; 8192]).unwrap();

        let report = scan_local_models_in(home);
        assert_eq!(report.total_models, 3);
        let qwen = report
            .models
            .iter()
            .find(|m| m.name == "qwen2.5:7b-q4_k_m")
            .unwrap();
        assert_eq!(qwen.quantization, "Q4_K_M");
        assert_eq!(qwen.size_bytes, 5120);
        assert_eq!(qwen.extra_paths.len(), 1); // Only unique blob; shared blob protected!

        // Delete qwen2.5: unique blob & manifest deleted, shared blob preserved!
        let del = delete_local_models_in(home, std::slice::from_ref(&qwen.path)).unwrap();
        assert_eq!(del.deleted_models, 1);
        assert!(del.failed.is_empty());
        assert!(!m_qwen.exists());
        assert!(!blobs.join(format!("sha256-{qwen_hex}")).exists());
        assert!(blobs.join(format!("sha256-{shared_hex}")).is_file());
        assert!(m_llama.is_file());
    }
}
