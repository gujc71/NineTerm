//! 화면(JS)과 코어 사이의 API.
//!
//! - 모든 호출은 코어 스레드 하나에서 처리한다. 창 쪽에서는 [`Core`]로 메시지를 보내고 응답을 기다린다.
//! - 반환값과 오류 문구에 비밀 정보를 넣지 않는다. 저장된 비밀 값은 JS로 돌려주지 않는다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

use crate::lang::tr;
use crate::ai::provider::{make_provider, ProviderFactory};
use crate::ai::service::{fail, read_guide_file, write_guide_file, AiService, Reply};
use crate::files::browse::{home_dir, list_local, recycle};
use crate::files::workspace::TempStore;
use crate::session::base::{AskAuth, AuthQuestion, ConnectError, HostKeyInfo, Transport};
use crate::session::control::Kind;
use crate::session::manager::{OutputSink, SessionManager};
use crate::session::serial::{self, SerialParams, SerialTransport};
use crate::session::ssh::{HostKeyStore, SshParams, SshTransport};
use crate::session::telnet::{TelnetParams, TelnetTransport};
use crate::store::ext::{check_tunnel, Tunnel, MAX_TUNNELS};
use crate::store::import;
use crate::store::prefs::{self, PREFS};
use crate::store::db::{validate_profile, ConnectionProfile, Database};
use crate::store::secrets::{AiKeyStore, Backend, SecretKind, SecretStore, SecretStoreError};
use crate::util::{as_int, clen, random_hex, truthy};

const CALL_TIMEOUT: f64 = 10.0;
/// 호스트 키 확인 대화상자를 기다리는 시간 포함
const CONNECT_TIMEOUT: f64 = 600.0;
/// 폴더째 지우면 오래 걸릴 수 있다. 사용자는 언제든 키 입력이나 [삭제 멈추기]로 멈춘다.
const DELETE_TIMEOUT: f64 = 6.0 * 3600.0;
const START_TIMEOUT: f64 = 6.0 * 3600.0;
const DIAL_TIMEOUT: f64 = 15.0;
const MAX_INPUT_CHARS: usize = 1_000_000;
const MAX_SECRET_CHARS: usize = 4096;
/// 창 크기와 위치(창 쪽이 앱을 닫을 때 저장한다. 화면에서는 부를 수 없다)
const WINDOW_KEY: &str = "ui.window";
/// 파일 탭 내 PC 칸의 최근 폴더(사용자 화면 전용, AI에 보내지 않음). 최근 것이 앞.
const LOCAL_HISTORY_KEY: &str = "ui.local_history";
/// 내 PC 칸과 서버 칸(접속마다 따로)에 남기는 최근 폴더 수
const HISTORY_MAX: usize = 10;
/// 거쳐 갈 수 있는 서버 수
const MAX_JUMPS: usize = 5;
const KEEP_ALIVE: i64 = 60;

fn bad_sid_msg() -> &'static str {
    tr("세션이 올바르지 않습니다.", "The session is not valid.")
}
fn no_conn_msg() -> &'static str {
    tr("접속 정보를 찾을 수 없습니다.", "Connection not found.")
}
fn telnet_warning_msg() -> &'static str {
    tr("텔넷은 암호화되지 않습니다. 입력한 비밀번호와 화면 내용이 네트워크에 그대로 보입니다.", "Telnet is not encrypted. Passwords you type and screen contents are visible on the network as is.")
}

/// JS가 부를 수 있는 이름 전부. 창 쪽에서 이 목록 밖의 이름은 보내지 않는다.
pub const METHODS: [&str; 86] = [
    "answer_auth", "list_host_keys", "remove_host_key", "forget_host_key", "list_serial_ports", "set_conn_group",
    "import_scan", "import_save", "export_connections", "log_start", "log_stop", "tunnel_list", "tunnel_add",
    "tunnel_set", "tunnel_remove", "rename_group",
    "request_attention",
    "list_connections", "save_connection", "delete_connection", "connect", "answer_host_key", "send_input", "send_binary",
    "resize", "ack", "apply_shell_marks", "disconnect", "get_ai_settings", "save_ai_settings", "ai_consent", "ai_start",
    "ai_approve", "ai_secret", "ai_reject", "ai_answer", "ai_stop", "ai_interrupt", "transfer_stop", "ai_set_auto", "ai_mask", "ai_chat_list", "ai_chat_new",
    "ai_chat_open", "ai_chat_delete", "ai_skill_list", "ai_skill_save", "ai_skill_set_enabled", "ai_skill_delete", "ai_skill_import",
    "get_ui_prefs", "save_ui_prefs", "get_local_history", "add_local_history", "get_remote_history", "add_remote_history", "list_audit", "exit_app",
    "view_file", "pick_folder", "read_guide", "save_guide", "pick_guide_file", "user_upload",
    "user_download", "remote_list", "user_delete_remote", "user_delete_local", "local_list", "pick_upload_file",
    "pick_key_file", "preview_zoom", "preview_theme", "list_fonts", "save_conn_ui", "user_tree", "user_view", "user_file_op",
    "user_less", "user_vi", "user_compare", "user_compare_open", "user_compare_save",
    "user_edit_open", "user_edit_save", "edit_unsaved",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Folder,
    AnyFile,
    Markdown,
}

/// 창이 있어야 할 수 있는 일(파일·폴더 고르기, 배율). 앱(Tauri) 쪽에서 구현한다.
#[async_trait(?Send)]
pub trait Dialogs {
    async fn pick(&self, what: Pick) -> Option<String>;
    /// 저장할 파일을 고른다. 이미 있는 파일을 덮어쓸지는 이 창이 묻는다.
    async fn save(&self, _name: &str) -> Option<String> {
        None
    }
    /// 앱 화면 전체의 배율(%)을 바꾼다.
    fn set_zoom(&self, _percent: u32) {}
    /// 창 제목 표시줄을 밝게 또는 어둡게 한다.
    fn set_theme(&self, _light: bool) {}
    /// 창이 뒤에 있으면 사용자를 부른다(작업 표시줄 깜빡임, toast면 Windows 알림도).
    fn attention(&self, _title: &str, _body: &str, _toast: bool) {}
    /// 앱 창을 닫는다(닫을지는 이미 사용자에게 물었다).
    fn exit(&self) {}
}

pub enum Target {
    Ssh(SshParams),
    Telnet(TelnetParams),
    Serial(SerialParams),
}

/// 접속에 쓴 비밀 하나의 출처. 인증에 실패하면 어느 것을 다시 물을지, 성공하면 무엇을 저장할지 안다.
struct Used {
    id: i64,
    kind: SecretKind,
    typed: String,
    remember: bool,
    from_store: bool,
}

/// 탭 하나의 터널. 저장된 것(saved)은 접속할 때 저절로 켠다.
#[derive(Clone)]
struct TunnelRow {
    id: u32,
    spec: Tunnel,
    saved: bool,
    on: bool,
    error: String,
}

type BoolFuture = Pin<Box<dyn Future<Output = bool>>>;
pub type Confirm = Box<dyn Fn(HostKeyInfo) -> BoolFuture>;
/// 접속 정보로 Transport를 만든다(테스트에서는 가짜로 바꾼다).
pub type Connector = Rc<dyn Fn(Target, Confirm, u16, u16) -> Rc<dyn Transport>>;

fn default_connector(known_hosts: PathBuf) -> Connector {
    Rc::new(move |t, confirm, cols, rows| match t {
        Target::Ssh(p) => SshTransport::new(p, HostKeyStore::new(&known_hosts), confirm, cols, rows),
        Target::Telnet(p) => TelnetTransport::new(p, cols, rows),
        Target::Serial(p) => SerialTransport::new(p),
    })
}

/// 세션이 끝나면 화면에 알리기 전에 AI 쪽도 정리한다.
struct Sink {
    out: Rc<dyn OutputSink>,
    ai: RefCell<Weak<AiService>>,
    tunnels: RefCell<HashMap<String, Vec<TunnelRow>>>,
}

impl OutputSink for Sink {
    fn send_output(&self, sid: &str, data: &[u8]) {
        self.out.send_output(sid, data);
    }
    fn send_event(&self, event: Value) {
        if event["type"] == "closed" {
            self.tunnels.borrow_mut().remove(event["sid"].as_str().unwrap_or(""));
            let ai = self.ai.borrow().upgrade();
            if let Some(ai) = ai {
                ai.forget(event["sid"].as_str().unwrap_or(""));
            }
        }
        self.out.send_event(event);
    }
}

pub struct Deps {
    pub data_dir: PathBuf,
    pub vault: Rc<dyn Backend>,
    pub sink: Rc<dyn OutputSink>,
    pub dialogs: Rc<dyn Dialogs>,
    pub factory: ProviderFactory,
    pub connector: Connector,
}

impl Deps {
    pub fn new(data_dir: &Path, vault: Rc<dyn Backend>, sink: Rc<dyn OutputSink>, dialogs: Rc<dyn Dialogs>) -> Self {
        Deps {
            data_dir: data_dir.into(),
            vault,
            sink,
            dialogs,
            factory: Rc::new(make_provider),
            connector: default_connector(data_dir.join("known_hosts")),
        }
    }
}

pub struct Bridge {
    manager: Rc<SessionManager>,
    db: Rc<Database>,
    secrets: SecretStore,
    ai: Rc<AiService>,
    sink: Rc<Sink>,
    dialogs: Rc<dyn Dialogs>,
    connector: Connector,
    confirms: RefCell<HashMap<String, oneshot::Sender<bool>>>,
    asks: RefCell<HashMap<String, oneshot::Sender<Option<Vec<String>>>>>,
    known_hosts: HostKeyStore,
    next_tunnel: std::cell::Cell<u32>,
    /// 편집 창에 저장하지 않은 내용이 있다(화면이 알려 준다)
    unsaved: std::cell::Cell<bool>,
}

/// JS에서 온 비밀 값 검사. 문자열이 아니거나 너무 길면 빈 값으로 본다.
fn secret_arg(v: &Value) -> String {
    v.as_str().filter(|s| clen(s) <= MAX_SECRET_CHARS).unwrap_or("").to_string()
}

fn size_arg(v: &Value, default: u16, lo: i64, hi: i64) -> u16 {
    if !truthy(v) {
        return default;
    }
    as_int(v).map_or(default, |n| n.clamp(lo, hi) as u16)
}

/// 접속 실패를 JS에 돌려줄 값으로 바꾼다. used는 이 접속에서 쓴 비밀(대상 서버의 것이 첫째).
fn connect_error(e: ConnectError, used: &[Used], conn_id: i64) -> Value {
    let mut r = fail(e.to_string());
    let (e, hop) = match e {
        ConnectError::Via { conn_id, name, error } => (*error, Some((conn_id, name))),
        e => (e, None),
    };
    let secret = used.iter().find(|u| u.id == hop.as_ref().map_or(conn_id, |h| h.0));
    if let Some((id, name)) = hop {
        r["secretFor"] = json!({"id": id, "name": name});
    }
    match e {
        ConnectError::NeedPassphrase => r["needSecret"] = "passphrase".into(),
        ConnectError::Cancelled => r["cancelled"] = true.into(),
        ConnectError::AuthFailed | ConnectError::WrongPassphrase if secret.is_some_and(|u| u.from_store) => {
            // 저장된 비밀이 틀렸으면 다시 입력받는다
            r["needSecret"] = secret.map_or("password", |u| u.kind.as_str()).into();
            r["storedSecretFailed"] = true.into();
        }
        ConnectError::HostKeyChanged { info, store_path } => {
            r["hostKeyChanged"] = json!({
                "host": info.host, "port": info.port, "algorithm": info.algorithm, "fingerprint": info.fingerprint,
                "known": info.known_fingerprints, "storePath": store_path.to_string_lossy(),
            });
        }
        _ => {}
    }
    r
}

fn jump_used_msg(names: &[String]) -> String {
    let list = names.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    trf!("이 접속을 점프 호스트로 쓰는 접속이 있습니다: {list}", "Other connections use this one as a jump host: {list}")
}

fn or_fail(what: &str, msg: &str, r: Reply) -> Value {
    r.unwrap_or_else(|e| {
        log::error!("{what} failed: {e}");
        fail(msg)
    })
}

fn ai_reply(r: Reply) -> Value {
    or_fail("ai call", tr("AI 요청을 처리하지 못했습니다.", "Could not process the AI request."), r)
}
fn skill_reply(r: Reply) -> Value {
    or_fail("skill call", tr("스킬을 처리하지 못했습니다.", "Could not process the skill."), r)
}

/// 시간이 지나면 화면에는 실패를 알리고, 하던 일은 끝까지 둔다.
async fn limited(sec: f64, msg: &str, f: impl Future<Output = Value> + 'static) -> Value {
    let job = tokio::task::spawn_local(f);
    match tokio::time::timeout(Duration::from_secs_f64(sec), job).await {
        Ok(Ok(v)) => v,
        Ok(Err(_)) => {
            log::error!("bridge call panicked");
            fail(msg)
        }
        Err(_) => {
            log::error!("bridge call timed out");
            fail(msg)
        }
    }
}

impl Bridge {
    pub fn new(d: Deps) -> anyhow::Result<Rc<Self>> {
        std::fs::create_dir_all(&d.data_dir)?;
        let db = Rc::new(Database::open(&d.data_dir.join("nineterm.db"))?);
        let temp = TempStore::open(&d.data_dir)?;
        let sink = Rc::new(Sink { out: d.sink, ai: RefCell::default(), tunnels: RefCell::default() });
        let manager = SessionManager::new(sink.clone());
        let ai = AiService::new(
            manager.clone(), db.clone(), AiKeyStore::new(d.vault.clone()), sink.clone(), d.factory, &d.data_dir,
            temp,
        );
        *sink.ai.borrow_mut() = Rc::downgrade(&ai);
        Ok(Rc::new(Bridge {
            manager,
            db,
            secrets: SecretStore::new(d.vault),
            ai,
            sink,
            dialogs: d.dialogs,
            connector: d.connector,
            confirms: RefCell::default(),
            asks: RefCell::default(),
            known_hosts: HostKeyStore::new(&d.data_dir.join("known_hosts")),
            next_tunnel: 1.into(),
            unsaved: false.into(),
        }))
    }

    pub async fn shutdown(&self) {
        if tokio::time::timeout(Duration::from_secs(5), self.manager.close_all()).await.is_err() {
            log::warn!("close_all timed out");
        }
        if !crate::files::transfer::wait_idle(Duration::from_secs(3)).await {
            log::warn!("transfer did not stop in time");
        }
        self.ai.temp.close();
    }

    /// 기다릴 일이 없는 호출은 온 순서 그대로 바로 처리한다(키 입력 순서 유지). 아니면 인자를 돌려준다.
    fn call_now(&self, method: &str, a: Vec<Value>) -> Result<Value, Vec<Value>> {
        let at = |i: usize| a.get(i).unwrap_or(&Value::Null);
        let sid = at(0).as_str();
        match method {
            "send_input" => {
                if let (Some(s), Some(t)) = (sid.and_then(|s| self.manager.get(s)), at(1).as_str())
                    && clen(t) <= MAX_INPUT_CHARS
                {
                    s.user_input(t, *at(2) == true);
                }
            }
            // xterm.js onBinary: 각 문자가 바이트 하나(0-255)인 문자열
            "send_binary" => {
                if let (Some(s), Some(t)) = (sid.and_then(|s| self.manager.get(s)), at(1).as_str())
                    && clen(t) <= MAX_INPUT_CHARS
                    && let Ok(raw) = t.chars().map(|c| u8::try_from(c as u32)).collect::<Result<Vec<u8>, _>>()
                {
                    s.user_binary(&raw);
                }
            }
            "resize" => {
                if let (Some(s), Some(c), Some(r)) = (sid, as_int(at(1)), as_int(at(2)))
                    && (2..=1000).contains(&c)
                    && (1..=500).contains(&r)
                {
                    self.manager.resize(s, c as u16, r as u16);
                }
            }
            "ack" => {
                if let (Some(s), Some(n)) = (sid.and_then(|s| self.manager.get(s)), as_int(at(1)))
                    && n > 0
                {
                    s.ack(n as usize);
                }
            }
            "answer_host_key" => {
                let tx = sid.and_then(|id| self.confirms.borrow_mut().remove(id));
                if let Some(tx) = tx {
                    let _ = tx.send(truthy(at(1)));
                }
            }
            // 인증 질문의 답. null이면 접속을 취소한다. 답은 기록하지 않는다
            "answer_auth" => {
                let tx = sid.and_then(|id| self.asks.borrow_mut().remove(id));
                if let Some(tx) = tx {
                    let _ = tx.send(at(1).as_array().map(|l| l.iter().map(secret_arg).collect()));
                }
            }
            _ => return Err(a),
        }
        Ok(Value::Null)
    }

    /// JS 호출 하나를 처리한다. 모르는 이름이면 null.
    pub async fn call(self: &Rc<Self>, method: &str, args: Vec<Value>) -> Value {
        match self.call_now(method, args) {
            Ok(v) => v,
            Err(args) => self.call_later(method, args).await,
        }
    }

    async fn call_later(self: &Rc<Self>, method: &str, args: Vec<Value>) -> Value {
        let mut args = args.into_iter();
        let mut next = || args.next().unwrap_or(Value::Null);
        let ai = self.ai.clone();
        match method {
            "list_connections" => return self.list_connections(),
            "save_connection" => return self.save_connection(&next()),
            "delete_connection" => return self.delete_connection(&next()),
            "connect" => return self.connect(&next(), &next()).await,
            "list_serial_ports" => return json!({"ok": true, "items": serial::ports()}),
            "list_host_keys" => {
                return match self.known_hosts.list() {
                    Ok(l) => {
                        let row = |(host, alg, fp, id): &(String, String, String, String)| json!({"host": host, "algorithm": alg, "fingerprint": fp, "id": id});
                        json!({"ok": true, "items": l.iter().map(row).collect::<Vec<_>>()})
                    }
                    Err(e) => fail(e.to_string()),
                };
            }
            "remove_host_key" => {
                return match self.known_hosts.remove(next().as_str().unwrap_or("")) {
                    Ok(done) => json!({"ok": done}),
                    Err(e) => fail(e.to_string()),
                };
            }
            // 바뀐 키 경고 창에서 사용자가 확인한 뒤. 접속은 다시 처음부터 지문을 확인받는다
            "forget_host_key" => {
                let (host, port) = (next(), as_int(&next()).and_then(|p| u16::try_from(p).ok()));
                let (Some(host), Some(port)) = (host.as_str().filter(|h| !h.is_empty()), port) else { return fail(no_conn_msg()) };
                return match self.known_hosts.forget(host, port) {
                    Ok(n) => json!({"ok": n > 0}),
                    Err(e) => fail(e.to_string()),
                };
            }
            "set_conn_group" => return self.set_conn_group(&next(), &next()),
            "rename_group" => return self.rename_group(&next(), &next()),
            "import_scan" => return self.import_scan(&next()).await,
            "import_save" => return self.import_save(&next()),
            "export_connections" => return self.export_connections().await,
            "get_ai_settings" => {
                let r = ai.settings_public().map(|s| json!({"ok": true, "settings": s}));
                return or_fail(method, tr("AI 설정을 읽지 못했습니다.", "Could not read the AI settings."), r);
            }
            "save_ai_settings" => return or_fail(method, tr("AI 설정을 저장하지 못했습니다.", "Could not save the AI settings."), ai.save_settings(&next())),
            "ai_consent" => return or_fail(method, tr("AI 설정을 저장하지 못했습니다.", "Could not save the AI settings."), ai.consent(&next())),
            "ai_skill_list" => return skill_reply(ai.skill_list()),
            "ai_skill_save" => return skill_reply(ai.skill_save(&next())),
            "ai_skill_set_enabled" => return skill_reply(ai.skill_set_enabled(&next(), &next())),
            "ai_skill_delete" => return skill_reply(ai.skill_delete(&next())),
            // 고른 파일을 편집 화면에 채울 값으로 돌려준다(저장은 사용자가 확인한 뒤)
            "ai_skill_import" => {
                return match self.dialogs.pick(Pick::Markdown).await {
                    Some(p) => AiService::skill_import(&p),
                    None => json!({"ok": false, "cancelled": true}),
                };
            }
            "get_ui_prefs" => return self.get_ui_prefs(),
            "save_ui_prefs" => return self.save_ui_prefs(&next()),
            "request_attention" => return self.request_attention(&next(), &next()),
            "preview_zoom" => return self.set_zoom(&next()),
            "preview_theme" => {
                let light = next().as_bool();
                if let Some(l) = light {
                    self.dialogs.set_theme(l);
                }
                return json!({"ok": light.is_some()});
            }
            "list_fonts" => return self.list_fonts().await,
            "save_conn_ui" => return self.save_conn_ui(&next(), &next()),
            // METHODS에 없으므로 화면에서는 부를 수 없다(창 쪽만 Core::host_call로 부른다)
            "host_get_window" => {
                let raw = self.db.get_settings().ok().and_then(|mut s| s.remove(WINDOW_KEY));
                return raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or(Value::Null);
            }
            "host_save_window" => return json!(self.db.set_settings([(WINDOW_KEY, next().to_string())]).is_ok()),
            "get_local_history" => return json!({"ok": true, "items": self.local_history()}),
            "add_local_history" => return self.add_local_history(&next()),
            "get_remote_history" => return self.get_remote_history(&next()),
            "add_remote_history" => return self.add_remote_history(&next(), &next()),
            "list_audit" => {
                let r = self.db.audit_list(300).and_then(|a| Ok(json!({"ok": true, "items": a, "transfers": self.db.transfer_list(300)?})));
                return or_fail(method, tr("감사 기록을 읽지 못했습니다.", "Could not read the audit log."), r);
            }
            // 창을 닫으려 할 때: 올리지 않은 AI 파일이나 편집 창에 저장하지 않은 내용이 있으면 화면에 물어보게 하고 true를 돌려준다(닫지 않음)
            "host_ask_exit" => {
                let files = ai.temp.unsent();
                if !files.is_empty() {
                    self.sink.send_event(json!({"type": "confirmExit", "files": files}));
                } else if self.unsaved.get() {
                    self.sink.send_event(json!({"type": "editExit"}));
                }
                return json!(!files.is_empty() || self.unsaved.get());
            }
            "edit_unsaved" => {
                self.unsaved.set(next() == true);
                return Value::Null;
            }
            // 화면의 확인 창에서 [지우고 끝내기]를 눌렀다
            "exit_app" => {
                self.dialogs.exit();
                return Value::Null;
            }
            "view_file" => return ai.view_file(next().as_str().unwrap_or(""), &next(), &next()).await,
            "read_guide" => return self.read_guide(&next()),
            "save_guide" => return self.save_guide(&next(), &next()),
            "pick_folder" => return json!(self.dialogs.pick(Pick::Folder).await),
            "pick_guide_file" => return json!(self.dialogs.pick(Pick::Markdown).await),
            "pick_upload_file" | "pick_key_file" => return json!(self.dialogs.pick(Pick::AnyFile).await),
            "local_list" => return self.local_list(next()).await,
            _ => {}
        }
        // 나머지는 모두 첫 인자가 세션 번호다
        let Value::String(sid) = next() else {
            return if method == "disconnect" { Value::Null } else { fail(bad_sid_msg()) };
        };
        let (b, c, d, e) = (next(), next(), next(), next());
        let failed = tr("AI 요청을 처리하지 못했습니다.", "Could not process the AI request.");
        match method {
            // 둘째 인자가 참이면 셸에서 동작하는 것까지 확인한다(AI 요청을 이어서 시작할 때)
            "apply_shell_marks" if truthy(&b) => {
                let Some(s) = self.manager.get(&sid) else { return fail(bad_sid_msg()) };
                if s.apply_and_wait().await {
                    json!({"ok": true})
                } else {
                    fail(tr(
                        "이 셸에 완료 감지를 적용하지 못해 요청을 시작하지 않았습니다. bash 4.4 이상이나 zsh가 아니면 exit로 나온 뒤 요청하세요.",
                        "Command tracking could not be applied to this shell, so the request was not started. If it is not bash 4.4 or later or zsh, leave it with exit and make the request again.",
                    ))
                }
            }
            "apply_shell_marks" => match self.manager.get(&sid) {
                Some(s) if s.apply_integration() => json!({"ok": true}),
                _ => fail(tr("지금은 적용할 수 없습니다.", "It cannot be applied right now.")),
            },
            "log_start" => {
                let Some(s) = self.manager.get(&sid) else { return fail(bad_sid_msg()) };
                let clean: String = s.name.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
                let name = format!("{clean}-{}.log", chrono::Local::now().format("%Y%m%d-%H%M%S"));
                let Some(path) = self.dialogs.save(&name).await else { return json!({"ok": false, "cancelled": true}) };
                match s.start_log(Path::new(&path), truthy(&b)) {
                    Ok(()) => json!({"ok": true, "path": path}),
                    Err(e) => fail(e),
                }
            }
            "log_stop" => {
                if let Some(s) = self.manager.get(&sid) {
                    s.stop_log("");
                }
                json!({"ok": true})
            }
            "tunnel_list" => self.tunnel_rows(&sid),
            "tunnel_add" => self.tunnel_add(&sid, &b, truthy(&c)).await,
            "tunnel_set" => self.tunnel_set(&sid, &b, truthy(&c)).await,
            "tunnel_remove" => self.tunnel_remove(&sid, &b).await,
            "disconnect" => {
                let m = self.manager.clone();
                limited(CALL_TIMEOUT, "", async move {
                    m.close_session(&sid).await;
                    Value::Null
                })
                .await;
                Value::Null
            }
            // [분석]으로 붙인 서버 파일을 먼저 받으므로 오래 걸릴 수 있다(사용자가 언제든 멈출 수 있음)
            "ai_start" => limited(START_TIMEOUT, failed, async move { ai_reply(ai.start(&sid, &b, &c, &d).await) }).await,
            "ai_approve" => ai.approve(&sid, &b),
            "ai_secret" => ai.secret(&sid, &b, &c, &d),
            "ai_reject" => ai.reject(&sid, &b, &c),
            "ai_answer" => ai.answer(&sid, &b, &c).await,
            "ai_stop" => ai.stop(&sid),
            "ai_interrupt" => ai.interrupt(&sid),
            "transfer_stop" => ai.stop_transfers(&sid),
            "ai_set_auto" => ai.set_auto(&sid, &b),
            "ai_mask" => ai.set_mask(&sid, &b),
            "ai_chat_list" => ai_reply(ai.chat_list(&sid, &b)),
            "ai_chat_new" => ai_reply(ai.chat_new(&sid)),
            "ai_chat_open" => ai_reply(ai.chat_open(&sid, &b)),
            "ai_chat_delete" => ai_reply(ai.chat_delete(&sid, &b)),
            // 파일 탭: 승인 없이 바로 시작하고, 같은 이름이 있으면 conflict를 돌려준다
            "user_upload" | "user_download" => {
                let kind = if method == "user_upload" { Kind::Upload } else { Kind::Download };
                limited(60.0, failed, async move { ai.start_user_transfer(kind, &sid, &b, &c, d == true, &e).await }).await
            }
            "remote_list" => limited(30.0, failed, async move { ai.remote_list(&sid, &b).await }).await,
            "user_delete_remote" => limited(DELETE_TIMEOUT, failed, async move { ai.delete_remote_files(&sid, &b, &c).await }).await,
            "user_delete_local" => limited(DELETE_TIMEOUT, failed, async move { ai.delete_local_files(&sid, &b, &c, recycle).await }).await,
            "user_tree" => limited(300.0, failed, async move { ai.user_tree(&sid, &b, &c, &d).await }).await,
            "user_view" => limited(60.0, failed, async move { ai.user_view(&sid, &b, &c).await }).await,
            "user_less" => ai.type_open(&sid, &b, false),
            "user_vi" => ai.type_open(&sid, &b, true),
            "user_compare" => limited(START_TIMEOUT, failed, async move { ai.compare_files(&sid, &b, &c).await }).await,
            "user_compare_open" => limited(300.0, failed, async move { ai.compare_open(&sid, &b, &c, &d).await }).await,
            "user_compare_save" => limited(START_TIMEOUT, failed, async move { ai.compare_save(&sid, &b, &c, &d, &e).await }).await,
            "user_edit_open" => limited(300.0, failed, async move { ai.edit_open(&sid, &b, &c).await }).await,
            "user_edit_save" => limited(START_TIMEOUT, failed, async move { ai.edit_save(&sid, &b, &c, &d).await }).await,
            "user_file_op" => limited(300.0, failed, async move { ai.user_file_op(&sid, &b, &c).await }).await,
            _ => {
                log::warn!("unknown api method");
                Value::Null
            }
        }
    }

    // ------------------------------------------------------------ 접속 목록

    fn public(&self, p: &ConnectionProfile) -> Value {
        let mut d = p.to_public();
        let has = |auth: &str, kind| p.auth == auth && p.id.is_some_and(|id| self.secrets.has(id, kind));
        d["hasPassword"] = has("password", SecretKind::Password).into();
        d["hasPassphrase"] = has("key", SecretKind::Passphrase).into();
        d["ui"] = self.conn_ui(p.id);
        d
    }

    fn list_connections(&self) -> Value {
        let r = self.db.list_connections().map(|l| {
            json!({"ok": true, "items": l.iter().map(|p| self.public(p)).collect::<Vec<_>>()})
        });
        or_fail("list_connections", tr("접속 목록을 읽지 못했습니다.", "Could not read the connection list."), r)
    }

    /// 접속 정보를 저장한다.
    ///
    /// savePassword/savePassphrase가 참이면 함께 온 값을 자격 증명 관리자에 저장하고, 값이 비어 있으면
    /// 이미 저장된 값을 그대로 둔다. 거짓이면 저장된 값을 지운다.
    fn save_connection(&self, data: &Value) -> Value {
        let mut profile = match validate_profile(data) {
            Ok(p) => p,
            Err(e) => return fail(e),
        };
        let old = match profile.id.map(|id| self.db.get_connection(id)) {
            Some(Ok(None)) => return fail(no_conn_msg()),
            Some(Err(e)) => {
                log::error!("get_connection failed: {e}");
                return fail(tr("접속 정보를 저장하지 못했습니다.", "Could not save the connection."));
            }
            Some(Ok(p)) => p,
            None => None,
        };
        // 터널은 터널 창에서 고친다. 편집 화면이 보내지 않으면 그대로 둔다
        if let (Some(o), true, true) = (&old, data["tunnels"].is_null(), profile.is_ssh()) {
            profile.ext.tunnels = o.ext.tunnels.clone();
        }
        if let Err(e) = self.jumps(&profile) {
            return fail(e);
        }
        let used = profile.id.filter(|_| !profile.is_ssh()).map(|id| self.jump_users(id)).unwrap_or_default();
        if !used.is_empty() {
            return fail(jump_used_msg(&used));
        }
        // 다른 서버를 가리키게 되면 예전 서버에서 켠 자동 승인을 물려받지 않는다
        if let Some(o) = old.as_ref().filter(|o| !o.same_server(&profile))
            && let Err(e) = self.db.delete_setting(&prefs::auto_key(o.id.unwrap_or_default()))
        {
            log::error!("reset auto failed: {e}");
            return fail(tr("접속 정보를 저장하지 못했습니다.", "Could not save the connection."));
        }
        let saved = self.db.save_connection(profile);
        let p = match saved {
            Ok(p) => p,
            Err(e) => {
                log::error!("save_connection failed: {e}");
                return fail(tr("접속 정보를 저장하지 못했습니다.", "Could not save the connection."));
            }
        };
        let warning = match self.save_secrets(&p, data) {
            Ok(()) => String::new(),
            Err(e) => trf!("접속 정보는 저장했지만 {e}", "The connection was saved, but: {e}"),
        };
        json!({"ok": true, "item": self.public(&p), "warning": warning})
    }

    fn save_secrets(&self, p: &ConnectionProfile, data: &Value) -> Result<(), SecretStoreError> {
        let id = p.id.expect("저장한 접속에는 번호가 있다");
        if !p.is_ssh() || p.ext.agent {
            // 텔넷과 시리얼은 로그인을 터미널에서 직접 하고, 에이전트는 비밀이 필요 없다(있던 것도 지운다)
            return self.secrets.delete_all(id);
        }
        let (keep, drop, flag) = if p.auth == "password" {
            (SecretKind::Password, SecretKind::Passphrase, "savePassword")
        } else {
            (SecretKind::Passphrase, SecretKind::Password, "savePassphrase")
        };
        self.secrets.delete(id, drop)?;
        if !truthy(&data[flag]) {
            return self.secrets.delete(id, keep);
        }
        match secret_arg(&data[keep.as_str()]) {
            s if s.is_empty() => Ok(()),
            s => self.secrets.set(id, keep, &s),
        }
    }

    fn delete_connection(&self, id: &Value) -> Value {
        let Some(id) = as_int(id) else { return fail(tr("접속 번호가 올바르지 않습니다.", "The connection number is not valid.")) };
        let used = self.jump_users(id);
        if !used.is_empty() {
            return fail(jump_used_msg(&used));
        }
        // 비밀 정보를 먼저 지운다. 실패하면 목록도 지우지 않아 비밀이 고아로 남지 않게 한다
        if let Err(e) = self.secrets.delete_all(id) {
            return fail(e.to_string());
        }
        let r = self.db.delete_connection(id).map(|_| json!({"ok": true}));
        or_fail("delete_connection", tr("접속 정보를 지우지 못했습니다.", "Could not delete the connection."), r)
    }

    fn profile(&self, id: &Value) -> Option<ConnectionProfile> {
        self.db.get_connection(as_int(id)?).ok().flatten()
    }

    /// 거쳐 갈 접속(먼저 접속하는 것이 앞). 없거나 돌고 돌면 오류.
    fn jumps(&self, p: &ConnectionProfile) -> Result<Vec<ConnectionProfile>, String> {
        let mut out: Vec<ConnectionProfile> = Vec::new();
        let mut next = p.ext.jump;
        while let Some(id) = next {
            if p.id == Some(id) || out.iter().any(|j| j.id == Some(id)) {
                return Err(tr("점프 호스트가 자기 자신으로 되돌아옵니다. 다른 접속을 고르세요.", "The jump host leads back to itself. Choose another connection.").into());
            }
            if out.len() >= MAX_JUMPS {
                return Err(trf!("점프 호스트는 {MAX_JUMPS}단계까지 거칠 수 있습니다.", "You can go through up to {MAX_JUMPS} jump hosts."));
            }
            let j = self.db.get_connection(id).ok().flatten().filter(|j| j.is_ssh());
            let j = j.ok_or(tr("점프 호스트로 정한 접속을 찾을 수 없습니다. 접속 수정에서 다시 고르세요.", "The connection set as the jump host was not found. Choose it again when editing the connection."))?;
            next = j.ext.jump;
            out.push(j);
        }
        out.reverse();
        Ok(out)
    }

    /// 이 접속을 점프 호스트로 쓰는 접속의 이름
    fn jump_users(&self, id: i64) -> Vec<String> {
        let all = self.db.list_connections().unwrap_or_default();
        all.into_iter().filter(|p| p.ext.jump == Some(id)).map(|p| p.name).collect()
    }

    fn group_arg(v: &Value) -> Result<String, String> {
        crate::store::ext::ProfileExt::check(&json!({"group": v}), "ssh").map(|e| e.group)
    }

    /// 접속 하나를 다른 폴더로 옮긴다. 비우면 폴더에서 뺀다.
    fn set_conn_group(&self, id: &Value, group: &Value) -> Value {
        let Some(mut p) = self.profile(id) else { return fail(no_conn_msg()) };
        match Self::group_arg(group) {
            Ok(g) => p.ext.group = g,
            Err(e) => return fail(e),
        }
        let r = self.db.save_connection(p).map(|_| json!({"ok": true}));
        or_fail("set_conn_group", tr("접속 정보를 저장하지 못했습니다.", "Could not save the connection."), r)
    }

    fn rename_group(&self, from: &Value, to: &Value) -> Value {
        let to = match Self::group_arg(to) {
            Ok(g) => g,
            Err(e) => return fail(e),
        };
        let from = from.as_str().unwrap_or("");
        let r = self.db.list_connections().and_then(|l| {
            for mut p in l.into_iter().filter(|p| !from.is_empty() && p.ext.group == from) {
                p.ext.group = to.clone();
                self.db.save_connection(p)?;
            }
            Ok(json!({"ok": true}))
        });
        or_fail("rename_group", tr("접속 정보를 저장하지 못했습니다.", "Could not save the connection."), r)
    }

    // ------------------------------------------------------------ 가져오기, 내보내기

    /// 다른 프로그램의 접속 정보를 읽어 보여 주기만 한다. 사용자가 고른 것만 import_save로 저장한다.
    async fn import_scan(&self, source: &Value) -> Value {
        let path = match source.as_str() {
            Some("file") => match self.dialogs.pick(Pick::AnyFile).await {
                Some(p) => Some(p),
                None => return json!({"ok": false, "cancelled": true}),
            },
            Some("openssh" | "putty") => None,
            _ => return fail(tr("가져올 곳이 올바르지 않습니다.", "The import source is not valid.")),
        };
        let putty = source == "putty";
        let found = tokio::task::spawn_blocking(move || match path {
            Some(p) => import::from_file(Path::new(&p)),
            None if putty => import::putty(),
            None => import::openssh(),
        });
        let have: Vec<(String, String)> =
            self.db.list_connections().unwrap_or_default().into_iter().map(|p| (p.name, p.host.to_lowercase())).collect();
        match found.await.unwrap_or_else(|_| Err(tr("파일을 읽지 못했습니다.", "Could not read the file.").into())) {
            Ok(mut f) => {
                for v in &mut f.items {
                    let key = (v["name"].as_str().unwrap_or("").to_string(), v["host"].as_str().unwrap_or("").to_lowercase());
                    v["exists"] = have.contains(&key).into();
                }
                json!({"ok": true, "items": f.items, "skipped": f.skipped})
            }
            Err(e) => fail(e),
        }
    }

    /// 고른 접속을 저장하고, 점프 호스트는 이름으로 찾아 잇는다(함께 가져온 것이 먼저).
    fn import_save(&self, items: &Value) -> Value {
        let list = items.as_array().filter(|l| !l.is_empty() && l.len() <= 1000);
        let Some(list) = list else { return fail(tr("가져올 접속을 고르세요.", "Choose connections to import.")) };
        let mut profiles = Vec::new();
        for v in list {
            let mut v = v.clone();
            v["id"] = Value::Null;
            v["jump"] = Value::Null;
            v["guidePath"] = Value::Null;
            match validate_profile(&v) {
                Ok(p) => profiles.push((p, v["jumpName"].as_str().unwrap_or("").to_string())),
                Err(e) => return fail(format!("{}: {e}", v["name"].as_str().unwrap_or(""))),
            }
        }
        let before = self.db.list_connections().unwrap_or_default();
        let done = self.db.batch(|| -> Result<(usize, Vec<String>), crate::store::db::DbError> {
            let mut saved = Vec::new();
            for (p, jump) in profiles {
                saved.push((self.db.save_connection(p)?, jump));
            }
            let find = |name: &str| {
                saved.iter().map(|s| &s.0).chain(&before).find(|p| p.is_ssh() && p.name == name).and_then(|p| p.id)
            };
            let mut lost = Vec::new();
            for (p, jump) in saved.iter().filter(|(_, j)| !j.is_empty()) {
                let mut p = p.clone();
                p.ext.jump = find(jump);
                // 이을 수 없으면 점프 호스트 없이 두지 않고 알린다(그대로 접속하면 다른 길로 가게 된다)
                if p.ext.jump.is_none() || self.jumps(&p).is_err() {
                    lost.push(p.name.clone());
                    continue;
                }
                self.db.save_connection(p)?;
            }
            Ok((saved.len(), lost))
        });
        let r = done.and_then(|r| r).map(|(n, lost)| json!({"ok": true, "count": n, "noJump": lost}));
        or_fail("import_save", tr("접속 정보를 저장하지 못했습니다.", "Could not save the connection."), r)
    }

    async fn export_connections(&self) -> Value {
        let Ok(list) = self.db.list_connections() else {
            return fail(tr("접속 목록을 읽지 못했습니다.", "Could not read the connection list."));
        };
        let Some(path) = self.dialogs.save("nineterm-connections.json").await else { return json!({"ok": false, "cancelled": true}) };
        let text = serde_json::to_string_pretty(&import::export(&list)).unwrap_or_default();
        match std::fs::write(&path, text) {
            Ok(()) => json!({"ok": true, "count": list.len(), "path": path}),
            Err(e) => fail(trf!("파일을 저장하지 못했습니다: {}", "Could not save the file: {}", crate::session::ssh::os_error(&e))),
        }
    }

    // ------------------------------------------------------------ 터널 (사용자 전용)

    fn tunnel_rows(&self, sid: &str) -> Value {
        let row = |r: &TunnelRow| {
            json!({"id": r.id, "kind": r.spec.kind, "port": r.spec.port, "host": r.spec.host, "to_port": r.spec.to_port,
                   "saved": r.saved, "on": r.on, "error": r.error})
        };
        let all = self.sink.tunnels.borrow();
        json!({"ok": true, "items": all.get(sid).into_iter().flatten().map(row).collect::<Vec<_>>()})
    }

    fn tunnels_changed(&self, sid: &str) -> Value {
        let mut r = self.tunnel_rows(sid);
        self.sink.send_event(json!({"type": "tunnels", "sid": sid, "items": r["items"]}));
        r["ok"] = true.into();
        r
    }

    /// 켜고 결과를 줄에 적는다. 연결이 그사이 끊겼으면 줄이 없다.
    async fn tunnel_open(&self, sid: &str, id: u32, spec: &Tunnel) {
        let Some(s) = self.manager.get(sid) else { return };
        let r = tokio::time::timeout(Duration::from_secs(20), s.transport.tunnel_start(id, spec)).await;
        let error = match r {
            Ok(Ok(())) => String::new(),
            Ok(Err(e)) => e.to_string(),
            Err(_) => tr("서버가 응답하지 않습니다.", "The server is not responding.").into(),
        };
        if let Some(t) = self.sink.tunnels.borrow_mut().get_mut(sid).and_then(|l| l.iter_mut().find(|t| t.id == id)) {
            t.on = error.is_empty();
            t.error = error;
        }
    }

    fn add_row(&self, sid: &str, spec: Tunnel, saved: bool) -> u32 {
        let id = self.next_tunnel.replace(self.next_tunnel.get() + 1);
        let row = TunnelRow { id, spec, saved, on: false, error: String::new() };
        self.sink.tunnels.borrow_mut().entry(sid.into()).or_default().push(row);
        id
    }

    /// 접속에 저장된 터널을 켠다. 하나가 실패해도 접속은 그대로 두고 터널 창과 알림에 이유를 보인다.
    async fn start_saved_tunnels(self: Rc<Self>, sid: String, list: Vec<Tunnel>) {
        for spec in list {
            if self.manager.get(&sid).is_none() {
                return;
            }
            let id = self.add_row(&sid, spec.clone(), true);
            self.tunnel_open(&sid, id, &spec).await;
        }
        self.tunnels_changed(&sid);
    }

    async fn tunnel_add(&self, sid: &str, spec: &Value, save: bool) -> Value {
        let spec = match check_tunnel(spec) {
            Ok(t) => t,
            Err(e) => return fail(e),
        };
        if self.manager.get(sid).is_none() {
            return fail(bad_sid_msg());
        }
        let count = self.sink.tunnels.borrow().get(sid).map_or(0, Vec::len);
        if count >= MAX_TUNNELS {
            return fail(trf!("터널은 {MAX_TUNNELS}개까지 저장할 수 있습니다.", "You can save up to {MAX_TUNNELS} tunnels."));
        }
        let id = self.add_row(sid, spec.clone(), save);
        self.tunnel_open(sid, id, &spec).await;
        if save && let Err(e) = self.store_tunnels(sid) {
            return fail(e);
        }
        self.tunnels_changed(sid)
    }

    async fn tunnel_set(&self, sid: &str, id: &Value, on: bool) -> Value {
        let id = as_int(id).unwrap_or(0) as u32;
        let row = self.sink.tunnels.borrow().get(sid).and_then(|l| l.iter().find(|t| t.id == id).cloned());
        let (Some(row), Some(s)) = (row, self.manager.get(sid)) else { return fail(bad_sid_msg()) };
        match (on, row.on) {
            (true, false) => self.tunnel_open(sid, id, &row.spec).await,
            (false, _) => {
                s.transport.tunnel_stop(id).await;
                if let Some(t) = self.sink.tunnels.borrow_mut().get_mut(sid).and_then(|l| l.iter_mut().find(|t| t.id == id)) {
                    (t.on, t.error) = (false, String::new());
                }
            }
            _ => {}
        }
        self.tunnels_changed(sid)
    }

    async fn tunnel_remove(&self, sid: &str, id: &Value) -> Value {
        let id = as_int(id).unwrap_or(0) as u32;
        if let Some(s) = self.manager.get(sid) {
            s.transport.tunnel_stop(id).await;
        }
        let mut saved = false;
        if let Some(l) = self.sink.tunnels.borrow_mut().get_mut(sid) {
            saved = l.iter().any(|t| t.id == id && t.saved);
            l.retain(|t| t.id != id);
        }
        if saved && let Err(e) = self.store_tunnels(sid) {
            return fail(e);
        }
        self.tunnels_changed(sid)
    }

    /// 이 탭에서 저장하기로 한 터널을 접속 정보에 쓴다.
    fn store_tunnels(&self, sid: &str) -> Result<(), String> {
        let bad = || tr("터널을 접속 정보에 저장하지 못했습니다.", "Could not save the tunnel to the connection.").to_string();
        let id = self.ai.conn_id(sid).ok_or(tr("저장하지 않은 접속이라 터널도 저장할 수 없습니다.", "The tunnel cannot be saved because this connection is not saved."))?;
        let mut p = self.db.get_connection(id).ok().flatten().ok_or_else(bad)?;
        p.ext.tunnels = self.sink.tunnels.borrow().get(sid).into_iter().flatten().filter(|t| t.saved).map(|t| t.spec.clone()).collect();
        self.db.save_connection(p).map(|_| ()).map_err(|_| bad())
    }

    // ------------------------------------------------------------ 접속

    /// SSH 서버 하나의 접속 정보. typed는 화면에서 입력한 비밀({password?, passphrase?, remember?}).
    /// 비밀이 필요하지만 없으면 needSecret을 돌려준다.
    fn ssh_params(&self, p: &ConnectionProfile, typed: &Value, keepalive: u32, ask: &AskAuth) -> Result<(SshParams, Option<Used>), Value> {
        let conn_id = p.id.unwrap_or_default();
        let mut out = SshParams {
            conn_id,
            name: p.name.clone(),
            host: p.host.clone(),
            port: p.port,
            username: p.username.clone(),
            agent: p.ext.agent,
            key_path: p.key_path.clone(),
            connect_timeout: DIAL_TIMEOUT,
            keepalive,
            ask: Some(ask.clone()),
            ..Default::default()
        };
        if p.ext.agent {
            return Ok((out, None));
        }
        let kind = if p.auth == "password" { SecretKind::Password } else { SecretKind::Passphrase };
        let given = secret_arg(&typed[kind.as_str()]);
        let mut used = Used { id: conn_id, kind, typed: given.clone(), remember: truthy(&typed["remember"]) && p.id.is_some(), from_store: false };
        let mut secret = given;
        if secret.is_empty() && p.id.is_some() {
            secret = match self.secrets.get(conn_id, kind) {
                Ok(s) => s.unwrap_or_default(),
                Err(e) => return Err(json!({"ok": false, "error": e.to_string(), "needSecret": kind.as_str()})),
            };
            used.from_store = !secret.is_empty();
        }
        let secret = Some(secret).filter(|s| !s.is_empty());
        if kind == SecretKind::Passphrase {
            (out.use_key, out.passphrase) = (true, secret);
        } else if secret.is_none() {
            return Err(json!({"ok": false, "needSecret": "password"}));
        } else {
            out.password = secret;
        }
        Ok((out, Some(used)))
    }

    /// 저장된 접속으로 연결한다. opts: {password?, passphrase?, remember?, hops?, quick?, cols, rows}
    ///
    /// - 비밀이 필요하지만 없으면 needSecret을 돌려준다. 점프 호스트의 비밀이면 secretFor에 그 접속을 적고,
    ///   화면은 hops에 {접속 번호: 비밀}로 담아 다시 부른다.
    /// - remember가 참이면 인증에 성공한 뒤에만 입력한 비밀을 자격 증명 관리자에 저장한다.
    /// - id가 null이고 quick이 있으면 저장하지 않는 접속이다.
    async fn connect(self: &Rc<Self>, id: &Value, opts: &Value) -> Value {
        let p = if id.is_null() && opts["quick"].is_object() {
            let mut q = opts["quick"].clone();
            q["id"] = Value::Null;
            match validate_profile(&q) {
                Ok(p) => p,
                Err(e) => return fail(e),
            }
        } else {
            let Some(p) = self.profile(id) else { return fail(no_conn_msg()) };
            p
        };
        let conn_id = p.id.unwrap_or_default();
        let settings = self.db.get_settings().unwrap_or_default();
        let keepalive = prefs::read_int(&settings, "keepAlive").unwrap_or(KEEP_ALIVE) as u32;
        let mut used: Vec<Used> = Vec::new();
        let (target, limit) = match p.protocol.as_str() {
            // 텔넷과 시리얼의 로그인은 사용자가 터미널에서 직접 한다
            "telnet" => (Target::Telnet(TelnetParams { host: p.host.clone(), port: p.port, connect_timeout: DIAL_TIMEOUT, keepalive }), 60.0),
            "serial" => (Target::Serial(SerialParams { port: p.host.clone(), set: p.ext.serial.clone().unwrap_or_default() }), 30.0),
            _ => {
                let me = Rc::downgrade(self);
                let ask: AskAuth = Rc::new(move |q| {
                    let me = me.upgrade();
                    Box::pin(async move { me?.ask_auth(q).await })
                });
                let jumps = match self.jumps(&p) {
                    Ok(j) => j,
                    Err(e) => return fail(e),
                };
                let (mut params, u) = match self.ssh_params(&p, opts, keepalive, &ask) {
                    Ok(x) => x,
                    Err(e) => return e,
                };
                used.extend(u);
                for j in &jumps {
                    let id = j.id.unwrap_or_default();
                    match self.ssh_params(j, &opts["hops"][id.to_string()], keepalive, &ask) {
                        Ok((x, u)) => {
                            params.jumps.push(x);
                            used.extend(u);
                        }
                        Err(mut e) => {
                            e["secretFor"] = json!({"id": id, "name": j.name});
                            return e;
                        }
                    }
                }
                (Target::Ssh(params), CONNECT_TIMEOUT)
            }
        };
        let me = Rc::downgrade(self);
        let confirm: Confirm = Box::new(move |info| {
            let me = me.upgrade();
            Box::pin(async move {
                match me {
                    Some(b) => b.confirm_host_key(info).await,
                    None => false,
                }
            })
        });
        let (cols, rows) = (size_arg(&opts["cols"], 80, 2, 1000), size_arg(&opts["rows"], 24, 1, 500));
        let transport = (self.connector)(target, confirm, cols, rows);
        let (b, prof) = (self.clone(), p.clone());
        let r = limited(limit, tr("접속 중 알 수 없는 오류가 발생했습니다.", "An unknown error occurred while connecting."), async move {
            match b.manager.open_session(transport, &prof.name, &prof.encoding, prof.shell_integration).await {
                Ok(s) => {
                    b.ai.register(&s.sid, prof);
                    b.ai.restore_auto(&s.sid);
                    let mut warning = String::new();
                    for u in used.iter().filter(|u| u.remember && !u.typed.is_empty()) {
                        if let Err(e) = b.secrets.set(u.id, u.kind, &u.typed) {
                            warning = e.to_string();
                        }
                    }
                    json!({"ok": true, "sid": s.sid, "warning": warning})
                }
                Err(e) => connect_error(e, &used, conn_id),
            }
        })
        .await;
        if r["ok"] != true {
            return r;
        }
        if !p.ext.tunnels.is_empty() && p.is_ssh() {
            let sid = r["sid"].as_str().unwrap_or("").to_string();
            tokio::task::spawn_local(self.clone().start_saved_tunnels(sid, p.ext.tunnels.clone()));
        }
        let mut out = json!({
            "ok": true, "sid": r["sid"], "connId": p.id, "name": p.name, "label": p.label(), "aiEnabled": p.ai_enabled,
            "warning": r["warning"], "protocol": p.protocol, "transfer": p.is_ssh(),
            "user": p.username, "host": p.host, "port": p.port,
        });
        if p.is_telnet() {
            out["telnetWarning"] = telnet_warning_msg().into();
        }
        out
    }

    /// 서버가 인증 중에 묻는 것을 화면에 보이고 답을 기다린다. 문구는 서버가 정하므로 길이를 줄이고 제어 문자를 뺀다.
    async fn ask_auth(&self, q: AuthQuestion) -> Option<Vec<String>> {
        let clean = |s: &str| -> String { s.chars().filter(|c| !c.is_control() || *c == '\n').take(500).collect() };
        if q.prompts.len() > 10 {
            return None;
        }
        let id = random_hex(16);
        let (tx, rx) = oneshot::channel();
        self.asks.borrow_mut().insert(id.clone(), tx);
        let prompts: Vec<Value> = q.prompts.iter().map(|(t, echo)| json!({"text": clean(t), "echo": echo})).collect();
        self.sink.send_event(json!({
            "type": "authPrompt", "requestId": id, "server": q.server, "name": clean(&q.name),
            "instructions": clean(&q.instructions), "prompts": prompts,
        }));
        rx.await.ok().flatten()
    }

    async fn confirm_host_key(&self, info: HostKeyInfo) -> bool {
        let id = random_hex(16);
        let (tx, rx) = oneshot::channel();
        self.confirms.borrow_mut().insert(id.clone(), tx);
        self.sink.send_event(json!({
            "type": "hostKeyConfirm", "requestId": id, "host": info.host, "port": info.port,
            "algorithm": info.algorithm, "fingerprint": info.fingerprint,
        }));
        rx.await.unwrap_or(false)
    }

    // ------------------------------------------------------------ 화면 설정 (비밀 정보 없음)

    fn get_ui_prefs(&self) -> Value {
        let Ok(st) = self.db.get_settings() else { return json!({"ok": false}) };
        let mut out = json!({"ok": true});
        for (name, key, kind) in PREFS {
            out[*name] = st.get(*key).map_or(Value::Null, |v| kind.parse(v));
        }
        out
    }

    /// 저장된 화면 언어와 AI 답변 언어를 적용한다. 앱을 시작할 때 한 번 부른다.
    pub fn init_language(&self) {
        let p = self.get_ui_prefs();
        crate::lang::init(p["lang"].as_str().unwrap_or("system"));
        crate::lang::set_ai(p["aiLang"].as_str().unwrap_or("app"));
    }

    /// 설정한 보관 기간이 지난 감사 기록을 지운다. 앱을 시작할 때와 설정을 저장할 때 부른다.
    pub fn prune_audit(&self) -> usize {
        let days = self.db.get_settings().ok().and_then(|s| prefs::read_int(&s, "auditKeep")).unwrap_or(0);
        if days == 0 {
            return 0;
        }
        self.db.audit_prune(days).unwrap_or_else(|e| {
            log::error!("audit prune failed: {e}");
            0
        })
    }

    /// 창이 뒤에 있을 때 사용자를 부른다. 다른 사람이 볼 수 있으므로 접속 이름과 종류만 알리고
    /// 명령이나 질문의 내용은 넣지 않는다.
    fn request_attention(&self, sid: &Value, kind: &Value) -> Value {
        let Some(s) = sid.as_str().and_then(|s| self.manager.get(s)) else { return fail(bad_sid_msg()) };
        let title = match kind.as_str() {
            Some("approval") => tr("AI 제안이 승인을 기다립니다", "An AI proposal is waiting for approval"),
            Some("question") => tr("AI가 답을 기다립니다", "The AI is waiting for an answer"),
            Some("input") => tr("실행 중인 명령이 입력을 기다립니다", "A running command is waiting for input"),
            Some("done") => tr("AI 작업이 끝났습니다", "The AI task has finished"),
            _ => return fail(tr("알 수 없는 알림입니다.", "Unknown notification.")),
        };
        let p = self.get_ui_prefs();
        if p["notify"] != "off" && (kind != "done" || p["notifyDone"] != 0) {
            self.dialogs.attention(title, &s.name, p["notify"] == "toast");
        }
        json!({"ok": true})
    }

    fn save_ui_prefs(&self, data: &Value) -> Value {
        let ok = prefs::to_store(data).is_some_and(|v| self.db.set_settings(v).is_ok());
        if ok {
            self.set_zoom(&data["zoom"]);
            if let Some(l) = data["aiLang"].as_str() {
                crate::lang::set_ai(l);
            }
        }
        let pruned = if ok && !data["auditKeep"].is_null() { self.prune_audit() } else { 0 };
        json!({"ok": ok, "auditPruned": pruned})
    }

    /// 앱 전체 배율. 저장하지 않고 화면에만 적용한다(설정 창의 미리보기에도 쓴다).
    fn set_zoom(&self, percent: &Value) -> Value {
        let n = percent.as_i64().filter(|n| prefs::ZOOMS.contains(n));
        if let Some(n) = n {
            self.dialogs.set_zoom(n as u32);
        }
        json!({"ok": n.is_some()})
    }

    async fn list_fonts(&self) -> Value {
        let items = tokio::task::spawn_blocking(crate::fonts::list_fonts).await.unwrap_or_default();
        json!({"ok": true, "items": items})
    }

    fn conn_ui(&self, id: Option<i64>) -> Value {
        let raw = id.and_then(|id| self.db.get_settings().ok()?.remove(&prefs::conn_key(id)));
        let v = raw.and_then(|r| serde_json::from_str(&r).ok()).and_then(|v| prefs::check_conn(&v));
        Value::Object(v.unwrap_or_default())
    }

    /// 접속 하나의 화면 설정(글꼴, 색 구성표, 구분 이름표). 통째로 바꾸며, 모두 비우면 전체 설정을 따른다.
    fn save_conn_ui(&self, id: &Value, data: &Value) -> Value {
        let Some(id) = self.profile(id).and_then(|p| p.id) else { return fail(no_conn_msg()) };
        let Some(v) = prefs::check_conn(data) else { return fail(tr("화면 설정 값이 올바르지 않습니다.", "A display setting value is not valid.")) };
        let key = prefs::conn_key(id);
        let saved = if v.is_empty() {
            self.db.delete_setting(&key)
        } else {
            self.db.set_settings([(key, Value::Object(v.clone()).to_string())])
        };
        or_fail("save_conn_ui", tr("화면 설정을 저장하지 못했습니다.", "Could not save the display settings."), saved.map(|_| json!({"ok": true, "ui": v})))
    }

    fn local_history(&self) -> Vec<String> {
        self.history(LOCAL_HISTORY_KEY)
    }

    fn history(&self, key: &str) -> Vec<String> {
        let raw = self.db.get_settings().ok().and_then(|mut s| s.remove(key)).unwrap_or_default();
        let items: Vec<Value> = serde_json::from_str(&raw).unwrap_or_default();
        items.iter().filter_map(|v| v.as_str().map(str::to_string)).take(HISTORY_MAX).collect()
    }

    /// 내 PC 칸에서 연 폴더를 최근 목록 맨 앞에 넣는다(같은 폴더는 대소문자 무시하고 하나만).
    fn add_local_history(&self, path: &Value) -> Value {
        let old = self.local_history();
        let ok = |p: &&str| clen(p) <= 4096 && !p.contains('\0') && Path::new(p).is_absolute();
        let Some(path) = path.as_str().filter(ok) else { return json!({"ok": false, "items": old}) };
        let norm = |p: &str| p.to_lowercase().replace('/', "\\");
        let mut items = vec![path.to_string()];
        items.extend(old.into_iter().filter(|p| norm(p) != norm(path)));
        items.truncate(HISTORY_MAX);
        let saved = self.db.set_settings([(LOCAL_HISTORY_KEY, json!(items).to_string())]).is_ok();
        json!({"ok": saved, "items": items})
    }

    /// 파일 탭 서버 칸의 최근 폴더(사용자 화면 전용, AI에 보내지 않음). 저장된 접속만 남긴다.
    fn get_remote_history(&self, id: &Value) -> Value {
        let Some(id) = self.profile(id).and_then(|p| p.id) else { return fail(no_conn_msg()) };
        json!({"ok": true, "items": self.history(&prefs::remote_history_key(id))})
    }

    /// 서버 칸에서 연 폴더를 그 접속의 최근 목록 맨 앞에 넣는다(서버 경로는 대소문자를 구분한다).
    fn add_remote_history(&self, id: &Value, path: &Value) -> Value {
        let Some(id) = self.profile(id).and_then(|p| p.id) else { return fail(no_conn_msg()) };
        let key = prefs::remote_history_key(id);
        let old = self.history(&key);
        let ok = |p: &&str| p.starts_with('/') && clen(p) <= 4096 && !p.chars().any(char::is_control);
        let Some(path) = path.as_str().filter(ok) else { return json!({"ok": false, "items": old}) };
        let mut items = vec![path.to_string()];
        items.extend(old.into_iter().filter(|p| p != path));
        items.truncate(HISTORY_MAX);
        let saved = self.db.set_settings([(key, json!(items).to_string())]).is_ok();
        json!({"ok": saved, "items": items})
    }

    /// 파일 탭의 내 PC 폴더 목록(사용자 화면 전용, 읽기만). null이면 홈 폴더, 비어 있으면 드라이브 목록.
    async fn local_list(&self, path: Value) -> Value {
        let path = if path.is_null() { home_dir().into() } else { path };
        // 느린 네트워크 폴더가 다른 탭을 멈추지 않게 다른 스레드에서 읽는다
        match tokio::task::spawn_blocking(move || list_local(&path)).await {
            Ok(Ok(mut v)) => {
                v["ok"] = true.into();
                v
            }
            Ok(Err(e)) => fail(e.0),
            Err(_) => fail(tr("폴더를 읽지 못했습니다.", "Could not read the folder.")),
        }
    }

    // ------------------------------------------------------------ 서버별 지침

    fn read_guide(&self, id: &Value) -> Value {
        let Some(p) = self.profile(id) else { return fail(no_conn_msg()) };
        let path = p.guide_path.unwrap_or_default();
        json!({"ok": true, "path": path, "text": read_guide_file(Some(&path))})
    }

    /// 지침 편집 화면에서 저장. 파일이 연결되지 않았으면 앱 데이터 폴더에 새로 만들고 연결한다.
    fn save_guide(&self, id: &Value, text: &Value) -> Value {
        let (Some(mut p), Some(text)) = (self.profile(id), text.as_str()) else { return fail(no_conn_msg()) };
        let linked = p.guide_path.clone().filter(|s| !s.is_empty());
        let path = match &linked {
            Some(s) => PathBuf::from(s),
            None => self.ai.default_guide_path(p.id.unwrap_or_default()),
        };
        if let Err(e) = write_guide_file(&path, text) {
            return fail(e);
        }
        let shown = path.to_string_lossy().into_owned();
        if linked.is_none() {
            p.guide_path = Some(shown.clone());
            if self.db.save_connection(p).is_err() {
                return fail(tr("지침 파일을 저장하지 못했습니다.", "Could not save the guide file."));
            }
        }
        json!({"ok": true, "path": shown})
    }
}

// ---------------------------------------------------------------- 코어 스레드

enum Msg {
    Call(String, Vec<Value>, oneshot::Sender<Value>),
    Stop,
}

/// 코어 스레드의 손잡이. 어느 스레드에서나 부를 수 있다.
pub struct Core {
    tx: mpsc::UnboundedSender<Msg>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Core {
    /// 코어 스레드를 띄운다. make는 그 스레드 안에서 브리지를 만든다. 준비에 실패하면 오류를 돌려준다.
    pub fn start(make: impl FnOnce() -> anyhow::Result<Rc<Bridge>> + Send + 'static) -> anyhow::Result<Self> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Msg>();
        let (ready, started) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new().name("core".into()).spawn(move || {
            let made = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|rt| Ok((rt, make()?)));
            let (rt, bridge) = match made {
                Ok(x) => x,
                Err(e) => return drop(ready.send(Err(e))),
            };
            let _ = ready.send(Ok(()));
            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, async move {
                while let Some(Msg::Call(method, args, reply)) = rx.recv().await {
                    match bridge.call_now(&method, args) {
                        Ok(v) => drop(reply.send(v)),
                        Err(args) => {
                            let b = bridge.clone();
                            tokio::task::spawn_local(async move { drop(reply.send(b.call_later(&method, args).await)) });
                        }
                    }
                }
                bridge.shutdown().await;
            });
            // 남은 SSH 채널은 정리할 때 런타임이 필요하다
            {
                let _in = rt.enter();
                drop(local);
            }
            // 끝나지 않는 파일 읽기 같은 일을 기다리느라 앱 종료가 막히지 않게 한다
            rt.shutdown_background();
        })?;
        started.recv()??;
        Ok(Core { tx, thread: Some(thread).into() })
    }

    pub async fn call(&self, method: &str, args: Vec<Value>) -> Value {
        if !METHODS.contains(&method) {
            return Value::Null;
        }
        self.host_call(method, args).await
    }

    /// 창 쪽(main.rs)이 직접 부르는 호출. 화면에서 온 이름을 넘기지 않는다.
    pub async fn host_call(&self, method: &str, args: Vec<Value>) -> Value {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Msg::Call(method.into(), args, tx));
        rx.await.unwrap_or(Value::Null)
    }

    /// 접속을 닫고 코어 스레드가 끝나기를 기다린다.
    pub fn stop(&self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.lock().unwrap().take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
