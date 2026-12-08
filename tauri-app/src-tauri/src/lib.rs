mod backup;
mod leftovers;
mod model;
mod registry;
mod util;

use model::{AppEntry, CleanRequest, CleanResult, ScanResult, UninstallResult};
use serde::Deserialize;
use std::process::Command;
use util::backup_dir;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRef {
    pub id: String,
    pub name: String,
    pub publisher: String,
}

fn find_app(id: &str) -> Option<AppEntry> {
    registry::list_installed().into_iter().find(|a| a.id == id)
}

#[tauri::command(async)]
fn list_apps() -> Vec<AppEntry> {
    registry::list_installed()
}

#[tauri::command(async)]
fn scan_leftovers(app: AppRef) -> ScanResult {
    let entry = find_app(&app.id).unwrap_or_else(|| AppEntry {
        id: app.id.clone(),
        name: app.name.clone(),
        publisher: app.publisher.clone(),
        version: String::new(),
        install_date: String::new(),
        size_kb: 0,
        install_location: String::new(),
        install_type: String::new(),
        uninstall_string: String::new(),
        quiet_uninstall_string: String::new(),
        ai_profile: registry::match_profile(&app.name, &app.publisher).map(|p| p.id.to_string()),
    });
    leftovers::scan(&entry)
}

#[tauri::command(async)]
fn run_uninstall(app_id: String) -> Result<UninstallResult, String> {
    let app = find_app(&app_id).ok_or_else(|| "未找到该程序。".to_string())?;
    let command = if !app.quiet_uninstall_string.is_empty() {
        app.quiet_uninstall_string.clone()
    } else if !app.uninstall_string.is_empty() {
        app.uninstall_string.clone()
    } else {
        return Err("该程序没有提供卸载命令。".to_string());
    };
    let status = Command::new("cmd.exe")
        .args(["/C", &command])
        .status()
        .map_err(|e| format!("无法启动卸载程序：{e}"))?;
    Ok(UninstallResult {
        exit_code: status.code().unwrap_or(-1),
        command,
    })
}

#[tauri::command(async)]
fn backup_and_clean(request: CleanRequest) -> CleanResult {
    backup::run(&request)
}

#[tauri::command]
fn backup_dir_path() -> String {
    backup_dir().to_string_lossy().to_string()
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("无法打开 {path}：{e}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_apps,
            scan_leftovers,
            run_uninstall,
            backup_and_clean,
            backup_dir_path,
            open_path
        ])
        .run(tauri::generate_context!())
        .expect("error while running AI Cleaner");
}
