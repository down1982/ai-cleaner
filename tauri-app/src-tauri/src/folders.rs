//! Temporary, user-selected folders. The webview only passes selection IDs
//! back to Rust. A chosen folder is not a permanent change to the settings.
use crate::{clean, config, platform};
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize, Copy, Clone)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    History,
    Restore,
}

#[derive(serde::Serialize, Clone)]
pub struct Selection {
    id: u64,
    path: PathBuf,
    #[serde(skip)]
    identity: clean::DirectoryId,
}

pub struct Authorized {
    pub path: PathBuf,
    _guard: Option<File>,
}

impl Selection {
    fn new(id: u64, path: PathBuf) -> Result<Self, String> {
        let (_, identity) = clean::guard_directory(&path).map_err(|e| e.to_string())?;
        Ok(Selection { id, path, identity })
    }

    fn checked(&self, id: u64) -> Result<Authorized, String> {
        let changed = "所选目录已变化，请重新选择。";
        if self.id != id {
            return Err(changed.into());
        }
        let (guard, identity) = clean::guard_directory(&self.path).map_err(|e| e.to_string())?;
        if self.identity != identity {
            return Err(changed.into());
        }
        Ok(Authorized {
            path: self.path.clone(),
            _guard: Some(guard),
        })
    }
}

#[derive(Default)]
pub struct Choices {
    history: Option<Selection>,
    restore: Option<Selection>,
}

impl Choices {
    pub fn choose(
        &mut self,
        parent: usize,
        purpose: Purpose,
        id: u64,
    ) -> Result<Option<Selection>, String> {
        let title = match purpose {
            Purpose::History => "选择包含 AI Cleaner 备份 ZIP 的目录",
            Purpose::Restore => "选择位置，恢复时将在这里新建文件夹",
        };
        let Some(path) = platform::choose_directory(parent, title)? else {
            return Ok(None);
        };
        let selected = Selection::new(id, path.into())?;
        match purpose {
            Purpose::History => {
                self.history = Some(selected.clone());
                self.restore = None;
            }
            Purpose::Restore => self.restore = Some(selected.clone()),
        }
        Ok(Some(selected))
    }

    pub fn source(&self, id: Option<u64>) -> Result<Authorized, String> {
        match id {
            None => Ok(Authorized {
                path: config::checked()?.backup_dir.into(),
                _guard: None,
            }),
            Some(id) => self
                .history
                .as_ref()
                .ok_or("请重新选择备份目录。")?
                .checked(id),
        }
    }

    pub fn target(&self, id: Option<u64>) -> Result<Option<Authorized>, String> {
        id.map(|id| {
            self.restore
                .as_ref()
                .ok_or("请重新选择恢复位置。")?
                .checked(id)
        })
        .transpose()
    }

    pub fn open_history(&self, path: &Path) -> Result<Option<Authorized>, String> {
        self.history
            .as_ref()
            .filter(|s| s.path == path)
            .map(|s| s.checked(s.id))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_are_scoped_and_replaced_directories_need_new_consent() {
        let fixture = crate::tests::Fixture::new();
        let dir = fixture.path.join("数据副本");
        std::fs::create_dir(&dir).unwrap();
        let selected = Selection::new(31, dir.clone()).unwrap();
        let choices = Choices {
            history: Some(selected),
            restore: None,
        };
        assert!(choices.source(Some(31)).is_ok());
        assert!(choices.target(Some(31)).is_err());
        assert!(choices.source(Some(32)).is_err());
        std::fs::rename(&dir, fixture.path.join("old")).unwrap();
        std::fs::create_dir(&dir).unwrap();
        assert!(choices.source(Some(31)).is_err());
        assert!(choices.open_history(&dir).is_err());
    }
}
