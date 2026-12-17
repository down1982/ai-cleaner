use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub backup_dir: String,
    pub scan_hidden: bool,
    pub auto_update_rules: bool,
}

impl Default for Config {
    fn default() -> Self {
        #[cfg(windows)]
        let backup_dir = crate::util::documents_dir()
            .join("AI Cleaner Backups")
            .to_string_lossy()
            .into_owned();
        #[cfg(not(windows))]
        let backup_dir = app_dir().join("Backups").to_string_lossy().into_owned();
        Config {
            backup_dir,
            scan_hidden: true,
            auto_update_rules: true,
        }
    }
}

pub fn app_dir() -> PathBuf {
    #[cfg(windows)]
    {
        crate::util::env_dir("LOCALAPPDATA")
            .unwrap_or_else(crate::util::home_dir)
            .join("AICleaner")
    }
    #[cfg(target_os = "macos")]
    {
        crate::util::home_dir()
            .join("Library")
            .join("Application Support")
            .join("AI Cleaner")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        crate::util::env_dir("XDG_DATA_HOME")
            .unwrap_or_else(|| crate::util::home_dir().join(".local").join("share"))
            .join("ai-cleaner")
    }
}

fn config_path() -> PathBuf {
    app_dir().join("config.json")
}

pub fn load() -> Config {
    read(&config_path()).unwrap_or_else(|_| Config {
        auto_update_rules: false,
        ..Config::default()
    })
}

fn read(path: &Path) -> Result<Config, String> {
    match fs::read(path) {
        Ok(raw) => serde_json::from_slice(&raw)
            .map_err(|_| "设置文件无法解析。请重新确认备份位置并保存设置。".to_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(error) => Err(format!("无法读取设置，{error}")),
    }
}

pub fn checked() -> Result<Config, String> {
    read(&config_path())
}

fn commit(path: &Path, config: &Config) -> Result<(), String> {
    let parent = path.parent().ok_or("无法定位设置目录。")?;
    fs::create_dir_all(parent).map_err(|e| format!("无法创建配置目录，{e}"))?;
    let raw = serde_json::to_vec_pretty(config).map_err(|e| e.to_string())?;
    let partial = parent.join(format!(
        "config-{}-{}.tmp",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&partial)
        .map_err(|e| format!("无法写入配置文件，{e}"))?;
    let written = file.write_all(&raw).and_then(|_| file.sync_all());
    drop(file);
    let saved = written.and_then(|_| fs::rename(&partial, path));
    if let Err(error) = saved {
        let _ = fs::remove_file(&partial);
        return Err(format!("无法保存设置，{error}"));
    }
    Ok(())
}

pub fn save(mut config: Config) -> Result<Config, String> {
    #[cfg(windows)]
    {
        config.backup_dir = config.backup_dir.trim().replace('/', "\\");
    }
    #[cfg(not(windows))]
    {
        config.backup_dir = config.backup_dir.trim().to_owned();
    }
    let target = Path::new(&config.backup_dir);
    crate::clean::validate_destination(target).map_err(|e| e.to_string())?;
    // Keep a single canonical spelling for handle checks, including drive-root destinations.
    config.backup_dir = target
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned();
    commit(&config_path(), &config)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previous_settings_survive_and_failed_reads_do_not_enable_networking() {
        let fixture = crate::tests::Fixture::new();
        let path = fixture.path.join("config.json");
        fs::write(
            &path,
            br#"{"backupDir":"D:\\my backups","scanHidden":false}"#,
        )
        .unwrap();
        let mut config = read(&path).unwrap();
        assert!(config.auto_update_rules);
        assert!(!config.scan_hidden);
        config.auto_update_rules = false;
        commit(&path, &config).unwrap();
        let config = read(&path).unwrap();
        assert!(!config.auto_update_rules);
        assert_eq!(config.backup_dir, r"D:\my backups");
        fs::write(&path, b"{").unwrap();
        assert!(read(&path).is_err());
    }
}
