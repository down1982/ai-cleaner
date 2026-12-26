use crate::model::Leftover;
use crate::util::home_dir;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FULL_HASH_BYTES: u64 = 8 * 1024 * 1024;
const PREFIX_SAMPLE_BYTES: usize = 64 * 1024;
const MAX_INDEXED_FILES: usize = 2000;

#[derive(Clone, Debug)]
struct SourceSession {
    provider: &'static str,
    provider_profile: &'static str,
    line_count: usize,
    file_bytes: u64,
}

#[derive(Debug)]
struct SessionFingerprint {
    full_hash: Option<[u8; 32]>,
    prefix_hash: Option<[u8; 32]>,
    session_id: Option<String>,
    line_count: usize,
    file_bytes: u64,
}

type SkillSource = (PathBuf, [u8; 32], &'static str);

/// Read-only cross-tool origin index for AI sessions, skills, and duplicated runtimes.
pub struct OriginIndex {
    by_full_hash: HashMap<[u8; 32], SourceSession>,
    by_session_id: HashMap<String, SourceSession>,
    by_prefix_hash: HashMap<[u8; 32], SourceSession>,
    shared_skills: HashMap<String, Vec<SkillSource>>,
    installed_profiles: BTreeSet<String>,
}

impl OriginIndex {
    /// Build origin fingerprints from the current user's home directories.
    pub fn build(installed_profiles: &BTreeSet<String>) -> Self {
        let home = home_dir();
        let session_sources = [
            (home.join(".codex").join("sessions"), "Codex", "codex"),
            (
                home.join(".claude").join("projects"),
                "Claude Code",
                "claude",
            ),
        ];
        let skill_roots = [
            (
                home.join(".agents").join("skills"),
                "共享技能 (~/.agents/skills)",
            ),
            (
                home.join(".codex").join("skills"),
                "Codex 技能 (~/.codex/skills)",
            ),
        ];
        Self::from_roots(installed_profiles, &session_sources, &skill_roots)
    }

    /// Build origin fingerprints from explicit roots (test-friendly, deterministic).
    pub fn from_roots(
        installed_profiles: &BTreeSet<String>,
        session_sources: &[(PathBuf, &'static str, &'static str)],
        skill_roots: &[(PathBuf, &'static str)],
    ) -> Self {
        let mut index = Self {
            by_full_hash: HashMap::new(),
            by_session_id: HashMap::new(),
            by_prefix_hash: HashMap::new(),
            shared_skills: HashMap::new(),
            installed_profiles: installed_profiles.clone(),
        };

        for (root, provider, profile) in session_sources {
            index.index_session_root(root, provider, profile);
        }
        for (root, label) in skill_roots {
            index.index_skill_root(root, label);
        }
        index
    }

    fn index_session_root(&mut self, root: &Path, provider: &'static str, profile: &'static str) {
        if !root.is_dir() {
            return;
        }
        let mut stack = vec![root.to_path_buf()];
        let mut indexed = 0usize;
        while let Some(dir) = stack.pop() {
            if indexed >= MAX_INDEXED_FILES {
                break;
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                if indexed >= MAX_INDEXED_FILES {
                    break;
                }
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !meta.is_file() || !is_session_file(&path) {
                    continue;
                }
                if let Some(fp) = fingerprint_session_file(&path) {
                    indexed += 1;
                    let src = SourceSession {
                        provider,
                        provider_profile: profile,
                        line_count: fp.line_count,
                        file_bytes: fp.file_bytes,
                    };
                    if let Some(h) = fp.full_hash {
                        self.by_full_hash.entry(h).or_insert_with(|| src.clone());
                    }
                    if let Some(sid) = fp.session_id {
                        self.by_session_id.entry(sid).or_insert_with(|| src.clone());
                    }
                    if let Some(ph) = fp.prefix_hash {
                        self.by_prefix_hash.entry(ph).or_insert(src);
                    }
                }
            }
        }
    }

    fn index_skill_root(&mut self, root: &Path, label: &'static str) {
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink() || !m.is_dir()) {
                continue;
            }
            let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let skill_md = dir.join("SKILL.md");
            if let Some(hash) = hash_small_file(&skill_md) {
                self.shared_skills
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .push((dir.clone(), hash, label));
            }
        }
    }

    /// Annotate each item with at most one mutually exclusive origin marker.
    pub fn annotate(&self, current_profile: Option<&str>, items: &mut [Leftover]) {
        let agents_skills_prefix = home_dir()
            .join(".agents")
            .join("skills")
            .to_string_lossy()
            .into_owned();

        for item in items.iter_mut() {
            let path = Path::new(&item.path);
            let name_lower = item.name_part.to_ascii_lowercase();

            // 1. Orphan residue from an uninstalled injector app (e.g., Orca)
            if let Some((source_name, source_profile)) = detect_orphan_injector(&name_lower) {
                if !self.installed_profiles.contains(source_profile)
                    && current_profile != Some(source_profile)
                {
                    item.lineage_tag = Some("orphan_residue".into());
                    item.lineage_source = Some(source_name.into());
                    item.lineage_detail = Some(format!(
                        "来自已卸载应用 {source_name} 的跨工具残留组件，可放心清理"
                    ));
                    if item.selectable {
                        item.default_selected = true;
                    }
                    continue;
                }
            }

            // 1b. Symlinks (shortcuts) and directories that contain symlinks
            let scan_children = matches!(item.category.as_deref(), Some("skill" | "session"));
            if let Some((target_summary, count, top_level)) = detect_symlinks(path, scan_children) {
                item.lineage_tag = Some("symlink".into());
                item.lineage_source = Some(format!("→ {target_summary}"));
                item.lineage_detail = Some(if top_level {
                    format!("软链接 → {target_summary}（不占空间，清理只解绑链接，不删除源文件）")
                } else {
                    format!("内含 {count} 个软链（指向 {target_summary}）；清理仅解绑链接，不影响目标目录")
                });
                if top_level {
                    item.size = 0;
                }
                item.default_selected = false;
                continue;
            }

            // 2. Copied / modified session files across tools
            if item.kind == "file"
                && item.category.as_deref() == Some("session")
                && is_session_file(path)
            {
                if let Some(fp) = fingerprint_session_file(path) {
                    if let Some(hash) = fp.full_hash {
                        if let Some(src) = self
                            .by_full_hash
                            .get(&hash)
                            .filter(|s| current_profile != Some(s.provider_profile))
                        {
                            item.lineage_tag = Some("copied".into());
                            item.lineage_source = Some(src.provider.into());
                            item.lineage_detail = Some(format!(
                                "拷贝自 {} · 内容与原件完全一致（{} B），可放心释放副本",
                                src.provider, src.file_bytes
                            ));
                            item.default_selected = false;
                            continue;
                        }
                    }

                    let matched_modified = fp
                        .session_id
                        .as_ref()
                        .and_then(|sid| self.by_session_id.get(sid))
                        .or_else(|| {
                            fp.prefix_hash
                                .as_ref()
                                .and_then(|ph| self.by_prefix_hash.get(ph))
                        })
                        .filter(|s| current_profile != Some(s.provider_profile));

                    if let Some(src) = matched_modified {
                        item.lineage_tag = Some("copied_modified".into());
                        item.lineage_source = Some(src.provider.into());
                        item.lineage_detail = Some(format!(
                            "拷贝自 {} · 后续已修改或续写（源 {} 行 → 当前 {} 行）",
                            src.provider, src.line_count, fp.line_count
                        ));
                        item.default_selected = false;
                        continue;
                    }
                }
            }

            // 3. Skill copies of the same skill living in another tool's directory
            if item.kind == "dir"
                && item.category.as_deref() == Some("skill")
                && !item.path.starts_with(&agents_skills_prefix)
            {
                let skill_md = path.join("SKILL.md");
                if let (Some(local_hash), Some(sources)) = (
                    hash_small_file(&skill_md),
                    self.shared_skills.get(&name_lower),
                ) {
                    if let Some((_, shared_hash, label)) =
                        sources.iter().find(|(dir, _, _)| dir.as_path() != path)
                    {
                        if local_hash == *shared_hash {
                            item.lineage_tag = Some("copied".into());
                            item.lineage_source = Some((*label).into());
                            item.lineage_detail = Some(format!("与 {label} 内容完全一致的副本"));
                        } else {
                            item.lineage_tag = Some("copied_modified".into());
                            item.lineage_source = Some((*label).into());
                            item.lineage_detail =
                                Some(format!("衍生自 {label}，拷贝后本机副本内容已修改"));
                        }
                        item.default_selected = false;
                        continue;
                    }
                }
            }

            // 4. Duplicate bundled runtime directories (e.g. OpenBot/provider-runtimes/codex)
            if item.kind == "dir" && item.category.as_deref() == Some("runtime") {
                if let Some((tool_name, tool_profile)) = detect_bundled_runtime(&name_lower) {
                    if self.installed_profiles.contains(tool_profile)
                        && current_profile != Some(tool_profile)
                    {
                        item.lineage_tag = Some("copied".into());
                        item.lineage_source = Some(tool_name.into());
                        item.lineage_detail = Some(format!(
                            "当前应用私自拉取的 {} 运行时副本（本机已独立安装 {}）",
                            tool_name, tool_name
                        ));
                        item.default_selected = false;
                    }
                }
            }
        }
    }
}

fn short_home(path: &Path) -> String {
    let home = home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.to_string_lossy()),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

fn resolve_link(link: &Path, target: PathBuf) -> PathBuf {
    let abs = if target.is_absolute() {
        target
    } else {
        link.parent().unwrap_or(Path::new("/")).join(target)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Returns (target summary, symlink count, is_top_level_symlink).
fn detect_symlinks(path: &Path, scan_children: bool) -> Option<(String, usize, bool)> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() {
        let target = resolve_link(path, fs::read_link(path).ok()?);
        return Some((short_home(&target), 1, true));
    }
    if !scan_children || !meta.is_dir() {
        return None;
    }
    let mut targets = BTreeSet::new();
    let mut count = 0usize;
    for entry in fs::read_dir(path).ok()?.flatten() {
        let child = entry.path();
        let Ok(m) = fs::symlink_metadata(&child) else {
            continue;
        };
        if !m.file_type().is_symlink() {
            continue;
        }
        let Ok(raw) = fs::read_link(&child) else {
            continue;
        };
        let target = resolve_link(&child, raw);
        if target.starts_with(path) {
            continue;
        }
        count += 1;
        let shown = target.parent().map(Path::to_path_buf).unwrap_or(target);
        targets.insert(short_home(&shown));
    }
    if count == 0 {
        return None;
    }
    Some((
        targets.into_iter().collect::<Vec<_>>().join("、"),
        count,
        false,
    ))
}

fn detect_orphan_injector(name_lower: &str) -> Option<(&'static str, &'static str)> {
    if name_lower.contains("orca") {
        return Some(("Orca", "orca"));
    }
    if name_lower.contains("openclaw") {
        return Some(("OpenClaw", "openclaw"));
    }
    None
}

fn detect_bundled_runtime(name_lower: &str) -> Option<(&'static str, &'static str)> {
    match name_lower {
        "codex" => Some(("Codex", "codex")),
        "opencode" => Some(("OpenCode", "opencode")),
        "antigravity" | "antigravity-acp" => Some(("Antigravity", "antigravity")),
        "claude" | "claude-code" => Some(("Claude Code", "claude")),
        _ => None,
    }
}

fn is_session_file(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jsonl" | "ndjson" | "json"
            )
        })
}

fn hash_small_file(path: &Path) -> Option<[u8; 32]> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_FULL_HASH_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    Some(Sha256::digest(&bytes).into())
}

fn fingerprint_session_file(path: &Path) -> Option<SessionFingerprint> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let file_bytes = meta.len();
    let mut file = File::open(path).ok()?;

    if file_bytes <= MAX_FULL_HASH_BYTES {
        let mut buf = Vec::with_capacity(file_bytes as usize);
        file.read_to_end(&mut buf).ok()?;
        let full_hash: [u8; 32] = Sha256::digest(&buf).into();
        let (prefix_hash, session_id, line_count) = extract_text_features(&buf, path);
        return Some(SessionFingerprint {
            full_hash: Some(full_hash),
            prefix_hash,
            session_id,
            line_count,
            file_bytes,
        });
    }

    let mut prefix_buf = vec![0u8; PREFIX_SAMPLE_BYTES];
    let n = file.read(&mut prefix_buf).ok()?;
    prefix_buf.truncate(n);
    let (prefix_hash, session_id, line_count) = extract_text_features(&prefix_buf, path);
    Some(SessionFingerprint {
        full_hash: None,
        prefix_hash,
        session_id,
        line_count,
        file_bytes,
    })
}

fn extract_text_features(bytes: &[u8], path: &Path) -> (Option<[u8; 32]>, Option<String>, usize) {
    let text = String::from_utf8_lossy(bytes);
    let non_empty: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let line_count = non_empty.len();

    let prefix_hash = if line_count >= 2 {
        let mut hasher = Sha256::new();
        for line in non_empty.iter().take(3) {
            hasher.update(line.as_bytes());
            hasher.update(b"\n");
        }
        Some(hasher.finalize().into())
    } else {
        None
    };

    let session_id = non_empty
        .first()
        .and_then(|first| extract_json_session_id(first))
        .or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .filter(|stem| is_plausible_session_id(stem))
                .map(|s| s.to_ascii_lowercase())
        });

    (prefix_hash, session_id, line_count)
}

fn extract_json_session_id(line: &str) -> Option<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
        return None;
    };
    for key in ["session_id", "sessionId", "id"] {
        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
            if is_plausible_session_id(s) {
                return Some(s.to_ascii_lowercase());
            }
        }
    }
    None
}

fn is_plausible_session_id(candidate: &str) -> bool {
    let s = candidate.trim();
    s.len() >= 12
        && s.len() <= 80
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && s.bytes().any(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{row, Fixture};

    #[test]
    fn annotates_copied_modified_native_orphan_and_duplicate_runtime() {
        let fixture = Fixture::new();
        let codex_sessions = fixture.path.join("codex-sessions");
        let kiro_sessions = fixture.path.join("kiro-sessions");
        let shared_skills = fixture.path.join("shared-skills");
        let app_plugins = fixture.path.join("hermes-plugins");
        let runtimes_dir = fixture.path.join("provider-runtimes");
        fs::create_dir_all(&codex_sessions).unwrap();
        fs::create_dir_all(&kiro_sessions).unwrap();
        fs::create_dir_all(shared_skills.join("my-skill")).unwrap();
        fs::create_dir_all(app_plugins.join("orca-status")).unwrap();
        fs::create_dir_all(&runtimes_dir).unwrap();

        let exact_src = codex_sessions.join("11111111-2222-3333-4444-555555555555.jsonl");
        let exact_body = "{\"id\":\"11111111-2222-3333-4444-555555555555\",\"role\":\"user\"}\n{\"role\":\"assistant\",\"text\":\"hi\"}\n";
        fs::write(&exact_src, exact_body).unwrap();

        let mod_src = codex_sessions.join("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee.jsonl");
        let mod_prefix = "{\"session_id\":\"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee\",\"turn\":1}\n{\"turn\":2}\n{\"turn\":3}\n";
        fs::write(&mod_src, mod_prefix).unwrap();

        let copied_file = kiro_sessions.join("11111111-2222-3333-4444-555555555555.jsonl");
        fs::write(&copied_file, exact_body).unwrap();

        let modified_file = kiro_sessions.join("renamed-session.jsonl");
        fs::write(
            &modified_file,
            format!("{mod_prefix}{{\"turn\":4,\"text\":\"continued in kiro\"}}\n"),
        )
        .unwrap();

        let native_file = kiro_sessions.join("native-only-session-01.jsonl");
        fs::write(
            &native_file,
            "{\"session_id\":\"native-99999999\",\"role\":\"user\"}\n{\"role\":\"assistant\",\"text\":\"local\"}\n",
        )
        .unwrap();

        fs::write(shared_skills.join("my-skill").join("SKILL.md"), b"skill-v1").unwrap();
        let local_skill = app_plugins.join("my-skill");
        fs::create_dir_all(&local_skill).unwrap();
        fs::write(local_skill.join("SKILL.md"), b"skill-v2-edited").unwrap();

        let orca_dir = app_plugins.join("orca-status");
        let runtime_codex = runtimes_dir.join("codex");
        fs::create_dir_all(&runtime_codex).unwrap();

        let mut installed = BTreeSet::new();
        installed.insert("codex".into());
        installed.insert("kirocrew".into());
        // Note: "orca" is NOT installed.

        let index = OriginIndex::from_roots(
            &installed,
            &[(codex_sessions, "Codex", "codex")],
            &[(shared_skills, "共享技能 (~/.agents/skills)")],
        );

        let mut r_copied = row(&copied_file, "i0", true);
        r_copied.kind = "file".into();
        r_copied.name_part = "11111111-2222-3333-4444-555555555555.jsonl".into();
        r_copied.category = Some("session".into());

        let mut r_modified = row(&modified_file, "i1", true);
        r_modified.kind = "file".into();
        r_modified.name_part = "renamed-session.jsonl".into();
        r_modified.category = Some("session".into());

        let mut r_native = row(&native_file, "i2", true);
        r_native.kind = "file".into();
        r_native.name_part = "native-only-session-01.jsonl".into();
        r_native.category = Some("session".into());

        let mut r_skill = row(&local_skill, "i3", true);
        r_skill.kind = "dir".into();
        r_skill.name_part = "my-skill".into();
        r_skill.category = Some("skill".into());

        let mut r_orphan = row(&orca_dir, "i4", true);
        r_orphan.kind = "dir".into();
        r_orphan.name_part = "orca-status".into();
        r_orphan.category = Some("skill".into());
        r_orphan.default_selected = false;

        let mut r_runtime = row(&runtime_codex, "i5", true);
        r_runtime.kind = "dir".into();
        r_runtime.name_part = "codex".into();
        r_runtime.category = Some("runtime".into());
        r_runtime.default_selected = false;

        let mut items = vec![r_copied, r_modified, r_native, r_skill, r_orphan, r_runtime];
        index.annotate(Some("kirocrew"), &mut items);

        assert_eq!(items[0].lineage_tag.as_deref(), Some("copied"));
        assert_eq!(items[0].lineage_source.as_deref(), Some("Codex"));
        assert!(!items[0].default_selected);

        assert_eq!(items[1].lineage_tag.as_deref(), Some("copied_modified"));
        assert_eq!(items[1].lineage_source.as_deref(), Some("Codex"));
        assert!(!items[1].default_selected);

        assert_eq!(items[2].lineage_tag, None);

        assert_eq!(items[3].lineage_tag.as_deref(), Some("copied_modified"));
        assert!(!items[3].default_selected);

        assert_eq!(items[4].lineage_tag.as_deref(), Some("orphan_residue"));
        assert_eq!(items[4].lineage_source.as_deref(), Some("Orca"));
        assert!(items[4].default_selected);

        assert_eq!(items[5].lineage_tag.as_deref(), Some("copied"));
        assert_eq!(items[5].lineage_source.as_deref(), Some("Codex"));
    }

    #[test]
    fn symlinks_are_tagged_and_skills_never_match_themselves() {
        let fixture = Fixture::new();
        let skills = fixture.path.join("codex-skills");
        fs::create_dir_all(skills.join("gdoc/scripts")).unwrap();
        fs::write(skills.join("gdoc/SKILL.md"), b"gdoc").unwrap();
        fs::create_dir_all(skills.join("docmost")).unwrap();
        fs::write(skills.join("docmost/SKILL.md"), b"docmost").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("../gdoc/scripts", skills.join("docmost/scripts")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(skills.join("gdoc"), fixture.path.join("shortcut")).unwrap();

        let index = OriginIndex::from_roots(
            &BTreeSet::new(),
            &[],
            &[(skills.clone(), "Codex 技能 (~/.codex/skills)")],
        );
        let mut gdoc = row(&skills.join("gdoc"), "g", true);
        gdoc.name_part = "gdoc".into();
        gdoc.category = Some("skill".into());
        let mut docmost = row(&skills.join("docmost"), "d", true);
        docmost.name_part = "docmost".into();
        docmost.category = Some("skill".into());
        let mut items = vec![gdoc, docmost];
        #[cfg(unix)]
        {
            let mut link = row(&fixture.path.join("shortcut"), "s", true);
            link.kind = "link".into();
            link.name_part = "shortcut".into();
            link.category = Some("skill".into());
            items.push(link);
        }
        index.annotate(Some("codex"), &mut items);
        assert_eq!(items[0].lineage_tag, None);
        #[cfg(unix)]
        {
            assert_eq!(items[1].lineage_tag.as_deref(), Some("symlink"));
            assert_eq!(items[2].lineage_tag.as_deref(), Some("symlink"));
            assert_eq!(items[2].size, 0);
        }
    }
}
