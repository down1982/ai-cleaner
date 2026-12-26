//! Manual updates for the portable Windows client. This channel can save a
//! verified ZIP only. It cannot supply paths, URLs, commands or run an update.
#[cfg(windows)]
mod http;
#[cfg(not(windows))]
mod http {
    use crate::transfer::Transfer;
    pub(super) fn get(
        _url: &str,
        _limit: usize,
        _progress: Option<&mut Transfer<'_>>,
    ) -> Result<Vec<u8>, String> {
        Err("当前平台暂不支持自动更新下载。".into())
    }
}
#[cfg(all(test, windows))]
mod tests;

use crate::{
    clean,
    transfer::Transfer,
    util::{from_hex, hex},
};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const DOMAIN: &[u8] = b"AI Cleaner desktop Windows x64 v1\0";
#[cfg_attr(not(windows), allow(dead_code))]
const PRODUCTION: &str = include_str!("../updates/production.json");
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_MANIFEST: usize = 16384;
const MAX_ZIP: usize = 64 * 1024 * 1024;
const MAX_AGE: i64 = 90 * 86400;
const INVALID: &str = "软件更新清单无效。";
const SIGNATURE: &str = "软件更新签名无效，已阻止下载。";
const EXPIRED: &str = "软件更新清单已过期或尚未生效，请核对系统时间。";

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Deployment {
    base_url: String,
    public_key: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    payload: String,
    signature: String,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Release {
    schema: u8,
    channel: String,
    platform: String,
    pub version: String,
    published_at: i64,
    expires_at: i64,
    bytes: usize,
    pub sha256: String,
    notes: String,
}

pub struct Channel {
    base: String,
    key: VerifyingKey,
}

fn version(text: &str) -> Result<[u16; 3], String> {
    let mut parts = text.split('.');
    let mut numbers = [0u16; 3];
    for n in &mut numbers {
        let word = parts.next().ok_or(INVALID)?;
        *n = word.parse().map_err(|_| INVALID)?;
        if word != n.to_string() {
            return Err(INVALID.into());
        }
    }
    if parts.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(numbers)
}

impl Release {
    fn check_time(&self, now: i64) -> Result<(), String> {
        if self.published_at <= 0
            || self.expires_at <= self.published_at
            || self.published_at > now.saturating_add(300)
            || self.expires_at <= now
            || self.expires_at - self.published_at > MAX_AGE
        {
            return Err(EXPIRED.into());
        }
        Ok(())
    }

    fn validate(&self, now: i64) -> Result<(), String> {
        if self.schema != 1
            || self.platform != "windows-x64"
            || self.channel != "stable"
            || !(1..=MAX_ZIP).contains(&self.bytes)
            || self.notes.chars().count() > 600
            || self.notes.chars().any(|ch| {
                ch.is_control() || matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            || hex(&from_hex::<32>(&self.sha256)?) != self.sha256
        {
            return Err(INVALID.into());
        }
        version(&self.version)?;
        self.check_time(now)
    }

    fn compare(&self, current: &str, previous: Option<&Self>) -> Result<bool, String> {
        let current = version(current)?;
        let offered = version(&self.version)?;
        if offered < current
            || previous.is_some_and(|old| {
                version(&old.version).is_ok_and(|v| {
                    v > offered
                        || (v == offered
                            && (self.sha256 != old.sha256 || self.expires_at < old.expires_at))
                })
            })
        {
            return Err("更新清单版本回退或同一版本内容已变更，已停止更新。".into());
        }
        Ok(offered > current)
    }

    fn filename(&self) -> String {
        format!("AI-Cleaner-tauri-{}-windows-x64.zip", self.version)
    }

    fn verify_zip(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() != self.bytes
            || !bytes.starts_with(b"PK\x03\x04")
            || hex(&Sha256::digest(bytes)) != self.sha256
        {
            return Err("下载的 ZIP 大小或 SHA-256 不匹配，未保存更新。".into());
        }
        Ok(())
    }
}

impl Channel {
    pub fn production() -> Result<Self, String> {
        #[cfg(not(windows))]
        {
            return Err("当前版本暂不支持在线更新通道，请使用本机构建或发布包。".into());
        }
        #[cfg(windows)]
        {
            let config: Deployment = serde_json::from_str(PRODUCTION).map_err(|_| INVALID)?;
            if config.base_url
                != "https://down1982.github.io/ai-cleaner-rules/v1/client/windows-x64/stable"
            {
                return Err("软件更新地址配置无效。".into());
            }
            let key =
                VerifyingKey::from_bytes(&from_hex(&config.public_key)?).map_err(|_| SIGNATURE)?;
            if key.is_weak() {
                return Err(SIGNATURE.into());
            }
            Ok(Self {
                base: config.base_url,
                key,
            })
        }
    }

    fn verify_manifest(&self, raw: &[u8], now: i64) -> Result<Release, String> {
        if raw.len() > MAX_MANIFEST {
            return Err(INVALID.into());
        }
        let envelope: Signed = serde_json::from_slice(raw).map_err(|_| INVALID)?;
        let signature =
            Signature::from_bytes(&from_hex(&envelope.signature).map_err(|_| SIGNATURE)?);
        self.key
            .verify_strict(&[DOMAIN, envelope.payload.as_bytes()].concat(), &signature)
            .map_err(|_| SIGNATURE)?;
        let release: Release = serde_json::from_str(&envelope.payload).map_err(|_| INVALID)?;
        release.validate(now)?;
        Ok(release)
    }

    fn latest(&self) -> Result<Release, String> {
        let data = http::get(&format!("{}/manifest.json", self.base), MAX_MANIFEST, None)?;
        self.verify_manifest(&data, chrono::Utc::now().timestamp())
    }

    pub fn check(&self, previous: Option<&Release>) -> Result<Option<Release>, String> {
        let info = self.latest()?;
        Ok(info.compare(CURRENT, previous)?.then_some(info))
    }

    pub fn download(
        &self,
        info: &Release,
        dir: &Path,
        progress: &mut Transfer<'_>,
    ) -> Result<PathBuf, String> {
        if !info.compare(CURRENT, None)? {
            return Err("当前版本无需更新。".into());
        }
        self.save(info, dir, progress, crate::platform::register_download)
    }

    fn save(
        &self,
        info: &Release,
        dir: &Path,
        progress: &mut Transfer<'_>,
        register: impl FnOnce(&Path, &str) -> Result<(), String>,
    ) -> Result<PathBuf, String> {
        info.validate(chrono::Utc::now().timestamp())?;
        let (_guard, _) = clean::guard_directory(dir).map_err(|e| e.to_string())?;
        let target = dir.join(format!("AI-Cleaner-{}-windows-x64", info.version));
        if target.try_exists().map_err(|e| e.to_string())? {
            return Err("此目录已有同名版本，请换一个位置。原文件未修改。".into());
        }
        let filename = info.filename();
        let url = format!("{}/packages/{filename}", self.base);
        progress
            .phase("download", info.bytes as u64)
            .map_err(|e| e.to_string())?;
        let zip = http::get(&url, info.bytes, Some(progress))?;
        info.check_time(chrono::Utc::now().timestamp())?;
        info.verify_zip(&zip)?;
        progress.commit().map_err(|e| e.to_string())?;
        clean::save_download(&target, &filename, &zip, |path| register(path, &url))?;
        Ok(target)
    }
}
