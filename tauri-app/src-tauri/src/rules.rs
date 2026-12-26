use crate::model::{AppEntry, CliProduct, Install};
#[cfg(windows)]
use crate::util;
use crate::util::from_hex;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
#[cfg(windows)]
use std::time::Duration;

const MAX_BUNDLE: usize = 512 * 1024;
const MAX_AGE: i64 = 30 * 86400;
const DOMAIN: &[u8] = b"AI Cleaner Windows catalog v1\0";
const EMBEDDED: &str = include_str!("../rules/baseline.json");
#[cfg_attr(not(windows), allow(dead_code))]
const PRODUCTION: &str = include_str!("../rules/production.json");

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    schema: u32,
    profiles: Vec<Profile>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Profile {
    id: String,
    #[serde(default)]
    npm: Vec<String>,
    #[serde(default)]
    msix: Vec<String>,
    #[serde(default)]
    win32: Vec<WinRule>,
    #[serde(default, rename = "bundleIds")]
    bundle_ids: Vec<String>,
}

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct WinRule {
    name: String,
    publisher: String,
    #[serde(default)]
    version_suffix: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    schema: u32,
    revision: u64,
    issued_at: i64,
    expires_at: i64,
    sha256: String,
    bytes: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    signed: String,
    signature: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cache {
    manifest: Signed,
    bundle: String,
    #[serde(default)]
    etag: Option<String>,
}

#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Deployment {
    base_url: String,
    public_key: String,
}

pub struct Updates {
    #[cfg_attr(not(windows), allow(dead_code))]
    base: String,
    key: VerifyingKey,
    dir: PathBuf,
}

impl Catalog {
    pub fn baseline() -> Self {
        Self::parse(EMBEDDED).expect("invalid bundled application catalog")
    }

    fn parse(bundle: &str) -> Result<Self, String> {
        let catalog: Self = serde_json::from_str(bundle).map_err(|e| e.to_string())?;
        if catalog.schema != 1 || catalog.profiles.len() > 1024 {
            return Err("规则格式或条目上限无效。".into());
        }
        let mut ids = BTreeSet::new();
        let mut selectors = BTreeSet::new();
        for profile in &catalog.profiles {
            if profile.id.is_empty()
                || profile.id.len() > 64
                || !profile
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !ids.insert(&profile.id)
            {
                return Err("规则应用 ID 无效或重复。".into());
            }
            for name in &profile.npm {
                if !crate::npm::valid_name(name)
                    || !selectors.insert(("npm", name.to_lowercase(), String::new()))
                {
                    return Err("npm 匹配项无效或重复。".into());
                }
            }
            for family in &profile.msix {
                if family.is_empty()
                    || !family
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    || !selectors.insert(("msix", family.to_lowercase(), String::new()))
                {
                    return Err("MSIX 匹配项无效或重复。".into());
                }
            }
            for rule in &profile.win32 {
                if rule.name.trim().is_empty()
                    || rule.publisher.trim().is_empty()
                    || !selectors.insert((
                        "win32",
                        rule.name.to_lowercase(),
                        rule.publisher.to_lowercase(),
                    ))
                {
                    return Err("Windows 匹配项无效或重复。".into());
                }
            }
        }
        Ok(catalog)
    }

    pub fn identify(&self, app: &AppEntry) -> Option<&str> {
        // Inventory-only built-in detection. Signed remote rules, data paths
        // and backup/uninstall support remain unchanged.
        if matches!(app.install, Install::StandaloneCli(CliProduct::Antigravity)) {
            return Some(CliProduct::Antigravity.profile());
        }
        self.profiles
            .iter()
            .find(|profile| match &app.install {
                Install::Msix { family, .. } => {
                    profile.msix.iter().any(|f| f.eq_ignore_ascii_case(family))
                }
                Install::Npm { package, .. } => {
                    profile.npm.iter().any(|p| p.eq_ignore_ascii_case(package))
                }
                #[cfg(windows)]
                Install::Managed { package, .. } => {
                    profile.npm.iter().any(|p| p.eq_ignore_ascii_case(package))
                }
                Install::Other if matches!(app.kind.as_str(), "npm" | "pnpm" | "bun" | "yarn") => {
                    profile
                        .npm
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&app.name))
                }
                Install::Win32 { .. } => profile.win32.iter().any(|rule| {
                    if !rule.publisher.eq_ignore_ascii_case(app.publisher.trim()) {
                        return false;
                    }
                    let name = app.name.trim().to_lowercase();
                    let expected = rule.name.to_lowercase();
                    name == expected
                        || rule.version_suffix
                            && name
                                .strip_prefix(&expected)
                                .and_then(|rest| rest.strip_prefix(' '))
                                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
                }),
                Install::StandaloneCli(product) => profile.id == product.profile(),
                Install::MacApp { bundle_id, .. } => profile
                    .bundle_ids
                    .iter()
                    .any(|id| id.eq_ignore_ascii_case(bundle_id)),
                Install::Other => false,
            })
            .map(|profile| profile.id.as_str())
            .or_else(|| identify_heuristic(app))
    }
}

const EXCLUDED_NON_AI_IDS: &[&str] = &[
    "com.eyelocal.aicleaner",
    "com.google.chrome",
    "com.microsoft.edgemac",
    "md.obsidian",
    "com.tiylabs.plume",
    "com.depthpicture.pixpin",
    "com.liguangming.shadowrocket",
    "com.interceptsuite.proxybridge",
];

const EXCLUDED_NON_AI_PREFIXES: &[&str] = &[
    "com.apple.",
    "com.docker.",
    "com.jetbrains.",
    "com.adobe.",
    "com.tencent.xinwechat",
    "com.tencent.meeting",
    "com.baidu.",
    "com.kingsoft.",
    "com.epicgames.",
    "com.unity3d.",
    "org.godotengine.",
    "com.obsproject.",
    "io.tailscale.",
    "com.youqu.todesk.",
    "com.netease.",
    "com.lemon.",
    "io.github.clash-verge-rev.",
    "org.jkiss.dbeaver.",
    "com.panabit.",
    "ely.zacharyzhang.",
];

const AI_BUNDLE_SEGMENTS: &[&str] = &[
    "ai",
    "llm",
    "gpt",
    "chatgpt",
    "claude",
    "codex",
    "copilot",
    "ollama",
    "mcp",
    "agent",
    "agents",
    "aibot",
    "openbot",
    "kiro",
    "kirocrew",
    "hermes",
    "dsbot",
    "openmausbot",
    "lmstudio",
    "anythingllm",
    "deepseek",
    "kimi",
    "qwen",
    "perplexity",
    "mistral",
];

const AI_NAME_TOKENS: &[&str] = &[
    "ai",
    "llm",
    "gpt",
    "chatgpt",
    "claude",
    "codex",
    "copilot",
    "ollama",
    "mcp",
    "agent",
    "agents",
    "bot",
    "deepseek",
    "kimi",
    "qwen",
    "perplexity",
    "hermes",
    "kiro",
];

const AI_PUBLISHERS: &[&str] = &[
    "openai",
    "anthropic",
    "nous research",
    "perplexity",
    "moonshot",
    "deepseek",
    "anysphere",
    "codeium",
    "stably ai",
    "synthetify labs",
    "mistral ai",
    "element labs",
    "mintplex labs",
];

fn split_app_tokens(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();

    for (idx, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current).to_lowercase());
            }
            continue;
        }
        if !current.is_empty() && ch.is_ascii_uppercase() {
            let prev = chars[idx - 1];
            let next_is_lower = chars.get(idx + 1).is_some_and(|c| c.is_ascii_lowercase());
            if prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_is_lower)
            {
                tokens.push(std::mem::take(&mut current).to_lowercase());
            }
        }
        current.push(ch);
    }
    if !current.is_empty() {
        tokens.push(current.to_lowercase());
    }
    tokens
}

fn is_excluded_non_ai(app_id: &str, bundle_id: Option<&str>, name_lower: &str) -> bool {
    if name_lower == "ai cleaner"
        || app_id.contains("com.eyelocal.aicleaner")
        || name_lower.contains("noise cancel")
    {
        return true;
    }
    if let Some(bid) = bundle_id {
        if EXCLUDED_NON_AI_IDS.contains(&bid)
            || EXCLUDED_NON_AI_PREFIXES
                .iter()
                .any(|prefix| bid.starts_with(prefix))
        {
            return true;
        }
    }
    false
}

fn identify_heuristic(app: &AppEntry) -> Option<&'static str> {
    let bid_lower = match &app.install {
        Install::MacApp { bundle_id, .. } => Some(bundle_id.to_ascii_lowercase()),
        _ => None,
    };
    let name_lower = app.name.trim().to_ascii_lowercase();
    let id_lower = app.id.trim().to_ascii_lowercase();

    if is_excluded_non_ai(&id_lower, bid_lower.as_deref(), &name_lower) {
        return None;
    }

    if let Some(bid) = bid_lower.as_deref() {
        if bid.starts_with("ai.") {
            return Some("detected-ai");
        }
        for seg in bid.split('.') {
            if AI_BUNDLE_SEGMENTS.contains(&seg) {
                return Some("detected-ai");
            }
            if seg.len() >= 5
                && seg.ends_with("bot")
                && !matches!(seg, "robot" | "reboot" | "about")
            {
                return Some("detected-ai");
            }
        }
    }

    let tokens = split_app_tokens(&app.name);
    if tokens
        .iter()
        .any(|tok| AI_NAME_TOKENS.contains(&tok.as_str()))
    {
        return Some("detected-ai");
    }

    let compact: String = app
        .name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if matches!(
        compact.as_str(),
        "deepseek" | "kirocrew" | "openbot" | "openmausbot" | "lmstudio" | "anythingllm"
    ) {
        return Some("detected-ai");
    }

    let publisher_lower = app.publisher.trim().to_ascii_lowercase();
    if !publisher_lower.is_empty() && AI_PUBLISHERS.iter().any(|p| publisher_lower.contains(p)) {
        return Some("detected-ai");
    }

    None
}

#[cfg(test)]
fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Updates {
    pub fn configured() -> Option<Self> {
        #[cfg(not(windows))]
        {
            return None;
        }
        #[cfg(windows)]
        {
            if option_env!("AICLEANER_RULES_OFFLINE") == Some("1") {
                return None;
            }
            let deployment: Deployment = serde_json::from_str(PRODUCTION).ok()?;
            let (base, public_key) = match (
                option_env!("AICLEANER_RULES_BASE_URL"),
                option_env!("AICLEANER_RULES_PUBLIC_KEY"),
            ) {
                (Some(base), Some(key)) => (base, key),
                (None, None) => (&*deployment.base_url, &*deployment.public_key),
                _ => return None,
            };
            let base = base.trim_end_matches('/');
            let key = VerifyingKey::from_bytes(&from_hex(public_key).ok()?).ok()?;
            if !base.starts_with("https://") || base.contains(['?', '#', '@', '\\']) {
                return None;
            }
            let dir = util::env_dir("LOCALAPPDATA")?
                .join("AICleaner")
                .join("rules-v1");
            Some(Self {
                base: base.into(),
                key,
                dir,
            })
        }
    }

    fn metadata(&self, envelope: &Signed) -> Result<Manifest, String> {
        let mut message = DOMAIN.to_vec();
        message.extend_from_slice(envelope.signed.as_bytes());
        let signature = Signature::from_bytes(&from_hex(&envelope.signature)?);
        self.key
            .verify_strict(&message, &signature)
            .map_err(|_| "规则清单签名无效。")?;
        let info: Manifest = serde_json::from_str(&envelope.signed).map_err(|e| e.to_string())?;
        if info.schema != 1
            || info.revision == 0
            || info.bytes == 0
            || info.bytes > MAX_BUNDLE
            || !info
                .expires_at
                .checked_sub(info.issued_at)
                .is_some_and(|age| (1..=MAX_AGE).contains(&age))
        {
            return Err("规则清单版本、大小或有效期无效。".into());
        }
        let _ = from_hex::<32>(&info.sha256)?;
        Ok(info)
    }

    fn active(info: &Manifest, now: i64) -> bool {
        info.issued_at <= now && now < info.expires_at
    }

    fn verified_catalog(&self, info: &Manifest, bundle: &str) -> Result<Catalog, String> {
        if bundle.len() != info.bytes
            || <[u8; 32]>::from(Sha256::digest(bundle.as_bytes())) != from_hex(&info.sha256)?
        {
            return Err("规则包摘要与签名清单不一致。".into());
        }
        let mut catalog = Catalog::parse(bundle)?;
        // A newer profile can replace its baseline selectors. Cleanup capabilities are independent.
        let overridden: BTreeSet<_> = catalog.profiles.iter().map(|p| p.id.clone()).collect();
        catalog.profiles.extend(
            Catalog::baseline()
                .profiles
                .into_iter()
                .filter(|p| !overridden.contains(&p.id)),
        );
        Ok(catalog)
    }

    fn cache(&self) -> Option<(Cache, Manifest)> {
        let file = File::open(self.dir.join("catalog.json")).ok()?;
        let mut raw = Vec::new();
        file.take((MAX_BUNDLE * 3) as u64)
            .read_to_end(&mut raw)
            .ok()?;
        let cache: Cache = serde_json::from_slice(&raw).ok()?;
        let info = self.metadata(&cache.manifest).ok()?;
        self.verified_catalog(&info, &cache.bundle).ok()?;
        Some((cache, info))
    }

    pub fn expires_at(&self) -> Option<i64> {
        self.cache().map(|(_, manifest)| manifest.expires_at)
    }

    pub fn offline(&self) -> (Catalog, Option<u64>) {
        let loaded = self.cache().and_then(|(cache, info)| {
            Self::active(&info, chrono::Utc::now().timestamp()).then_some(())?;
            Some((
                self.verified_catalog(&info, &cache.bundle).ok()?,
                Some(info.revision),
            ))
        });
        loaded.unwrap_or_else(|| (Catalog::baseline(), None))
    }

    #[cfg(windows)]
    fn get(
        &self,
        name: &str,
        max: usize,
        etag: Option<&str>,
    ) -> Result<Option<(String, Option<String>)>, String> {
        #[cfg(test)]
        let protocol = if self.base.starts_with("http://127.0.0.1:") {
            "=http"
        } else {
            "=https"
        };
        #[cfg(not(test))]
        let protocol = "=https";
        let url = format!("{}/{}", self.base, name);
        let mut command = Command::new(crate::system::system_program("curl.exe"));
        command.args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            protocol,
            "--connect-timeout",
            "3",
            "--max-time",
            "8",
            "--max-filesize",
            &max.to_string(),
            "--write-out",
            "\n%{http_code}\n%header{etag}",
        ]);
        if let Some(etag) = etag {
            command.args(["--header", &format!("If-None-Match: {etag}")]);
        }
        let output = crate::system::probe(command.args(["--", &url]), Duration::from_secs(10))?;
        if !output.status.success() || output.stdout.len() > max + 260 {
            return Err("规则服务暂不可用。".into());
        }
        let raw = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
        let (body_and_status, tag) = raw.rsplit_once('\n').ok_or("无法读取规则响应头。")?;
        match body_and_status.rsplit_once('\n') {
            Some(("", "304")) if etag.is_some() => Ok(None),
            Some((body, "200")) if body.len() <= max => {
                Ok(Some((body.into(), valid_etag(tag).map(str::to_string))))
            }
            _ => Err("规则服务返回了无效响应。".into()),
        }
    }

    #[cfg(not(windows))]
    fn get(
        &self,
        _name: &str,
        _max: usize,
        _etag: Option<&str>,
    ) -> Result<Option<(String, Option<String>)>, String> {
        Err("当前系统暂不支持在线规则更新。".into())
    }

    pub fn refresh(&self) -> Result<Option<u64>, String> {
        let cached = self.cache();
        let etag = cached
            .as_ref()
            .filter(|(_, info)| Self::active(info, chrono::Utc::now().timestamp()))
            .and_then(|(cache, _)| cache.etag.as_deref())
            .and_then(valid_etag);
        let Some((raw, etag)) = self.get("manifest.json", 16384, etag)? else {
            return Ok(None);
        };
        let manifest: Signed = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let info = self.metadata(&manifest)?;
        if !Self::active(&info, chrono::Utc::now().timestamp()) {
            return Err("规则清单已过期或尚未生效。".into());
        }
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let mut lock_opts = OpenOptions::new();
        lock_opts.create(true).truncate(false).write(true);
        #[cfg(windows)]
        lock_opts.share_mode(0);
        let _lock = lock_opts
            .open(self.dir.join("update.lock"))
            .map_err(|e| e.to_string())?;
        if let Some((_, cached)) = self.cache() {
            if cached.revision > info.revision
                || cached.revision == info.revision && cached.sha256 != info.sha256
            {
                return Err("拒绝旧版本或同版本不同内容的规则。".into());
            }
            if cached.revision == info.revision && cached.expires_at >= info.expires_at {
                return Ok(None);
            }
        }
        let (bundle, _) = self
            .get(
                &format!("revisions/{}.json", info.revision),
                info.bytes,
                None,
            )?
            .ok_or("未收到规则包。")?;
        self.verified_catalog(&info, &bundle)?;
        let raw = serde_json::to_vec(&Cache {
            manifest,
            bundle,
            etag,
        })
        .map_err(|e| e.to_string())?;
        publish_cache(&self.dir, &raw).map_err(|e| e.to_string())?;
        Ok(Some(info.revision))
    }
}

fn valid_etag(value: &str) -> Option<&str> {
    let value = value.trim();
    if value.len() > 255 {
        return None;
    }
    let quoted = value.strip_prefix("W/").unwrap_or(value);
    let token = quoted.strip_prefix('"')?.strip_suffix('"')?;
    token
        .bytes()
        .all(|b| b.is_ascii_graphic() && b != b'"')
        .then_some(value)
}

fn publish_cache(dir: &Path, raw: &[u8]) -> std::io::Result<()> {
    let partial = dir.join(format!(
        "catalog-{}-{}.tmp",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)?;
    let written = file.write_all(raw).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| fs::rename(&partial, dir.join("catalog.json")));
    if result.is_err() {
        let _ = fs::remove_file(partial);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use crate::system;
    #[cfg(windows)]
    use std::net::{TcpListener, TcpStream};
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;

    #[test]
    fn expired_signed_cache_falls_back_to_the_builtin_catalog() {
        use ed25519_dalek::{Signer, SigningKey};
        let fixture = crate::tests::Fixture::new();
        let key = SigningKey::from_bytes(&[41; 32]);
        let updates = Updates {
            base: "https://example.invalid".into(),
            key: key.verifying_key(),
            dir: fixture.path.clone(),
        };
        let now = chrono::Utc::now().timestamp();
        let bundle = r#"{"schema":1,"profiles":[]}"#.to_string();
        let signed =
            serde_json::json!({"schema":1,"revision":20,"issuedAt":now-86401,"expiresAt":now-1,
            "sha256":hex_sha256(bundle.as_bytes()),"bytes":bundle.len()})
            .to_string();
        let message = [DOMAIN, signed.as_bytes()].concat();
        let signature = key
            .sign(&message)
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let cache = Cache {
            manifest: Signed { signed, signature },
            bundle,
            etag: None,
        };
        fs::write(
            updates.dir.join("catalog.json"),
            serde_json::to_vec(&cache).unwrap(),
        )
        .unwrap();
        assert_eq!(updates.cache().unwrap().1.revision, 20);
        let (fallback, revision) = updates.offline();
        assert_eq!(revision, None);
        assert!(fallback.profiles.iter().any(|p| p.id == "codex"));
    }

    #[test]
    fn catalog_schema_cannot_supply_cleanup_policy() {
        assert!(Catalog::parse(
            r#"{"schema":1,"profiles":[{"id":"codex","deletePaths":["anywhere"]}]}"#
        )
        .is_err());
    }

    #[cfg(windows)]
    struct Server(std::process::Child);
    #[cfg(windows)]
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "runs the release publisher and HTTP API with a temporary signing key"]
    fn published_rules_validate_and_survive_network_loss() {
        let fixture = crate::tests::Fixture::new();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let publisher = root.join("rules-api").join("publish.mjs");
        let server = root.join("rules-api").join("server.mjs");
        let key_path = fixture.path.join("test-private.pem");
        let public = fixture.path.join("public");
        let catalog = fixture.path.join("catalog.json");
        fs::write(
            &catalog,
            r#"{"schema":1,"profiles":[{"id":"fixture-ai","npm":["fixture-ai"]}]}"#,
        )
        .unwrap();
        let key_result = system::probe(
            Command::new("node.exe")
                .arg(&publisher)
                .arg("keygen")
                .arg(&key_path),
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(
            key_result.status.success(),
            "{}",
            String::from_utf8_lossy(&key_result.stderr)
        );
        let key = VerifyingKey::from_bytes(
            &from_hex(String::from_utf8_lossy(&key_result.stdout).trim()).unwrap(),
        )
        .unwrap();
        let publish = |revision: &str| {
            let result = system::probe(
                Command::new("node.exe")
                    .arg(&publisher)
                    .arg("publish")
                    .arg(&catalog)
                    .arg(revision)
                    .arg(&public)
                    .arg(&key_path),
                Duration::from_secs(5),
            )
            .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        };
        publish("1");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let server = Server(
            Command::new("node.exe")
                .arg(server)
                .arg(&public)
                .arg(address.port().to_string())
                .env("HOST", "127.0.0.1")
                .creation_flags(0x0800_0000)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
        let base = format!("http://{address}/v1/rules/windows/stable");
        assert!(
            (0..80).any(|_| {
                if TcpStream::connect(address).is_ok() {
                    true
                } else {
                    std::thread::sleep(Duration::from_millis(25));
                    false
                }
            }),
            "API server did not start"
        );
        let updates = Updates {
            base,
            key,
            dir: fixture.path.join("cache"),
        };
        assert_eq!(updates.offline().1, None);
        assert_eq!(updates.refresh().unwrap(), Some(1));
        assert_eq!(updates.refresh().unwrap(), None);
        assert_eq!(updates.offline().1, Some(1));
        assert!(updates
            .offline()
            .0
            .profiles
            .iter()
            .any(|p| p.id == "fixture-ai"));
        let release = public.join(r"v1\rules\windows\stable");
        let old = fs::read(release.join("manifest.json")).unwrap();
        publish("2");
        fs::write(release.join(r"revisions\2.json"), b"tampered catalog").unwrap();
        assert!(updates.refresh().is_err());
        assert_eq!(updates.offline().1, Some(1));
        publish("3");
        let mut envelope: Signed =
            serde_json::from_slice(&fs::read(release.join("manifest.json")).unwrap()).unwrap();
        envelope.signature = "00".repeat(64);
        fs::write(
            release.join("manifest.json"),
            serde_json::to_vec(&envelope).unwrap(),
        )
        .unwrap();
        assert!(updates.refresh().is_err());
        fs::remove_file(release.join("manifest.json")).unwrap();
        publish("3");
        assert_eq!(updates.refresh().unwrap(), Some(3));
        fs::write(release.join("manifest.json"), old).unwrap();
        assert!(updates.refresh().is_err());
        drop(server);
        assert!(updates.refresh().is_err());
        assert_eq!(updates.offline().1, Some(3));
        assert!(updates.offline().0.profiles.iter().any(|p| p.id == "codex"));
    }

    #[test]
    fn macos_bundle_ids_identify_installed_ai_apps() {
        let catalog = Catalog::baseline();
        let cases = [
            ("com.google.antigravity", "Antigravity", "antigravity"),
            ("com.anthropic.claudefordesktop", "Claude", "claude"),
            ("com.openai.codex", "ChatGPT", "codex"),
            ("com.ccswitch.desktop", "CC Switch", "cc-switch"),
            (
                "com.jlcodes.cockpit-tools",
                "Cockpit Tools",
                "cockpit-tools",
            ),
            ("com.tencent.workbuddy.mac", "WorkBuddy", "workbuddy"),
            ("com.t3tools.t3code", "T3 Code (Nightly)", "t3-code"),
            ("com.javis.tokenmonitor", "Token Monitor", "token-monitor"),
            ("app.openbot.desktop", "OpenBot", "openbot"),
            ("com.amazon.kiro.crew", "Kiro Crew", "kirocrew"),
            ("com.nousresearch.hermes.setup", "Hermes", "hermes"),
            ("com.openmausbot.app", "OpenMausBot", "openmausbot"),
            ("io.github.fei2411.dsbot", "DS Bot", "ds-bot"),
        ];
        for (bundle_id, name, expected_profile) in cases {
            let entry = AppEntry {
                id: format!("macapp|{bundle_id}"),
                name: name.into(),
                publisher: String::new(),
                version: "1.0.0".into(),
                install_date: String::new(),
                size_kb: 0,
                install_location: format!("/Applications/{name}.app"),
                install_type: "macOS 应用 (.app)".into(),
                uninstall_string: String::new(),
                icon_source: None,
                action_token: String::new(),
                backup_profile: None,
                ai_profile: None,
                kind: "app".into(),
                has_npm: false,
                can_uninstall: true,
                install: Install::MacApp {
                    bundle_id: bundle_id.into(),
                    app_path: PathBuf::from(format!("/Applications/{name}.app")),
                },
                data_profile: None,
            };
            assert_eq!(
                catalog.identify(&entry),
                Some(expected_profile),
                "bundle_id {bundle_id} should match {expected_profile}"
            );
        }
    }

    #[test]
    fn heuristic_identifies_unknown_ai_apps_without_false_positives() {
        let catalog = Catalog::baseline();
        let make_mac = |bid: &str, name: &str, pub_name: &str| AppEntry {
            id: format!("macapp|{bid}"),
            name: name.into(),
            publisher: pub_name.into(),
            version: "1.0.0".into(),
            install_date: String::new(),
            size_kb: 0,
            install_location: format!("/Applications/{name}.app"),
            install_type: "macOS 应用 (.app)".into(),
            uninstall_string: String::new(),
            icon_source: None,
            action_token: String::new(),
            backup_profile: None,
            ai_profile: None,
            kind: "app".into(),
            has_npm: false,
            can_uninstall: true,
            install: Install::MacApp {
                bundle_id: bid.into(),
                app_path: PathBuf::from(format!("/Applications/{name}.app")),
            },
            data_profile: None,
        };

        for (bid, name, publisher) in [
            ("com.example.superagent", "SuperAgent", "Example"),
            ("io.example.foobot", "FooBot", "Example"),
            ("ai.acme.coder", "Acme Coder", "Acme"),
            ("dev.my.studio", "MyLLM Studio", "Indie"),
            ("com.other.unknown", "Assistant", "Mistral AI"),
        ] {
            let entry = make_mac(bid, name, publisher);
            assert_eq!(
                catalog.identify(&entry),
                Some("detected-ai"),
                "expected heuristic match for {bid} / {name}"
            );
        }

        for (bid, name, publisher) in [
            ("com.eyelocal.aicleaner", "AI Cleaner", "eyelocal"),
            ("com.apple.Safari", "Safari", "Apple"),
            ("ely.zacharyzhang.office.mail", "ElyMail", "ZacharyZhang"),
            ("io.tailscale.ipn.macsys", "Tailscale", "Tailscale"),
            ("com.docker.docker", "Docker", "Docker Inc."),
            ("com.jetbrains.pycharm", "PyCharm", "JetBrains"),
            ("md.obsidian", "Obsidian", "Dynalist"),
            ("com.tencent.xinWeChat", "WeChat", "Tencent"),
            ("com.tiylabs.plume", "Plume", "TiyLabs"),
            ("org.godotengine.godot", "Godot", "Godot"),
            ("com.example.robot", "RobotControl", "Robotics"),
            (
                "com.asus.audio",
                "AI Noise Cancelation Audio Software",
                "ASUSTeK",
            ),
        ] {
            let entry = make_mac(bid, name, publisher);
            assert_eq!(
                catalog.identify(&entry),
                None,
                "unexpected false positive for {bid} / {name}"
            );
        }

        let croli = AppEntry {
            id: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\c5d7013e\系统 · 64 位".into(),
            name: "Croli 0.0.24 (所有用户)".into(),
            publisher: "STARRYY PRIVATE LIMITED".into(),
            version: "0.0.24".into(),
            install_date: String::new(),
            size_kb: 0,
            install_location: r"C:\Program Files\Croli".into(),
            install_type: "系统 · 64 位".into(),
            uninstall_string: String::new(),
            icon_source: None,
            action_token: String::new(),
            backup_profile: None,
            ai_profile: None,
            kind: "app".into(),
            has_npm: false,
            can_uninstall: true,
            install: Install::Win32 {
                branch: crate::model::RegistryBranch::Machine64,
                subkey: "c5d7013e".into(),
                msi: false,
            },
            data_profile: None,
        };
        assert_eq!(catalog.identify(&croli), Some("croli"));
    }
}
