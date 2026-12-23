//! Observe paths, not process arguments. Never include script contents or
//! environment values in receipts, output or the frontend.
use super::*;
use std::{io::Read, os::unix::fs::OpenOptionsExt};

pub(super) fn probe(cmd: &mut Command) -> Result<std::process::Output, String> {
    crate::system::probe(cmd, Duration::from_secs(12))
}
pub(super) fn jobs() -> Result<BTreeMap<String, u32>, String> {
    let out = probe(Command::new("/bin/launchctl").arg("list"))?;
    if !out.status.success() {
        return Err("无法核对 launchd 任务，未继续。".into());
    }
    let mut jobs = BTreeMap::new();
    for l in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
        let mut f = l.split_whitespace();
        if let (Some(pid), Some(_), Some(label)) = (f.next(), f.next(), f.next()) {
            jobs.insert(label.into(), pid.parse().unwrap_or(0));
        }
    }
    Ok(jobs)
}
pub(super) fn domain() -> String {
    format!("gui/{}", unsafe { libc::getuid() })
}
pub(super) fn job_location(label: &str, path: &Path) -> bool {
    let target = format!("{}/{label}", domain());
    probe(Command::new("/bin/launchctl").args(["print", &target])).is_ok_and(|o| {
        o.status.success()
            && String::from_utf8_lossy(&o.stdout).lines().any(|l| {
                l.trim()
                    .strip_prefix("path = ")
                    .is_some_and(|s| Path::new(s) == path)
            })
    })
}

#[derive(Default)]
pub(super) struct Activity {
    pub processes: Vec<(u32, u32, PathBuf)>,
    pub files: Vec<(u32, PathBuf)>,
}
impl Activity {
    pub fn read(include_files: bool) -> Result<Self, String> {
        let ps = probe(Command::new("/bin/ps").args(["-axww", "-o", "pid=,ppid=,comm="]))?;
        if !ps.status.success() {
            return Err("无法核对运行进程。".into());
        }
        let mut a = Self::default();
        for l in String::from_utf8_lossy(&ps.stdout).lines() {
            let Some((pid, rest)) = l.trim().split_once(char::is_whitespace) else {
                continue;
            };
            let Some((parent, name)) = rest.trim_start().split_once(char::is_whitespace) else {
                continue;
            };
            if let (Ok(pid), Ok(parent)) = (pid.parse(), parent.parse()) {
                a.processes.push((pid, parent, PathBuf::from(name.trim())));
            }
        }
        if a.processes.is_empty() {
            return Err("没有可复核的进程清单。".into());
        }
        if include_files {
            let out = probe(Command::new("/usr/sbin/lsof").args([
                "-nP",
                "-u",
                &unsafe { libc::getuid() }.to_string(),
                "-Fpn",
            ]))?;
            if !out.status.success() || out.stdout.is_empty() {
                return Err("无法核对正在使用的文件，已停止。".into());
            }
            let mut pid = 0;
            for l in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some(p) = l.strip_prefix('p') {
                    pid = p.parse().unwrap_or(0)
                }
                if let Some(p) = l.strip_prefix('n').filter(|p| p.starts_with('/')) {
                    a.files.push((pid, PathBuf::from(p)));
                }
            }
        }
        Ok(a)
    }
    pub fn app_pids(&self, roots: &[&Path]) -> BTreeSet<u32> {
        self.processes
            .iter()
            .filter(|(_, _, p)| roots.iter().any(|r| p.starts_with(r)))
            .map(|(id, _, _)| *id)
            .collect()
    }
    pub fn owned(&self, roots: &[&Path], job_pids: impl Iterator<Item = u32>) -> BTreeSet<u32> {
        let mut ids = self.app_pids(roots);
        ids.extend(job_pids.filter(|id| *id > 1));
        loop {
            let before = ids.len();
            for (pid, parent, _) in &self.processes {
                if ids.contains(parent) {
                    ids.insert(*pid);
                }
            }
            if ids.len() == before {
                break;
            }
        }
        ids
    }
    pub fn used(&self, path: &Path, owned: &BTreeSet<u32>) -> bool {
        self.processes
            .iter()
            .any(|(pid, _, p)| !owned.contains(pid) && p.starts_with(path))
            || self
                .files
                .iter()
                .any(|(pid, p)| !owned.contains(pid) && p.starts_with(path))
    }
}

pub(super) struct Sources {
    refs: Vec<(PathBuf, String)>,
    pub incomplete: bool,
}
fn read_text(path: &Path) -> Result<String, ()> {
    let meta = fs::symlink_metadata(path).map_err(|_| ())?;
    if meta.is_symlink() {
        return path
            .canonicalize()
            .or_else(|_| fs::read_link(path))
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|_| ());
    }
    if !meta.is_file() {
        return Ok(String::new());
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| ())?;
    let mut data = Vec::new();
    (&mut file)
        .take(4096)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    if data.contains(&0) {
        return Ok(String::new());
    }
    if meta.len() > 256 * 1024 {
        return if data.starts_with(b"#!") {
            Err(())
        } else {
            Ok(String::new())
        };
    }
    file.take(256 * 1024)
        .read_to_end(&mut data)
        .map_err(|_| ())?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn plist_strings(value: &plist::Value, out: &mut String) {
    match value {
        plist::Value::String(v) => {
            out.push_str(v);
            out.push('\n')
        }
        plist::Value::Array(items) => {
            for v in items {
                plist_strings(v, out)
            }
        }
        plist::Value::Dictionary(d) => {
            for v in d.values() {
                plist_strings(v, out)
            }
        }
        _ => {}
    }
}
fn mentions(text: &str, path: &Path, home: &Path) -> bool {
    let raw = path.to_string_lossy();
    let mut variants = vec![raw.to_string()];
    if let Ok(rel) = path.strip_prefix(home) {
        for base in ["~", "$HOME", "${HOME}"] {
            variants.push(format!("{base}/{}", rel.display()));
        }
    }
    variants.into_iter().any(|s| {
        text.match_indices(&s).any(|(i, _)| {
            let rest = &text[i + s.len()..];
            rest.is_empty()
                || rest.starts_with(['/', ':', ' ', '\t', '\n', '\r', '\'', '"', ')', ',', ';'])
        })
    })
}

impl Sources {
    pub fn collect(plan: &mut Plan, home: &Path, loaded: &BTreeMap<String, u32>) -> Self {
        let mut index = Sources {
            refs: Vec::new(),
            incomplete: false,
        };
        let mut dirs = vec![
            (home.join(".local/bin"), false),
            (home.join("bin"), false),
            (home.join("Library/LaunchAgents"), true),
        ];
        for p in [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/Library/LaunchAgents",
            "/Library/LaunchDaemons",
        ] {
            dirs.push((p.into(), p.starts_with("/Library/")));
        }
        for (root, agent) in dirs {
            let files = match fs::read_dir(&root) {
                Ok(d) => d,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => {
                    index.incomplete = true;
                    continue;
                }
            };
            for file in files {
                let Ok(file) = file else {
                    index.incomplete = true;
                    continue;
                };
                let p = file.path();
                if agent {
                    if p.extension().is_none_or(|ext| ext != "plist") {
                        continue;
                    }
                    let Ok(m) = fs::symlink_metadata(&p) else {
                        index.incomplete = true;
                        continue;
                    };
                    if !m.is_file() || m.len() > 1024 * 1024 {
                        index.incomplete = true;
                        continue;
                    }
                    let Ok(value) = plist::Value::from_file(&p) else {
                        index.incomplete = true;
                        continue;
                    };
                    if let Some(label) = catalog::agent(plan, home, &p, &value) {
                        let live = loaded.contains_key(&label);
                        if !live || job_location(&label, &p) {
                            plan.push(p.clone(), Kind::Agent, "已核实的用户启动项");
                            if let Some(entry) = plan
                                .entries
                                .iter_mut()
                                .find(|e| e.path == p && e.kind == Kind::Agent)
                            {
                                if live {
                                    plan.loaded.insert(label.clone());
                                }
                                entry.job = Some(label);
                            }
                        } else {
                            plan.push(p.clone(), Kind::Keep, "同名任务的实际来源不一致");
                        }
                    }
                    let mut contents = String::new();
                    plist_strings(&value, &mut contents);
                    index.refs.push((p, contents));
                } else {
                    let Ok(text) = read_text(&p) else {
                        index.incomplete = true;
                        continue;
                    };
                    if catalog::launcher(plan, home, &p, &text) {
                        plan.push(p.clone(), Kind::Command, "仅启动该软件的本地命令");
                    }
                    index.refs.push((p, text));
                }
            }
        }
        for file in [
            ".profile",
            ".zprofile",
            ".zshrc",
            ".zshenv",
            ".bashrc",
            ".bash_profile",
            ".config/fish/config.fish",
            ".codex/config.toml",
            ".claude/settings.json",
            ".gemini/antigravity/mcp_config.json",
        ] {
            let p = home.join(file);
            if !p.exists() {
                continue;
            }
            match read_text(&p) {
                Ok(data) => index.refs.push((p, data)),
                Err(()) => index.incomplete = true,
            }
        }
        index
    }
    pub fn external(&self, path: &Path, home: &Path, own: &BTreeSet<PathBuf>) -> Option<&Path> {
        self.refs
            .iter()
            .find(|(source, text)| {
                !own.contains(source) && !source.starts_with(path) && mentions(text, path, home)
            })
            .map(|(p, _)| p.as_path())
    }
}

/// Refuse to treat a hard link into another tree as a private component.
/// Internal links are safe for an atomic directory move, never for ZIP cleanup.
pub(super) fn guard_tree(root: &Path, archive: bool, allow_checkout: bool) -> Option<&'static str> {
    let mut stack = vec![root.to_path_buf()];
    let mut links: BTreeMap<(u64, u64), (u64, u64)> = BTreeMap::new();
    let mut examined = 0;
    while let Some(path) = stack.pop() {
        examined += 1;
        if examined > 250_000 {
            return Some("目录过大，不能完整核对");
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return Some("文件状态无法核实");
        };
        if path.file_name().is_some_and(|n| n == ".git")
            && !(allow_checkout && path == root.join(".git"))
        {
            return Some("包含代码仓库，保留整个目录");
        }
        if meta.is_symlink() {
            if path == root {
                return Some("根路径是链接");
            }
            continue;
        }
        if meta.is_file() && meta.nlink() > 1 {
            if archive {
                return Some("包含硬链接，避免改动共享文件");
            }
            let e = links
                .entry((meta.dev(), meta.ino()))
                .or_insert((0, meta.nlink()));
            e.0 += 1;
        }
        if meta.is_dir() {
            let Ok(items) = fs::read_dir(&path) else {
                return Some("存在不可读目录");
            };
            for e in items {
                let Ok(e) = e else {
                    return Some("目录枚举不完整");
                };
                stack.push(e.path());
            }
        }
    }
    if links.values().any(|(count, total)| count != total) {
        return Some("与其他目录共用硬链接");
    }
    None
}
