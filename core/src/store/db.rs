//! SQLite: 접속 목록, AI 설정, 감사 기록, AI 대화 기록, AI 채팅 기록(채팅별 화면 표시와 대화 맥락), AI 스킬.
//!
//! 이 DB에는 비밀번호, 키 암호, 개인 키 내용을 넣지 않는다. 키는 파일 경로만 저장한다.
//! 이미 저장된 DB를 그대로 열 수 있게 파일 이름과 스키마 버전을 유지한다.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::{json, Map, Value};

use crate::lang::tr;
use super::ext::{com_port, ProfileExt};
use crate::session::encoding::Charset;
use crate::util::{as_int, clen, head, truthy};

const SCHEMA: &str = include_str!("schema.sql");
const SCHEMA_EXTRA: &str = include_str!("schema_extra.sql");
pub const SCHEMA_VERSION: i64 = 6;
const MAX_AI_MESSAGE_CHARS: usize = 20000;
const MAX_CHAT_TITLE: usize = 80;
/// 채팅 하나에 저장하는 화면 표시 이벤트 수 상한
const MAX_CHAT_EVENTS: i64 = 5000;

#[derive(Debug)]
pub enum DbError {
    Sql(rusqlite::Error),
    /// 고칠 항목이 없다
    NotFound,
    /// 같은 이름이 이미 있다
    Duplicate,
}

impl std::error::Error for DbError {}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Sql(e) => write!(f, "sqlite: {e}"),
            DbError::NotFound => f.write_str(tr("없음", "not found")),
            DbError::Duplicate => f.write_str(tr("중복", "duplicate")),
        }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::ConstraintViolation) => DbError::Duplicate,
            _ => DbError::Sql(e),
        }
    }
}

type Res<T> = Result<T, DbError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionProfile {
    pub id: Option<i64>,
    pub name: String,
    pub host: String,
    pub username: String,
    pub port: u16,
    /// password / key
    pub auth: String,
    pub key_path: Option<String>,
    pub encoding: String,
    /// 명령 완료 감지(현재 셸에 OSC 133 설정 한 줄 입력)
    pub shell_integration: bool,
    /// 이 접속에서 AI를 쓸 수 있는가
    pub ai_enabled: bool,
    /// 서버별 작업 지침(마크다운 파일 경로)
    pub guide_path: Option<String>,
    /// ssh / telnet(암호화되지 않음) / serial(호스트 자리에 COM 포트 이름)
    pub protocol: String,
    /// 집계 결과만 AI에 보내기
    pub aggregate_only: bool,
    pub ext: ProfileExt,
}

impl ConnectionProfile {
    pub fn is_telnet(&self) -> bool {
        self.protocol == "telnet"
    }

    /// 비밀번호·키 인증, 파일 전송, 터널은 SSH에만 있다
    pub fn is_ssh(&self) -> bool {
        self.protocol == "ssh"
    }

    /// 같은 서버에 같은 사용자로, 같은 길로 접속하는가(이름이나 화면 설정은 보지 않는다)
    pub fn same_server(&self, o: &Self) -> bool {
        (&self.protocol, &self.host, self.port, &self.username, self.ext.jump) == (&o.protocol, &o.host, o.port, &o.username, o.ext.jump)
    }

    pub fn label(&self) -> String {
        if let Some(s) = &self.ext.serial {
            return format!("{} ({})", self.host, s.baud);
        }
        let default = if self.is_telnet() { 23 } else { 22 };
        let port = if self.port == default { String::new() } else { format!(":{}", self.port) };
        if self.is_telnet() {
            let user = if self.username.is_empty() { String::new() } else { format!("{}@", self.username) };
            return format!("telnet://{user}{}{port}", self.host);
        }
        format!("{}@{}{port}", self.username, self.host)
    }

    pub fn to_public(&self) -> Value {
        json!({
            "name": self.name, "host": self.host, "username": self.username, "port": self.port, "auth": self.auth,
            "key_path": self.key_path, "encoding": self.encoding, "shell_integration": self.shell_integration,
            "ai_enabled": self.ai_enabled, "guide_path": self.guide_path, "protocol": self.protocol,
            "aggregate_only": self.aggregate_only, "id": self.id,
            "label": self.label(),
            "group": self.ext.group, "jump": self.ext.jump, "agent": self.ext.agent, "tunnels": self.ext.tunnels,
            "serial": self.ext.serial,
        })
    }

    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(ConnectionProfile {
            id: r.get("id")?,
            name: r.get("name")?,
            host: r.get("host")?,
            port: r.get("port")?,
            username: r.get("username")?,
            auth: r.get("auth")?,
            key_path: r.get("key_path")?,
            encoding: r.get("encoding")?,
            shell_integration: r.get::<_, i64>("shell_integration")? != 0,
            ai_enabled: r.get::<_, i64>("ai_enabled")? != 0,
            guide_path: r.get("guide_path")?,
            protocol: r.get("protocol")?,
            aggregate_only: r.get::<_, i64>("aggregate_only")? != 0,
            ext: ProfileExt::load(r.get("extra")?),
        })
    }
}

fn clean_text(v: &Value, field: &str, required: bool, max: usize) -> Result<String, String> {
    let s = match v {
        Value::Null => "",
        Value::String(s) => s.trim(),
        _ => return Err(trf!("{field} 값이 올바르지 않습니다.", "{field}: the value is not valid.")),
    };
    if required && s.is_empty() {
        return Err(trf!("{field}을(를) 입력하세요.", "{field}: enter a value."));
    }
    if clen(s) > max {
        return Err(trf!("{field}이(가) 너무 깁니다.", "{field}: too long."));
    }
    if s.chars().any(|c| c < ' ' || c == '\x7f') {
        return Err(trf!("{field}에 제어 문자를 쓸 수 없습니다.", "{field}: control characters are not allowed."));
    }
    Ok(s.to_string())
}

fn choice(v: &Value, default: &str, allowed: &[&str], err: &str) -> Result<String, String> {
    let s = if truthy(v) { v.as_str().unwrap_or("?") } else { default };
    if allowed.contains(&s) { Ok(s.to_string()) } else { Err(err.to_string()) }
}

/// JS에서 온 객체를 검사해 ConnectionProfile로 만든다. 비밀 필드는 무시한다.
pub fn validate_profile(data: &Value) -> Result<ConnectionProfile, String> {
    if !data.is_object() {
        return Err(tr("접속 정보가 올바르지 않습니다.", "The connection information is not valid.").into());
    }
    let host = clean_text(&data["host"], tr("호스트", "Host"), true, 255)?;
    if host.contains(char::is_whitespace) {
        return Err(tr("호스트에 공백을 쓸 수 없습니다.", "The host cannot contain spaces.").into());
    }
    let protocol = choice(&data["protocol"], "ssh", &["ssh", "telnet", "serial"], tr("접속 방식이 올바르지 않습니다.", "The connection type is not valid."))?;
    let telnet = protocol == "telnet";
    let serial = protocol == "serial";
    let host = if serial {
        com_port(&host).ok_or(tr("시리얼 포트는 COM3처럼 입력하세요.", "Enter the serial port like COM3."))?
    } else {
        host
    };
    // 텔넷은 로그인을 터미널에서 직접 하므로 사용자 이름은 선택이다
    let username = clean_text(&data["username"], tr("사용자 이름", "User name"), protocol == "ssh", 255)?;
    let port = if truthy(&data["port"]) {
        as_int(&data["port"]).ok_or(tr("포트는 숫자여야 합니다.", "The port must be a number."))?
    } else if telnet {
        23
    } else {
        22
    };
    let port = if serial { 0 } else { port };
    if !serial && !(1..=65535).contains(&port) {
        return Err(tr("포트는 1~65535 사이여야 합니다.", "The port must be between 1 and 65535.").into());
    }
    let ext = ProfileExt::check(data, &protocol)?;
    let mut auth = choice(&data["auth"], "password", &["password", "key", "agent"], tr("인증 방식이 올바르지 않습니다.", "The authentication method is not valid."))?;
    let encoding = choice(&data["encoding"], "utf-8", &Charset::NAMES, tr("지원하지 않는 인코딩입니다.", "This encoding is not supported."))?;
    if protocol != "ssh" {
        auth = "password".into(); // 텔넷과 시리얼은 앱이 인증하지 않는다(비밀번호를 저장하지 않음)
    }
    let key = auth == "key";
    if ext.agent {
        auth = "key".into(); // auth 열은 password/key만 받는다. 에이전트는 키 파일 없는 key로 저장한다
    }
    let key_path = clean_text(&data["keyPath"], tr("키 파일", "Key file"), key, 1024)?;
    let name = clean_text(&data["name"], tr("이름", "Name"), false, 100)?;
    let path = |field: &str, label: &str| -> Result<Option<String>, String> {
        Ok(Some(clean_text(&data[field], label, false, 1024)?).filter(|s| !s.is_empty()))
    };
    let flag = |k: &str, default: bool| data.get(k).map_or(default, truthy);
    let id = match &data["id"] {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        v => Some(as_int(v).ok_or(tr("접속 번호가 올바르지 않습니다.", "The connection number is not valid."))?),
    };
    let mut p = ConnectionProfile {
        id,
        name,
        host,
        username,
        port: port as u16,
        key_path: key.then_some(key_path),
        auth,
        encoding,
        shell_integration: flag("shellIntegration", true),
        ai_enabled: flag("aiEnabled", true),
        guide_path: path("guidePath", tr("작업 지침 파일", "Guide file"))?,
        protocol,
        aggregate_only: flag("aggregateOnly", false),
        ext,
    };
    if p.name.is_empty() {
        p.name = p.label();
    }
    Ok(p)
}

const TS_FORMAT: &str = "%Y-%m-%dT%H:%M:%S+00:00";

fn now() -> String {
    chrono::Utc::now().format(TS_FORMAT).to_string()
}

fn row_json(r: &Row) -> rusqlite::Result<Value> {
    let mut m = Map::new();
    let names: Vec<String> = r.as_ref().column_names().into_iter().map(|s| s.to_string()).collect();
    for (i, n) in names.into_iter().enumerate() {
        let v = match r.get_ref(i)? {
            ValueRef::Null => Value::Null,
            ValueRef::Integer(x) => json!(x),
            ValueRef::Real(x) => json!(x),
            ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
            ValueRef::Blob(_) => Value::Null,
        };
        m.insert(n, v);
    }
    Ok(Value::Object(m))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub body: String,
    pub enabled: bool,
    pub updated_at: String,
}

fn skill_row(r: &Row) -> rusqlite::Result<Skill> {
    Ok(Skill {
        id: r.get("id")?,
        name: r.get("name")?,
        description: r.get("description")?,
        body: r.get("body")?,
        enabled: r.get::<_, i64>("enabled")? != 0,
        updated_at: r.get("updated_at")?,
    })
}

#[derive(Debug, Clone)]
pub struct Chat {
    pub id: i64,
    pub conn_id: Option<i64>,
    pub title: String,
    pub state: String,
    pub events: Vec<String>,
}

pub struct TransferRecord<'a> {
    pub decision: &'a str,
    pub result: &'a str,
    pub size: Option<u64>,
    pub sha256: &'a str,
    pub backup: &'a str,
    pub detail: &'a str,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Res<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(SCHEMA)?;
        Self::migrate(&tx)?;
        tx.execute_batch(SCHEMA_EXTRA)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(Database { conn })
    }

    fn migrate(c: &Connection) -> Res<()> {
        let cols: Vec<String> =
            c.prepare("PRAGMA table_info(connections)")?.query_map([], |r| r.get("name"))?.collect::<Result<_, _>>()?;
        for (name, def) in [
            ("shell_integration", "INTEGER NOT NULL DEFAULT 1"), // 1 -> 2
            ("ai_enabled", "INTEGER NOT NULL DEFAULT 1"),        // 2 -> 3
            ("guide_path", "TEXT"),
            ("protocol", "TEXT NOT NULL DEFAULT 'ssh'"), // 3 -> 4
            ("workspace_path", "TEXT"), // 지금은 쓰지 않는다(DB 형식을 유지하려고 남겨 둠)
            ("aggregate_only", "INTEGER NOT NULL DEFAULT 0"),
            ("extra", "TEXT"), // 폴더, 점프 호스트, 에이전트, 터널, 시리얼(store/ext.rs)
        ] {
            if !cols.iter().any(|c| c == name) {
                c.execute_batch(&format!("ALTER TABLE connections ADD COLUMN {name} {def}"))?;
            }
        }
        Ok(())
    }

    // ---- 접속 목록

    pub fn list_connections(&self) -> Res<Vec<ConnectionProfile>> {
        let mut st = self.conn.prepare("SELECT * FROM connections ORDER BY name COLLATE NOCASE, id")?;
        let rows = st.query_map([], ConnectionProfile::from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_connection(&self, id: i64) -> Res<Option<ConnectionProfile>> {
        let sql = "SELECT * FROM connections WHERE id = ?";
        Ok(self.conn.query_row(sql, [id], ConnectionProfile::from_row).optional()?)
    }

    pub fn save_connection(&self, mut p: ConnectionProfile) -> Res<ConnectionProfile> {
        let now = now();
        match p.id {
            None => {
                self.conn.execute(
                    "INSERT INTO connections (name, host, port, username, auth, key_path, encoding, \
                     shell_integration, ai_enabled, guide_path, protocol, aggregate_only, \
                     extra, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14)",
                    params![
                        p.name, p.host, p.port, p.username, p.auth, p.key_path, p.encoding, p.shell_integration,
                        p.ai_enabled, p.guide_path, p.protocol, p.aggregate_only, p.ext.stored(), now
                    ],
                )?;
                p.id = Some(self.conn.last_insert_rowid());
            }
            Some(id) => {
                let n = self.conn.execute(
                    "UPDATE connections SET name=?1, host=?2, port=?3, username=?4, auth=?5, key_path=?6, \
                     encoding=?7, shell_integration=?8, ai_enabled=?9, guide_path=?10, protocol=?11, \
                     aggregate_only=?12, extra=?13, updated_at=?14 WHERE id=?15",
                    params![
                        p.name, p.host, p.port, p.username, p.auth, p.key_path, p.encoding, p.shell_integration,
                        p.ai_enabled, p.guide_path, p.protocol, p.aggregate_only, p.ext.stored(), now, id
                    ],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound);
                }
            }
        }
        Ok(p)
    }

    pub fn delete_connection(&self, id: i64) -> Res<bool> {
        let gone = self.conn.execute("DELETE FROM connections WHERE id = ?", [id])? > 0;
        self.delete_setting(&super::prefs::conn_key(id))?;
        self.delete_setting(&super::prefs::remote_history_key(id))?;
        self.delete_setting(&super::prefs::auto_key(id))?;
        Ok(gone)
    }

    // ---- 설정 (비밀 값은 넣지 않는다)

    pub fn get_settings(&self) -> Res<HashMap<String, String>> {
        let mut st = self.conn.prepare("SELECT key, value FROM settings")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_settings<K: AsRef<str>, V: AsRef<str>>(&self, values: impl IntoIterator<Item = (K, V)>) -> Res<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (k, v) in values {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [k.as_ref(), v.as_ref()],
            )?;
        }
        Ok(tx.commit()?)
    }

    pub fn delete_setting(&self, key: &str) -> Res<()> {
        self.conn.execute("DELETE FROM settings WHERE key = ?", [key])?;
        Ok(())
    }

    // ---- 감사 기록

    fn list_json(&self, sql: &str, p: impl rusqlite::Params) -> Res<Vec<Value>> {
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map(p, row_json)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn audit_add(&self, conn_name: &str, command: &str, reason: &str, risk: &str) -> Res<i64> {
        self.conn.execute(
            "INSERT INTO audit (ts, conn_name, command, reason, risk) VALUES (?, ?, ?, ?, ?)",
            [&now(), conn_name, command, reason, risk],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn audit_decision(&self, id: i64, decision: &str, sent: Option<&str>) -> Res<()> {
        self.conn
            .execute("UPDATE audit SET decision = ?, sent_command = ? WHERE id = ?", params![decision, sent, id])?;
        Ok(())
    }

    pub fn audit_result(&self, id: i64, status: &str, exit_code: Option<i32>) -> Res<()> {
        self.conn.execute("UPDATE audit SET status = ?, exit_code = ? WHERE id = ?", params![status, exit_code, id])?;
        Ok(())
    }

    pub fn audit_list(&self, limit: i64) -> Res<Vec<Value>> {
        self.list_json("SELECT * FROM audit ORDER BY id DESC LIMIT ?", [limit])
    }

    /// days일보다 오래된 명령·파일 전송 감사 기록을 지우고 지운 수를 돌려준다.
    pub fn audit_prune(&self, days: i64) -> Res<usize> {
        let before = (chrono::Utc::now() - chrono::Duration::days(days)).format(TS_FORMAT).to_string();
        let tx = self.conn.unchecked_transaction()?;
        let n = tx.execute("DELETE FROM audit WHERE ts < ?", [&before])?
            + tx.execute("DELETE FROM transfers WHERE ts < ?", [&before])?;
        tx.commit()?;
        Ok(n)
    }

    // ---- 파일 전송 감사 기록 (방향, 경로, 크기, 해시, 백업 위치, 결과)

    /// 여러 기록을 한 번에 쓴다(항목마다 디스크에 쓰면 수천 개일 때 오래 걸린다).
    pub fn batch<T>(&self, f: impl FnOnce() -> T) -> Res<T> {
        let tx = self.conn.unchecked_transaction()?;
        let r = f();
        tx.commit()?;
        Ok(r)
    }

    pub fn transfer_add(&self, conn: &str, direction: &str, local: &str, remote: &str, reason: &str) -> Res<i64> {
        self.conn.execute(
            "INSERT INTO transfers (ts, conn_name, direction, local_path, remote_path, reason) \
             VALUES (?, ?, ?, ?, ?, ?)",
            [&now(), conn, direction, local, remote, reason],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn transfer_result(&self, id: i64, r: &TransferRecord) -> Res<()> {
        let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
        self.conn.execute(
            "UPDATE transfers SET decision=?, result=?, size=?, sha256=?, backup_path=?, detail=? WHERE id=?",
            params![
                r.decision, r.result, r.size.map(|s| s as i64), some(r.sha256), some(r.backup), head(r.detail, 2000), id
            ],
        )?;
        Ok(())
    }

    pub fn transfer_list(&self, limit: i64) -> Res<Vec<Value>> {
        self.list_json("SELECT * FROM transfers ORDER BY id DESC LIMIT ?", [limit])
    }

    // ---- AI 대화 기록 (비밀 정보를 가린 뒤 저장한다. 앱을 다시 켜도 자동으로 이어서 실행하지 않는다)

    pub fn add_ai_message(&self, conn_name: &str, role: &str, content: &str) -> Res<()> {
        self.conn.execute(
            "INSERT INTO ai_messages (ts, conn_name, role, content) VALUES (?, ?, ?, ?)",
            [&now(), conn_name, role, head(content, MAX_AI_MESSAGE_CHARS)],
        )?;
        Ok(())
    }

    // ---- AI 채팅 기록 (AI 창의 [채팅 기록]. 채팅마다 화면 표시 이벤트와 AI 대화 맥락을 둔다)
    // 저장하는 쪽(ai/service.rs)이 비밀 정보를 가린 뒤 넘긴다. 불러와도 명령이나 전송을 다시 실행하지 않는다.

    pub fn chat_create(&self, conn_id: Option<i64>, conn_name: &str, title: &str) -> Res<i64> {
        self.conn.execute(
            "INSERT INTO ai_chats (conn_id, conn_name, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            params![conn_id, conn_name, head(title, MAX_CHAT_TITLE), now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn chat_add_event(&self, chat_id: i64, data: &str) -> Res<()> {
        let sql = "SELECT COUNT(*) FROM ai_chat_events WHERE chat_id = ?";
        if self.conn.query_row(sql, [chat_id], |r| r.get::<_, i64>(0))? >= MAX_CHAT_EVENTS {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("INSERT INTO ai_chat_events (chat_id, data) VALUES (?, ?)", params![chat_id, data])?;
        tx.execute("UPDATE ai_chats SET updated_at = ? WHERE id = ?", params![now(), chat_id])?;
        Ok(tx.commit()?)
    }

    pub fn chat_save_state(&self, chat_id: i64, state: &str) -> Res<()> {
        self.conn
            .execute("UPDATE ai_chats SET state = ?, updated_at = ? WHERE id = ?", params![state, now(), chat_id])?;
        Ok(())
    }

    pub fn chat_delete(&self, chat_id: i64) -> Res<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM ai_chat_events WHERE chat_id = ?", [chat_id])?;
        tx.execute("DELETE FROM ai_chats WHERE id = ?", [chat_id])?;
        Ok(tx.commit()?)
    }

    /// 이 접속의 채팅을 최근 keep개만 남기고 오래된 것부터 지운다. open(열어 둔 채팅)은 지우지 않는다. 지운 번호를 돌려준다.
    pub fn chat_prune(&self, conn_id: Option<i64>, keep: i64, open: &[i64]) -> Res<Vec<i64>> {
        let old: Vec<i64> = {
            let mut st = self.conn.prepare(
                "SELECT id FROM ai_chats WHERE conn_id IS ? ORDER BY updated_at DESC, id DESC LIMIT -1 OFFSET ?",
            )?;
            let rows = st.query_map(params![conn_id, keep], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        let old: Vec<i64> = old.into_iter().filter(|id| !open.contains(id)).collect();
        for id in &old {
            self.chat_delete(*id)?;
        }
        Ok(old)
    }

    /// query가 비어 있지 않으면 제목에 그 글자가 든 채팅만(이 접속의 전체 채팅에서) 찾는다.
    pub fn chat_list(&self, conn_id: Option<i64>, query: &str, limit: i64) -> Res<Vec<Value>> {
        self.list_json(
            "SELECT id, title, created_at, updated_at FROM ai_chats WHERE conn_id IS ?1 \
             AND (?2 = '' OR instr(lower(title), lower(?2)) > 0) \
             ORDER BY updated_at DESC, id DESC LIMIT ?3",
            params![conn_id, query, limit],
        )
    }

    pub fn chat_get(&self, chat_id: i64) -> Res<Option<Chat>> {
        let chat = self
            .conn
            .query_row("SELECT * FROM ai_chats WHERE id = ?", [chat_id], |r| {
                Ok(Chat {
                    id: r.get("id")?,
                    conn_id: r.get("conn_id")?,
                    title: r.get("title")?,
                    state: r.get("state")?,
                    events: Vec::new(),
                })
            })
            .optional()?;
        let Some(mut chat) = chat else { return Ok(None) };
        let mut st = self.conn.prepare("SELECT data FROM ai_chat_events WHERE chat_id = ? ORDER BY id")?;
        chat.events = st.query_map([chat_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(Some(chat))
    }

    // ---- AI 스킬 (사용자가 앱에서 등록한 작업 절차서. 여러 개. 검사는 ai/skills.rs가 한다)

    pub fn skill_list(&self) -> Res<Vec<Skill>> {
        let mut st = self.conn.prepare("SELECT * FROM ai_skills ORDER BY name")?;
        let rows = st.query_map([], skill_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn skill_count(&self) -> Res<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM ai_skills", [], |r| r.get(0))?)
    }

    pub fn skill_get(&self, id: i64) -> Res<Option<Skill>> {
        Ok(self.conn.query_row("SELECT * FROM ai_skills WHERE id = ?", [id], skill_row).optional()?)
    }

    /// 새로 만들거나(id 없음) 고친다. 같은 이름이 있으면 Duplicate, 고칠 스킬이 없으면 NotFound.
    pub fn skill_save(&self, id: Option<i64>, name: &str, desc: &str, body: &str, enabled: bool) -> Res<i64> {
        let now = now();
        let Some(id) = id else {
            self.conn.execute(
                "INSERT INTO ai_skills (name, description, body, enabled, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![name, desc, body, enabled, now],
            )?;
            return Ok(self.conn.last_insert_rowid());
        };
        let n = self.conn.execute(
            "UPDATE ai_skills SET name=?, description=?, body=?, enabled=?, updated_at=? WHERE id=?",
            params![name, desc, body, enabled, now, id],
        )?;
        if n == 0 { Err(DbError::NotFound) } else { Ok(id) }
    }

    pub fn skill_delete(&self, id: i64) -> Res<bool> {
        Ok(self.conn.execute("DELETE FROM ai_skills WHERE id = ?", [id])? > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(extra: Value) -> Result<ConnectionProfile, String> {
        let mut d = json!({"host": "srv.example", "username": "u", "port": 22, "auth": "password"});
        for (k, v) in extra.as_object().unwrap() {
            d[k] = v.clone();
        }
        validate_profile(&d)
    }

    #[test]
    fn validates_profiles() {
        let p = profile(json!({"port": "2222"})).unwrap();
        assert_eq!((p.name.as_str(), p.port, p.encoding.as_str()), ("u@srv.example:2222", 2222, "utf-8"));
        assert!(profile(json!({"auth": "key"})).is_err());
        let p = profile(json!({"auth": "key", "keyPath": " C:/keys/id ", "password": "pw", "passphrase": "pp"})).unwrap();
        assert_eq!(p.key_path.as_deref(), Some("C:/keys/id"));
        assert!(!p.to_public().to_string().contains("pw"));
        assert_eq!(profile(json!({"keyPath": "C:/k"})).unwrap().key_path, None);
        for bad in [
            json!({"host": ""}), json!({"host": "a b"}), json!({"username": ""}), json!({"port": "0"}),
            json!({"port": "x"}), json!({"port": 70000}), json!({"auth": "none"}), json!({"encoding": "latin-1"}),
            json!({"name": "a\nb"}), json!({"host": "h\x1b"}), json!({"id": "abc"}), json!({"protocol": "rlogin"}),
            json!({"host": 5}),
        ] {
            assert!(profile(bad.clone()).is_err(), "{bad}");
        }
        assert!(validate_profile(&json!("x")).is_err());
        let t = profile(json!({"protocol": "telnet", "port": "", "username": "", "auth": "key"})).unwrap();
        assert_eq!((t.port, t.label().as_str(), t.auth.as_str()), (23, "telnet://srv.example", "password"));
        let a = profile(json!({"auth": "agent", "keyPath": "C:/k", "group": "운영"})).unwrap();
        assert!(a.auth == "key" && a.key_path.is_none() && a.ext.agent && a.ext.group == "운영");
        let s = profile(json!({"protocol": "serial", "host": "com3", "username": "", "serial": {"baud": 115200}})).unwrap();
        assert_eq!((s.label().as_str(), s.port, s.is_ssh()), ("COM3 (115200)", 0, false));
        assert!(profile(json!({"protocol": "serial", "host": "srv"})).is_err());
    }

    #[test]
    fn crud_persists_and_sorts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let db = Database::open(&path).unwrap();
        for n in ["db-01", "App", "web"] {
            db.save_connection(profile(json!({"name": n, "shellIntegration": false})).unwrap()).unwrap();
        }
        let mut p = db.list_connections().unwrap().pop().unwrap();
        p.host = "10.0.0.5".into();
        p.encoding = "cp949".into();
        p.ext.group = "운영".into();
        p.ext.jump = Some(1);
        db.save_connection(p.clone()).unwrap();
        drop(db);
        let db = Database::open(&path).unwrap(); // 재시작
        let names: Vec<String> = db.list_connections().unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["App", "db-01", "web"]);
        let id = p.id.unwrap();
        assert_eq!(db.get_connection(id).unwrap(), Some(p.clone()));
        assert!(!p.shell_integration);
        assert!(db.delete_connection(id).unwrap() && !db.delete_connection(id).unwrap());
        assert!(matches!(db.save_connection(p), Err(DbError::NotFound)));
    }

    #[test]
    fn schema_has_no_secret_columns() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let cols = db.list_json("PRAGMA table_info(connections)", []).unwrap();
        for c in cols {
            let n = c["name"].as_str().unwrap();
            assert!(["pass", "secret", "token", "private"].iter().all(|w| !n.contains(w)), "{n}");
        }
    }

    /// 1단계·2단계에서 만든 DB(나중에 추가된 열 없음)를 열면 열을 추가하고 기존 접속은 기본값으로 둔다.
    #[test]
    fn migrates_version_1() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE connections (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, host TEXT NOT NULL,
                    port INTEGER NOT NULL DEFAULT 22, username TEXT NOT NULL,
                    auth TEXT NOT NULL CHECK (auth IN ('password', 'key')), key_path TEXT,
                    encoding TEXT NOT NULL DEFAULT 'utf-8', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 INSERT INTO connections (name, host, username, auth, created_at, updated_at)
                    VALUES ('old', 'h', 'u', 'password', 'x', 'x');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        let db = Database::open(&path).unwrap();
        let old = db.list_connections().unwrap().pop().unwrap();
        assert!(old.shell_integration && old.ai_enabled && !old.aggregate_only);
        assert!(old.protocol == "ssh" && old.guide_path.is_none());
        let v: i64 = db.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, 6);
        assert!(db.skill_list().unwrap().is_empty() && db.transfer_list(5).unwrap().is_empty());
    }

    #[test]
    fn audit_prune_removes_only_old_records() {
        let db = Database::open(Path::new(":memory:")).unwrap();
        let ids = [db.audit_add("web", "old", "", "low").unwrap(), db.audit_add("web", "new", "", "low").unwrap()];
        let xfer = db.transfer_add("web", "upload", "a", "/a", "").unwrap();
        let old = (chrono::Utc::now() - chrono::Duration::days(31)).format(TS_FORMAT).to_string();
        db.conn.execute("UPDATE audit SET ts = ? WHERE id = ?", params![old, ids[0]]).unwrap();
        db.conn.execute("UPDATE transfers SET ts = ? WHERE id = ?", params![old, xfer]).unwrap();
        assert_eq!(db.audit_prune(90).unwrap(), 0);
        assert_eq!(db.audit_prune(30).unwrap(), 2);
        let left = db.audit_list(9).unwrap();
        assert!(left.len() == 1 && left[0]["command"] == "new" && db.transfer_list(9).unwrap().is_empty());
    }

    #[test]
    fn audit_and_skills() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("t.db")).unwrap();
        let a = db.audit_add("web", "df -h", "이유", "low").unwrap();
        db.audit_decision(a, "approved", Some("df -h")).unwrap();
        db.audit_result(a, "done", Some(0)).unwrap();
        let r = &db.audit_list(10).unwrap()[0];
        assert_eq!((&r["decision"], &r["sent_command"], &r["exit_code"]), (&json!("approved"), &json!("df -h"), &json!(0)));
        let s = db.skill_save(None, "a", "d", "b", true).unwrap();
        assert!(matches!(db.skill_save(None, "a", "d", "b", true), Err(DbError::Duplicate)));
        assert!(matches!(db.skill_save(Some(99), "z", "d", "b", true), Err(DbError::NotFound)));
        assert_eq!(db.skill_count().unwrap(), 1);
        assert!(db.skill_delete(s).unwrap());
        let c = db.chat_create(None, "web", &"가".repeat(100)).unwrap();
        db.chat_add_event(c, "{}").unwrap();
        let g = db.chat_get(c).unwrap().unwrap();
        assert_eq!((clen(&g.title), g.events.len()), (80, 1));
        assert_eq!(db.chat_list(None, "", 5).unwrap().len(), 1);
        assert!(db.chat_list(Some(1), "", 5).unwrap().is_empty());
        // 찾기: 대소문자를 가리지 않고, %와 _는 글자 그대로 찾고, 지우면 이벤트도 함께 지운다
        db.chat_create(None, "web", "Disk 90% 확인").unwrap();
        assert_eq!(db.chat_list(None, "disk", 5).unwrap().len(), 1);
        assert_eq!(db.chat_list(None, "%", 5).unwrap().len(), 1);
        assert!(db.chat_list(None, "_", 5).unwrap().is_empty());
        db.chat_delete(c).unwrap();
        assert!(db.chat_get(c).unwrap().is_none());
        let n: i64 = db.conn.query_row("SELECT COUNT(*) FROM ai_chat_events", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        // 정리: 접속별로 최근 것만 남기고, 열어 둔 채팅과 다른 접속의 채팅은 지우지 않는다
        let other = db.chat_create(Some(8), "db", "x").unwrap();
        let v: Vec<i64> = (0..5).map(|i| db.chat_create(Some(7), "web", &format!("{i}")).unwrap()).collect();
        assert_eq!(db.chat_prune(Some(7), 2, &[v[0]]).unwrap(), [v[2], v[1]]);
        let left: Vec<i64> = db.chat_list(Some(7), "", 9).unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect();
        assert_eq!(left, [v[4], v[3], v[0]]);
        assert!(db.chat_get(other).unwrap().is_some());
    }
}
