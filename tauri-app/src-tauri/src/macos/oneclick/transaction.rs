use super::*;
use std::{
    ffi::CString,
    io::Write,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
};

fn private_dir(path: &Path, exclusive: bool) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("隔离位置必须为绝对路径。".into());
    }
    if !path.exists() || exclusive {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(path)
            .map_err(|e| format!("无法新建本机隔离目录。{e}"))?;
    }
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !m.is_dir()
        || m.uid() != unsafe { libc::getuid() }
        || m.mode() & 0o077 != 0
        || path.canonicalize().as_deref().ok() != Some(path)
    {
        return Err("隔离区必须是当前用户独占的本地目录，且不能经过链接。".into());
    }
    Ok(())
}

/// Both forward moves and compensation are single-volume and no-clobber.
fn rename(src: &Path, dst: &Path) -> Result<(), String> {
    for p in [src, dst] {
        let parent = p.parent().ok_or("无效的隔离路径")?;
        if parent.canonicalize().as_deref().ok() != Some(parent) {
            return Err("目录已变化，拒绝移动。".into());
        }
    }
    let a = CString::new(src.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let b = CString::new(dst.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } != 0 {
        return Err(format!(
            "无法安全移动 {}。{}",
            src.display(),
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

pub(super) struct Pending {
    pub dir: PathBuf,
    moved: Vec<(PathBuf, PathBuf, Identity)>,
    stopped: Vec<(String, PathBuf, Identity)>,
    cleared_env: Option<String>,
    committed: bool,
}

impl Pending {
    pub fn start(plan: &Plan) -> Result<Self, String> {
        let parent = config::app_dir();
        if parent.canonicalize().as_deref().ok() != Some(&parent) {
            return Err("AI Cleaner 配置目录经过链接。".into());
        }
        let base = parent.join("Quarantine");
        private_dir(&base, false)?;
        let dir = base.join(format!(
            "{}-{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S%.6f"),
            std::process::id()
        ));
        private_dir(&dir, true)?;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dir.join("manifest.json"))
            .map_err(|e| e.to_string())?;
        let actions=plan.entries.iter().enumerate().filter(|(_,e)|matches!(e.kind,Kind::Bundle|Kind::Runtime|Kind::Command|Kind::Agent))
            .map(|(i,e)|serde_json::json!({"original":e.path,"stored":slot(i),"type":e.kind,"service":e.job,"identity":e.stamp})).collect::<Vec<_>>();
        let data = serde_json::json!({"schema":1,"app":plan.app_name,"id":plan.app_id,"loaded":plan.loaded,"items":actions});
        f.write_all(&serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?)
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            dir,
            moved: vec![],
            stopped: vec![],
            cleared_env: None,
            committed: false,
        })
    }
    pub fn stop(&mut self, plan: &Plan) -> Result<(), String> {
        for entry in plan.entries.iter().filter(|e| e.kind == Kind::Agent) {
            let label = entry.job.as_ref().ok_or("缺少启动项标识。")?;
            if !entry.unchanged() {
                return Err("启动项已变化，未继续。".into());
            }
            if plan.loaded.contains(label) {
                if !evidence::job_location(label, &entry.path) {
                    return Err("启动任务来源已变化。".into());
                }
                let target = format!("{}/{label}", evidence::domain());
                let out =
                    evidence::probe(Command::new("/bin/launchctl").args(["bootout", &target]))?;
                if !out.status.success() {
                    return Err(format!("无法安全停用 {label}，未移动应用。"));
                }
                self.stopped.push((
                    label.clone(),
                    entry.path.clone(),
                    entry.stamp.clone().unwrap(),
                ));
            }
            if label == catalog::OPENBOT_JOB {
                let key = catalog::OPENBOT_ENV;
                let out = evidence::probe(Command::new("/bin/launchctl").args(["getenv", key]))?;
                let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if out.status.success()
                    && Path::new(&value) == util::home_dir().join(".local/bin/agy")
                {
                    let unset =
                        evidence::probe(Command::new("/bin/launchctl").args(["unsetenv", key]))?;
                    if !unset.status.success() {
                        return Err("无法撤销应用专用变量。".into());
                    }
                    self.cleared_env = Some(value);
                }
            }
        }
        Ok(())
    }
    pub fn park(&mut self, i: usize, entry: &Entry) -> Result<(), String> {
        if !entry.unchanged() {
            return Err(format!("{} 已变化，停止卸载。", entry.path.display()));
        }
        private_dir(&self.dir, false)?;
        let dst = self.dir.join(slot(i));
        let stamp = entry.stamp.clone().ok_or("缺少文件身份。")?;
        rename(&entry.path, &dst)?;
        self.moved
            .push((entry.path.clone(), dst.clone(), stamp.clone()));
        if identity(&dst)? != stamp {
            return Err("移动前后文件身份不一致。".into());
        }
        Ok(())
    }
    pub fn finish(&mut self) {
        self.committed = true;
    }
    pub fn rollback(&mut self) -> Vec<String> {
        let mut errors = vec![];
        for (src, dst, stamp) in self.moved.drain(..).rev() {
            if identity(&dst).as_ref().ok() != Some(&stamp) || rename(&dst, &src).is_err() {
                errors.push(format!(
                    "原位置已被占用或身份变化，保留在 {}",
                    dst.display()
                ));
            }
        }
        if let Some(value) = self.cleared_env.take() {
            let key = catalog::OPENBOT_ENV;
            if evidence::probe(Command::new("/bin/launchctl").args(["getenv", key]))
                .is_ok_and(|o| o.stdout.is_empty())
                && !evidence::probe(Command::new("/bin/launchctl").args(["setenv", key, &value]))
                    .is_ok_and(|o| o.status.success())
            {
                errors.push("原环境变量未能还原".into());
            }
        }
        for (label, path, stamp) in self.stopped.drain(..).rev() {
            if identity(&path).as_ref().ok() != Some(&stamp)
                || !errors.is_empty()
                || !evidence::probe(
                    Command::new("/bin/launchctl")
                        .args(["bootstrap", &evidence::domain()])
                        .arg(&path),
                )
                .is_ok_and(|o| o.status.success())
            {
                errors.push(format!("需核对启动项 {label}"));
            }
        }
        self.committed = true;
        errors
    }
}
fn slot(i: usize) -> String {
    format!("component-{i:04}")
}
impl Drop for Pending {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.rollback();
        }
    }
}
