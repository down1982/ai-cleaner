//! Only local identity and fixed, application-specific layouts grant ownership.
//! A display name or a remote rule must never authorize moving a home directory.
use super::*;
use std::os::unix::fs::PermissionsExt;

const HERMES: &str = "com.nousresearch.hermes.setup";
const OPENBOT: &str = "app.openbot.desktop";
const WORKBUDDY: &str = "com.tencent.workbuddy.mac";
const DSH: &str = "com.deepseek.dsh";
pub(super) const OPENBOT_JOB: &str = "local.openbot.antigravity-cli";
pub(super) const OPENBOT_ENV: &str = "OPENBOT_ANTIGRAVITY_PATH";

fn named_package(plan: &Plan, id: &str, file: &str) -> bool {
    plan.bid.eq_ignore_ascii_case(id) && plan.package.file_name().is_some_and(|n| n == file)
}

fn app_data(plan: &mut Plan, home: &Path, folder: &str) {
    let lib = home.join("Library");
    for base in ["Application Support", "Logs", "Caches"] {
        plan.push(lib.join(base).join(folder), Kind::Archive, "应用专属数据");
    }
}

fn git_checkout(root: &Path) -> bool {
    if !root.join(".git").is_dir() {
        return false;
    }
    let git = |args: &[&str]| {
        crate::system::probe(
            Command::new("/usr/bin/git")
                .args([
                    "--no-optional-locks",
                    "-c",
                    "core.fsmonitor=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-C",
                ])
                .arg(root)
                .args(args),
            Duration::from_secs(5),
        )
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
    };
    let Some(url) = git(&["remote", "get-url", "origin"]) else {
        return false;
    };
    let origin = url.trim().to_ascii_lowercase();
    let upstream = origin.trim_end_matches(".git");
    matches!(
        upstream,
        "https://github.com/nousresearch/hermes-agent" | "git@github.com:nousresearch/hermes-agent"
    ) && git(&["status", "--porcelain", "--untracked-files=normal"]).is_some_and(|s| s.is_empty())
}

pub(super) fn roots(plan: &mut Plan, home: &Path) {
    let lib = home.join("Library");
    let bid = plan.bid.clone();
    for (base, suffix) in [
        ("Caches", ""),
        ("Caches", ".ShipIt"),
        ("HTTPStorages", ""),
        ("WebKit", ""),
        ("Preferences", ".plist"),
        ("Saved Application State", ".savedState"),
        ("Logs", ""),
        ("Application Support", ""),
    ] {
        plan.push(
            lib.join(base).join(format!("{bid}{suffix}")),
            Kind::Archive,
            "应用标识匹配",
        );
    }
    if named_package(plan, HERMES, "Hermes.app") {
        app_data(plan, home, "Hermes");
        plan.push(
            lib.join("Preferences/com.nousresearch.hermes.plist"),
            Kind::Archive,
            "Hermes 偏好设置",
        );
        let repo = home.join(".hermes/hermes-agent");
        if repo.join(".git").exists() && !git_checkout(&repo) {
            plan.push(repo, Kind::Keep, "代码库来源不明或包含本地修改");
        } else if repo.join(".hermes/bin/hermes").is_file() {
            plan.push(repo, Kind::Runtime, "Hermes 安装目录");
        }
        for leaf in ["tools", "installs", "bootstrap-cache"] {
            plan.push(
                home.join(".hermes").join(leaf),
                Kind::Runtime,
                "Hermes 专属工具",
            );
        }
        plan.push(
            home.join(".hermes"),
            Kind::Keep,
            "保留历史、凭据、技能和用户工作区",
        );
    } else if named_package(plan, OPENBOT, "OpenBot.app") {
        plan.push(
            lib.join("Application Support/OpenBot"),
            Kind::Runtime,
            "OpenBot 专属数据，整体隔离",
        );
        plan.push(
            lib.join("Caches/openbot-updater"),
            Kind::Archive,
            "更新器缓存",
        );
        plan.push(home.join("OpenBot"), Kind::Keep, "用户工作目录");
    } else if named_package(plan, WORKBUDDY, "WorkBuddy.app") {
        app_data(plan, home, "WorkBuddy");
        plan.push(
            lib.join("Preferences/com.workbuddy.workbuddy.plist"),
            Kind::Archive,
            "应用偏好设置",
        );
        for name in [
            "binaries/python",
            "binaries/node",
            "binaries/.cache",
            "editor-sdk-static-cache",
        ] {
            plan.push(
                home.join(".workbuddy").join(name),
                Kind::Runtime,
                "独立运行组件",
            );
        }
        plan.push(
            lib.join("Caches/com.tencent.workbuddy.mac.BundleMigration"),
            Kind::Runtime,
            "桌面版更新缓存",
        );
        for dir in [".workbuddy", "WorkBuddy"] {
            plan.push(home.join(dir), Kind::Keep, "保留项目、配置和会话");
        }
    } else if named_package(plan, "com.anthropic.claudefordesktop", "Claude.app") {
        app_data(plan, home, "Claude");
        for name in [".claude", ".claude.json", ".agents/skills"] {
            plan.push(home.join(name), Kind::Keep, "与 Claude Code 或其他工具共用");
        }
    } else if named_package(plan, DSH, "DeepSeek Harness.app") {
        plan.push(home.join(".dsh"), Kind::Keep, "保留会话、凭据和命令行配置");
        plan.push(
            lib.join("Application Support/@deepseek-ai/dsh-desktop"),
            Kind::Archive,
            "DSH 桌面版数据",
        );
        plan.push(lib.join("Logs/DeepSeek Harness"), Kind::Archive, "DSH 日志");
        let group = lib.join("Application Support/DeepSeek Harness/Computer Use");
        if group.canonicalize().as_deref().ok() == Some(group.as_path()) {
            for dir in fs::read_dir(&group).into_iter().flatten().flatten() {
                let s = dir.file_name();
                let version = s.to_string_lossy();
                if version.len() != 64 || !version.bytes().all(|b| b.is_ascii_hexdigit()) {
                    continue;
                }
                let bundle = dir.path().join("DSH Computer Use.app");
                let info = bundle.join("Contents/Info.plist");
                if info.canonicalize().as_deref().ok() != Some(&info) {
                    continue;
                }
                if let Ok(d) = plist::Value::from_file(&info) {
                    let id = "com.deepseek.harness.computer-use";
                    if d.as_dictionary()
                        .and_then(|d| d.get("CFBundleIdentifier"))
                        .and_then(|v| v.as_string())
                        == Some(id)
                        && bundle.join("Contents/MacOS/dsh-cua-native").is_file()
                    {
                        plan.helpers.push((id.into(), bundle.clone()));
                        plan.push(bundle, Kind::Runtime, "DSH Computer Use 独立助手");
                    }
                }
            }
        }
    }
}

fn valid_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 220
        && !s.starts_with('.')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub(super) fn agent(plan: &Plan, home: &Path, path: &Path, value: &plist::Value) -> Option<String> {
    let d = value.as_dictionary()?;
    let label = d.get("Label")?.as_string()?;
    if !valid_label(label)
        || path
            != home
                .join("Library/LaunchAgents")
                .join(format!("{label}.plist"))
    {
        return None;
    }
    let args: Vec<_> = d
        .get("ProgramArguments")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_string())
        .collect();
    let program = d
        .get("Program")
        .and_then(|v| v.as_string())
        .or_else(|| args.first().copied())?;
    let owned = if label == OPENBOT_JOB && named_package(plan, OPENBOT, "OpenBot.app") {
        program == "/bin/launchctl"
            && args.len() == 4
            && args[..3] == ["/bin/launchctl", "setenv", OPENBOT_ENV]
            && Path::new(args[3]) == home.join(".local/bin/agy")
    } else if label == "ai.hermes.gateway" && named_package(plan, HERMES, "Hermes.app") {
        let root = home.join(".hermes");
        let exe = root.join("hermes-agent/.hermes/bin/hermes");
        let direct = Path::new(program) == exe && args.contains(&"gateway");
        let scripted = program == "/usr/bin/osascript"
            && args.contains(&"-e")
            && args.iter().any(|a| {
                a.contains(exe.to_string_lossy().as_ref())
                    && a.contains("gateway")
                    && a.contains("run")
            });
        (direct || scripted)
            && d.get("WorkingDirectory")?.as_string().map(Path::new) == Some(root.as_path())
    } else {
        let exe = Path::new(program);
        (label.eq_ignore_ascii_case(&plan.bid)
            || label
                .to_ascii_lowercase()
                .starts_with(&format!("{}.", plan.bid.to_ascii_lowercase())))
            && exe.is_absolute()
            && exe
                .canonicalize()
                .is_ok_and(|p| p.starts_with(&plan.package))
    };
    owned.then(|| label.into())
}

/// Accept only direct launchers. An unrelated tool's shebang is evidence of
/// consumption, never evidence that the tool belongs to the application.
pub(super) fn launcher(plan: &Plan, home: &Path, path: &Path, text: &str) -> bool {
    if ![home.join(".local/bin"), home.join("bin")]
        .iter()
        .any(|r| path.parent() == Some(r.as_path()))
    {
        return false;
    }
    let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
        return false;
    };
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.is_symlink() {
        return path.canonicalize().is_ok_and(|target| {
            target.is_file()
                && target.starts_with(&plan.package)
                && target
                    .file_name()
                    .and_then(|v| v.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
        });
    }
    if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 || text.len() > 1024 {
        return false;
    }
    let lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if lines.len() != 2 || !matches!(lines[0], "#!/bin/sh" | "#!/bin/bash" | "#!/bin/zsh") {
        return false;
    }
    let Some(exec) = lines[1]
        .strip_prefix("exec ")
        .and_then(|s| s.strip_suffix(" \"$@\""))
    else {
        return false;
    };
    let target = if name == "hermes-agent" {
        let Some(value) = exec.strip_suffix(" --run-module run_agent") else {
            return false;
        };
        value
    } else {
        exec
    };
    let target = target.trim_matches(['\'', '"']);
    let expanded = target
        .strip_prefix("~/")
        .or_else(|| target.strip_prefix("$HOME/"))
        .map(|s| home.join(s))
        .unwrap_or_else(|| PathBuf::from(target));
    if named_package(plan, HERMES, "Hermes.app")
        && matches!(name, "hermes" | "hermes-agent" | "hermes-acp")
    {
        let tool = if name == "hermes-acp" {
            "hermes-acp"
        } else {
            "hermes"
        };
        return expanded == home.join(".hermes/hermes-agent/.hermes/bin").join(tool);
    }
    expanded.is_absolute()
        && expanded.canonicalize().is_ok_and(|p| {
            p.starts_with(&plan.package)
                && p.is_file()
                && p.file_name()
                    .and_then(|v| v.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
}
