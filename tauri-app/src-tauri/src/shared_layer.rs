//! Cross-Agent shared layer diagnostics & lossless deduplication:
//! - Dangling symlinks inside Agent skill/plugin directories
//! - Byte-identical duplicate skill copies across ~/.agents / ~/.claude / ~/.codex / ~/.gemini / ~/.cursor
//! - Dead absolute filesystem paths referenced by Hooks / MCP Server config files
use crate::util::home_dir;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DanglingLink {
    pub agent: String,
    pub name: String,
    pub path: String,
    pub target: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateSkill {
    pub skill_name: String,
    pub duplicate_agent: String,
    pub duplicate_path: String,
    pub canonical_agent: String,
    pub canonical_path: String,
    pub reclaimable_bytes: u64,
    pub digest_short: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeadConfigRef {
    pub config_agent: String,
    pub config_path: String,
    pub key_hint: String,
    pub missing_path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedLayerReport {
    pub scanned_roots: usize,
    pub total_skills: usize,
    pub dangling_links: Vec<DanglingLink>,
    pub duplicate_skills: Vec<DuplicateSkill>,
    pub dead_config_refs: Vec<DeadConfigRef>,
    pub reclaimable_bytes: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedFixReport {
    pub fixed: usize,
    pub freed_bytes: u64,
    pub details: Vec<String>,
    pub failed: Vec<String>,
}

fn shared_skill_roots(home: &Path) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("Shared (.agents)", home.join(".agents/skills")),
        ("Claude Code", home.join(".claude/skills")),
        ("Codex", home.join(".codex/skills")),
        ("Antigravity", home.join(".gemini/antigravity/skills")),
        ("Gemini CLI", home.join(".gemini/skills")),
        ("Cursor", home.join(".cursor/skills")),
        ("OpenClaw", home.join(".openclaw/skills")),
        ("OpenCode", home.join(".opencode/skills")),
        ("Hermes", home.join(".hermes/skills")),
    ]
}

fn shared_config_files(home: &Path) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("Claude Code", home.join(".claude/settings.json")),
        ("Claude Code", home.join(".claude.json")),
        ("Codex", home.join(".codex/hooks.json")),
        ("Codex", home.join(".codex/config.toml")),
        (
            "Gemini / Antigravity",
            home.join(".gemini/config/hooks.json"),
        ),
        (
            "Antigravity MCP",
            home.join(".gemini/antigravity/mcp_config.json"),
        ),
        ("Cursor MCP", home.join(".cursor/mcp.json")),
    ]
}

fn hash_skill_dir(dir: &Path) -> Option<(String, u64)> {
    if dir.join(".git").exists() {
        return None;
    }
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else {
            return None;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let fname = entry.file_name();
            let fname_str = fname.to_string_lossy();
            if fname_str == ".DS_Store" || fname_str == "__pycache__" || fname_str == ".git" {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else {
                return None;
            };
            if meta.file_type().is_symlink() {
                return None;
            }
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                if meta.len() > 20 * 1024 * 1024 {
                    return None;
                }
                files.push((p, meta.len()));
            }
            if files.len() > 1000 {
                return None;
            }
        }
    }
    if files.is_empty() {
        return None;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut hasher = Sha256::new();
    let mut total_bytes = 0u64;
    let mut buf = [0u8; 8192];
    for (file_path, size) in files {
        let rel = file_path.strip_prefix(dir).ok()?;
        hasher.update(rel.to_string_lossy().replace('\\', "/").as_bytes());
        hasher.update([0u8]);
        let mut f = fs::File::open(&file_path).ok()?;
        loop {
            let n = f.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        hasher.update([0xffu8]);
        total_bytes = total_bytes.saturating_add(size);
    }
    Some((crate::util::hex(&hasher.finalize()), total_bytes))
}

fn looks_like_local_abs_path(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > 400 || trimmed.contains('\n') {
        return None;
    }
    // Skip URLs, env-var templates, or glob patterns
    if trimmed.contains("://")
        || trimmed.contains("${")
        || trimmed.contains('$')
        || trimmed.contains('*')
        || trimmed.contains('?')
    {
        return None;
    }
    let candidate = if trimmed.starts_with('/') {
        // Skip colon-separated PATH lists like "/Users/a:/Applications/b"
        if trimmed.contains(':') {
            return None;
        }
        // Only check plausible user/app executable/script paths, not API endpoints like "/v1/..."
        let prefixes = [
            "/Users/",
            "/home/",
            "/Applications/",
            "/opt/",
            "/usr/local/",
            "/Library/",
            "/var/",
            "/private/",
            "/tmp/",
        ];
        if !prefixes.iter().any(|p| trimmed.starts_with(p)) {
            return None;
        }
        let unquoted = trimmed.trim_matches(|c| c == '"' || c == '\'');
        // If the full path (possibly containing spaces like "Application Support") exists, it's valid.
        if Path::new(unquoted).exists() || fs::symlink_metadata(unquoted).is_ok() {
            return None;
        }
        // If it looks like "<path> --flag ...", strip the CLI arguments while preserving spaces inside paths
        let path_only = if let Some(idx) = unquoted.find(" -") {
            unquoted[..idx].trim_end()
        } else {
            unquoted
        };
        path_only.to_string()
    } else if trimmed.len() >= 4
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
        && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/')
    {
        // Never report a Windows PATH list or a command's arguments as a missing file.
        if trimmed.contains(';') || trimmed[2..].contains(':') {
            return None;
        }
        if Path::new(trimmed).exists() || fs::symlink_metadata(trimmed).is_ok() {
            return None;
        }
        trimmed
            .split_once(" -")
            .map_or(trimmed, |(p, _)| p.trim_end())
            .to_string()
    } else {
        return None;
    };

    if candidate.len() < 8 {
        return None;
    }
    Some(candidate)
}

fn collect_json_dead_refs(
    val: &Value,
    key_hint: &str,
    agent: &str,
    config_path: &Path,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<DeadConfigRef>,
) {
    match val {
        Value::String(s) => {
            if let Some(path_str) = looks_like_local_abs_path(s) {
                let p = Path::new(&path_str);
                if !p.exists() && fs::symlink_metadata(p).is_err() {
                    let dedup = format!("{}|{}", config_path.display(), path_str);
                    if seen.insert(dedup) {
                        out.push(DeadConfigRef {
                            config_agent: agent.into(),
                            config_path: config_path.to_string_lossy().into_owned(),
                            key_hint: key_hint.to_string(),
                            missing_path: path_str,
                        });
                    }
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_json_dead_refs(item, key_hint, agent, config_path, seen, out);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                let next_hint = if key_hint.is_empty() {
                    k.clone()
                } else {
                    format!("{key_hint}.{k}")
                };
                collect_json_dead_refs(v, &next_hint, agent, config_path, seen, out);
            }
        }
        _ => {}
    }
}

fn scan_config_dead_refs(
    agent: &str,
    config_path: &Path,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<DeadConfigRef>,
) {
    if !config_path.is_file() {
        return;
    }
    let Ok(raw) = fs::read_to_string(config_path) else {
        return;
    };
    if config_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            collect_json_dead_refs(&val, "", agent, config_path, seen, out);
        }
    } else {
        // Lightweight TOML quoted string scanner for command / path values
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('#') || !trimmed.contains('=') {
                continue;
            }
            let Some((k, rest)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k.trim();
            for chunk in rest.split('"').skip(1).step_by(2) {
                if let Some(path_str) = looks_like_local_abs_path(chunk) {
                    let p = Path::new(&path_str);
                    if !p.exists() && fs::symlink_metadata(p).is_err() {
                        let dedup = format!("{}|{}", config_path.display(), path_str);
                        if seen.insert(dedup) {
                            out.push(DeadConfigRef {
                                config_agent: agent.into(),
                                config_path: config_path.to_string_lossy().into_owned(),
                                key_hint: key.to_string(),
                                missing_path: path_str,
                            });
                        }
                    }
                }
            }
        }
    }
}

pub fn scan_shared_layer_in(home: &Path) -> SharedLayerReport {
    let started = Instant::now();
    let roots = shared_skill_roots(home);
    let mut scanned_roots = 0usize;
    let mut total_skills = 0usize;
    let mut dangling_links = Vec::new();
    // digest -> Vec<(priority_idx, agent, skill_name, path, bytes)>
    type SkillCopy = (usize, String, String, PathBuf, u64);
    let mut skill_hashes: BTreeMap<String, Vec<SkillCopy>> = BTreeMap::new();

    for (priority, (agent, root)) in roots.iter().enumerate() {
        if !root.is_dir() {
            continue;
        }
        scanned_roots += 1;
        let Ok(rd) = fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                total_skills += 1;
                if !p.exists() {
                    let target = fs::read_link(&p)
                        .map(|t| t.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    dangling_links.push(DanglingLink {
                        agent: (*agent).into(),
                        name,
                        path: p.to_string_lossy().into_owned(),
                        target,
                    });
                }
                continue;
            }
            if meta.is_dir() {
                total_skills += 1;
                if let Some((digest, bytes)) = hash_skill_dir(&p) {
                    skill_hashes.entry(digest).or_default().push((
                        priority,
                        (*agent).into(),
                        name,
                        p,
                        bytes,
                    ));
                }
            }
        }
    }

    let mut duplicate_skills = Vec::new();
    let mut reclaimable_bytes = 0u64;
    for (digest, mut instances) in skill_hashes {
        if instances.len() < 2 {
            continue;
        }
        instances.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.3.cmp(&b.3)));
        let canonical = &instances[0];
        let short: String = digest.chars().take(10).collect();
        for dup in &instances[1..] {
            reclaimable_bytes = reclaimable_bytes.saturating_add(dup.4);
            duplicate_skills.push(DuplicateSkill {
                skill_name: dup.2.clone(),
                duplicate_agent: dup.1.clone(),
                duplicate_path: dup.3.to_string_lossy().into_owned(),
                canonical_agent: canonical.1.clone(),
                canonical_path: canonical.3.to_string_lossy().into_owned(),
                reclaimable_bytes: dup.4,
                digest_short: short.clone(),
            });
        }
    }
    duplicate_skills.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| a.skill_name.cmp(&b.skill_name))
    });

    let mut dead_config_refs = Vec::new();
    let mut seen_refs = BTreeSet::new();
    for (agent, cfg_path) in shared_config_files(home) {
        scan_config_dead_refs(agent, &cfg_path, &mut seen_refs, &mut dead_config_refs);
    }

    SharedLayerReport {
        scanned_roots,
        total_skills,
        dangling_links,
        duplicate_skills,
        dead_config_refs,
        reclaimable_bytes,
        duration_ms: started.elapsed().as_millis() as u64,
    }
}

pub fn scan_shared_layer() -> SharedLayerReport {
    scan_shared_layer_in(&home_dir())
}

fn is_direct_child_of_skill_roots(path: &Path, home: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let Ok(canon_parent) = fs::canonicalize(parent) else {
        return false;
    };
    shared_skill_roots(home)
        .into_iter()
        .filter_map(|(_, r)| fs::canonicalize(r).ok())
        .any(|r| r == canon_parent)
}

pub fn clean_dangling_symlinks_in(
    home: &Path,
    paths: &[String],
) -> Result<SharedFixReport, String> {
    if paths.is_empty() {
        return Err("没有需要清理的失效软链。".into());
    }
    let mut fixed = 0usize;
    let mut details = Vec::new();
    let mut failed = Vec::new();
    for raw in paths {
        let p = Path::new(raw);
        if !is_direct_child_of_skill_roots(p, home) {
            failed.push(format!("路径不在已核验 Agent 技能目录内：{raw}"));
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(p) else {
            continue;
        };
        if !meta.file_type().is_symlink() || p.exists() {
            failed.push(format!("已非失效软链，已跳过：{raw}"));
            continue;
        }
        match fs::remove_file(p) {
            Ok(()) => {
                fixed += 1;
                details.push(raw.clone());
            }
            Err(err) => failed.push(format!("{raw}：{err}")),
        }
    }
    Ok(SharedFixReport {
        fixed,
        freed_bytes: 0,
        details,
        failed,
    })
}

pub fn clean_dangling_symlinks(paths: &[String]) -> Result<SharedFixReport, String> {
    clean_dangling_symlinks_in(&home_dir(), paths)
}

#[cfg(unix)]
pub fn deduplicate_skill_copy_in(
    home: &Path,
    duplicate_path: &str,
    canonical_path: &str,
) -> Result<SharedFixReport, String> {
    let dup = Path::new(duplicate_path);
    let canon = Path::new(canonical_path);
    if dup == canon {
        return Err("副本路径与源路径相同。".into());
    }
    if !is_direct_child_of_skill_roots(dup, home) || !is_direct_child_of_skill_roots(canon, home) {
        return Err("路径不在已核验 Agent 技能目录内，已拒绝操作。".into());
    }
    let dup_meta = fs::symlink_metadata(dup).map_err(|e| format!("无法读取副本：{e}"))?;
    let canon_meta = fs::symlink_metadata(canon).map_err(|e| format!("无法读取源目录：{e}"))?;
    if dup_meta.file_type().is_symlink() || !dup_meta.is_dir() || !canon_meta.is_dir() {
        return Err("仅支持对两个真实目录执行无损去重。".into());
    }
    let Some((dup_hash, dup_bytes)) = hash_skill_dir(dup) else {
        return Err("副本包含受保护内容或链接，已跳过。".into());
    };
    let Some((canon_hash, _)) = hash_skill_dir(canon) else {
        return Err("源目录包含受保护内容或链接，已跳过。".into());
    };
    if dup_hash != canon_hash {
        return Err("文件内容已变化（SHA-256 不再一致），已拒绝去重以防丢失改动。".into());
    }
    fs::remove_dir_all(dup).map_err(|e| format!("移除重复副本失败：{e}"))?;
    std::os::unix::fs::symlink(canon, dup).map_err(|e| format!("创建软链失败：{e}"))?;
    Ok(SharedFixReport {
        fixed: 1,
        freed_bytes: dup_bytes,
        details: vec![format!("{} -> {}", duplicate_path, canonical_path)],
        failed: Vec::new(),
    })
}

#[cfg(not(unix))]
pub fn deduplicate_skill_copy_in(
    _home: &Path,
    _duplicate_path: &str,
    _canonical_path: &str,
) -> Result<SharedFixReport, String> {
    Err("Windows 下创建目录符号链接需管理员权限，请手动清理重复副本。".into())
}

pub fn deduplicate_skill_copy(
    duplicate_path: &str,
    canonical_path: &str,
) -> Result<SharedFixReport, String> {
    deduplicate_skill_copy_in(&home_dir(), duplicate_path, canonical_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Fixture;

    #[test]
    fn detects_duplicates_dead_refs_and_dangling_links() {
        let fixture = Fixture::new();
        let home = &fixture.path;

        let shared_skill = home.join(".agents/skills/demo-skill");
        let codex_copy = home.join(".codex/skills/demo-skill");
        fs::create_dir_all(&shared_skill).unwrap();
        fs::create_dir_all(&codex_copy).unwrap();
        fs::write(shared_skill.join("SKILL.md"), b"# Demo\nidentical").unwrap();
        fs::write(codex_copy.join("SKILL.md"), b"# Demo\nidentical").unwrap();

        #[cfg(unix)]
        {
            let broken = home.join(".claude/skills/broken-link");
            fs::create_dir_all(broken.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(home.join("nonexistent-target"), &broken).unwrap();
        }

        let hooks = home.join(".codex/hooks.json");
        let existing_spaced = home.join("Library/Application Support/Existing App/run.sh");
        fs::create_dir_all(existing_spaced.parent().unwrap()).unwrap();
        fs::write(&existing_spaced, b"#!/bin/sh\n").unwrap();
        fs::write(
            &hooks,
            serde_json::to_vec(&serde_json::json!({"hooks": [
                {"command": format!("{} --run", home.join("gone-app/bin/hook.sh").display())},
                {"command": existing_spaced},
                {"command": format!("{} --check", existing_spaced.display())},
                {"env": std::env::join_paths([home.as_path(), existing_spaced.as_path()]).unwrap().to_string_lossy()}
            ]})).unwrap(),
        )
        .unwrap();

        let report = scan_shared_layer_in(home);
        assert_eq!(report.duplicate_skills.len(), 1);
        assert_eq!(
            report.duplicate_skills[0].canonical_agent,
            "Shared (.agents)"
        );
        assert_eq!(report.duplicate_skills[0].duplicate_agent, "Codex");
        assert_eq!(report.dead_config_refs.len(), 1);
        assert_eq!(
            Path::new(&report.dead_config_refs[0].missing_path),
            home.join("gone-app/bin/hook.sh")
        );

        #[cfg(unix)]
        {
            assert_eq!(report.dangling_links.len(), 1);
            let link_fix =
                clean_dangling_symlinks_in(home, &[report.dangling_links[0].path.clone()]).unwrap();
            assert_eq!(link_fix.fixed, 1);

            let dedup = deduplicate_skill_copy_in(
                home,
                &report.duplicate_skills[0].duplicate_path,
                &report.duplicate_skills[0].canonical_path,
            )
            .unwrap();
            assert_eq!(dedup.fixed, 1);
            assert!(fs::symlink_metadata(&codex_copy)
                .unwrap()
                .file_type()
                .is_symlink());
            assert_eq!(
                fs::read(codex_copy.join("SKILL.md")).unwrap(),
                b"# Demo\nidentical"
            );
        }
    }
}
