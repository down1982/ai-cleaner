//! Bounded requests for the desktop channel only. No redirects, user curl
//! config, credentials or executable from PATH. Keep the HTTP status separate
//! from the signed data, even for binary ZIP responses.
use crate::{system, transfer::Transfer};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::time::{Duration, Instant};

pub(super) const UNAVAILABLE: &str = "暂时无法连接软件更新服务。可继续使用本地功能。";
pub(super) const NOT_FOUND: &str = "暂未找到 Windows 便携版更新清单。可继续使用当前版本。";

pub(super) fn get(
    url: &str,
    limit: usize,
    mut progress: Option<&mut Transfer<'_>>,
) -> Result<Vec<u8>, String> {
    let timeout = if progress.is_some() { 100 } else { 8 };
    let mut cmd = Command::new(system::system_program("curl.exe"));
    cmd.arg("-q");
    #[cfg(test)]
    let protocol = if url.starts_with("http://127.0.0.1:") {
        cmd.args(["--noproxy", "*"]);
        "=http"
    } else {
        "=https"
    };
    #[cfg(not(test))]
    let protocol = "=https";
    let mut child = cmd
        .args([
            "--silent",
            "--fail",
            "--proto",
            protocol,
            "--connect-timeout",
            "4",
            "--max-time",
            &timeout.to_string(),
            "--max-filesize",
            &limit.to_string(),
            "--write-out",
            "%{http_code}",
            "--",
            url,
        ])
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "无法启动 Windows 的 curl 下载组件。")?;
    let mut input = child.stdout.take().expect("piped stdout");
    let (send, receive) = sync_channel(2);
    let reader = std::thread::spawn(move || -> std::io::Result<()> {
        let mut buf = [0u8; 32768];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 || send.send(buf[..n].to_vec()).is_err() {
                return Ok(());
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(timeout + 2);
    let mut bytes = Vec::with_capacity(limit.min(256 * 1024));
    let collect = (|| -> Result<(), String> {
        loop {
            if Instant::now() >= deadline {
                return Err(UNAVAILABLE.into());
            }
            let delta = match receive.recv_timeout(Duration::from_millis(90)) {
                Ok(chunk) => {
                    if bytes.len() + chunk.len() > limit + 3 {
                        return Err("下载内容超过大小上限。".into());
                    }
                    let old = bytes.len().saturating_sub(3);
                    bytes.extend_from_slice(&chunk);
                    bytes.len().saturating_sub(3) - old
                }
                Err(RecvTimeoutError::Timeout) => 0,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if let Some(p) = progress.as_deref_mut() {
                p.advance(delta as u64).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    drop(receive);
    if collect.is_err() {
        let _ = child.kill();
    }
    let status = child.wait();
    let read = reader.join();
    collect?;
    if !matches!(read, Ok(Ok(()))) || bytes.len() < 3 {
        return Err(UNAVAILABLE.into());
    }
    match &bytes[bytes.len() - 3..] {
        b"200" if status.is_ok_and(|s| s.success()) => {
            bytes.truncate(bytes.len() - 3);
            Ok(bytes)
        }
        b"404" if progress.is_none() => Err(NOT_FOUND.into()),
        b"404" => Err("暂未找到此版本的 ZIP，请稍后重新检查更新。".into()),
        _ => Err(UNAVAILABLE.into()),
    }
}
