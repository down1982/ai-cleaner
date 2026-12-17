#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
pub fn system_program(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join("System32")
        .join(name)
}

pub fn probe(command: &mut Command, timeout: Duration) -> Result<Output, String> {
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    use std::io::Read;
    let mut stdout = child.stdout.take().ok_or("无法读取子进程输出。")?;
    let mut stderr = child.stderr.take().ok_or("无法读取子进程错误输出。")?;
    let out = std::thread::spawn(move || {
        let mut data = Vec::new();
        stdout.read_to_end(&mut data).map(|_| data)
    });
    let err = std::thread::spawn(move || {
        let mut data = Vec::new();
        stderr.read_to_end(&mut data).map(|_| data)
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("系统查询超时。".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let collect = |task: std::thread::JoinHandle<std::io::Result<Vec<u8>>>| {
        task.join()
            .map_err(|_| "子进程输出读取失败。".to_string())?
            .map_err(|e| e.to_string())
    };
    Ok(Output {
        status,
        stdout: collect(out)?,
        stderr: collect(err)?,
    })
}

#[cfg(windows)]
pub fn powershell(script: &str, timeout: Duration) -> Result<String, String> {
    let full = format!("[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); $ErrorActionPreference = 'Stop'; {script}");
    // The scripts are supplied by the backend. Identifiers passed to them are validated before interpolation.
    let output = probe(
        Command::new(system_program(r"WindowsPowerShell\v1.0\powershell.exe")).args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &full,
        ]),
        timeout,
    )?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .trim()
            .chars()
            .take(500)
            .collect());
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}
