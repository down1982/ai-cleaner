//! Install-time macOS privileged helper protocol, strict allowlist validators, and client.
use crate::system;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const HELPER_LABEL: &str = "com.eyelocal.aicleaner.helper";
pub const HELPER_BIN: &str = "/Library/PrivilegedHelperTools/com.eyelocal.aicleaner.helper";
pub const HELPER_PLIST: &str = "/Library/LaunchDaemons/com.eyelocal.aicleaner.helper.plist";
pub const HELPER_SOCK: &str = "/var/run/com.eyelocal.aicleaner.helper.sock";
pub const HELPER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Ping,
    UnlinkCliSymlink {
        path: String,
        expected_target: String,
    },
    RemoveAppBundle {
        app_path: String,
    },
    RemoveLaunchPlist {
        path: String,
        bundle_id: String,
    },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub ok: bool,
    pub version: Option<String>,
    pub message: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HelperStatus {
    pub installed: bool,
    pub authorized: bool,
    pub version: Option<String>,
    pub message: String,
}

fn single_normal_child(path: &Path, parents: &[&str]) -> bool {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
        return false;
    }
    parents.iter().any(|p| parent == Path::new(p))
}

pub fn validate_cli_symlink(path: &Path, expected_target: &Path) -> Result<(), String> {
    if !single_normal_child(path, &["/usr/local/bin", "/opt/homebrew/bin"]) {
        return Err("仅允许清理 /usr/local/bin 或 /opt/homebrew/bin 下的 CLI 软链。".into());
    }
    if !expected_target.is_absolute()
        || expected_target
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("软链目标路径无效。".into());
    }
    let target_str = expected_target.to_string_lossy();
    let points_into_app = (target_str.starts_with("/Applications/")
        || (target_str.starts_with("/Users/") && target_str.contains("/Applications/")))
        && target_str.contains(".app/");
    if !points_into_app {
        return Err("软链目标不指向受管 .app 应用包内部。".into());
    }
    Ok(())
}

pub fn validate_app_bundle(app_path: &Path) -> Result<(), String> {
    if !single_normal_child(app_path, &["/Applications"])
        || app_path.extension().and_then(|e| e.to_str()) != Some("app")
    {
        return Err("仅允许移除 /Applications 下的独立 .app 应用包。".into());
    }
    let name = app_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if name.eq_ignore_ascii_case("AI Cleaner.app") {
        return Err("不可通过特权助手移除 AI Cleaner 自身。".into());
    }
    if app_path.join("Contents").join("Info.plist").is_file() {
        if let Ok(val) = plist::Value::from_file(app_path.join("Contents").join("Info.plist")) {
            if let Some(bid) = val
                .as_dictionary()
                .and_then(|d| d.get("CFBundleIdentifier"))
                .and_then(plist::Value::as_string)
            {
                let lower = bid.to_ascii_lowercase();
                if lower.starts_with("com.apple.") || lower == "com.eyelocal.aicleaner" {
                    return Err("受保护的系统应用或 AI Cleaner 自身不可移除。".into());
                }
            }
        }
    }
    Ok(())
}

pub fn validate_launch_plist(path: &Path, bundle_id: &str) -> Result<(), String> {
    if bundle_id.is_empty()
        || bundle_id.len() > 160
        || !bundle_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("LaunchAgent/Daemon 的 bundle_id 格式无效。".into());
    }
    let bid_lower = bundle_id.to_ascii_lowercase();
    if bid_lower.starts_with("com.apple.") || bid_lower.starts_with("com.eyelocal.aicleaner") {
        return Err("受保护的 launchd 服务不可移除。".into());
    }
    if !single_normal_child(path, &["/Library/LaunchAgents", "/Library/LaunchDaemons"])
        || path.extension().and_then(|e| e.to_str()) != Some("plist")
    {
        return Err(
            "仅允许移除 /Library/LaunchAgents 或 /Library/LaunchDaemons 下的 .plist。".into(),
        );
    }
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !fname.starts_with(&bid_lower) {
        return Err("plist 文件名与目标应用标识不匹配。".into());
    }
    Ok(())
}

fn send_request(req: &Request) -> Result<Response, String> {
    let mut stream = UnixStream::connect(HELPER_SOCK)
        .map_err(|e| format!("特权授权助手未运行（请先在安装时完成授权）：{e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut line = serde_json::to_string(req).map_err(|e| e.to_string())?;
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| format!("发送请求到授权助手失败：{e}"))?;

    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    reader
        .read_line(&mut resp_line)
        .map_err(|e| format!("读取授权助手响应失败：{e}"))?;
    serde_json::from_str::<Response>(resp_line.trim())
        .map_err(|e| format!("无法解析授权助手响应：{e}"))
}

pub fn status() -> HelperStatus {
    let installed = Path::new(HELPER_BIN).is_file() && Path::new(HELPER_PLIST).is_file();
    if !installed {
        return HelperStatus {
            installed: false,
            authorized: false,
            version: None,
            message: "尚未完成安装时管理员授权（可执行 install-helper 完成一次性授权）。".into(),
        };
    }
    match send_request(&Request::Ping) {
        Ok(resp) if resp.ok => HelperStatus {
            installed: true,
            authorized: true,
            version: resp.version,
            message: "已授权，后续卸载与系统目录清理将直接沿用此授权。".into(),
        },
        Ok(resp) => HelperStatus {
            installed: true,
            authorized: false,
            version: resp.version,
            message: resp
                .message
                .unwrap_or_else(|| "授权助手返回异常状态。".into()),
        },
        Err(err) => HelperStatus {
            installed: true,
            authorized: false,
            version: None,
            message: err,
        },
    }
}

pub fn unlink_cli_symlink(path: &Path, expected_target: &Path) -> Result<(), String> {
    validate_cli_symlink(path, expected_target)?;
    let resp = send_request(&Request::UnlinkCliSymlink {
        path: path.to_string_lossy().into_owned(),
        expected_target: expected_target.to_string_lossy().into_owned(),
    })?;
    if resp.ok {
        Ok(())
    } else {
        Err(resp
            .message
            .unwrap_or_else(|| "授权助手未能移除 CLI 软链。".into()))
    }
}

pub fn remove_app_bundle(app_path: &Path) -> Result<(), String> {
    validate_app_bundle(app_path)?;
    let resp = send_request(&Request::RemoveAppBundle {
        app_path: app_path.to_string_lossy().into_owned(),
    })?;
    if resp.ok {
        Ok(())
    } else {
        Err(resp
            .message
            .unwrap_or_else(|| "授权助手未能移除应用包。".into()))
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

pub fn default_helper_source() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序路径：{e}"))?;
    let sibling = exe
        .parent()
        .map(|d| d.join("ai-cleaner-helper"))
        .filter(|p| p.is_file());
    if let Some(p) = sibling {
        return Ok(p);
    }
    let bundled = PathBuf::from("/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-helper");
    if bundled.is_file() {
        return Ok(bundled);
    }
    Err("未找到随包附带的 ai-cleaner-helper 二进制文件。".into())
}

pub fn install_from_binary(source_helper_bin: &Path) -> Result<HelperStatus, String> {
    if !source_helper_bin.is_absolute() || !source_helper_bin.is_file() {
        return Err(format!(
            "无效的 helper 源文件路径：{}",
            source_helper_bin.display()
        ));
    }
    let plist_body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{HELPER_LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{HELPER_BIN}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
</dict>
</plist>
"#
    );
    let tmp_plist = std::env::temp_dir().join(format!(
        "aicleaner-helper-{}-{}.plist",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::write(&tmp_plist, plist_body)
        .map_err(|e| format!("无法写入临时 launchd 配置：{e}"))?;

    let src_q = shell_quote(&source_helper_bin.to_string_lossy());
    let tmp_q = shell_quote(&tmp_plist.to_string_lossy());
    let bin_q = shell_quote(HELPER_BIN);
    let plist_q = shell_quote(HELPER_PLIST);
    let shell_cmd = format!(
        "mkdir -p /Library/PrivilegedHelperTools && \
         install -m 755 -o root -g wheel {src_q} {bin_q} && \
         install -m 644 -o root -g wheel {tmp_q} {plist_q} && \
         /bin/launchctl bootout system/{HELPER_LABEL} >/dev/null 2>&1 || true; \
         /bin/launchctl bootstrap system {plist_q}"
    );
    let output = if unsafe { libc::geteuid() } == 0 {
        system::probe(
            Command::new("/bin/sh").args(["-c", &shell_cmd]),
            Duration::from_secs(30),
        )
    } else {
        let escaped = shell_cmd.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "tell application \"System Events\" to activate\ndo shell script \"{escaped}\" with administrator privileges"
        );
        system::probe(
            Command::new("/usr/bin/osascript").args(["-e", &script]),
            Duration::from_secs(120),
        )
    };
    let _ = std::fs::remove_file(&tmp_plist);
    let output = output?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("安装授权助手未完成：{stderr}"));
    }

    for _ in 0..25 {
        let st = status();
        if st.authorized {
            return Ok(st);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(status().message)
}

pub fn uninstall() -> Result<(), String> {
    let bin_q = shell_quote(HELPER_BIN);
    let plist_q = shell_quote(HELPER_PLIST);
    let sock_q = shell_quote(HELPER_SOCK);
    let shell_cmd = format!(
        "/bin/launchctl bootout system/{HELPER_LABEL} >/dev/null 2>&1 || true; \
         rm -f {plist_q} {bin_q} {sock_q}"
    );
    let escaped = shell_cmd.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("do shell script \"{escaped}\" with administrator privileges");
    let output = system::probe(
        Command::new("/usr/bin/osascript").args(["-e", &script]),
        Duration::from_secs(60),
    )?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("卸载授权助手未完成：{stderr}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_symlink_validator_allows_only_bin_symlinks_into_app_bundles() {
        assert!(validate_cli_symlink(
            Path::new("/usr/local/bin/orca"),
            Path::new("/Applications/Orca.app/Contents/Resources/bin/orca")
        )
        .is_ok());
        assert!(validate_cli_symlink(
            Path::new("/opt/homebrew/bin/orca"),
            Path::new("/Applications/Orca.app/Contents/Resources/bin/orca")
        )
        .is_ok());
        for (link, target) in [
            (
                "/usr/bin/orca",
                "/Applications/Orca.app/Contents/Resources/bin/orca",
            ),
            (
                "/usr/local/bin/../sbin/orca",
                "/Applications/Orca.app/Contents/Resources/bin/orca",
            ),
            ("/usr/local/bin/sh", "/bin/sh"),
            ("/usr/local/bin/orca", "/Applications/Orca.app/../evil"),
        ] {
            assert!(
                validate_cli_symlink(Path::new(link), Path::new(target)).is_err(),
                "{link} -> {target}"
            );
        }
    }

    #[test]
    fn app_bundle_and_launch_plist_validators_enforce_strict_allowlists() {
        assert!(validate_app_bundle(Path::new("/Applications/Orca.app")).is_ok());
        assert!(validate_app_bundle(Path::new("/Applications/AI Cleaner.app")).is_err());
        assert!(validate_app_bundle(Path::new("/System/Applications/Notes.app")).is_err());
        assert!(validate_app_bundle(Path::new("/Applications/NotAnApp")).is_err());

        assert!(validate_launch_plist(
            Path::new("/Library/LaunchDaemons/com.stablyai.orca.helper.plist"),
            "com.stablyai.orca"
        )
        .is_ok());
        assert!(validate_launch_plist(
            Path::new("/Library/LaunchDaemons/com.eyelocal.aicleaner.helper.plist"),
            "com.eyelocal.aicleaner"
        )
        .is_err());
        assert!(validate_launch_plist(
            Path::new("/Library/LaunchDaemons/com.other.plist"),
            "com.stablyai.orca"
        )
        .is_err());
    }
}
