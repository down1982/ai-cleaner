//! Capability checks live here. Remote rules may label applications, never grant file operations.
use crate::{clean, config, leftovers, model::*, registry};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Backup,
    Cleanup,
}

pub struct Preview {
    purpose: Purpose,
    plan: clean::Plan,
    created: Instant,
}

impl Preview {
    pub fn id(&self) -> u64 {
        self.plan.id
    }

    pub fn take(
        active: &mut Option<Self>,
        id: u64,
        purpose: Purpose,
    ) -> Result<clean::Plan, String> {
        let preview = active
            .as_ref()
            .filter(|p| p.id() == id && p.purpose == purpose)
            .ok_or("预览已失效，请重新扫描。")?;
        if preview.created.elapsed() > Duration::from_secs(30 * 60) {
            *active = None;
            return Err("预览已超过 30 分钟，请重新扫描。".into());
        }
        let plan = active.take().ok_or("找不到当前预览。")?.plan;
        let cfg = config::checked()?;
        if Path::new(&cfg.backup_dir) != plan.dir || leftovers::customized_root(&plan.profile) {
            return Err("备份位置或数据目录已变化，请重新扫描。".into());
        }
        if plan.root.is_some() && leftovers::data_root(&plan.profile) != plan.root {
            return Err("备份位置或数据目录已变化，请重新扫描。".into());
        }
        Ok(plan)
    }
}

pub fn confirm(
    inventory: &registry::Inventory,
    app_id: &str,
    token: &str,
) -> Result<AppEntry, String> {
    let app = inventory
        .apps
        .iter()
        .find(|a| a.id == app_id)
        .ok_or("找不到这项安装，请刷新软件列表。")?;
    if token.is_empty() || token != app.action_token || token != app.fingerprint() {
        return Err("安装版本、来源或命令已变化。请刷新软件列表后重新确认。".into());
    }
    Ok(app.clone())
}

fn capture(
    app: &AppEntry,
    id: u64,
    profile: &str,
    result: &mut ScanResult,
    purpose: Purpose,
) -> Result<Preview, String> {
    let dir = PathBuf::from(&result.backup_dir);
    clean::validate_destination(&dir).map_err(|e| format!("请在设置中检查备份目录。{e}"))?;
    let plan = if matches!(app.install, Install::MacApp { .. })
        || leftovers::data_root(profile).is_none()
    {
        clean::Plan::capture_multi(
            id,
            &app.id,
            &app.name,
            profile,
            dir,
            &mut result.items,
        )
        .map_err(|e| e.to_string())?
    } else {
        let root = leftovers::data_root(profile).ok_or("无法定位当前用户的数据目录。")?;
        clean::Plan::capture(
            id,
            &app.id,
            &app.name,
            profile,
            &root,
            dir,
            &mut result.items,
        )
        .map_err(|e| e.to_string())?
    };
    result.plan_id = id;
    result.zip_name = plan.zip_name.clone();
    Ok(Preview {
        purpose,
        plan,
        created: Instant::now(),
    })
}

pub fn backup(app: &AppEntry, id: u64) -> Result<(ScanResult, Preview), String> {
    let profile = app
        .local_backup_profile()
        .ok_or("此安装来源尚未支持会话备份。")?;
    if leftovers::customized_root(profile) {
        return Err("检测到自定义数据目录。当前仅支持默认目录，未读取或修改自定义目录。".into());
    }
    let mut result = leftovers::backup_preview(app, &config::checked()?);
    if result.notice.is_some() {
        return Err("数据目录包含链接或无法读取。请检查文件权限和目录位置后重试。".into());
    }
    let preview = capture(app, id, profile, &mut result, Purpose::Backup)?;
    for item in &mut result.items {
        item.selectable = false;
        item.default_selected = false;
    }
    Ok((result, preview))
}

pub fn can_clean(inventory: &registry::Inventory, app_id: &str, profile: &str) -> bool {
    inventory.complete
        && !leftovers::customized_root(profile)
        && !registry::standalone_cli(profile)
        && !inventory
            .apps
            .iter()
            .any(|app| app.id == app_id || registry::shares_data(app, profile))
}

pub fn scan(
    inventory: &registry::Inventory,
    removed: Option<&AppEntry>,
    app_id: &str,
    id: u64,
) -> Result<(ScanResult, Option<Preview>), String> {
    let installed = inventory.apps.iter().find(|app| app.id == app_id);
    let app = installed
        .or_else(|| removed.filter(|a| a.id == app_id))
        .ok_or("找不到软件，请刷新列表。")?;
    let config = config::checked();
    let cfg = config.clone().unwrap_or_else(|_| config::load());
    let mac_bundle = match &app.install {
        Install::MacApp { bundle_id, .. } => Some(bundle_id.as_str()),
        _ => None,
    };
    let profile = app.data_profile.as_deref().or(mac_bundle);
    let allowed = installed.is_none()
        && config.is_ok()
        && profile.is_some_and(|p| can_clean(inventory, app_id, p));
    let mut result = leftovers::scan(app, &cfg, allowed);
    if !allowed {
        let message = if let Err(error) = config {
            format!("{error} 本次只提供预览。")
        } else if profile.is_none() {
            "此安装来源的残留仅供查看，不会删除文件。".into()
        } else if installed.is_some() {
            "应用仍在安装，当前仅供查看。".into()
        } else if !inventory.complete {
            "没有完整核对所有安装来源，本次只提供预览。".into()
        } else if profile.is_some_and(leftovers::customized_root) {
            "检测到自定义数据目录，本次只提供预览。".into()
        } else {
            "其他安装可能共用会话和配置，为保护数据，本次只提供预览。".into()
        };
        result.notice = Some(message);
    }
    if let Some(profile) =
        profile.filter(|_| allowed && result.items.iter().any(|item| item.selectable))
    {
        match capture(app, id, profile, &mut result, Purpose::Cleanup) {
            Ok(preview) => return Ok((result, Some(preview))),
            Err(error) => {
                for item in &mut result.items {
                    item.selectable = false;
                    item.default_selected = false;
                    item.backup = false;
                }
                result.notice = Some(format!("本次只提供预览。{error}"));
            }
        }
    }
    Ok((result, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{row, Fixture};
    use std::fs;

    #[test]
    fn only_a_current_confirmed_install_may_be_acted_on() {
        let mut app = AppEntry {
            id: "a".into(),
            name: "demo".into(),
            publisher: String::new(),
            version: "1".into(),
            install_date: String::new(),
            size_kb: 0,
            install_location: String::new(),
            install_type: "EXE".into(),
            uninstall_string: "uninstaller.exe".into(),
            icon_source: None,
            action_token: String::new(),
            backup_profile: None,
            ai_profile: Some("codex".into()),
            kind: "app".into(),
            has_npm: false,
            can_uninstall: true,
            install: Install::Win32 {
                branch: RegistryBranch::User,
                subkey: "test".into(),
                msi: false,
            },
            data_profile: None,
        };
        app.action_token = app.fingerprint();
        let token = app.action_token.clone();
        assert!(app.local_backup_profile().is_none());
        let json = serde_json::to_string(&app).unwrap();
        assert!(!json.contains("uninstaller.exe"));
        let mut list = registry::Inventory {
            apps: vec![app.clone()],
            complete: true,
            msix_complete: true,
            win32_complete: true,
            npm_complete: true,
        };
        assert!(confirm(&list, "a", &token).is_ok());
        assert!(confirm(&list, "a", "").is_err());
        assert!(confirm(&list, "b", &token).is_err());
        list.apps[0].version = "2".into();
        assert!(confirm(&list, "a", &token).is_err());
        list.apps[0] = app.clone();
        list.apps[0].install_type = "当前用户 (MSI)".into();
        assert!(confirm(&list, "a", &token).is_err());
        list.apps[0] = app.clone();
        list.apps[0].uninstall_string = "another.exe".into();
        assert!(confirm(&list, "a", &token).is_err());
        list.apps[0] = app;
        list.apps[0].install = Install::StandaloneCli(CliProduct::Codex);
        assert!(confirm(&list, "a", &token).is_err());
        let (shown, plan) = scan(&list, None, "a", 2).unwrap();
        assert!(plan.is_none() && shown.items.iter().all(|i| !i.selectable));
    }

    #[test]
    fn copy_cannot_authorize_deletion_and_expired_previews_are_discarded() {
        let sample = Fixture::new();
        let source = sample.path.join("config.toml");
        fs::write(&source, "test").unwrap();
        let plan = clean::Plan::capture(
            5,
            "Codex",
            "Codex",
            "codex",
            &sample.path,
            sample.path.join("backup"),
            &mut [row(&source, "item", true)],
        )
        .unwrap();
        let mut active = Some(Preview {
            purpose: Purpose::Backup,
            plan,
            created: Instant::now(),
        });
        assert!(Preview::take(&mut active, 5, Purpose::Cleanup).is_err());
        assert!(Preview::take(&mut active, 6, Purpose::Backup).is_err());
        active.as_mut().unwrap().created -= Duration::from_secs(2000);
        assert!(Preview::take(&mut active, 5, Purpose::Backup).is_err());
        assert!(active.is_none());
        assert_eq!(fs::read_to_string(source).unwrap(), "test");
    }
}
