use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Serialize)]
pub enum CliProduct {
    Codex,
    Claude,
    Gemini,
    OpenCode,
    Antigravity,
}

impl CliProduct {
    pub fn profile(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Gemini => "gemini-cli",
            Self::OpenCode => "opencode",
            Self::Antigravity => "antigravity-cli",
        }
    }
}

#[derive(Clone, Copy, Serialize)]
pub enum RegistryBranch {
    Machine64,
    Machine32,
    User,
}

#[derive(Clone, Serialize)]
#[cfg(windows)]
pub struct ManagerCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub target: PathBuf,
    pub proof: String,
}

#[derive(Clone, Serialize)]
pub enum Install {
    #[cfg(windows)]
    Managed {
        package: String,
        removal: Option<Box<ManagerCommand>>,
    },
    Win32 {
        branch: RegistryBranch,
        subkey: String,
        msi: bool,
    },
    Msix {
        full_name: String,
        family: String,
    },
    Npm {
        node: PathBuf,
        cli: PathBuf,
        prefix: PathBuf,
        package: String,
    },
    StandaloneCli(CliProduct),
    MacApp {
        bundle_id: String,
        app_path: PathBuf,
    },
    Other,
}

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
    #[serde(skip)]
    pub uninstall_string: String,
    #[serde(skip)]
    pub icon_source: Option<String>,
    pub action_token: String,
    pub backup_profile: Option<String>,
    pub ai_profile: Option<String>,
    pub kind: String,
    pub has_npm: bool,
    pub can_uninstall: bool,
    #[serde(skip)]
    pub install: Install,
    #[serde(skip)]
    pub data_profile: Option<String>,
}

impl AppEntry {
    pub fn local_backup_profile(&self) -> Option<&str> {
        match self.install {
            Install::StandaloneCli(CliProduct::Codex) => Some("codex"),
            Install::StandaloneCli(CliProduct::Claude) => Some("claude"),
            _ => self.data_profile.as_deref(),
        }
    }

    // Bind the user's confirmation to the observed install, including its native removal command.
    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let identity = (
            &self.id,
            &self.name,
            &self.publisher,
            &self.version,
            &self.install_location,
            &self.install_type,
            &self.install,
            &self.uninstall_string,
        );
        let Ok(bytes) = serde_json::to_vec(&identity) else {
            return String::new();
        };
        crate::util::hex(&Sha256::digest(bytes))
    }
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
    pub backup: bool,
    pub link_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_bucket: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip)]
    pub extra_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite_adapter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite_row_id: Option<String>,
}

impl Leftover {
    /// Shared by the Windows preview, dry run and actual cleanup.
    /// Old single-directory records have no category. Only match exact AI entries.
    pub fn is_session_for(&self, profile: &str) -> bool {
        self.category.as_deref() == Some("session")
            || (cfg!(windows)
                && self.group == "ai"
                && matches!(
                    (profile, self.name_part.as_str()),
                    ("codex", "sessions" | "archived_sessions" | "history.jsonl")
                        | ("claude", "projects" | "history.jsonl")
                ))
    }

    #[cfg(windows)]
    pub(crate) fn apply_session_default(&mut self, profile: &str) {
        if self.is_session_for(profile) {
            self.category = Some("session".into());
            self.default_selected = false;
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub plan_id: u64,
    pub backup_only: bool,
    #[serde(default)]
    pub in_app: bool,
    pub notice: Option<String>,
    pub app_name: String,
    pub ai_supported: bool,
    pub items: Vec<Leftover>,
    pub backup_dir: String,
    pub zip_name: String,
    pub backup_before_delete: bool,
    pub symlink_guard: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CleanRequest {
    pub plan_id: u64,
    pub item_ids: Vec<String>,
    #[serde(default)]
    pub skip_backup_for_caches: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub zip_name: String,
    pub zip_path: String,
    pub zip_size: u64,
    pub zip_entries: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CleanResult {
    pub ok: bool,
    pub cleaned_items: usize,
    pub cleaned_files: u64,
    pub freed_bytes: u64,
    pub links_removed: usize,
    pub retained_files: Vec<String>,
    pub backup: Option<BackupInfo>,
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
