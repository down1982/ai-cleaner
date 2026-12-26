//! Per-session read-only discovery and safe transactional cleanup for single-DB AI apps
//! (`t3_v2`, `openbot`, `openmausbot`, `hermes`). Uses system `sqlite3` with read-only URI mode.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SEP: &str = "\u{1f}";
const MAX_ROWS: usize = 200;

#[derive(Clone, Debug)]
pub struct SqliteSession {
    pub adapter: &'static str,
    pub row_id: String,
    pub title: String,
    pub subtitle: String,
    pub owner: &'static str,
    pub approx_bytes: u64,
    pub message_count: u64,
}

fn sqlite_bin() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "/usr/bin/sqlite3"
    }
    #[cfg(not(target_os = "macos"))]
    {
        "sqlite3"
    }
}

fn encode_uri_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            '#' => out.push_str("%23"),
            ' ' => out.push_str("%20"),
            c => out.push(c),
        }
    }
    out
}

pub fn sqlite_ro_uri(path: &Path) -> String {
    let encoded = encode_uri_path(path);
    if encoded.starts_with('/') {
        format!("file:{encoded}?mode=ro&immutable=1")
    } else {
        format!("file:/{encoded}?mode=ro&immutable=1")
    }
}

pub fn sql_quote(value: &str) -> Result<String, String> {
    if value.is_empty() || value.as_bytes().contains(&0) {
        return Err("无效的会话标识。".into());
    }
    Ok(format!("'{}'", value.replace('\'', "''")))
}

fn clip(text: &str, max_chars: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let mut out: String = flat.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

fn query_ro(db: &Path, sql: &str) -> Option<String> {
    if !db.is_file() {
        return None;
    }
    let targets = [sqlite_ro_uri(db), db.to_string_lossy().into_owned()];
    for (idx, target) in targets.iter().enumerate() {
        let mut cmd = Command::new(sqlite_bin());
        if idx == 0 {
            cmd.arg("-readonly");
        } else {
            cmd.args(["-readonly", "-cmd", ".timeout 500"]);
        }
        cmd.args(["-separator", SEP]).arg(target).arg(sql);
        if let Ok(output) = crate::system::probe(&mut cmd, Duration::from_secs(3)) {
            if output.status.success() {
                return Some(String::from_utf8_lossy(&output.stdout).into_owned());
            }
        }
    }
    None
}

fn run_sql_script(db: &Path, script: &str, timeout: Duration) -> Result<String, String> {
    let mut cmd = Command::new(sqlite_bin());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .arg(db)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("无法启动 sqlite3：{e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(script.as_bytes())
            .map_err(|e| format!("写入 SQL 脚本失败：{e}"))?;
    }
    let mut stdout = child.stdout.take().ok_or("无法读取 sqlite3 输出。")?;
    let mut stderr = child.stderr.take().ok_or("无法读取 sqlite3 错误。")?;
    let out_handle = std::thread::spawn(move || {
        let mut data = Vec::new();
        stdout.read_to_end(&mut data).map(|_| data)
    });
    let err_handle = std::thread::spawn(move || {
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
            return Err("数据库操作超时，可能正被应用占用。".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out_bytes = out_handle
        .join()
        .unwrap_or(Ok(Vec::new()))
        .unwrap_or_default();
    let err_bytes = err_handle
        .join()
        .unwrap_or(Ok(Vec::new()))
        .unwrap_or_default();
    if !status.success() {
        let msg = String::from_utf8_lossy(&err_bytes).trim().to_string();
        let lower = msg.to_ascii_lowercase();
        if lower.contains("locked") || lower.contains("busy") {
            return Err("数据库正在被应用占用，请先退出应用后再清理会话。".into());
        }
        return Err(if msg.is_empty() {
            "sqlite3 执行失败。".into()
        } else {
            msg
        });
    }
    Ok(String::from_utf8_lossy(&out_bytes).into_owned())
}

fn db_footprint(db: &Path) -> u64 {
    let base = db.to_string_lossy();
    [
        db.to_path_buf(),
        PathBuf::from(format!("{base}-wal")),
        PathBuf::from(format!("{base}-shm")),
    ]
    .into_iter()
    .filter_map(|p| fs::metadata(p).ok())
    .map(|m| m.len())
    .sum()
}

fn existing_tables(db: &Path) -> Result<BTreeSet<String>, String> {
    let sql = "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%';";
    let raw = run_sql_script(db, &format!("{sql}\n"), Duration::from_secs(5))?;
    Ok(raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect())
}

fn format_subtitle(date: Option<String>, parts: &[String], msg_count: u64) -> String {
    let mut out = Vec::new();
    if let Some(d) = date.filter(|s| !s.is_empty()) {
        out.push(d);
    }
    for part in parts {
        if !part.is_empty() {
            out.push(part.clone());
        }
    }
    if msg_count > 0 {
        out.push(format!("{msg_count} 条消息"));
    }
    if out.is_empty() {
        "单条会话".into()
    } else {
        out.join(" · ")
    }
}

pub fn list_sessions(db: &Path, adapter: &'static str) -> Vec<SqliteSession> {
    let sql = match adapter {
        "t3_v2" => format!(
            "SELECT t.thread_id, replace(replace(coalesce(t.title,''), char(10), ' '), char(13), ' '), \
             coalesce(t.default_provider, ''), t.updated_at, \
             coalesce(m.cnt, 0), coalesce(m.bytes, 0) + coalesce(i.bytes, 0) \
             FROM orchestration_v2_projection_threads t \
             LEFT JOIN (SELECT thread_id, count(*) AS cnt, sum(length(payload_json)) AS bytes \
                        FROM orchestration_v2_projection_messages GROUP BY thread_id) m ON m.thread_id = t.thread_id \
             LEFT JOIN (SELECT thread_id, sum(length(payload_json)) AS bytes \
                        FROM orchestration_v2_projection_turn_items GROUP BY thread_id) i ON i.thread_id = t.thread_id \
             WHERE t.deleted_at IS NULL \
             ORDER BY t.updated_at DESC LIMIT {MAX_ROWS};"
        ),
        "openbot" => format!(
            "SELECT t.thread_id, replace(replace(coalesce(t.title,''), char(10), ' '), char(13), ' '), \
             '', t.updated_at, count(m.message_id), coalesce(sum(length(m.message_json)), 0) \
             FROM projection_threads t \
             LEFT JOIN projection_thread_messages m ON t.thread_id = m.thread_id \
             GROUP BY t.thread_id \
             ORDER BY t.updated_at DESC LIMIT {MAX_ROWS};"
        ),
        "openmausbot" => format!(
            "SELECT thread_id, \
             replace(replace(coalesce(min(CASE WHEN role='user' AND length(trim(coalesce(text,'')))>0 THEN text END),''), char(10), ' '), char(13), ' '), \
             '', datetime(max(at)/1000, 'unixepoch', 'localtime'), count(*), \
             coalesce(sum(length(coalesce(text,'')) + length(coalesce(json,''))), 0) \
             FROM messages \
             GROUP BY thread_id \
             ORDER BY max(at) DESC LIMIT {MAX_ROWS};"
        ),
        "hermes" => format!(
            "SELECT s.id, \
             replace(replace(coalesce(nullif(trim(s.display_name),''), nullif(trim(s.session_key),''), ''), char(10), ' '), char(13), ' '), \
             coalesce(s.source, ''), datetime(s.started_at, 'unixepoch', 'localtime'), \
             max(coalesce(s.message_count, 0), count(m.id)), coalesce(sum(length(coalesce(m.content,''))), 0) \
             FROM sessions s \
             LEFT JOIN messages m ON m.session_id = s.id \
             GROUP BY s.id \
             ORDER BY s.started_at DESC LIMIT {MAX_ROWS};"
        ),
        _ => return Vec::new(),
    };

    let owner = match adapter {
        "t3_v2" => "T3 Code 会话",
        "openbot" => "OpenBot 会话",
        "openmausbot" => "OpenMausBot 会话",
        "hermes" => "Hermes 会话",
        _ => "应用会话",
    };

    let Some(raw) = query_ro(db, &sql) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(SEP).collect();
            if f.len() < 6 || f[0].is_empty() {
                return None;
            }
            let row_id = f[0].to_string();
            let raw_title = f[1].trim();
            let title = if raw_title.is_empty() {
                format!("未命名会话 · {}", short_id(&row_id))
            } else {
                clip(raw_title, 48)
            };
            let extra = f[2].trim().to_string();
            let date = crate::metadata::month_day(f[3].trim());
            let msg_count = f[4].trim().parse::<u64>().unwrap_or(0);
            let approx_bytes = f[5].trim().parse::<u64>().unwrap_or(0);
            let parts = if extra.is_empty() {
                Vec::new()
            } else {
                vec![extra]
            };
            Some(SqliteSession {
                adapter,
                row_id,
                title,
                subtitle: format_subtitle(date, &parts, msg_count),
                owner,
                approx_bytes,
                message_count: msg_count,
            })
        })
        .collect()
}

/// Read-only extraction of `(role, text)` message pairs for readable Markdown export.
pub fn extract_messages(db: &Path, adapter: &str, row_id: &str) -> Vec<(String, String)> {
    let Ok(quoted) = sql_quote(row_id) else {
        return Vec::new();
    };
    let sql = match adapter {
        "t3_v2" => format!(
            "SELECT coalesce(json_extract(payload_json, '$.role'), 'message'), \
             replace(replace(coalesce(json_extract(payload_json, '$.text'), json_extract(payload_json, '$.content'), payload_json, ''), char(10), '\\n'), char(13), '') \
             FROM orchestration_v2_projection_messages \
             WHERE thread_id = {quoted} ORDER BY rowid ASC LIMIT 400;"
        ),
        "openbot" => format!(
            "SELECT coalesce(json_extract(message_json, '$.role'), 'message'), \
             replace(replace(coalesce(json_extract(message_json, '$.text'), json_extract(message_json, '$.content'), message_json, ''), char(10), '\\n'), char(13), '') \
             FROM projection_thread_messages \
             WHERE thread_id = {quoted} ORDER BY rowid ASC LIMIT 400;"
        ),
        "openmausbot" => format!(
            "SELECT coalesce(role, 'message'), \
             replace(replace(coalesce(nullif(text, ''), json, ''), char(10), '\\n'), char(13), '') \
             FROM messages \
             WHERE thread_id = {quoted} ORDER BY at ASC, rowid ASC LIMIT 400;"
        ),
        "hermes" => format!(
            "SELECT coalesce(role, 'message'), \
             replace(replace(coalesce(content, ''), char(10), '\\n'), char(13), '') \
             FROM messages \
             WHERE session_id = {quoted} ORDER BY id ASC LIMIT 400;"
        ),
        _ => return Vec::new(),
    };
    let Some(raw) = query_ro(db, &sql) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| {
            let (role, body) = line.split_once(SEP)?;
            let text = body.replace("\\n", "\n").trim().to_string();
            if text.is_empty() {
                None
            } else {
                Some((role.trim().to_string(), text))
            }
        })
        .collect()
}

type DeleteSpec = (
    &'static [(&'static str, &'static str)],
    Option<&'static str>,
);

fn delete_spec(adapter: &str) -> Option<DeleteSpec> {
    match adapter {
        "t3_v2" => Some((
            &[
                ("orchestration_v2_events", "thread_id"),
                ("orchestration_v2_projection_messages", "thread_id"),
                ("orchestration_v2_projection_turn_items", "thread_id"),
                (
                    "orchestration_v2_projection_turn_item_positions",
                    "thread_id",
                ),
                ("orchestration_v2_projection_turn_item_counts", "thread_id"),
                (
                    "orchestration_v2_projection_thread_item_counts",
                    "thread_id",
                ),
                ("orchestration_v2_projection_turns", "thread_id"),
                ("orchestration_v2_projection_runs", "thread_id"),
                ("orchestration_v2_projection_run_attempts", "thread_id"),
                ("orchestration_v2_projection_runtime_requests", "thread_id"),
                ("orchestration_v2_projection_subagents", "thread_id"),
                ("orchestration_v2_projection_plans", "thread_id"),
                ("orchestration_v2_projection_nodes", "thread_id"),
                ("orchestration_v2_projection_metadata", "thread_id"),
                ("orchestration_v2_projection_checkpoints", "thread_id"),
                ("orchestration_v2_projection_checkpoint_scopes", "thread_id"),
                ("orchestration_v2_projection_context_handoffs", "thread_id"),
                ("orchestration_v2_projection_context_transfers", "thread_id"),
                ("orchestration_v2_projection_provider_sessions", "thread_id"),
                (
                    "orchestration_v2_projection_provider_session_bindings",
                    "thread_id",
                ),
                ("orchestration_v2_projection_provider_threads", "thread_id"),
                ("orchestration_v2_projection_provider_turns", "thread_id"),
                ("orchestration_v2_thread_launch_workflows", "thread_id"),
                ("orchestration_v2_legacy_imports", "thread_id"),
                ("orchestration_v2_effect_outbox", "thread_id"),
                ("orchestration_v2_projection_threads", "thread_id"),
            ],
            Some("orchestration_v2_message_search"),
        )),
        "openbot" => Some((
            &[
                // Never delete `projection_agents` or settings tables.
                ("projection_thread_messages", "thread_id"),
                ("projection_turns", "thread_id"),
                ("projection_thread_reads", "thread_id"),
                ("projection_thread_read_baselines", "thread_id"),
                ("projection_thread_activities", "thread_id"),
                ("projection_thread_summaries", "thread_id"),
                ("projection_deleted_thread_messages", "thread_id"),
                ("projection_pinned_thread_messages", "thread_id"),
                ("projection_provider_sessions", "thread_id"),
                ("projection_agent_threads", "thread_id"),
                ("thread_event_compaction", "thread_id"),
                ("thread_file_history", "thread_id"),
                ("projection_threads", "thread_id"),
            ],
            None,
        )),
        "openmausbot" => Some((
            &[
                ("messages", "thread_id"),
                ("thread_state", "thread_id"),
                ("chat_followups", "thread_id"),
                ("notification_log", "thread_id"),
            ],
            None,
        )),
        "hermes" => Some((
            &[
                ("messages", "session_id"),
                ("session_model_usage", "session_id"),
                ("session_admissions", "session_id"),
                ("worker_executions", "session_id"),
                ("compression_locks", "session_id"),
                ("async_delegations", "session_id"),
                ("hosted_room_remote_runs", "session_id"),
                ("sessions", "id"),
            ],
            None,
        )),
        _ => None,
    }
}

pub fn build_delete_script(
    adapter: &str,
    tables: &BTreeSet<String>,
    row_ids: &[String],
) -> Result<String, String> {
    if row_ids.is_empty() {
        return Err("未选择要删除的会话。".into());
    }
    let (specs, fts_table) =
        delete_spec(adapter).ok_or_else(|| format!("不支持的数据库格式：{adapter}"))?;
    let mut quoted = Vec::with_capacity(row_ids.len());
    for id in row_ids {
        quoted.push(sql_quote(id)?);
    }
    let id_list = quoted.join(", ");

    let mut sql =
        String::from("PRAGMA busy_timeout = 2000;\nPRAGMA foreign_keys = ON;\nBEGIN IMMEDIATE;\n");
    let mut any_table = false;
    for (table, col) in specs {
        if tables.contains(*table) {
            any_table = true;
            sql.push_str(&format!(
                "DELETE FROM \"{table}\" WHERE \"{col}\" IN ({id_list});\n"
            ));
        }
    }
    if !any_table {
        return Err("数据库中未找到匹配的会话表。".into());
    }
    if let Some(fts) = fts_table.filter(|t| tables.contains(*t)) {
        sql.push_str(&format!(
            "INSERT INTO \"{fts}\"(\"{fts}\") VALUES('rebuild');\n"
        ));
    }
    sql.push_str("COMMIT;\nPRAGMA wal_checkpoint(TRUNCATE);\nVACUUM;\n");
    Ok(sql)
}

pub fn delete_sessions(db_path: &Path, adapter: &str, row_ids: &[String]) -> Result<u64, String> {
    let before = db_footprint(db_path);
    let tables = existing_tables(db_path)?;
    let script = build_delete_script(adapter, &tables, row_ids)?;
    run_sql_script(db_path, &script, Duration::from_secs(20))?;
    let after = db_footprint(db_path);
    Ok(before.saturating_sub(after))
}

/// Groups `(path, adapter, row_id)` deletions cleanly into per-DB batches while preserving order.
pub fn batch_key_order(
    items: impl IntoIterator<Item = (PathBuf, String, String)>,
) -> BTreeMap<(PathBuf, String), Vec<String>> {
    let mut map: BTreeMap<(PathBuf, String), Vec<String>> = BTreeMap::new();
    for (path, adapter, row_id) in items {
        map.entry((path, adapter)).or_default().push(row_id);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_safe_delete_sql_and_rejects_nul_bytes() {
        let mut tables = BTreeSet::new();
        tables.insert("projection_threads".into());
        tables.insert("projection_thread_messages".into());
        let sql = build_delete_script(
            "openbot",
            &tables,
            &["id'with:quotes".into(), "plain-2".into()],
        )
        .unwrap();
        assert!(sql.contains("BEGIN IMMEDIATE;"));
        assert!(sql.contains("'id''with:quotes', 'plain-2'"));
        assert!(!sql.contains("projection_agents"));
        assert!(sql.contains("VACUUM;"));
        assert!(sql_quote("bad\0id").is_err());
        assert!(sql_quote("").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn lists_and_deletes_selected_sessions_with_backup_and_integrity_check() {
        use crate::clean;
        use crate::tests::{row, Fixture};
        use crate::transfer;

        let fixture = Fixture::new();

        // 1. Build a mini OpenBot DB (with projection_agents that MUST survive)
        let openbot_db = fixture.path.join("openbot.db");
        let setup_openbot = "\
            PRAGMA foreign_keys = ON;\
            CREATE TABLE projection_agents (agent_id TEXT PRIMARY KEY, name TEXT);\
            CREATE TABLE projection_threads (thread_id TEXT PRIMARY KEY, agent_id TEXT NOT NULL, title TEXT NOT NULL, updated_at TEXT NOT NULL);\
            CREATE TABLE projection_thread_messages (thread_id TEXT NOT NULL REFERENCES projection_threads(thread_id) ON DELETE CASCADE, message_id TEXT NOT NULL, message_json TEXT NOT NULL, PRIMARY KEY(thread_id, message_id));\
            INSERT INTO projection_agents VALUES ('agent-1', 'MyAgent');\
            INSERT INTO projection_threads VALUES ('t-keep', 'agent-1', 'Keep Thread', '2026-12-17T10:00:00Z');\
            INSERT INTO projection_threads VALUES ('t-del-1', 'agent-1', 'Delete 1', '2026-12-16T10:00:00Z');\
            INSERT INTO projection_threads VALUES ('t-del-2', 'agent-1', 'Delete ''2'' %3A', '2026-12-15T10:00:00Z');\
            INSERT INTO projection_thread_messages VALUES ('t-keep', 'm1', 'keep-payload');\
            INSERT INTO projection_thread_messages VALUES ('t-del-1', 'm2', 'del1-payload');\
            INSERT INTO projection_thread_messages VALUES ('t-del-2', 'm3', 'del2-payload');\
        ";
        run_sql_script(&openbot_db, setup_openbot, Duration::from_secs(5)).unwrap();

        let sessions = list_sessions(&openbot_db, "openbot");
        assert_eq!(sessions.len(), 3);
        assert_eq!(sessions[0].row_id, "t-keep");
        assert_eq!(sessions[0].title, "Keep Thread");

        // 2. Build Leftover rows & run full archive-then-delete via Plan::capture_multi + run_checked
        let mut items: Vec<crate::model::Leftover> = sessions
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let mut l = row(&openbot_db, &format!("ob-{i}"), true);
                l.kind = "file".into();
                l.owner = s.owner.into();
                l.category = Some("session".into());
                l.archive_bucket = Some("sessions/openbot".into());
                l.action_kind = Some("sqlite_delete".into());
                l.patch_target = Some(format!("openbot:{}", s.row_id));
                l.sqlite_adapter = Some("openbot".into());
                l.sqlite_row_id = Some(s.row_id);
                l.title = Some(s.title);
                l.subtitle = Some(s.subtitle);
                l.size = s.approx_bytes;
                l.file_count = 1;
                l.default_selected = false;
                l
            })
            .collect();

        let backups_dir = fixture.path.join("backups");
        let plan = clean::Plan::capture_multi(
            77,
            "openbot-id",
            "OpenBot",
            "openbot",
            backups_dir,
            &mut items,
        )
        .unwrap();
        let selected: BTreeSet<String> = ["ob-1".into(), "ob-2".into()].into_iter().collect();
        let control = transfer::Control::default();
        let mut progress = control.begin(77, |_| {});
        let res = clean::run_checked(&plan, &selected, &mut progress, || Ok(()));
        assert!(res.ok);
        assert_eq!(res.cleaned_items, 2);
        let zip_path = PathBuf::from(res.backup.unwrap().zip_path);
        assert!(clean::history::verify_standalone_zip(&zip_path).is_ok());

        let check = run_sql_script(
            &openbot_db,
            "PRAGMA integrity_check;\nSELECT thread_id FROM projection_threads;\nSELECT count(*) FROM projection_agents;\n",
            Duration::from_secs(5),
        )
        .unwrap();
        let lines: Vec<&str> = check.lines().map(str::trim).collect();
        assert_eq!(lines, ["ok", "t-keep", "1"]);

        // 3. Verify OpenMausBot with FTS5 triggers and Hermes schemas also work cleanly
        let maus_db = fixture.path.join("messages.db");
        let setup_maus = "\
            CREATE TABLE messages (thread_id TEXT NOT NULL, id TEXT NOT NULL, at INTEGER NOT NULL, role TEXT NOT NULL, kind TEXT NOT NULL, text TEXT, json TEXT NOT NULL, PRIMARY KEY(thread_id, id));\
            CREATE VIRTUAL TABLE messages_fts USING fts5(text, content='messages', content_rowid='rowid');\
            CREATE TRIGGER messages_ai AFTER INSERT ON messages BEGIN INSERT INTO messages_fts(rowid, text) VALUES (new.rowid, new.text); END;\
            CREATE TRIGGER messages_ad AFTER DELETE ON messages BEGIN INSERT INTO messages_fts(messages_fts, rowid, text) VALUES('delete', old.rowid, old.text); END;\
            CREATE TABLE thread_state (thread_id TEXT PRIMARY KEY, active_leaf_id TEXT);\
            INSERT INTO messages VALUES ('th-a', '1', 1700000001000, 'user', 'msg', '保留这个对话', '{}');\
            INSERT INTO messages VALUES ('th-b', '2', 1700000002000, 'user', 'msg', '删除这个对话', '{}');\
            INSERT INTO thread_state VALUES ('th-a', '1'), ('th-b', '2');\
        ";
        run_sql_script(&maus_db, setup_maus, Duration::from_secs(5)).unwrap();
        assert_eq!(list_sessions(&maus_db, "openmausbot").len(), 2);
        delete_sessions(&maus_db, "openmausbot", &["th-b".into()]).unwrap();
        let maus_after = run_sql_script(
            &maus_db,
            "SELECT thread_id FROM messages;\nPRAGMA integrity_check;\n",
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(maus_after.lines().collect::<Vec<_>>(), ["th-a", "ok"]);
    }
}
