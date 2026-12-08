use serde::{Deserialize, Serialize};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub install_date: String,
    pub size_kb: u64,
    pub install_location: String,
    pub install_type: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub ai_profile: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Leftover {
    pub id: String,
    pub kind: String,
    pub path: String,
    pub dir_part: String,
    pub name_part: String,
    pub owner: String,
    pub size: u64,
    pub file_count: u64,
    pub group: String,
    pub selectable: bool,
    pub default_selected: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub app_name: String,
    pub ai_supported: bool,
    pub items: Vec<Leftover>,
    pub backup_dir: String,
    pub zip_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanRequest {
    pub app_name: String,
    pub items: Vec<CleanItem>,
    pub zip_name: String,
    pub read_only_count: usize,
    pub unselected_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanItem {
    pub kind: String,
    pub path: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CleanResult {
    pub ok: bool,
    pub cleaned_items: usize,
    pub cleaned_files: u64,
    pub freed_bytes: u64,
    pub zip_name: String,
    pub zip_path: String,
    pub zip_size: u64,
    pub zip_entries: u64,
    pub backup_dir: String,
    pub read_only_count: usize,
    pub unselected_count: usize,
    pub failure: Option<CleanFailure>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CleanFailure {
    pub message: String,
    pub detail: String,
    pub zip_kept: String,
    pub next_steps: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub exit_code: i32,
    pub command: String,
}
