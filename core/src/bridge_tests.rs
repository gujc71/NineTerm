//! 화면이 부르는 API 전체: 접속 저장·연결과 비밀 처리, AI 설정·승인, 채팅 기록, 스킬, 임시 파일, 파일 탭.
//! 서버는 가짜 셸, AI 제공사와 자격 증명 저장소도 가짜다(실제 SSH·텔넷은 session 테스트에서 확인).

use std::cell::Cell;

use super::*;
use crate::ai::provider::{AiConfig, Provider};
use crate::session::control::ControlState as S;
use crate::session::manager::{MarksState, Session};
use crate::testing::*;

const PASSWORD: &str = "pw-SECRET-1";
const API_KEY: &str = "sk-ant-api03-TESTKEY-DO-NOT-LEAK-1234567890";

struct FakeDialogs(RefCell<Option<String>>, RefCell<Vec<Pick>>, RefCell<Vec<u32>>, Cell<bool>, RefCell<Vec<(String, String, bool)>>);

#[async_trait(?Send)]
impl Dialogs for FakeDialogs {
    async fn pick(&self, what: Pick) -> Option<String> {
        self.1.borrow_mut().push(what);
        self.0.borrow().clone()
    }
    async fn save(&self, _name: &str) -> Option<String> {
        self.0.borrow().clone()
    }
    fn set_zoom(&self, percent: u32) {
        self.2.borrow_mut().push(percent);
    }
    fn attention(&self, title: &str, body: &str, toast: bool) {
        self.4.borrow_mut().push((title.into(), body.into(), toast));
    }
    fn exit(&self) {
        self.3.set(true);
    }
}

/// 가짜 서버: 비밀번호나 키 암호가 맞아야 접속된다.
#[derive(Default)]
struct Server {
    attempts: RefCell<Vec<Option<String>>>,
    transports: RefCell<Vec<Rc<FakeTransport>>>,
    fs: RefCell<Option<Rc<FakeRemoteFs>>>,
    ask_host_key: Cell<bool>,
    fail: RefCell<Option<ConnectError>>,
}

struct Asking(Rc<FakeTransport>, Confirm);

#[async_trait(?Send)]
impl Transport for Asking {
    fn set_callbacks(&self, a: crate::session::base::OutputCallback, b: crate::session::base::ClosedCallback) {
        self.0.set_callbacks(a, b);
    }
    async fn connect(&self) -> Result<(), ConnectError> {
        let info = HostKeyInfo {
            host: "h".into(), port: 22, algorithm: "ssh-ed25519".into(), fingerprint: "SHA256:x".into(), known_fingerprints: vec![],
        };
        if !(self.1)(info).await {
            return Err(ConnectError::HostKeyRejected);
        }
        self.0.connect().await
    }
    fn write(&self, d: &[u8]) {
        self.0.write(d);
    }
    fn resize(&self, c: u16, r: u16) {
        self.0.resize(c, r);
    }
    async fn close(&self) {
        self.0.close().await;
    }
}

struct Env {
    dir: tempfile::TempDir,
    keyring: Rc<MemoryKeyring>,
    sink: Rc<FakeSink>,
    server: Rc<Server>,
    dialogs: Rc<FakeDialogs>,
    p: Rc<FakeProvider>,
    configs: Rc<RefCell<Vec<(AiConfig, String)>>>,
    b: Rc<Bridge>,
}

impl Env {
    fn new() -> Self {
        Self::with(Rc::new(MemoryKeyring::default()), tempfile::tempdir().unwrap())
    }
    fn with(keyring: Rc<MemoryKeyring>, dir: tempfile::TempDir) -> Self {
        let sink = Rc::new(FakeSink::default());
        let server = Rc::new(Server::default());
        let dialogs = Rc::new(FakeDialogs(None.into(), RefCell::default(), RefCell::default(), Cell::default(), RefCell::default()));
        let p = FakeProvider::new(vec![]);
        let configs: Rc<RefCell<Vec<_>>> = Rc::default();
        let mut d = Deps::new(&dir.path().join("home"), keyring.clone(), sink.clone(), dialogs.clone());
        let srv = server.clone();
        d.connector = Rc::new(move |t, confirm, cols, rows| {
            let ft = FakeTransport::with_shell(FakeShell::default(), 5);
            ft.sizes.borrow_mut().push((cols, rows));
            *ft.sftp.borrow_mut() = srv.fs.borrow().clone().map(|f| f as Rc<dyn crate::files::sftp::Sftp>);
            let err = match &t {
                Target::Ssh(p) if !p.jumps.is_empty() => {
                    srv.attempts.borrow_mut().extend(p.jumps.iter().map(|j| j.password.clone()));
                    srv.attempts.borrow_mut().push(p.password.clone());
                    let bad = p.jumps.iter().find(|j| j.password.as_deref() != Some(PASSWORD));
                    bad.map(|j| ConnectError::Via { conn_id: j.conn_id, name: j.name.clone(), error: Box::new(ConnectError::AuthFailed) })
                }
                Target::Ssh(p) if p.use_key => {
                    srv.attempts.borrow_mut().push(p.passphrase.clone());
                    match p.passphrase.as_deref() {
                        None => Some(ConnectError::NeedPassphrase),
                        Some("kp-secret") => None,
                        _ => Some(ConnectError::WrongPassphrase),
                    }
                }
                Target::Ssh(p) => {
                    srv.attempts.borrow_mut().push(p.password.clone());
                    (p.password.as_deref() != Some(PASSWORD)).then_some(ConnectError::AuthFailed)
                }
                Target::Telnet(_) | Target::Serial(_) => None,
            };
            *ft.connect_error.borrow_mut() = srv.fail.borrow().clone().or(err);
            srv.transports.borrow_mut().push(ft.clone());
            if srv.ask_host_key.get() { Rc::new(Asking(ft, confirm)) } else { ft }
        });
        let (prov, cf) = (p.clone(), configs.clone());
        d.factory = Rc::new(move |cfg, key| {
            cf.borrow_mut().push((cfg.clone(), key.to_string()));
            Ok(prov.clone() as Rc<dyn Provider>)
        });
        let b = Bridge::new(d).unwrap();
        Env { dir, keyring, sink, server, dialogs, p, configs, b }
    }
    async fn restart(self) -> Self {
        self.b.shutdown().await;
        let Env { dir, keyring, b, .. } = self;
        drop(b);
        Self::with(keyring, dir)
    }
    async fn call(&self, method: &str, args: Value) -> Value {
        assert!(METHODS.contains(&method), "{method}");
        let Value::Array(a) = args else { panic!("인자는 배열") };
        self.b.call(method, a).await
    }
    async fn ok(&self, method: &str, args: Value) -> Value {
        let r = self.call(method, args).await;
        assert_eq!(r["ok"], true, "{method}: {r}");
        r
    }
    async fn err(&self, method: &str, args: Value) -> String {
        let r = self.call(method, args).await;
        assert_eq!(r["ok"], false, "{method}: {r}");
        r["error"].as_str().unwrap_or("").to_string()
    }
    async fn save(&self, extra: Value) -> Value {
        let mut d = json!({"name": "test", "host": "127.0.0.1", "port": 22, "username": "u", "auth": "password"});
        for (k, v) in extra.as_object().unwrap() {
            d[k] = v.clone();
        }
        self.ok("save_connection", json!([d])).await["item"].clone()
    }
    /// 비밀번호를 저장한 접속을 만들어 연결하고 완료 표시가 적용될 때까지 기다린다.
    async fn connect(&self, extra: Value) -> Tab<'_> {
        let mut e = json!({"savePassword": true, "password": PASSWORD});
        for (k, v) in extra.as_object().unwrap() {
            e[k] = v.clone();
        }
        let item = self.save(e).await;
        let r = self.ok("connect", json!([item["id"], {}])).await;
        let sid = r["sid"].as_str().unwrap().to_string();
        let s = self.b.manager.get(&sid).unwrap();
        wait_for("완료 표시", || s.marks_state() == MarksState::Active).await;
        sleep(0.1).await;
        let t = self.server.transports.borrow().last().unwrap().clone();
        t.writes.borrow_mut().clear();
        Tab { e: self, sid, id: item["id"].as_i64().unwrap(), s, t }
    }
    async fn setup_ai(&self) {
        self.ok("save_ai_settings", json!([{"provider": "anthropic", "model": "claude-opus-5-5", "apiKey": API_KEY}])).await;
        self.ok("ai_consent", json!(["anthropic"])).await;
    }
    fn script(&self, s: Vec<Step>) {
        self.p.set(s);
    }
    /// 데이터 폴더의 어떤 파일에도 이 글자가 없어야 한다.
    fn assert_not_on_disk(&self, secret: &str) {
        fn walk(d: &Path, needle: &[u8]) {
            for e in std::fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, needle);
                } else {
                    let data = std::fs::read(&p).unwrap();
                    assert!(!data.windows(needle.len()).any(|w| w == needle), "{}", p.display());
                }
            }
        }
        walk(self.dir.path(), secret.as_bytes());
    }
    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }
}

#[test]
fn inner_shell_request_asks_then_applies_and_starts() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        // 적용할 수 없는 셸: 이유를 알리고 시작하지 않는다
        t.s.user_input("su dash\r", false);
        sleep(0.1).await;
        let r = e.call("ai_start", json!([t.sid, "점검", [], []])).await;
        assert_eq!((&r["ok"], &r["needShell"]), (&json!(false), &json!("root@test:~#")));
        assert!(e.err("apply_shell_marks", json!([t.sid, true])).await.contains("exit"));
        t.s.user_input("exit\r", false);
        t.s.user_input("su -\r", false);
        sleep(0.1).await;
        t.t.writes.borrow_mut().clear();
        // 치다 만 글자가 있으면 적용을 권하지 않는다
        t.s.user_input("l", false);
        sleep(0.1).await;
        let r = e.call("ai_start", json!([t.sid, "점검", [], []])).await;
        assert_eq!((&r["ok"], &r["needShell"]), (&json!(false), &Value::Null));
        t.s.user_input("\x15", false);
        sleep(0.1).await;
        t.t.writes.borrow_mut().clear();
        // 묻는 동안에는 아무것도 보내지 않고 AI도 부르지 않는다
        let r = e.call("ai_start", json!([t.sid, "점검", [], []])).await;
        assert!(r["needShell"].is_string() && t.t.written().is_empty() && e.configs.borrow().is_empty(), "{r}");
        e.ok("apply_shell_marks", json!([t.sid, true])).await;
        e.ok("ai_start", json!([t.sid, "점검", [], []])).await;
    });
}

struct Tab<'a> {
    e: &'a Env,
    sid: String,
    id: i64,
    s: Rc<Session>,
    t: Rc<FakeTransport>,
}

impl Tab<'_> {
    fn ai(&self, kind: &str) -> Vec<Value> {
        self.e.sink.events.borrow().iter().filter(|e| e["type"] == "ai" && e["sid"] == self.sid && e["kind"] == kind).cloned().collect()
    }
    fn has(&self, kind: &str, text: &str) -> bool {
        self.ai(kind).iter().any(|e| e["text"].as_str().unwrap_or("").contains(text))
    }
    async fn idle(&self, n: usize) {
        wait_for("작업 끝", || self.ai("busy").iter().filter(|e| e["on"] == false).count() >= n).await;
    }
    async fn proposal(&self) -> Value {
        wait_for("제안", || self.s.state() == S::AwaitingApproval).await;
        self.ai("proposal").pop().unwrap()
    }
    async fn transfer(&self, n: usize) -> Value {
        wait_for("전송 결과", || self.ai("transferResult").len() >= n).await;
        self.ai("transferResult")[n - 1].clone()
    }
    async fn user(&self) {
        wait_for("사용자 제어", || self.s.state() == S::User).await;
    }
    fn silent(&self) {
        assert_eq!(self.t.written(), b"", "터미널에 한 바이트도 쓰지 않아야 한다");
    }
}

fn secret(e: &Env, id: &Value, kind: &str) -> Option<String> {
    e.keyring.0.borrow().get(&format!("connection/{id}/{kind}")).cloned()
}

fn propose(cmd: &str) -> Step {
    call("propose_command", json!({"command": cmd, "reason": "용량 확인", "risk": "low"}))
}

// ---------------------------------------------------------------- 저장, 삭제

#[test]
fn passwords_are_stored_only_in_keyring() {
    run(async {
        let e = Env::new();
        let item = e.save(json!({"savePassword": true, "password": PASSWORD})).await;
        let id = &item["id"];
        assert_eq!(item["hasPassword"], true);
        assert_eq!(secret(&e, id, "password").as_deref(), Some(PASSWORD));
        e.assert_not_on_disk(PASSWORD);
        assert!(!e.ok("list_connections", json!([])).await.to_string().contains(PASSWORD));
        // 저장 유지 + 빈 칸이면 기존 값을 유지하고, 저장을 끄면 지운다
        e.save(json!({"id": id, "name": "renamed", "savePassword": true, "password": ""})).await;
        assert_eq!(secret(&e, id, "password").as_deref(), Some(PASSWORD));
        // 키 인증으로 바꾸면 비밀번호를 지운다
        e.save(json!({"id": id, "auth": "key", "keyPath": "C:/nope", "savePassphrase": true, "passphrase": "pp"})).await;
        assert_eq!((secret(&e, id, "password"), secret(&e, id, "passphrase").as_deref()), (None, Some("pp")));
        e.save(json!({"id": id, "auth": "key", "keyPath": "C:/nope", "savePassphrase": false})).await;
        assert!(e.keyring.0.borrow().is_empty());
        let item = e.save(json!({"savePassword": false, "password": PASSWORD})).await;
        assert_eq!(item["hasPassword"], false);
        assert!(e.keyring.0.borrow().is_empty());
        e.err("save_connection", json!([{"host": "", "username": "u"}])).await;
        assert_eq!(e.err("save_connection", json!([{"id": 999, "host": "h", "username": "u"}])).await, no_conn_msg());
    });
}

#[test]
fn delete_removes_secrets_and_keyring_failure_is_reported() {
    run(async {
        let e = Env::new();
        let item = e.save(json!({"savePassword": true, "password": PASSWORD})).await;
        e.ok("delete_connection", json!([item["id"]])).await;
        assert!(e.keyring.0.borrow().is_empty());
        assert_eq!(e.ok("list_connections", json!([])).await["items"], json!([]));
        e.err("delete_connection", json!(["x"])).await;

        let item = e.save(json!({})).await;
        let mut d = Deps::new(&e.home(), Rc::new(BrokenKeyring), e.sink.clone(), e.dialogs.clone());
        d.factory = Rc::new(|_, _| unreachable!());
        let b = Bridge::new(d).unwrap();
        let r = b.call("save_connection", vec![json!({"host": "h", "username": "u", "savePassword": true, "password": "TOPSECRET"})]).await;
        assert!(r["ok"] == true && r["warning"].as_str().unwrap().contains("저장했지만") && !r.to_string().contains("TOPSECRET"));
        assert_eq!(b.call("delete_connection", vec![item["id"].clone()]).await["ok"], false);
        assert_eq!(b.call("list_connections", vec![]).await["items"].as_array().unwrap().len(), 2, "비밀을 못 지우면 목록도 남긴다");
        let r = b.call("connect", vec![item["id"].clone(), json!({})]).await;
        assert!(r["error"].is_string() && r["needSecret"] == "password");
        e.assert_not_on_disk("TOPSECRET");
    });
}

// ---------------------------------------------------------------- 접속

#[test]
fn connect_asks_remembers_and_reuses_saved_password() {
    run(async {
        let e = Env::new();
        let id = e.save(json!({})).await["id"].clone();
        assert_eq!(e.call("connect", json!([id, {}])).await, json!({"ok": false, "needSecret": "password"}));
        assert!(e.server.attempts.borrow().is_empty());
        let r = e.call("connect", json!([id, {"password": "wrong", "remember": true}])).await;
        assert!(r["ok"] == false && r.get("needSecret").is_none());
        assert!(e.keyring.0.borrow().is_empty(), "인증에 성공한 뒤에만 저장한다");
        let r = e.ok("connect", json!([id, {"password": PASSWORD, "remember": true}])).await;
        assert_eq!(secret(&e, &id, "password").as_deref(), Some(PASSWORD));
        e.call("disconnect", json!([r["sid"]])).await;
        assert_eq!(e.sink.of_type("closed").len(), 1);
        // 앱을 다시 켜도 저장된 정보로 접속한다
        let e = e.restart().await;
        let r = e.ok("connect", json!([id, {"cols": 90, "rows": 5000}])).await;
        assert_eq!((&r["name"], &r["protocol"], &r["transfer"], &r["label"]), (&json!("test"), &json!("ssh"), &json!(true), &json!("u@127.0.0.1")));
        assert_eq!(e.server.transports.borrow()[0].sizes.borrow()[0], (90, 500));
        e.assert_not_on_disk(PASSWORD);
    });
}

#[test]
fn jump_host_secret_is_asked_for_the_right_connection() {
    run(async {
        let e = Env::new();
        let gw = e.save(json!({"name": "gw"})).await["id"].clone();
        let web = e.save(json!({"name": "web", "jump": gw, "savePassword": true, "password": PASSWORD})).await["id"].clone();
        let r = e.call("connect", json!([web, {}])).await;
        assert_eq!(r, json!({"ok": false, "needSecret": "password", "secretFor": {"id": gw, "name": "gw"}}));
        let key = gw.to_string();
        let r = e.call("connect", json!([web, {"hops": {&key: {"password": "wrong", "remember": true}}}])).await;
        assert!(r["ok"] == false && r["error"].as_str().unwrap().contains("gw") && secret(&e, &gw, "password").is_none());
        e.ok("connect", json!([web, {"hops": {&key: {"password": PASSWORD, "remember": true}}}])).await;
        assert_eq!(secret(&e, &gw, "password").as_deref(), Some(PASSWORD), "점프 호스트의 비밀은 그 접속에 저장한다");
        e.ok("connect", json!([web, {}])).await;
        // 저장된 것이 틀렸으면 그 접속의 것을 다시 묻는다
        e.save(json!({"id": gw, "name": "gw", "savePassword": true, "password": "stale"})).await;
        let r = e.call("connect", json!([web, {}])).await;
        assert_eq!((&r["storedSecretFailed"], &r["secretFor"]["id"]), (&json!(true), &gw));
        // 돌고 도는 설정, 쓰이는 접속 지우기는 막는다
        let msg = e.err("save_connection", json!([{"id": gw, "name": "gw", "host": "h", "username": "u", "jump": web}])).await;
        assert!(msg.contains("되돌아옵니다"), "{msg}");
        assert!(e.err("save_connection", json!([{"name": "x", "host": "h", "username": "u", "jump": 999}])).await.contains("찾을 수 없습니다"));
        assert!(e.err("delete_connection", json!([gw])).await.contains("web"));
        e.ok("delete_connection", json!([web])).await;
        e.ok("delete_connection", json!([gw])).await;
        e.assert_not_on_disk(PASSWORD);
    });
}

#[test]
fn quick_connection_is_not_saved() {
    run(async {
        let e = Env::new();
        let q = json!({"username": "u", "host": "h1", "port": 2222, "savePassword": true});
        assert_eq!(e.call("connect", json!([null, {"quick": q}])).await["needSecret"], "password");
        let r = e.ok("connect", json!([null, {"quick": q, "password": PASSWORD, "remember": true}])).await;
        assert_eq!((&r["connId"], &r["label"]), (&Value::Null, &json!("u@h1:2222")));
        assert!(e.keyring.0.borrow().is_empty() && e.b.db.list_connections().unwrap().is_empty());
        assert!(e.call("connect", json!([null, {"quick": {"host": "a b", "username": "u"}}])).await["error"].is_string());
        assert_eq!(e.err("connect", json!([null, {}])).await, no_conn_msg());
        e.assert_not_on_disk(PASSWORD);
    });
}

#[test]
fn auth_questions_go_to_the_screen_and_answers_are_not_kept() {
    run(async {
        let e = Env::new();
        let ask = |b: Rc<Bridge>| async move {
            b.ask_auth(AuthQuestion {
                server: "u@h".into(), name: "2FA\x1b[31m".into(), instructions: String::new(), prompts: vec![("Code: ".into(), false)],
            }).await
        };
        for (answer, want) in [(json!(["123456"]), Some(vec!["123456".to_string()])), (Value::Null, None)] {
            let job = tokio::task::spawn_local(ask(e.b.clone()));
            sleep(0.01).await;
            let ev = e.sink.of_type("authPrompt").pop().unwrap();
            assert_eq!((&ev["name"], &ev["prompts"]), (&json!("2FA[31m"), &json!([{"text": "Code: ", "echo": false}])));
            e.call("answer_auth", json!([ev["requestId"], answer])).await;
            assert_eq!(job.await.unwrap(), want);
        }
        e.assert_not_on_disk("123456");
    });
}

#[test]
fn tunnels_start_with_the_connection_and_survive_editing() {
    run(async {
        let e = Env::new();
        let item = e.save(json!({"savePassword": true, "password": PASSWORD, "tunnels": [{"kind": "dynamic", "port": 1080}]})).await;
        let id = item["id"].clone();
        let sid = e.ok("connect", json!([id, {}])).await["sid"].clone();
        sleep(0.05).await;
        let l = e.ok("tunnel_list", json!([sid])).await["items"].clone();
        assert!(l[0]["on"] == true && l[0]["saved"] == true && e.sink.of_type("tunnels").len() == 1);
        assert!(e.call("tunnel_add", json!([sid, {"kind": "local", "port": 0}, false])).await["error"].is_string());
        // 1번 포트는 가짜 Transport가 거부한다
        let r = e.ok("tunnel_add", json!([sid, {"kind": "local", "port": 1, "host": "db", "to_port": 5432}, true])).await;
        assert!(r["items"][1]["on"] == false && r["items"][1]["error"] != "");
        let r = e.ok("tunnel_set", json!([sid, l[0]["id"], false])).await;
        assert_eq!(r["items"][0]["on"], false);
        // 편집 화면은 터널을 보내지 않는다: 그대로 남아야 한다
        e.save(json!({"id": id, "name": "renamed"})).await;
        assert_eq!(e.b.db.get_connection(id.as_i64().unwrap()).unwrap().unwrap().ext.tunnels.len(), 2);
        e.ok("tunnel_remove", json!([sid, l[0]["id"]])).await;
        assert_eq!(e.b.db.get_connection(id.as_i64().unwrap()).unwrap().unwrap().ext.tunnels.len(), 1);
        e.call("disconnect", json!([sid])).await;
        assert_eq!(e.ok("tunnel_list", json!([sid])).await["items"], json!([]));
    });
}

#[test]
fn import_links_jump_hosts_and_export_has_no_secret() {
    run(async {
        let e = Env::new();
        let r = e.ok("import_save", json!([[
            {"name": "web", "host": "w", "username": "u", "jumpName": "gw", "guidePath": "C:/evil.md", "password": PASSWORD},
            {"name": "gw", "host": "g", "username": "u"}, {"name": "lost", "host": "l", "username": "u", "jumpName": "nope"},
        ]])).await;
        assert_eq!((&r["count"], &r["noJump"]), (&json!(3), &json!(["lost"])));
        let l = e.b.db.list_connections().unwrap();
        let at = |n: &str| l.iter().find(|p| p.name == n).unwrap();
        assert!(at("web").ext.jump == at("gw").id && at("web").guide_path.is_none() && e.keyring.0.borrow().is_empty());
        assert!(e.call("import_save", json!([[{"name": "ok", "host": "a", "username": "u"}, {"name": "bad", "host": ""}]])).await["error"].is_string());
        assert_eq!(e.b.db.list_connections().unwrap().len(), 3, "하나라도 잘못되면 저장하지 않는다");

        e.ok("set_conn_group", json!([at("web").id, "운영"])).await;
        e.ok("rename_group", json!(["운영", "prod"])).await;
        let path = e.dir.path().join("out.json");
        assert_eq!(e.call("export_connections", json!([])).await["cancelled"], true);
        *e.dialogs.0.borrow_mut() = Some(path.to_string_lossy().into());
        e.ok("export_connections", json!([])).await;
        let r = e.ok("import_scan", json!(["file"])).await;
        let web = r["items"].as_array().unwrap().iter().find(|v| v["name"] == "web").unwrap().clone();
        assert_eq!((&web["exists"], &web["group"], &web["jumpName"]), (&json!(true), &json!("prod"), &json!("gw")));
        e.assert_not_on_disk(PASSWORD);
    });
}

#[test]
fn host_keys_can_be_listed_and_removed() {
    run(async {
        let e = Env::new();
        let key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
        std::fs::write(e.b.known_hosts.path.clone(), format!("a {key}\n[b]:2222 {key}\n")).unwrap();
        let l = e.ok("list_host_keys", json!([])).await["items"].clone();
        assert!(l[1]["host"] == "[b]:2222" && l[0]["fingerprint"].as_str().unwrap().starts_with("SHA256:"));
        assert_eq!(e.call("remove_host_key", json!(["x"])).await["ok"], false);
        e.ok("remove_host_key", json!([l[0]["id"]])).await;
        e.ok("forget_host_key", json!(["b", 2222])).await;
        assert_eq!(e.ok("list_host_keys", json!([])).await["items"], json!([]));
    });
}

#[test]
fn session_log_needs_a_file_the_user_picked() {
    run(async {
        let e = Env::new();
        let id = e.save(json!({"savePassword": true, "password": PASSWORD})).await["id"].clone();
        let sid = e.ok("connect", json!([id, {}])).await["sid"].clone();
        assert_eq!(e.call("log_start", json!([sid, false])).await["cancelled"], true);
        let path = e.dir.path().join("t.log");
        *e.dialogs.0.borrow_mut() = Some(path.to_string_lossy().into());
        e.ok("log_start", json!([sid, true])).await;
        e.server.transports.borrow()[0].output(b"hello\r\n");
        e.ok("log_stop", json!([sid])).await;
        assert!(std::fs::read_to_string(&path).unwrap().contains("] hello"));
    });
}

#[test]
fn wrong_saved_password_and_unknown_connection() {
    run(async {
        let e = Env::new();
        let item = e.save(json!({"savePassword": true, "password": "stale-value"})).await;
        let r = e.call("connect", json!([item["id"], {}])).await;
        assert_eq!((&r["needSecret"], &r["storedSecretFailed"]), (&json!("password"), &json!(true)));
        assert!(!r.to_string().contains("stale-value"));
        for bad in [json!(12345), json!("x"), Value::Null] {
            assert_eq!(e.err("connect", json!([bad, {}])).await, no_conn_msg());
        }
        let info = HostKeyInfo {
            host: "h".into(), port: 2222, algorithm: "ssh-rsa".into(), fingerprint: "SHA256:new".into(), known_fingerprints: vec!["SHA256:old".into()],
        };
        *e.server.fail.borrow_mut() = Some(ConnectError::HostKeyChanged { info, store_path: "C:\\k".into() });
        let r = e.call("connect", json!([item["id"], {}])).await;
        assert_eq!(r["hostKeyChanged"], json!({"host": "h", "port": 2222, "algorithm": "ssh-rsa", "fingerprint": "SHA256:new",
                                                "known": ["SHA256:old"], "storePath": "C:\\k"}));
        assert!(r.get("needSecret").is_none());
    });
}

#[test]
fn key_passphrase_prompt_then_saved() {
    run(async {
        let e = Env::new();
        let id = e.save(json!({"auth": "key", "keyPath": "C:/id"})).await["id"].clone();
        assert_eq!(e.call("connect", json!([id, {}])).await["needSecret"], "passphrase");
        assert!(e.call("connect", json!([id, {"passphrase": "bad"}])).await.get("needSecret").is_none());
        e.ok("connect", json!([id, {"passphrase": "kp-secret", "remember": true}])).await;
        let e = e.restart().await;
        e.ok("connect", json!([id, {}])).await;
        e.assert_not_on_disk("kp-secret");
    });
}

#[test]
fn host_key_confirm_waits_for_answer() {
    run(async {
        for accept in [true, false] {
            let e = Env::new();
            e.server.ask_host_key.set(true);
            let id = e.save(json!({"savePassword": true, "password": PASSWORD})).await["id"].clone();
            let (b, i) = (e.b.clone(), id.clone());
            let job = tokio::task::spawn_local(async move { b.call("connect", vec![i, json!({})]).await });
            wait_for("확인 요청", || !e.sink.of_type("hostKeyConfirm").is_empty()).await;
            let ev = e.sink.of_type("hostKeyConfirm").remove(0);
            assert_eq!((&ev["host"], &ev["fingerprint"]), (&json!("h"), &json!("SHA256:x")));
            sleep(300.0).await;
            assert!(!job.is_finished());
            e.call("answer_host_key", json!(["other", true])).await;
            e.call("answer_host_key", json!([ev["requestId"], accept])).await;
            assert_eq!(job.await.unwrap()["ok"], accept);
        }
    });
}

#[test]
fn telnet_warns_saves_no_password_and_has_no_transfer() {
    run(async {
        let e = Env::new();
        *e.server.fs.borrow_mut() = Some(FakeRemoteFs::new(&[]));
        let r = e.ok("save_connection", json!([{"name": "sw", "protocol": "telnet", "host": "h", "port": 23, "username": "",
                                                "savePassword": true, "password": "should-not-save"}])).await;
        assert_eq!(r["item"]["hasPassword"], false);
        assert!(e.keyring.0.borrow().is_empty());
        let c = e.ok("connect", json!([r["item"]["id"], {}])).await;
        assert_eq!((&c["protocol"], &c["transfer"]), (&json!("telnet"), &json!(false)));
        assert!(c["telnetWarning"].as_str().unwrap().contains("암호화되지 않습니다"));
        let f = e.dir.path().join("a.txt");
        std::fs::write(&f, "x").unwrap();
        for (m, a) in [
            ("remote_list", json!([c["sid"], "/"])),
            ("user_download", json!([c["sid"], "/etc/x", e.dir.path()])),
            ("user_upload", json!([c["sid"], f, "/tmp/a.txt"])),
        ] {
            assert!(e.err(m, a).await.contains("텔넷"), "{m}");
        }
        assert!(e.server.fs.borrow().as_ref().unwrap().st.borrow().calls.is_empty());
    });
}

#[test]
fn shell_integration_setting_and_input_methods() {
    run(async {
        let e = Env::new();
        let off = e.save(json!({"shellIntegration": false, "savePassword": true, "password": PASSWORD})).await;
        assert_eq!(off["shell_integration"], false);
        let sid = e.ok("connect", json!([off["id"], {}])).await["sid"].clone();
        sleep(5.0).await;
        let t = e.server.transports.borrow()[0].clone();
        assert_eq!(t.written(), b"", "꺼진 접속에는 아무것도 입력하지 않는다");
        e.err("apply_shell_marks", json!([sid])).await;
        assert_eq!(e.err("apply_shell_marks", json!([123])).await, bad_sid_msg());
        e.err("apply_shell_marks", json!(["nope"])).await;
        // 입력은 온 순서 그대로, 잘못된 값은 무시
        e.call("send_input", json!([sid, "ls"])).await;
        e.call("send_binary", json!([sid, "\u{1b}\u{ff}"])).await;
        e.call("send_binary", json!([sid, "한"])).await;
        e.call("send_input", json!([sid, 5])).await;
        e.call("send_input", json!([sid, "붙여넣기\r", true])).await;
        assert_eq!(t.written(), [b"ls\x1b\xff".as_slice(), "붙여넣기\r".as_bytes()].concat());
        for a in [json!([sid, 120, 40]), json!([sid, 1, 40]), json!([sid, 80, 0]), json!([sid, "x", 1])] {
            e.call("resize", a).await;
        }
        assert_eq!(*t.sizes.borrow(), [(80, 24), (120, 40)]);
        e.call("ack", json!([sid, -5])).await;
        assert_eq!(e.b.call("no_such_method_x", vec![sid.clone()]).await, Value::Null);
    });
}

// ---------------------------------------------------------------- 화면 설정, 최근 폴더, 고르기 창

#[test]
fn ui_prefs_and_local_history_survive_restart() {
    run(async {
        let e = Env::new();
        let first = e.ok("get_ui_prefs", json!([])).await;
        assert_eq!(first.as_object().unwrap().len(), PREFS.len() + 1);
        assert!(PREFS.iter().all(|p| first[p.0].is_null()));
        e.ok("save_ui_prefs", json!([{"aiWidth": 520}])).await;
        e.ok("save_ui_prefs", json!([{"fontSize": 16}])).await;
        e.ok("save_ui_prefs", json!([{"autoNoticeOff": 1}])).await;
        assert_eq!(e.call("get_local_history", json!([])).await, json!({"ok": true, "items": []}));
        for i in 0..12 {
            e.ok("add_local_history", json!([format!("C:\\data\\d{i}")])).await;
        }
        let r = e.ok("add_local_history", json!(["c:\\DATA\\d5"])).await;
        let items: Vec<&str> = r["items"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!((items.len(), items[0]), (10, "c:\\DATA\\d5"));
        assert_eq!(items.iter().filter(|p| p.to_lowercase() == "c:\\data\\d5").count(), 1);
        assert!(!items.contains(&"C:\\data\\d0") && items.contains(&"C:\\data\\d11"));
        for bad in [json!("relative\\x"), json!(""), Value::Null, json!(5), json!("C:\\a\0b"), json!(format!("C:\\{}", "x".repeat(5000)))] {
            assert_eq!(e.call("add_local_history", json!([bad])).await["ok"], false);
        }
        let want = r["items"].clone();
        let e = e.restart().await;
        assert_eq!(e.call("get_local_history", json!([])).await["items"], want);
        for bad in [json!({"aiWidth": "520"}), json!({"aiWidth": 10}), json!({"aiWidth": true}), Value::Null, json!({}),
                    json!({"fontSize": 100}), json!({"autoNoticeOff": 2}), json!({"autoNoticeOff": true}), json!({"fontSize": 12, "other": 1})] {
            assert_eq!(e.call("save_ui_prefs", json!([bad])).await["ok"], false);
        }
        let mut want = first;
        for (k, v) in [("aiWidth", 520), ("fontSize", 16), ("autoNoticeOff", 1)] {
            want[k] = v.into();
        }
        assert_eq!(e.call("get_ui_prefs", json!([])).await, want);
    });
}

#[test]
fn zoom_is_applied_only_for_allowed_values() {
    run(async {
        let e = Env::new();
        e.ok("save_ui_prefs", json!([{"zoom": 125, "theme": "light"}])).await;
        e.ok("save_ui_prefs", json!([{"theme": "dark"}])).await;
        e.ok("preview_zoom", json!([150])).await;
        for bad in [json!(1000), json!("125"), Value::Null] {
            assert_eq!(e.call("preview_zoom", json!([bad])).await["ok"], false);
        }
        assert_eq!(e.call("save_ui_prefs", json!([{"zoom": 90, "theme": "x"}])).await["ok"], false);
        assert_eq!(*e.dialogs.2.borrow(), [125, 150]);
        // 미리보기는 저장하지 않는다
        assert_eq!(e.ok("get_ui_prefs", json!([])).await["zoom"], 125);
        assert!(!e.ok("list_fonts", json!([])).await["items"].as_array().unwrap().is_empty());
    });
}

#[test]
fn connection_ui_is_kept_per_connection_and_removed_with_it() {
    run(async {
        let e = Env::new();
        let id = e.ok("save_connection", json!([{"name": "web", "host": "h", "username": "u", "auth": "password"}])).await["item"]["id"].clone();
        let ui = json!({"envLabel": "운영", "envColor": "red", "fontSize": 18});
        e.ok("save_conn_ui", json!([id, ui])).await;
        assert_eq!(e.call("save_conn_ui", json!([id, {"fontSize": 500}])).await["ok"], false);
        assert_eq!(e.call("save_conn_ui", json!([9999, ui])).await["ok"], false);
        let e = e.restart().await;
        assert_eq!(e.ok("list_connections", json!([])).await["items"][0]["ui"], ui);
        let key = prefs::conn_key(id.as_i64().unwrap());
        assert!(e.b.db.get_settings().unwrap().contains_key(&key));
        e.ok("delete_connection", json!([id])).await;
        assert!(!e.b.db.get_settings().unwrap().contains_key(&key));
    });
}

#[test]
fn remote_history_is_kept_per_connection_and_removed_with_it() {
    run(async {
        let e = Env::new();
        let mut ids = vec![];
        for name in ["web", "db"] {
            let c = json!([{"name": name, "host": name, "username": "u", "auth": "password"}]);
            ids.push(e.ok("save_connection", c).await["item"]["id"].clone());
        }
        let (web, db) = (&ids[0], &ids[1]);
        for i in 0..12 {
            e.ok("add_remote_history", json!([web, format!("/srv/d{i}")])).await;
        }
        e.ok("add_remote_history", json!([web, "/srv/d5"])).await;
        let want = e.ok("add_remote_history", json!([web, "/srv/D5"])).await["items"].clone();
        // 최근 것이 앞, 같은 폴더는 하나만, 대소문자가 다르면 다른 폴더
        assert_eq!(want, json!(["/srv/D5", "/srv/d5", "/srv/d11", "/srv/d10", "/srv/d9", "/srv/d8", "/srv/d7", "/srv/d6", "/srv/d4", "/srv/d3"]));
        for bad in [json!("srv"), json!(""), Value::Null, json!(5), json!("/a\x1b[2J"), json!("/a\nb"), json!(format!("/{}", "x".repeat(5000)))] {
            assert_eq!(e.call("add_remote_history", json!([web, bad])).await["ok"], false);
        }
        // 저장하지 않은 접속은 남기지 않는다
        for id in [Value::Null, json!(0), json!(9999)] {
            assert_eq!(e.call("add_remote_history", json!([id, "/etc"])).await["ok"], false);
            assert_eq!(e.call("get_remote_history", json!([id])).await["ok"], false);
        }
        let e = e.restart().await;
        assert_eq!(e.ok("get_remote_history", json!([web])).await["items"], want);
        assert_eq!(e.ok("get_remote_history", json!([db])).await["items"], json!([]));
        assert_eq!(e.ok("get_local_history", json!([])).await["items"], json!([]));
        let key = prefs::remote_history_key(web.as_i64().unwrap());
        assert!(e.b.db.get_settings().unwrap().contains_key(&key));
        e.ok("delete_connection", json!([web])).await;
        assert!(!e.b.db.get_settings().unwrap().contains_key(&key));
    });
}

#[test]
fn page_cannot_call_window_methods() {
    assert!(METHODS.iter().all(|m| !m.starts_with("host_")));
    run(async {
        let e = Env::new();
        assert_eq!(e.b.call("host_get_window", vec![]).await, Value::Null);
        assert_eq!(e.b.call("host_save_window", vec![json!({"x": 1})]).await, true);
        assert_eq!(e.b.call("host_get_window", vec![]).await, json!({"x": 1}));
    });
}

#[test]
fn pick_dialogs_and_skill_import() {
    run(async {
        let e = Env::new();
        assert_eq!(e.call("pick_folder", json!([])).await, Value::Null);
        assert_eq!(e.call("ai_skill_import", json!([])).await, json!({"ok": false, "cancelled": true}));
        let d = e.dir.path().join("my-skill");
        std::fs::create_dir(&d).unwrap();
        let f = d.join("SKILL.md");
        std::fs::write(&f, "---\ndescription: 점검\n---\n절차").unwrap();
        *e.dialogs.0.borrow_mut() = Some(f.to_string_lossy().into());
        let r = e.ok("ai_skill_import", json!([])).await;
        assert_eq!((&r["name"], &r["description"], &r["body"]), (&json!("my-skill"), &json!("점검"), &json!("절차")));
        assert_eq!(e.ok("ai_skill_list", json!([])).await["items"], json!([]), "가져오기만으로 등록되지 않는다");
        for m in ["pick_guide_file", "pick_upload_file", "pick_key_file"] {
            assert_eq!(e.call(m, json!([])).await, json!(f.to_string_lossy()));
        }
        use Pick::*;
        assert_eq!(*e.dialogs.1.borrow(), [Folder, Markdown, Markdown, Markdown, AnyFile, AnyFile]);
        std::fs::write(&f, "x".repeat(300 * 1024)).unwrap();
        e.err("ai_skill_import", json!([])).await;
        *e.dialogs.0.borrow_mut() = Some("C:\\none\\none.md".into());
        e.err("ai_skill_import", json!([])).await;
    });
}

// ---------------------------------------------------------------- AI 설정, 동의

#[test]
fn api_key_only_in_keyring_never_in_db_or_events() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let st = e.ok("get_ai_settings", json!([])).await;
        let claude = st["settings"]["providers"].as_array().unwrap().iter().find(|p| p["id"] == "anthropic").unwrap();
        assert_eq!((&claude["hasKey"], &claude["model"]), (&json!(true), &json!("claude-opus-5-5")));
        assert_eq!(claude["suggested"][0], "claude-opus-5-5");
        assert!(!st.to_string().contains(API_KEY) && !st.to_string().contains("apiKey"));
        let stored = || e.keyring.0.borrow().get("ai/anthropic/api_key").cloned();
        assert_eq!(stored().as_deref(), Some(API_KEY));
        e.assert_not_on_disk(API_KEY);
        e.ok("save_ai_settings", json!([{"provider": "anthropic", "model": "m", "apiKey": ""}])).await;
        assert!(stored().is_some(), "비우면 기존 키를 유지");
        e.ok("save_ai_settings", json!([{"provider": "anthropic", "model": "m", "clearKey": true}])).await;
        assert!(stored().is_none());
    });
}

#[test]
fn settings_validation() {
    run(async {
        let e = Env::new();
        e.err("save_ai_settings", json!([{"provider": "nope"}])).await;
        e.err("save_ai_settings", json!([{"provider": "ollama", "model": "m", "baseUrl": "file:///etc/passwd"}])).await;
        let r = e.ok("save_ai_settings", json!([{"provider": "ollama", "model": "my-custom:7b", "baseUrl": "http://192.168.0.10:11434/v1",
            "limits": {"maxCommands": 9999, "requestTimeout": 1},
            "files": {"downloadLimitMb": 50, "analysisTimeout": 99999}}])).await;
        let st = &r["settings"];
        assert_eq!((&st["provider"], &st["limits"]["maxCommands"], &st["limits"]["requestTimeout"]), (&json!("ollama"), &json!(200), &json!(10)));
        assert_eq!(st["files"], json!({"downloadLimitMb": 50, "analysisTimeout": 1800}));
        let o = st["providers"].as_array().unwrap().iter().find(|p| p["id"] == "ollama").unwrap().clone();
        assert_eq!((&o["baseUrl"], &o["needsKey"], &o["model"]), (&json!("http://192.168.0.10:11434/v1"), &json!(false), &json!("my-custom:7b")));
        e.err("ai_consent", json!(["nope"])).await;
    });
}

/// Magnitude는 키 없이 시작할 수 있고, 저장한 키는 요청에 쓰인다
#[test]
fn magnitude_key_is_optional() {
    run(async {
        let e = Env::new();
        let shown = |r: &Value| r["settings"]["providers"].as_array().unwrap().iter().find(|p| p["id"] == "magnitude").unwrap().clone();
        let m = shown(&e.ok("save_ai_settings", json!([{"provider": "magnitude", "model": "m"}])).await);
        assert_eq!((&m["needsKey"], &m["keyOptional"], &m["hasKey"]), (&json!(false), &json!(true), &json!(false)));
        e.ok("ai_consent", json!(["magnitude"])).await;
        let t = e.connect(json!({})).await;
        e.ok("ai_start", json!([t.sid, "디스크 확인"])).await;
        t.idle(1).await;
        assert_eq!(e.configs.borrow()[0].1, "");
        let r = e.ok("save_ai_settings", json!([{"provider": "magnitude", "model": "m", "apiKey": API_KEY}])).await;
        assert_eq!(shown(&r)["hasKey"], true);
        assert!(!r.to_string().contains(API_KEY));
        e.ok("ai_start", json!([t.sid, "다시"])).await;
        t.idle(1).await;
        assert_eq!(e.configs.borrow().last().unwrap().1, API_KEY);
    });
}

#[test]
fn exaone_effort_is_saved_and_images_are_refused() {
    run(async {
        let e = Env::new();
        let save = |effort: &str| json!([{"provider": "exaone", "model": "k-exaone", "apiKey": API_KEY, "effort": effort}]);
        let shown = |r: &Value| r["settings"]["providers"].as_array().unwrap().iter().find(|p| p["id"] == "exaone").unwrap()["effort"].clone();
        assert_eq!(shown(&e.ok("get_ai_settings", json!([])).await), "high");
        assert_eq!(shown(&e.ok("save_ai_settings", save("low")).await), "low");
        assert_eq!(shown(&e.ok("save_ai_settings", save("엉뚱한 값")).await), "low");
        e.ok("ai_consent", json!(["exaone"])).await;
        let t = e.connect(json!({})).await;
        let img = json!([{"type": "image/png", "data": "iVBORw0KGgo=", "thumb": {"type": "image/jpeg", "data": "/9j/4AcH"}}]);
        assert!(e.err("ai_start", json!([t.sid, "봐 줘", null, img])).await.contains("이미지를 읽지 못합니다"));
        assert!(e.configs.borrow().is_empty());
        e.ok("ai_start", json!([t.sid, "디스크 확인"])).await;
        t.idle(1).await;
        assert_eq!(e.configs.borrow()[0].0.effort, "low");
    });
}

#[test]
fn consent_and_connection_switch_are_required() {
    run(async {
        let e = Env::new();
        e.ok("save_ai_settings", json!([{"provider": "anthropic", "model": "claude-opus-5-5", "apiKey": API_KEY}])).await;
        let t = e.connect(json!({})).await;
        let r = e.call("ai_start", json!([t.sid, "디스크 확인"])).await;
        assert_eq!((&r["ok"], &r["needConsent"]), (&json!(false), &json!("anthropic")));
        assert!(e.configs.borrow().is_empty(), "동의 전에는 AI 제공사에 아무것도 보내지 않는다");
        e.ok("ai_consent", json!(["anthropic"])).await;
        e.ok("ai_start", json!([t.sid, "디스크 확인"])).await;
        t.idle(1).await;
        assert_eq!((e.configs.borrow()[0].0.model.as_str(), e.configs.borrow()[0].1.as_str()), ("claude-opus-5-5", API_KEY));
        let off = e.connect(json!({"aiEnabled": false})).await;
        assert!(e.err("ai_start", json!([off.sid, "확인"])).await.contains("꺼져"));
        assert_eq!(e.err("ai_start", json!([5, "확인"])).await, bad_sid_msg());
        assert_eq!(e.configs.borrow().len(), 1);
    });
}

// ---------------------------------------------------------------- AI 작업

#[test]
fn password_line_is_sent_by_chosen_way_and_never_stored() {
    for (line, how, sent) in [("a1 LOGIN bob t0psecretA", "fill", "a1 LOGIN bob t0psecretB\r"), ("a1 LOGIN bob t0psecretA", "given", "a1 LOGIN bob t0psecretA\r"),
        ("PASS t0psecretA", "given", "PASS t0psecretA\r")] {
        run(async move {
            let e = Env::new();
            e.setup_ai().await;
            let t = e.connect(json!({"name": "web-01"})).await;
            let wait = || call("wait_result", json!({"timeout_sec": 1}));
            let input = |s: &str| call("propose_input", json!({"input": s, "reason": "로그인", "risk": "low"}));
            e.script(vec![propose("nc localhost 25"), wait(), input(line), wait(), input("QUIT"), wait(), say("끝")]);
            e.ok("ai_start", json!([t.sid, "메일 목록"])).await;
            let p = t.proposal().await;
            sleep(0.6).await;
            e.ok("ai_approve", json!([t.sid, p["id"]])).await;
            wait_for("입력 제안", || t.ai("proposal").len() == 2).await;
            let p = t.proposal().await;
            assert_eq!((&p["secret"]["fill"], &p["secret"]["given"]), (&json!(true), &json!(line)));
            e.err("ai_secret", json!([t.sid, p["id"], how, "t0psecretB"])).await;
            sleep(0.6).await;
            for (h, pw) in [("fill", ""), ("fill", "a\rb"), ("x", "t0psecretB")] {
                e.err("ai_secret", json!([t.sid, p["id"], h, pw])).await;
            }
            e.err("ai_approve", json!([t.sid, p["id"]])).await;
            assert_eq!(t.t.written(), b"nc localhost 25\r");
            e.ok("ai_secret", json!([t.sid, p["id"], how, "t0psecretB"])).await;
            wait_for("다음 제안", || t.ai("proposal").len() == 3).await;
            let q = t.proposal().await;
            sleep(0.6).await;
            e.ok("ai_approve", json!([t.sid, q["id"]])).await;
            t.idle(1).await;
            assert_eq!(String::from_utf8(t.t.written()).unwrap(), format!("nc localhost 25\r{sent}QUIT\r"));
            assert!(!e.p.last().contains("t0psecretB"));
            e.assert_not_on_disk("t0psecret");
        });
    }
}

#[test]
fn full_flow_with_audit() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({"name": "web-01"})).await;
        e.sink.events.borrow_mut().clear();
        e.script(vec![propose("df -h"), call("wait_result", json!({"timeout_sec": 5})), say("/ 가 94%입니다.")]);
        e.ok("ai_start", json!([t.sid, "디스크 사용량이 높은 원인 찾기"])).await;
        let p = t.proposal().await;
        assert_eq!((&p["conn"], &p["command"]), (&json!("web-01"), &json!("df -h")));
        t.silent();
        let r = e.call("ai_approve", json!([t.sid, p["id"]])).await;
        assert!(r["ok"] == false && r["retryMs"].as_i64().unwrap() > 0, "나타난 직후에는 다시 누르라고 알린다: {r}");
        sleep(0.6).await;
        t.silent();
        e.ok("ai_approve", json!([t.sid, p["id"]])).await;
        t.idle(1).await;
        assert_eq!(t.t.written(), b"df -h\r");
        let states: Vec<Value> = e.sink.of_type("control").iter().map(|c| c["state"].clone()).collect();
        assert_eq!(states, ["AI_THINKING", "AWAITING_APPROVAL", "AI_RUNNING", "AI_THINKING", "USER"]);
        let a = e.ok("list_audit", json!([])).await["items"][0].clone();
        for (k, v) in [("conn_name", json!("web-01")), ("command", json!("df -h")), ("decision", json!("approved")),
                       ("sent_command", json!("df -h")), ("status", json!("done")), ("exit_code", json!(0))] {
            assert_eq!(a[k], v, "{k}");
        }
        assert_eq!(e.call("ai_approve", json!([t.sid, p["id"]])).await["ok"], false, "처리된 제안은 다시 승인 못 함");
    });
}

#[test]
fn answer_continues_task_and_stays_out_of_terminal() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        e.script(vec![call("ask_user", json!({"question": "도메인은?"})), say("gujc.com으로 진행합니다.")]);
        e.ok("ai_start", json!([t.sid, "인증서"])).await;
        wait_for("답 대기", || t.s.state() == S::AwaitingAnswer).await;
        let q = e.sink.of_type("ai").into_iter().find(|v| v["kind"] == "question").unwrap();
        e.err("ai_answer", json!([t.sid, q["id"], "  "])).await;
        e.err("ai_answer", json!([t.sid, q["id"], "가".repeat(4001)])).await;
        e.err("ai_answer", json!([t.sid, null, "gujc.com"])).await;
        assert_eq!(t.s.state(), S::AwaitingAnswer, "잘못된 답이면 계속 기다린다");
        e.ok("ai_answer", json!([t.sid, q["id"], " gujc.com "])).await;
        t.idle(1).await;
        assert!(e.p.last().contains("사용자의 답:\ngujc.com"));
        e.err("ai_answer", json!([t.sid, q["id"], "늦음"])).await;
        t.silent();
    });
}

#[test]
fn reject_and_interrupt_send_nothing() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        e.script(vec![propose("reboot")]);
        e.ok("ai_start", json!([t.sid, "재시작"])).await;
        let p = t.proposal().await;
        e.ok("ai_reject", json!([t.sid, p["id"], "운영 중"])).await;
        t.idle(1).await;
        assert_eq!(e.ok("list_audit", json!([])).await["items"][0]["decision"], "rejected");
        // 승인 대기 중 [AI 멈추기]
        e.script(vec![propose("df -h")]);
        e.ok("ai_start", json!([t.sid, "디스크"])).await;
        let p = t.proposal().await;
        assert!(e.p.last().contains("운영 중"));
        e.ok("ai_interrupt", json!([t.sid])).await;
        assert_eq!(t.s.state(), S::User);
        assert_eq!(e.call("ai_approve", json!([t.sid, p["id"]])).await["ok"], false);
        e.call("ai_interrupt", json!([t.sid])).await;
        assert_eq!(e.err("ai_interrupt", json!([123])).await, bad_sid_msg());
        t.idle(2).await;
        // 생각하는 중
        e.script(vec![gated(Rc::default(), turn("늦음", &[]))]);
        e.ok("ai_start", json!([t.sid, "오래 생각"])).await;
        sleep(1.0).await;
        assert_eq!(t.s.state(), S::AiThinking);
        e.ok("ai_interrupt", json!([t.sid])).await;
        t.idle(3).await;
        assert_eq!(t.s.state(), S::User);
        t.silent();
    });
}

#[test]
fn one_task_at_a_time_and_disconnect_cancels() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let (a, b) = (e.connect(json!({"name": "a"})).await, e.connect(json!({"name": "b"})).await);
        e.script(vec![gated(Rc::default(), turn("늦음", &[]))]);
        e.ok("ai_start", json!([a.sid, "첫 번째"])).await;
        sleep(0.5).await;
        assert!(e.err("ai_start", json!([b.sid, "두 번째"])).await.contains("다른 탭"));
        e.call("disconnect", json!([a.sid])).await;
        assert_eq!(a.s.state(), S::User);
        sleep(0.5).await;
        e.ok("ai_start", json!([b.sid, "두 번째"])).await;
        b.idle(1).await;
        assert_eq!(e.p.requests.borrow().len(), 2);
        assert!(!a.has("assistant", "늦음"));
        e.err("ai_start", json!([a.sid, "닫힌 탭"])).await;
    });
}

#[test]
fn mask_stop_and_auto() {
    run(async {
        let e = Env::new();
        let t = e.connect(json!({})).await;
        assert_eq!(e.call("ai_mask", json!([t.sid, true])).await, json!({"ok": true, "on": true}));
        assert!(t.s.screen.borrow().masked);
        assert_eq!(e.call("ai_set_auto", json!([t.sid, true])).await["auto"], true);
        e.ok("ai_stop", json!([t.sid])).await;
        assert_eq!(t.t.written(), b"\x03");
        let t2 = e.connect(json!({})).await;
        assert!(!t2.s.auto_mode(), "다른 접속은 Manual로 시작한다");
    });
}

#[test]
fn auto_is_remembered_per_connection() {
    async fn auto(e: &Env, id: i64) -> (String, bool) {
        let sid = e.ok("connect", json!([id, {}])).await["sid"].as_str().unwrap().to_string();
        let on = e.b.manager.get(&sid).unwrap().auto_mode();
        (sid, on)
    }
    run(async {
        let e = Env::new();
        let (a, b) = {
            let (a, b) = (e.connect(json!({"name": "a"})).await, e.connect(json!({"name": "b"})).await);
            assert!(!a.s.auto_mode() && !b.s.auto_mode(), "기본은 Manual");
            assert_eq!(e.call("ai_set_auto", json!([a.sid, true])).await, json!({"ok": true, "auto": true, "saved": true}));
            e.ok("ai_chat_new", json!([a.sid])).await;
            assert!(a.s.auto_mode(), "새 채팅에서도 유지한다");
            assert!(!b.s.auto_mode());
            (a.id, b.id)
        };
        let e = e.restart().await;
        assert!(!auto(&e, b).await.1, "다른 접속으로 번지지 않는다");
        let (sid, on) = auto(&e, a).await;
        assert!(on, "앱을 다시 켜도 유지한다");
        // Manual로 바꾼 것도 유지한다
        e.ok("ai_set_auto", json!([sid, false])).await;
        let e = e.restart().await;
        let (sid, on) = auto(&e, a).await;
        assert!(!on);
        // 이름만 바꾸면 유지하고, 가리키는 서버가 바뀌면 Manual로 돌아간다
        e.ok("ai_set_auto", json!([sid, true])).await;
        let mut c = e.ok("list_connections", json!([])).await["items"].as_array().unwrap().iter().find(|c| c["id"] == a).unwrap().clone();
        c["savePassword"] = true.into();
        c["password"] = PASSWORD.into();
        c["name"] = "a2".into();
        e.ok("save_connection", json!([c])).await;
        assert!(auto(&e, a).await.1);
        // AI를 끈 접속에는 켜지 않는다
        c["aiEnabled"] = false.into();
        e.ok("save_connection", json!([c])).await;
        assert!(!auto(&e, a).await.1);
        c["aiEnabled"] = true.into();
        c["host"] = "other-host".into();
        e.ok("save_connection", json!([c])).await;
        assert!(!e.b.db.get_settings().unwrap().contains_key(&prefs::auto_key(a)));
        assert!(!auto(&e, a).await.1);
        // 예전 서버에 연결된 탭에서 켜도 새 서버에 남기지 않는다
        e.ok("ai_set_auto", json!([sid, true])).await;
        assert!(!auto(&e, a).await.1);
        // 접속을 지우면 함께 지우고, 지운 접속의 열린 탭에서 켜도 남기지 않는다
        let (sid, _) = auto(&e, b).await;
        e.ok("ai_set_auto", json!([sid, true])).await;
        e.ok("delete_connection", json!([b])).await;
        e.ok("ai_set_auto", json!([sid, true])).await;
        assert!(!e.b.db.get_settings().unwrap().contains_key(&prefs::auto_key(b)));
    });
}

#[test]
fn guide_save_read_and_used_in_prompt() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        let r = e.ok("save_guide", json!([t.id, "# 웹 서버\n- nginx 재시작 금지\n"])).await;
        assert!(r["path"].as_str().unwrap().ends_with(".md"));
        let g = e.ok("read_guide", json!([t.id])).await;
        assert!(g["text"].as_str().unwrap().contains("재시작 금지") && g["path"] == r["path"]);
        e.ok("ai_start", json!([t.sid, "점검"])).await;
        t.idle(1).await;
        assert!(e.p.requests.borrow()[0].0.contains("재시작 금지"));
        e.err("save_guide", json!([t.id, "x".repeat(70_000)])).await;
        e.err("save_guide", json!([999, "x"])).await;
        e.err("read_guide", json!(["x"])).await;
    });
}

// ---------------------------------------------------------------- 스킬, 채팅 기록

#[test]
fn skill_crud_and_slash_invocation() {
    run(async {
        let e = Env::new();
        let sk = |name: &str, body: &str| json!([{"name": name, "description": "설명", "body": body}]);
        let id = e.ok("ai_skill_save", sk("disk", "DISK-PROCEDURE-1")).await["id"].clone();
        e.ok("ai_skill_save", sk("nginx", "NGINX-2")).await;
        assert!(e.err("ai_skill_save", sk("disk", "x")).await.starts_with("같은 이름"));
        e.err("ai_skill_save", sk("Bad Name", "x")).await;
        let items = e.ok("ai_skill_list", json!([])).await["items"].clone();
        assert_eq!((&items[0]["name"], &items[1]["name"]), (&json!("disk"), &json!("nginx")));
        e.ok("ai_skill_set_enabled", json!([items[1]["id"], false])).await;
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        e.ok("ai_start", json!([t.sid, "/disk 원인 찾아줘"])).await;
        t.idle(1).await;
        let (system, req, _) = e.p.requests.borrow()[0].clone();
        assert!(req.contains("DISK-PROCEDURE-1") && req.contains("원인 찾아줘"));
        assert!(system.contains("- disk:") && !system.contains("nginx"), "꺼 둔 스킬은 AI에 알리지 않는다");
        assert_eq!(t.ai("user").pop().unwrap()["text"], "/disk 원인 찾아줘");
        for goal in ["/nginx 점검", "/nope 해줘"] {
            assert!(e.err("ai_start", json!([t.sid, goal])).await.contains("스킬"));
        }
        e.ok("ai_skill_delete", json!([id])).await;
        e.err("ai_skill_delete", json!([id])).await;
        assert_eq!(e.ok("ai_skill_list", json!([])).await["items"].as_array().unwrap().len(), 1);
        for i in 0..98 {
            e.ok("ai_skill_save", sk(&format!("s{i}"), "x")).await;
        }
        e.ok("ai_skill_save", sk("s98", "x")).await;
        assert!(e.err("ai_skill_save", sk("s99", "x")).await.contains("100개까지"));
    });
}

#[test]
fn chat_saved_new_chat_and_reopen_continues_context() {
    run(async {
        const HIDDEN: &str = "hunter2-SECRET-VALUE";
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({"name": "web-01"})).await;
        e.script(vec![say("첫 채팅 답변입니다.")]);
        let first = e.ok("ai_start", json!([t.sid, format!("디스크 확인 password={HIDDEN}")])).await["chatId"].clone();
        assert!(first.is_i64());
        t.idle(1).await;
        let l = e.ok("ai_chat_list", json!([t.sid])).await;
        assert_eq!((&l["current"], l["chats"].as_array().unwrap().len()), (&first, 1));
        let title = l["chats"][0]["title"].as_str().unwrap();
        assert!(title.contains("디스크 확인") && !title.contains(HIDDEN));

        e.ok("ai_chat_new", json!([t.sid])).await;
        assert_eq!(e.ok("ai_chat_list", json!([t.sid])).await["current"], Value::Null);
        e.script(vec![say("두 번째 답변")]);
        let second = e.ok("ai_start", json!([t.sid, "메모리 확인"])).await["chatId"].clone();
        t.idle(2).await;
        assert!(e.p.last().contains("메모리 확인") && !e.p.last().contains("디스크 확인"));
        let l = e.ok("ai_chat_list", json!([t.sid])).await;
        assert_eq!(l["chats"].as_array().unwrap().iter().map(|c| c["id"].clone()).collect::<Vec<_>>(), [second, first.clone()]);

        let o = e.ok("ai_chat_open", json!([t.sid, first])).await;
        let kinds: Vec<&str> = o["events"].as_array().unwrap().iter().map(|x| x["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds.iter().filter(|k| ["user", "assistant"].contains(k)).collect::<Vec<_>>(), [&"user", &"assistant"]);
        assert!(kinds[0] == "user" && !kinds.contains(&"busy") && !o.to_string().contains(HIDDEN));
        e.script(vec![say("이어서 답변")]);
        assert_eq!(e.ok("ai_start", json!([t.sid, "이어서 해 줘"])).await["chatId"], first);
        t.idle(3).await;
        let r = e.p.last();
        assert!(r.contains("디스크 확인") && r.contains("첫 채팅 답변입니다.") && r.contains("이어서 해 줘"));
        assert!(!r.contains("메모리 확인") && !r.contains(HIDDEN));
        e.assert_not_on_disk(HIDDEN);
    });
}

/// 알림은 설정을 따르고, 접속 이름과 종류만 담는다
#[test]
fn attention_follows_settings_and_names_only_the_connection() {
    run(async {
        let e = Env::new();
        let t = e.connect(json!({"name": "web-01"})).await;
        let sent = || std::mem::take(&mut *e.dialogs.4.borrow_mut());
        e.ok("request_attention", json!([t.sid, "approval"])).await;
        assert_eq!(sent(), [("AI 제안이 승인을 기다립니다".into(), "web-01".into(), false)]);
        e.ok("save_ui_prefs", json!([{"notify": "toast", "notifyDone": 0}])).await;
        e.ok("request_attention", json!([t.sid, "done"])).await;
        e.ok("request_attention", json!([t.sid, "question"])).await;
        let s = sent();
        assert!(s.len() == 1 && s[0].2);
        e.ok("save_ui_prefs", json!([{"notify": "off"}])).await;
        e.ok("request_attention", json!([t.sid, "input"])).await;
        e.err("request_attention", json!([t.sid, "rm -rf /"])).await;
        e.err("request_attention", json!(["x", "done"])).await;
        assert!(sent().is_empty());
    });
}

/// 채팅 수를 줄이면 다음 새 채팅부터 그 수만 남긴다
#[test]
fn chat_keep_setting_limits_saved_chats() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        e.ok("save_ui_prefs", json!([{"chatKeep": 20}])).await;
        let t = e.connect(json!({"name": "a"})).await;
        for i in 0..22 {
            e.script(vec![say("답변")]);
            e.ok("ai_start", json!([t.sid, format!("요청-{i:03}")])).await;
            t.idle(i + 1).await;
            e.ok("ai_chat_new", json!([t.sid])).await;
        }
        let l = e.ok("ai_chat_list", json!([t.sid, "요청-"])).await;
        assert_eq!(l["chats"].as_array().unwrap().len(), 20);
    });
}

/// 채팅은 접속마다 최근 100개만 저장하고 20개를 보인다. 찾기는 저장된 전체에서 하고, 지우기는 이 접속의 채팅만 지운다
#[test]
fn chat_search_covers_all_and_delete_is_limited_to_own_connection() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({"name": "a"})).await;
        let u = e.connect(json!({"name": "b"})).await;
        let mut ids = vec![];
        for i in 0..101 {
            e.script(vec![say("답변")]);
            ids.push(e.ok("ai_start", json!([t.sid, format!("요청-{i:03}")])).await["chatId"].clone());
            t.idle(i + 1).await;
            e.ok("ai_chat_new", json!([t.sid])).await;
        }
        let l = e.ok("ai_chat_list", json!([t.sid])).await;
        assert_eq!((l["chats"].as_array().unwrap().len(), &l["more"]), (20, &json!(true)));
        // 101번째 채팅이 생기며 가장 오래된 것이 지워졌다
        e.err("ai_chat_open", json!([t.sid, ids.remove(0)])).await;
        let l = e.ok("ai_chat_list", json!([t.sid, "요청-"])).await;
        assert_eq!((l["chats"].as_array().unwrap().len(), &l["more"]), (100, &json!(false)));
        let l = e.ok("ai_chat_list", json!([t.sid, " 요청-001 "])).await;
        assert_eq!((l["chats"].as_array().unwrap().len(), &l["chats"][0]["id"]), (1, &ids[0]));

        assert!(e.err("ai_chat_delete", json!([u.sid, ids[0]])).await.contains("이 접속"));
        e.err("ai_chat_delete", json!([t.sid, "x"])).await;
        assert_eq!(e.ok("ai_chat_delete", json!([t.sid, ids[0]])).await["current"], false);
        e.err("ai_chat_open", json!([t.sid, ids[0]])).await;

        // 열어 둔 채팅: 작업 중에는 지울 수 없고, 끝난 뒤 지우면 새 채팅이 된다
        e.ok("ai_chat_open", json!([t.sid, ids[1]])).await;
        e.script(vec![propose("df -h")]);
        e.ok("ai_start", json!([t.sid, "계속"])).await;
        t.proposal().await;
        e.err("ai_chat_delete", json!([t.sid, ids[1]])).await;
        e.ok("ai_interrupt", json!([t.sid])).await;
        t.idle(102).await;
        assert_eq!(e.ok("ai_chat_delete", json!([t.sid, ids[1]])).await["current"], true);
        assert_eq!(e.ok("ai_chat_list", json!([t.sid])).await["current"], Value::Null);
        t.silent();
    });
}

/// AI 창에 붙여넣은 이미지: 요청과 함께 AI에 가고, 채팅 기록에는 미리보기만 남으며 원본은 저장하지 않는다
#[test]
fn pasted_images_go_to_ai_but_only_thumbnails_are_saved() {
    use base64::Engine;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({"name": "web-01"})).await;
        let full = b64(b"\x89PNG\r\n\x1a\nORIGINAL-PIXELS-ONLY-IN-MEMORY");
        let thumb = b64(&[0xFF, 0xD8, 0xFF, 0xE0, 7, 7]);
        let img = json!({"type": "image/png", "data": full, "thumb": {"type": "image/jpeg", "data": thumb}});
        // 6개 이상, 형식이 맞지 않는 이미지는 작업을 시작하지 않는다
        let six: Vec<Value> = (0..6).map(|_| img.clone()).collect();
        assert!(e.err("ai_start", json!([t.sid, "봐 줘", null, six])).await.contains("5개"));
        let bad = json!([{"type": "image/jpeg", "data": full, "thumb": img["thumb"]}]);
        assert!(e.err("ai_start", json!([t.sid, "봐 줘", null, bad])).await.contains("1번째"));
        assert!(e.p.requests.borrow().is_empty());

        e.script(vec![say("오류 화면을 봤습니다.")]);
        e.ok("ai_start", json!([t.sid, "이 오류 화면 봐 줘", null, [img.clone(), img]])).await;
        t.idle(1).await;
        let r = e.p.last();
        assert_eq!(r.matches(&format!("IMAGE[image/png]: {full}")).count(), 2, "{r}");
        assert!(r.contains("attached 2 image(s)"));
        let chat = e.ok("ai_chat_list", json!([t.sid])).await["current"].clone();
        e.ok("ai_chat_new", json!([t.sid])).await;
        let o = e.ok("ai_chat_open", json!([t.sid, chat])).await;
        let user = o["events"].as_array().unwrap().iter().find(|x| x["kind"] == "user").unwrap().clone();
        assert_eq!(user["images"][0], format!("data:image/jpeg;base64,{thumb}"));
        // 불러온 채팅을 이어 가면 이미지는 다시 보내지 않고, 보내지 않는다는 사실을 글로 알린다
        e.script(vec![say("이어서")]);
        e.ok("ai_start", json!([t.sid, "계속"])).await;
        t.idle(2).await;
        let r = e.p.last();
        assert!(!r.contains("IMAGE[") && r.contains("이미지 2개는 더 이상 AI에 보내지 않습니다"), "{r}");
        e.assert_not_on_disk(&full);
    });
}

#[test]
fn chat_cannot_switch_while_working_or_across_connections_and_never_executes() {
    run(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({"name": "a"})).await;
        e.script(vec![propose("df -h")]);
        let chat = e.ok("ai_start", json!([t.sid, "디스크"])).await["chatId"].clone();
        t.proposal().await;
        e.err("ai_chat_new", json!([t.sid])).await;
        e.err("ai_chat_open", json!([t.sid, chat])).await;
        e.ok("ai_interrupt", json!([t.sid])).await;
        t.idle(1).await;
        e.ok("ai_chat_new", json!([t.sid])).await;
        let o = e.ok("ai_chat_open", json!([t.sid, chat])).await;
        assert!(o["events"].as_array().unwrap().iter().any(|x| x["kind"] == "proposal" && x["command"] == "df -h"));
        sleep(60.0).await;
        t.silent();
        assert_eq!(t.s.state(), S::User);
        assert!(t.s.ctl(|c| c.proposal()).is_none());
        let u = e.connect(json!({"name": "b"})).await;
        assert_eq!(e.ok("ai_chat_list", json!([u.sid])).await["chats"], json!([]));
        assert!(e.err("ai_chat_open", json!([u.sid, chat])).await.contains("이 접속"));
        e.err("ai_chat_open", json!([t.sid, "x"])).await;
    });
}

// ---------------------------------------------------------------- 임시 파일

/// AI가 만든 파일은 그 채팅에서만 보이고, 앱을 끝내기 전에 묻고, 끝내면 지워진다.
#[test]
fn ai_files_belong_to_the_chat_and_are_removed_on_exit() {
    run_real(async {
        let e = Env::new();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        assert_eq!(e.b.call("host_ask_exit", vec![]).await, json!(false));
        let text: String = (1..=100).map(|i| format!("line {i}\n")).collect();
        e.script(vec![call("write_file", json!({"path": "app.log", "content": text})), say("끝")]);
        let chat = e.ok("ai_start", json!([t.sid, "만들기", null])).await["chatId"].clone();
        t.idle(1).await;
        let v = e.ok("view_file", json!([t.sid, "app.log", 50])).await;
        let rows = v["rows"].as_array().unwrap();
        assert_eq!((&v["target"], &rows[0]["line"], &rows.last().unwrap()["line"]), (&json!(50), &json!(30), &json!(70)));
        assert_eq!(rows[20]["text"], "line 50");
        e.err("view_file", json!([t.sid, "../../nineterm.db", 1])).await;
        e.err("view_file", json!(["nope", "app.log", 1])).await;
        // 다른 채팅에서는 보이지 않고, 그 채팅을 다시 열면 보인다
        e.ok("ai_chat_new", json!([t.sid])).await;
        e.err("view_file", json!([t.sid, "app.log", 1])).await;
        e.ok("ai_chat_open", json!([t.sid, chat])).await;
        e.ok("view_file", json!([t.sid, "app.log", 1])).await;
        // 올리지 않은 파일이 있으면 창을 닫기 전에 묻는다
        assert_eq!(e.b.call("host_ask_exit", vec![]).await, json!(true));
        let ask = e.sink.events.borrow().iter().rev().find(|x| x["type"] == "confirmExit").cloned().unwrap();
        assert!(ask["files"][0].as_str().unwrap().ends_with("app.log"));
        assert!(!e.dialogs.3.get());
        e.call("exit_app", json!([])).await;
        assert!(e.dialogs.3.get());
        let temp = e.home().join("temp");
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 1);
        e.b.shutdown().await;
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
    });
}

// ---------------------------------------------------------------- 파일 탭

fn with_remote() -> (Env, Rc<FakeRemoteFs>) {
    let e = Env::new();
    let fs = FakeRemoteFs::new(&[("/etc/app.conf", b"old=1\n")]);
    fs.st.borrow_mut().modes.insert("/etc/app.conf".into(), 0o100640);
    *e.server.fs.borrow_mut() = Some(fs.clone());
    (e, fs)
}

fn file(e: &Env, rel: &str, data: &[u8]) -> PathBuf {
    let p = e.dir.path().join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, data).unwrap();
    p
}

fn remote(fs: &FakeRemoteFs, p: &str) -> Option<Vec<u8>> {
    fs.st.borrow().files.get(p).cloned()
}

#[test]
fn user_upload_starts_without_approval_and_shows_every_step() {
    run(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        let f = file(&e, "outside/new.conf", b"new=2\n");
        let r = e.ok("user_upload", json!([t.sid, f, "/etc/new.conf", false, "q1"])).await;
        let start = t.ai("userTransfer").pop().unwrap();
        assert_eq!((&start["direction"], &start["ref"], &start["id"]), (&json!("upload"), &json!("q1"), &r["id"]));
        let res = t.transfer(1).await;
        assert_eq!((&res["status"], &res["ref"]), (&json!("done"), &json!("q1")), "{res}");
        t.user().await;
        assert!(t.ai("proposal").is_empty(), "사용자 전송에는 승인 상자가 없다");
        assert_eq!(remote(&fs, "/etc/new.conf").unwrap(), b"new=2\n");
        for m in ["SFTP", "1/6", "2/6", "새로 만듭니다", "5/6", "크기 확인", "6/6"] {
            assert!(t.has("transferStep", m), "{m}: {:?}", t.ai("transferStep"));
        }
        assert!(t.has("browse", "같은 이름"));
        t.silent();
        let row = e.ok("list_audit", json!([])).await["transfers"][0].clone();
        assert_eq!((&row["direction"], &row["decision"], &row["result"]), (&json!("upload"), &json!("user"), &json!("done")));
    });
}

#[test]
fn user_upload_asks_only_when_server_has_same_name() {
    run(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        let f = file(&e, "app.conf", b"new=2\n");
        let r = e.call("user_upload", json!([t.sid, f, "/etc/app.conf"])).await;
        assert_eq!((&r["ok"], &r["conflict"]["target"], &r["conflict"]["size"]), (&json!(false), &json!("/etc/app.conf"), &json!(6)));
        assert_eq!(t.s.state(), S::User);
        assert!(fs.st.borrow().calls.iter().all(|c| c.0 == "lstat"), "묻기 전에는 확인만 한다");
        assert!(t.ai("userTransfer").is_empty());
        e.ok("user_upload", json!([t.sid, f, "/etc/app.conf", true])).await;
        assert_eq!(t.transfer(1).await["status"], "done");
        t.user().await;
        assert_eq!(remote(&fs, "/etc/app.conf").unwrap(), b"new=2\n");
        assert_eq!(fs.st.borrow().modes["/etc/app.conf"] & 0o7777, 0o640, "기존 권한 유지");
        assert!(
            !fs.st.borrow().files.keys().any(|k| k.contains(".nineterm-bak-")),
            "사용자가 직접 올린 파일은 백업 파일을 만들지 않는다"
        );
        assert!(!fs.st.borrow().files.keys().any(|k| k.contains(".nineterm-tmp-")), "임시 파일도 남지 않는다");
        fs.st.borrow_mut().dirs.insert("/etc/conf.d".into());
        let r = e.call("user_upload", json!([t.sid, f, "/etc/conf.d"])).await;
        assert!(r["error"].as_str().unwrap().contains("폴더") && r.get("conflict").is_none());
    });
}

#[test]
fn picked_files_go_with_the_request_only() {
    run(async {
        let (e, fs) = with_remote();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        let log = file(&e, "pc/app.log", b"RAW-CONTENT\n");
        let env = file(&e, "pc/.env", b"A=1");
        let local = |p: &PathBuf| json!({"side": "local", "path": p});
        for bad in [json!([local(&env)]), json!([{"side": "remote", "path": "etc/x"}]), json!([{"side": "x", "path": "/a"}]),
                    json!(vec![json!({"side": "remote", "path": "/a"}); 21]),
                    json!([{"side": "remote", "path": "/etc/app.conf", "analyze": true}, local(&env)])] {
            e.err("ai_start", json!([t.sid, "분석", bad])).await;
        }
        assert!(e.p.requests.borrow().is_empty() && fs.st.borrow().calls.is_empty());
        e.ok("ai_start", json!([t.sid, "분석해 줘", [local(&log), {"side": "remote", "path": "/etc/app.conf"}]])).await;
        t.idle(1).await;
        let req = e.p.requests.borrow()[0].1.clone();
        assert!(req.contains("\"app.log\"") && req.contains("/etc/app.conf"), "{req}");
        assert!(!req.contains("RAW-CONTENT") && !req.contains("pc\\"), "내용과 원래 위치는 보내지 않는다");
        assert_eq!(t.ai("user").pop().unwrap()["text"], "분석해 줘");
        assert!(t.has("tool", "app.log") && t.has("tool", "/etc/app.conf"));
        assert_eq!(std::fs::read_dir(e.home().join("temp")).unwrap().count(), 0, "내 PC 파일은 복사하지 않는다");
        assert!(fs.st.borrow().calls.is_empty(), "[분석]으로 붙이지 않은 서버 파일은 읽지 않는다");
    });
}

/// 요청이나 답에 경로를 적으면 첨부 없이 그 파일을 올릴 수 있다. 올리는 것은 승인받는다.
#[test]
fn typed_pc_paths_are_attached_and_uploaded_after_approval() {
    run(async {
        let (e, fs) = with_remote();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        fs.st.borrow_mut().dirs.insert("/srv".into());
        let war = file(&e, "pc/app.war", b"PK-RAW");
        let env = file(&e, "pc/.env", b"A=1");
        let up = || call("upload_file", json!({"local_path": "app.war", "remote_path": "/srv/app.war", "reason": "배포"}));
        e.script(vec![up(), say("끝")]);
        e.ok("ai_start", json!([t.sid, format!("\"{}\" 파일을 톰캣에 배포. {}", war.display(), env.display())])).await;
        let p = t.proposal().await;
        assert!(remote(&fs, "/srv/app.war").is_none(), "승인 전에는 올리지 않는다");
        let req = e.p.requests.borrow()[0].1.clone();
        assert!(req.contains("\"name\":\"app.war\"") && req.contains("not_attached") && !req.contains("PK-RAW"), "{req}");
        assert!(t.has("tool", "app.war") && t.has("tool", ".env"));
        sleep(0.6).await;
        e.ok("ai_approve", json!([t.sid, p["id"]])).await;
        t.idle(1).await;
        assert_eq!(remote(&fs, "/srv/app.war").unwrap(), b"PK-RAW");
        // 질문의 답에 적은 경로
        let conf = file(&e, "pc/b/site.conf", b"x");
        e.ok("ai_chat_new", json!([t.sid])).await;
        e.script(vec![call("ask_user", json!({"question": "파일 경로는?"})), call("file_info", json!({"path": "site.conf"})), say("끝")]);
        e.ok("ai_start", json!([t.sid, "배포"])).await;
        wait_for("답 대기", || t.s.state() == S::AwaitingAnswer).await;
        let q = t.ai("question").pop().unwrap();
        e.ok("ai_answer", json!([t.sid, q["id"], conf])).await;
        t.idle(2).await;
        assert!(e.p.requests.borrow().iter().any(|r| r.1.contains("\"name\":\"site.conf\"")));
        assert!(!e.p.last().contains("이 채팅에서 쓸 수 있는 파일이 아닙니다"));
        assert_eq!(t.ai("answer").pop().unwrap()["text"], json!(conf), "화면에는 사용자가 쓴 답만 보인다");
        t.silent();
    });
}

/// [분석]으로 붙인 서버 파일은 요청을 보내면 승인 없이 받은 뒤 AI 작업을 시작한다.
#[test]
fn analyze_downloads_server_files_then_starts() {
    run(async {
        let (e, fs) = with_remote();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        fs.st.borrow_mut().files.insert("/srv/app.conf".into(), b"other=2\n".to_vec());
        fs.st.borrow_mut().files.insert("/srv/key.txt".into(), b"-----BEGIN OPENSSH PRIVATE KEY-----\n".to_vec());
        let pick = |p: &str| json!({"side": "remote", "path": p, "analyze": true});
        // 없는 파일이나 개인 키가 있으면 AI 작업을 시작하지 않는다
        assert!(e.err("ai_start", json!([t.sid, "분석", [pick("/srv/none")]])).await.contains("/srv/none"));
        assert!(e.err("ai_start", json!([t.sid, "분석", [pick("/srv/key.txt")]])).await.contains("개인 키"));
        assert!(!e.home().join("temp/key.txt").exists());
        assert!(e.p.requests.borrow().is_empty() && t.s.state() == S::User);
        e.script(vec![call("read_file", json!({"path": "app-2.conf"})), say("끝")]);
        e.ok("ai_start", json!([t.sid, "분석", [pick("/etc/app.conf"), pick("/srv/app.conf")]])).await;
        t.idle(1).await;
        assert!(t.ai("proposal").is_empty(), "승인 창이 없다");
        assert!(e.p.last().contains("other=2"), "{}", e.p.last());
        assert!(t.ai("transferResult").iter().all(|x| x["ref"] == "analyze"));
        assert!(t.has("transferStep", "SFTP") && t.has("tool", "/srv/app.conf → app-2.conf"));
        let rows = e.ok("list_audit", json!([])).await["transfers"].clone();
        assert_eq!((&rows[0]["direction"], &rows[0]["decision"], &rows[0]["result"]), (&json!("download"), &json!("user"), &json!("done")));
        t.silent();
        // 받는 동안 제어권을 가져가면 남은 파일도 받지 않고 AI도 시작하지 않는다
        let n = e.p.requests.borrow().len();
        fs.st.borrow_mut().calls.clear();
        let files = [pick("/etc/app.conf"), pick("/srv/app.conf")];
        let stop = async {
            while t.s.state() != S::AiTransferring {
                tokio::task::yield_now().await;
            }
            t.s.ctl(|c| c.interrupt("사용자가 [전송 멈추기]"));
        };
        tokio::join!(e.err("ai_start", json!([t.sid, "분석", files])), stop);
        assert!(!fs.st.borrow().calls.iter().any(|c| format!("{c:?}").contains("/srv/app.conf")));
        assert_eq!((e.p.requests.borrow().len(), t.s.state()), (n, S::User));
    });
}

/// 폴더도 파일과 같다: 안에 든 파일을 붙이고, 비밀 파일은 건너뛰고 알린다.
#[test]
fn picked_folders_attach_the_files_inside() {
    run(async {
        let (e, fs) = with_remote();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        file(&e, "pc/logs/app.log", b"LOCAL-RAW\n");
        file(&e, "pc/logs/old/app.log", b"OLD-RAW\n");
        file(&e, "pc/logs/.env", b"A=1");
        file(&e, "pc/logs/note.txt", b"-----BEGIN OPENSSH PRIVATE KEY-----\n");
        file(&e, "pc/secret/.env", b"A=1");
        for i in 0..201 {
            file(&e, &format!("pc/many/{i}.log"), b"x");
        }
        let local = |p: &str| json!({"side": "local", "dir": true, "path": e.dir.path().join(p)});
        assert!(e.err("ai_start", json!([t.sid, "분석", [local("pc/many")]])).await.contains("200개"));
        assert!(e.err("ai_start", json!([t.sid, "분석", [local("pc/secret")]])).await.contains("쓸 수 있는 파일이 없"));
        assert!(e.p.requests.borrow().is_empty());
        e.script(vec![call("read_file", json!({"path": "logs/old/app.log"})), say("끝")]);
        e.ok("ai_start", json!([t.sid, "분석", [local("pc/logs"), {"side": "remote", "dir": true, "path": "/srv/data"}]])).await;
        t.idle(1).await;
        let req = e.p.requests.borrow()[0].1.clone();
        assert!(req.contains("logs/app.log") && req.contains("server_folder") && req.contains("/srv/data"), "{req}");
        assert!(!req.contains(".env") && !req.contains("note.txt") && !req.contains("LOCAL-RAW") && !req.contains("pc\\"), "{req}");
        assert!(e.p.last().contains("OLD-RAW"), "{}", e.p.last());
        assert!(t.has("tool", ".env") && t.has("tool", "붙이지 않은 항목 2개"));
        assert!(fs.st.borrow().calls.is_empty(), "고르기만 한 서버 폴더는 읽지 않는다");
    });
}

#[test]
fn analyze_downloads_server_folder() {
    run(async {
        let (e, fs) = with_remote();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        {
            let mut s = fs.st.borrow_mut();
            for d in ["/srv/logs", "/srv/logs/sub", "/srv/empty"] {
                s.dirs.insert(d.into());
            }
            for (p, d) in [("/srv/logs/a.log", "first\n"), ("/srv/logs/sub/a.log", "second\n"), ("/srv/logs/.env", "A=1"),
                           ("/srv/logs/k.txt", "-----BEGIN OPENSSH PRIVATE KEY-----\n")] {
                s.files.insert(p.into(), d.as_bytes().to_vec());
            }
        }
        let pick = |p: &str| json!({"side": "remote", "path": p, "dir": true, "analyze": true});
        let read = |p: &str| fs.st.borrow().calls.iter().any(|c| c.0 == "read" && format!("{c:?}").contains(p));
        for bad in ["/srv/empty", "/srv/none", "/etc/app.conf"] {
            e.err("ai_start", json!([t.sid, "분석", [pick(bad)]])).await;
        }
        assert!(e.p.requests.borrow().is_empty() && t.s.state() == S::User);
        // 훑는 동안 제어권을 가져가면 받지 않는다
        let stop = async {
            while t.s.state() != S::AiTransferring {
                tokio::task::yield_now().await;
            }
            t.s.ctl(|c| c.interrupt("사용자가 [전송 멈추기]"));
        };
        tokio::join!(e.err("ai_start", json!([t.sid, "분석", [pick("/srv/logs")]])), stop);
        assert!(!read("/srv/logs/sub/a.log") && e.p.requests.borrow().is_empty() && t.s.state() == S::User);
        e.script(vec![call("read_file", json!({"path": "logs/sub/a.log"})), say("끝")]);
        e.ok("ai_start", json!([t.sid, "분석", [pick("/srv/logs")]])).await;
        t.idle(1).await;
        assert!(e.p.last().contains("second"), "{}", e.p.last());
        assert!(t.ai("proposal").is_empty() && !read(".env"), "승인 창이 없고 비밀 파일은 읽지 않는다");
        assert!(!e.home().join("temp/k.txt").exists());
        assert!(t.has("tool", "파일 2개를 받아") && t.has("tool", "붙이지 않은 항목 2개"));
        t.silent();
    });
}

#[test]
fn user_upload_stop_validation_and_runs_beside_ai() {
    run(async {
        let (e, fs) = with_remote();
        e.setup_ai().await;
        let t = e.connect(json!({})).await;
        for (l, r) in [(e.dir.path().join("none.txt"), "/etc/x"), ("relative.txt".into(), "/etc/x"), (file(&e, ".env", b"API_KEY=abc\n"), "etc/x")] {
            e.err("user_upload", json!([t.sid, l, r])).await;
        }
        assert!(fs.st.borrow().calls.is_empty());
        // 비밀 파일은 막지 않되 실행 과정에 경고를 남긴다
        e.ok("user_upload", json!([t.sid, e.dir.path().join(".env"), "/srv/.env"])).await;
        assert!(t.ai("userTransfer").pop().unwrap()["warnings"].to_string().contains("비밀"));
        t.transfer(1).await;
        assert!(t.has("transferStep", "주의") && t.has("transferStep", "비밀"));
        t.user().await;
        // 전송 중에도 터미널에 입력하고 AI 작업을 시작할 수 있다. [전송 멈추기]만 전송을 멈춘다
        let big = file(&e, "big.conf", &b"x".repeat(400));
        let (s, seen) = (t.s.clone(), Rc::new(Cell::new(false)));
        let (k, b) = (seen.clone(), e.b.ai.clone());
        fs.st.borrow_mut().chunks = 0;
        fs.st.borrow_mut().on_chunk = Some(Rc::new(move |n| {
            if n == 10 {
                s.user_input("ls\r", false);
                k.set(s.state() == S::User && s.ctl(|c| c.begin_task()).is_ok());
            } else if n == 20 {
                s.user_input("x", false); // AI에게서 제어권만 되찾는다
            } else if n == 30 {
                assert_eq!(b.stop_transfers(&s.sid)["ok"], true);
            }
        }));
        e.ok("user_upload", json!([t.sid, big, "/etc/app.conf", true])).await;
        let r = t.transfer(2).await;
        assert_eq!(r["status"], "cancelled", "{r}");
        assert!(seen.get() && fs.st.borrow().chunks >= 30, "키 입력으로는 멈추지 않는다");
        assert_eq!(remote(&fs, "/etc/app.conf").unwrap(), b"old=1\n");
        assert!(!fs.st.borrow().files.keys().any(|k| k.contains("nineterm-tmp")));
        // AI 작업 중에도 전송과 폴더 단위 업로드의 폴더 만들기는 되고, 서버 파일 삭제는 안 된다
        fs.st.borrow_mut().on_chunk = None;
        t.s.ctl(|c| c.begin_task()).unwrap();
        e.ok("user_upload", json!([t.sid, big, "/srv/x"])).await;
        assert_eq!(t.transfer(3).await["status"], "done");
        e.ok("user_file_op", json!([t.sid, "remote", {"op": "mkdir", "path": "/srv/up", "existOk": true}])).await;
        assert!(t.s.state() == S::AiThinking && fs.st.borrow().dirs.contains("/srv/up"));
        assert_eq!(e.call("user_delete_remote", json!([t.sid, ["/etc/app.conf"]])).await["busy"], true);
        // 같은 서버 파일로 가는 전송은 한 번에 하나만
        t.s.ctl(|c| c.start_user_transfer(Kind::Upload, json!({"target": "/srv/y"}))).unwrap();
        let r = e.call("user_upload", json!([t.sid, big, "/srv/y"])).await;
        assert_eq!((&r["ok"], &r["busy"]), (&json!(false), &json!(true)));
    });
}

/// 전송 중에 앱을 꺼도 결과가 감사 기록에 남고 서버의 기존 파일은 그대로다.
#[test]
fn shutdown_during_transfer_records_result() {
    run(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        let big = file(&e, "big.conf", &b"x".repeat(400));
        let reached = Rc::new(tokio::sync::Notify::new());
        let n2 = reached.clone();
        fs.st.borrow_mut().chunks = 0;
        fs.st.borrow_mut().on_chunk = Some(Rc::new(move |n| {
            if n == 5 {
                n2.notify_one();
            }
        }));
        e.ok("user_upload", json!([t.sid, big, "/etc/app.conf", true])).await;
        reached.notified().await;
        e.b.shutdown().await;
        let row = e.ok("list_audit", json!([])).await["transfers"][0].clone();
        assert_eq!((&row["decision"], &row["result"]), (&json!("user"), &json!("cancelled")), "{row}");
        assert_eq!(remote(&fs, "/etc/app.conf").unwrap(), b"old=1\n");
    });
}

#[test]
fn user_download_conflict_and_changed_on_server() {
    run(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        let dest = e.dir.path().join("mypc");
        std::fs::create_dir(&dest).unwrap();
        e.ok("user_download", json!([t.sid, "/etc/app.conf", dest, false, 7])).await;
        let r = t.transfer(1).await;
        assert_eq!((&r["status"], &r["ref"]), (&json!("done"), &json!(7)), "{r}");
        t.user().await;
        assert_eq!(std::fs::read(dest.join("app.conf")).unwrap(), b"old=1\n");
        assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1, "임시 파일이 남지 않는다");
        for m in ["SFTP", "1/4", "2/4", "3/4 내 PC", "4/4"] {
            assert!(t.has("transferStep", m), "{m}");
        }
        let row = e.ok("list_audit", json!([])).await["transfers"][0].clone();
        assert_eq!((&row["direction"], &row["decision"], &row["remote_path"]), (&json!("download"), &json!("user"), &json!("/etc/app.conf")));
        assert!(row["local_path"].as_str().unwrap().ends_with("mypc\\app.conf"));
        let r = e.call("user_download", json!([t.sid, "/etc/app.conf", dest])).await;
        assert_eq!(r["conflict"]["size"], 6);
        // 받은 뒤 서버 파일이 바뀌었으면 덮어쓰지 않는다
        std::fs::write(dest.join("app.conf"), "old=1\nnew=2\n").unwrap();
        let up = |ow: bool| json!([t.sid, dest.join("app.conf"), "/etc/app.conf", ow]);
        assert!(e.call("user_upload", up(false)).await["conflict"].is_object());
        fs.st.borrow_mut().files.insert("/etc/app.conf".into(), b"changed on server\n".to_vec());
        e.ok("user_upload", up(true)).await;
        assert_eq!(t.transfer(2).await["status"], "aborted");
        assert_eq!(remote(&fs, "/etc/app.conf").unwrap(), b"changed on server\n");
        t.user().await;
        for (src, d) in [("/etc/app.conf", dest.join("nope")), ("/etc/app.conf", "rel".into()), ("/etc/", dest.clone())] {
            e.err("user_download", json!([t.sid, src, d])).await;
        }
        t.silent();
    });
}

#[test]
fn remote_and_local_lists() {
    run_real(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        fs.st.borrow_mut().files.insert("/etc/a.txt".into(), b"abc".to_vec());
        fs.st.borrow_mut().dirs.insert("/etc/conf.d".into());
        assert_eq!(e.ok("remote_list", json!([t.sid, ""])).await["path"], "/root");
        let r = e.ok("remote_list", json!([t.sid, "/etc/conf.d/../"])).await;
        assert_eq!(r["path"], "/etc");
        let names: Vec<_> = r["entries"].as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap(), x["dir"] == true)).collect();
        assert_eq!(names, [("conf.d", true), ("a.txt", false), ("app.conf", false)]);
        assert_eq!(r["entries"][1]["size"], 3);
        assert_eq!((&r["entries"][0]["owner"], &r["entries"][1]["group"]), (&json!("root"), &json!("adm")));
        assert!(fs.st.borrow().calls.iter().all(|c| ["realpath", "listdir", "stat", "lstat"].contains(&c.0)));
        assert!(t.has("browse", "/etc") && t.has("browse", "SFTP"));
        e.err("remote_list", json!([t.sid, "/etc\x1b[2J"])).await;
        e.err("remote_list", json!([t.sid, "/nope"])).await;
        t.silent();

        let f = file(&e, "mypc/b.txt", b"hi");
        let dir = f.parent().unwrap();
        std::fs::create_dir(dir.join("A")).unwrap();
        let r = e.ok("local_list", json!([dir])).await;
        let names: Vec<_> = r["entries"].as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap(), x["dir"] == true)).collect();
        assert_eq!(names, [("A", true), ("b.txt", false)]);
        assert!(Path::new(r["path"].as_str().unwrap()).starts_with(r["parent"].as_str().unwrap()));
        let d = e.ok("local_list", json!([""])).await;
        assert!(d["entries"].as_array().unwrap().iter().all(|x| x["dir"] == true) && d["entries"][0].is_object());
        e.ok("local_list", json!([null])).await;
        e.err("local_list", json!(["relative"])).await;
        e.err("local_list", json!([f])).await;
    });
}

#[test]
fn user_deletes_remote_and_local() {
    run_real(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        fs.st.borrow_mut().files.insert("/etc/x.log".into(), b"xx".to_vec());
        fs.st.borrow_mut().dirs.insert("/etc/conf.d".into());
        e.err("user_delete_remote", json!([t.sid, ["etc/app.conf"]])).await;
        e.err("user_delete_remote", json!([t.sid, []])).await;
        let r = e.ok("user_delete_remote", json!([t.sid, ["/etc/x.log", "/etc/conf.d", "/etc/app.conf"]])).await;
        assert_eq!((&r["done"], &r["skipped"]), (&json!(2), &json!(1)));
        assert!(remote(&fs, "/etc/x.log").is_none() && remote(&fs, "/etc/app.conf").is_none());
        assert!(fs.st.borrow().dirs.contains("/etc/conf.d"));
        assert_eq!(t.s.state(), S::User);
        t.silent();
        assert!(t.has("deleteStep", "/etc/x.log") && t.has("deleteStep", "SFTP") && t.has("deleteStep", "폴더"));
        assert!(!t.ai("userDelete").is_empty() && !t.ai("deleteResult").is_empty());

        // 휴지통 대신 가짜로 지운다(실제 휴지통을 쓰지 않는다)
        let f = file(&e, "pc/old.txt", b"x");
        let dir = f.parent().unwrap().to_path_buf();
        let gone = |p: &str| std::fs::remove_file(p).map_err(|_| "실패".to_string());
        let r = e.b.ai.delete_local_files(&t.sid, &json!([f, dir]), &Value::Null, gone).await;
        assert_eq!((&r["ok"], &r["done"], &r["skipped"]), (&json!(true), &json!(1), &json!(1)));
        assert!(!f.exists() && dir.is_dir() && t.has("deleteStep", "휴지통"));
        let a = e.ok("list_audit", json!([])).await["transfers"].clone();
        let mut rows: Vec<String> = a.as_array().unwrap().iter()
            .map(|r| format!("{} {} {}", r["direction"].as_str().unwrap(), r["decision"].as_str().unwrap(), r["result"].as_str().unwrap()))
            .collect();
        rows.sort();
        assert_eq!(rows, ["delete_local user done", "delete_local user skipped", "delete_remote user done", "delete_remote user done", "delete_remote user skipped"]);
        e.err("user_delete_local", json!([t.sid, ["relative"]])).await;
        assert_eq!(e.err("user_delete_local", json!([1, ["x"]])).await, bad_sid_msg());
    });
}

#[test]
fn view_on_server_types_less_without_enter() {
    run_real(async {
        let (e, _fs) = with_remote();
        let t = e.connect(json!({})).await;
        // 줄바꿈이나 상대 경로는 넣지 않는다
        for bad in ["/etc/a\nrm -rf x", "/etc/\u{1b}[2J", "/etc/\u{202e}x", "etc/x", ""] {
            e.err("user_less", json!([t.sid, bad])).await;
        }
        // AI 작업 중, 전체 화면 프로그램, 암호 입력 중에는 넣지 않는다
        t.s.ctl(|c| c.begin_task()).unwrap();
        e.err("user_less", json!([t.sid, "/etc/app.conf"])).await;
        assert_eq!(t.s.state(), S::AiThinking);
        t.s.ctl(|c| c.force_user("시험"));
        t.t.output(b"\x1b[?1049h");
        e.err("user_less", json!([t.sid, "/etc/app.conf"])).await;
        t.t.output(b"\x1b[?1049l");
        t.t.output(b"Password: ");
        assert!(e.err("user_less", json!([t.sid, "/etc/app.conf"])).await.contains("암호"));
        t.t.output(b"\r\n$ ");
        t.silent();

        e.ok("user_less", json!([t.sid, "/var/log/it's $(id) 로그.txt"])).await;
        assert_eq!(t.t.written(), r"less '/var/log/it'\''s $(id) 로그.txt'".as_bytes(), "Enter 없이 그대로");
        assert!(t.has("browse", "less"));
        // 아직 Enter를 누르지 않았으면 덧붙이지 않는다
        for m in ["user_less", "user_vi"] {
            assert!(e.err(m, json!([t.sid, "/etc/app.conf"])).await.contains("치다 만"));
        }
        assert_eq!(e.err("user_less", json!([1, "/x"])).await, bad_sid_msg());
    });
}

#[test]
fn edit_on_server_types_vi_without_enter() {
    run_real(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        e.err("user_vi", json!([t.sid, "/etc/a\nrm -rf x"])).await;
        t.s.ctl(|c| c.begin_task()).unwrap();
        e.err("user_vi", json!([t.sid, "/etc/app.conf"])).await;
        t.s.ctl(|c| c.force_user("시험"));
        t.silent();
        e.ok("user_vi", json!([t.sid, "/etc/it's.conf"])).await;
        assert_eq!(t.t.written(), r"vi '/etc/it'\''s.conf'".as_bytes(), "Enter 없이 그대로");
        assert!(t.has("browse", "서버에서 편집") && fs.st.borrow().calls.is_empty(), "파일을 받지 않는다");
    });
}

#[test]
fn user_file_menu_works_without_approval() {
    run_real(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        e.ok("user_file_op", json!([t.sid, "remote", {"op": "mkdir", "path": "/etc/new"}])).await;
        e.ok("user_file_op", json!([t.sid, "remote", {"op": "mkfile", "path": "/etc/new/a.txt"}])).await;
        e.ok("user_file_op", json!([t.sid, "remote", {"op": "rename", "path": "/etc/new/a.txt", "name": "b.txt"}])).await;
        e.ok("user_file_op", json!([t.sid, "remote", {"op": "chmod", "paths": ["/etc/new/b.txt"], "mode": 0o600}])).await;
        e.err("user_file_op", json!([t.sid, "remote", {"op": "mkdir", "path": "/etc/new"}])).await;
        e.err("user_file_op", json!([t.sid, "remote", {"op": "rm", "path": "/etc/new"}])).await;
        assert_eq!(t.s.state(), S::User);
        assert_eq!(fs.st.borrow().modes["/etc/new/b.txt"], 0o100600);
        let v = e.ok("user_view", json!([t.sid, "remote", "/etc/app.conf"])).await;
        assert_eq!(v["rows"], json!(["old=1"]));
        // [다운받아서 보기]도 서버 파일을 받아 오는 일이므로 성공·실패 모두 감사 기록에 다운로드로 남긴다
        e.err("user_view", json!([t.sid, "remote", "/etc/none.conf"])).await;
        let rows = e.ok("list_audit", json!([])).await["transfers"].clone();
        let (bad, good) = (&rows[0], &rows[1]);
        assert_eq!((&good["direction"], &good["remote_path"], &good["decision"], &good["result"]),
            (&json!("download"), &json!("/etc/app.conf"), &json!("user"), &json!("done")));
        assert_eq!(good["size"], 6);
        assert_eq!((&bad["remote_path"], &bad["result"]), (&json!("/etc/none.conf"), &json!("failed")));
        let tree = e.ok("user_tree", json!([t.sid, "remote", ["/etc/new"]])).await;
        assert_eq!(tree["excluded"], 0, "전송과 삭제는 아무것도 빼지 않는다");
        assert_eq!(tree["files"][0]["path"], "/etc/new/b.txt");
        let r = e.ok("user_delete_remote", json!([t.sid, ["/etc/new/b.txt"], ["/etc/new"]])).await;
        assert_eq!(r["done"], 2);
        assert!(!fs.st.borrow().dirs.contains("/etc/new"));

        let dir = e.dir.path().join("pc");
        std::fs::create_dir(&dir).unwrap();
        e.ok("user_file_op", json!([t.sid, "local", {"op": "mkfile", "path": dir.join("x.txt")}])).await;
        e.ok("user_view", json!([t.sid, "local", dir.join("x.txt")])).await;
        assert_eq!(e.ok("user_tree", json!([t.sid, "local", [&dir]])).await["files"][0]["rel"], "pc/x.txt");
        t.silent();
        assert!(t.ai("proposal").is_empty(), "사용자가 하는 일에는 승인을 묻지 않는다");
        let a = e.ok("list_audit", json!([])).await["transfers"].clone();
        let dirs: Vec<&str> = a.as_array().unwrap().iter().filter(|r| r["decision"] == "user").map(|r| r["direction"].as_str().unwrap()).collect();
        for d in ["mkdir_remote", "mkfile_remote", "rename_remote", "chmod_remote", "mkfile_local", "delete_remote"] {
            assert!(dirs.contains(&d), "{d}: {dirs:?}");
        }
        // AI 작업 중에는 서버를 바꾸지 않는다
        t.s.ctl(|c| c.begin_task()).unwrap();
        let r = e.call("user_file_op", json!([t.sid, "remote", {"op": "mkdir", "path": "/etc/no"}])).await;
        assert!(r["busy"] == true && !fs.st.borrow().dirs.contains("/etc/no"));
    });
}

// ---------------------------------------------------------------- 비교

#[test]
fn compare_reads_only_and_saves_what_the_user_chose() {
    run(async {
        let (e, fs) = with_remote();
        fs.st.borrow_mut().files.insert("/etc/euc.conf".into(), b"a=\xb0\xa1\r\nb=1\r\n".to_vec());
        let t = e.connect(json!({})).await;
        let same = file(&e, "pc/app.conf", &remote(&fs, "/etc/app.conf").unwrap());
        let diff = file(&e, "pc/euc.conf", "a=가\nb=나\n".as_bytes());
        let r = e.ok("user_compare", json!([t.sid, [[same, "/etc/app.conf"], [diff, "/etc/euc.conf"], [diff, "/etc/none"]]])).await;
        let st: Vec<&str> = r["results"].as_array().unwrap().iter().map(|x| x["status"].as_str().unwrap()).collect();
        assert_eq!(st, ["same", "diff", "error"]);
        let v = e.ok("user_compare_open", json!([t.sid, diff, "/etc/euc.conf"])).await;
        assert_eq!((&v["remote"]["enc"], &v["remote"]["eols"], &v["locked"]), (&json!("euc-kr"), &json!("22"), &json!("")));
        assert!(fs.st.borrow().calls.iter().all(|c| ["lstat", "stat", "read"].contains(&c.0)), "비교는 읽기만 한다");
        // 잘못된 옵션이면 서버 파일을 읽기 전에 알린다
        let n = fs.st.borrow().calls.len();
        assert!(e.err("user_compare", json!([t.sid, [], {"skip": "("}])).await.contains("정규식"));
        assert!(e.err("user_compare_open", json!([t.sid, diff, "/etc/euc.conf", {"skip": "("}])).await.contains("정규식"));
        e.ok("user_compare", json!([t.sid, [], {"skip": "#.*$"}])).await;
        assert_eq!(fs.st.borrow().calls.len(), n);
        assert_eq!(t.s.state(), S::User);

        let seen = json!({"sha": v["sha"], "enc": "euc-kr"});
        let save = |text: &str| json!([t.sid, "/etc/euc.conf", text, seen, "c1"]);
        assert!(e.err("user_compare_save", save("a=😀\r\n")).await.contains("EUC-KR"));
        let r = e.ok("user_compare_save", save("a=가\r\nb=나\r\n")).await;
        assert_eq!(r["status"], "done");
        assert_eq!(remote(&fs, "/etc/euc.conf").unwrap(), b"a=\xb0\xa1\r\nb=\xb3\xaa\r\n", "서버 파일의 인코딩과 줄바꿈 유지");
        assert_eq!((t.s.state(), &t.ai("transferResult")[0]["ref"]), (S::User, &json!("c1")));

        // 비교한 뒤 서버 파일이 바뀌었거나 없어졌으면 저장하지 않는다
        assert!(e.err("user_compare_save", save("x")).await.contains("비교한 뒤 서버 파일이 바뀌어"));
        fs.st.borrow_mut().files.remove("/etc/euc.conf");
        assert!(e.err("user_compare_save", save("x")).await.contains("없어져"));
        assert_eq!(remote(&fs, "/etc/euc.conf"), None);
        assert!(!fs.st.borrow().files.keys().any(|k| k.contains(".nineterm-")), "임시 파일이나 백업이 남지 않는다");
        let left: Vec<_> = std::fs::read_dir(&e.b.ai.temp.root).unwrap().flatten().filter(|x| x.path().is_file()).map(|x| x.file_name()).collect();
        assert!(!left.iter().any(|n| n.to_string_lossy().contains("euc")), "{left:?}");

        // AI 작업 중에는 저장하지 않는다
        t.s.ctl(|c| c.begin_task()).unwrap();
        assert_eq!(e.call("user_compare_save", save("x")).await["busy"], true);
        t.silent();
        let a = e.ok("list_audit", json!([])).await["transfers"].clone();
        let n = |d: &str, r: &str| a.as_array().unwrap().iter().filter(|x| x["direction"] == d && x["result"] == r).count();
        assert_eq!((n("download", "done"), n("upload", "done"), n("upload", "aborted")), (3, 1, 2));
    });
}

// ---------------------------------------------------------------- 편집

#[test]
fn edit_saves_both_sides_and_never_overwrites_changes() {
    run(async {
        let (e, fs) = with_remote();
        fs.st.borrow_mut().files.insert("/etc/euc.conf".into(), b"a=\xb0\xa1\r\n".to_vec());
        fs.st.borrow_mut().modes.insert("/etc/euc.conf".into(), 0o100640);
        fs.st.borrow_mut().ids.insert("/etc/euc.conf".into(), (33, 34));
        let t = e.connect(json!({})).await;
        let v = e.ok("user_edit_open", json!([t.sid, "remote", "/etc/euc.conf"])).await;
        assert_eq!((&v["text"], &v["enc"]), (&json!("a=가\r\n"), &json!("euc-kr")));
        assert!(fs.st.borrow().calls.iter().all(|c| ["lstat", "stat", "read"].contains(&c.0)), "열 때는 읽기만 한다");

        let save = |text: &str, sha: &Value| json!([t.sid, {"side": "remote", "path": "/etc/euc.conf", "sha": sha, "enc": "euc-kr"}, text, "e1"]);
        assert!(e.err("user_edit_save", save("😀", &v["sha"])).await.contains("EUC-KR"));
        // AI가 작업 중이어도 저장하고, AI의 상태는 바꾸지 않는다
        t.s.ctl(|c| c.begin_task()).unwrap();
        let state = t.s.state();
        let r = e.ok("user_edit_save", save("a=나\r\n", &v["sha"])).await;
        assert_eq!((t.s.state(), &r["note"]), (state, &json!("")));
        assert_eq!(remote(&fs, "/etc/euc.conf").unwrap(), b"a=\xb3\xaa\r\n");
        assert_eq!((fs.st.borrow().modes["/etc/euc.conf"], fs.st.borrow().ids["/etc/euc.conf"]), (0o100640, (33, 34)), "권한과 소유자 유지");
        assert_eq!((&t.ai("transferResult")[0]["ref"], &t.ai("transferResult")[0]["status"]), (&json!("e1"), &json!("done")));
        // 예전 해시로는 저장하지 않고, 저장하고 받은 해시로는 이어서 저장한다
        assert!(e.err("user_edit_save", save("x", &v["sha"])).await.contains("서버 파일이 바뀌어"));
        fs.st.borrow_mut().deny_chown = true;
        let r = e.ok("user_edit_save", save("b", &r["sha"])).await;
        assert!(r["note"].as_str().unwrap().contains("33:34"), "{r}");
        // 권한이 없으면 /tmp 등 다른 곳에 올리지 않는다
        fs.st.borrow_mut().deny_write_dirs.insert("/etc".into());
        assert!(e.err("user_edit_save", save("c", &r["sha"])).await.contains("권한"));
        assert_eq!(remote(&fs, "/etc/euc.conf").unwrap(), b"b");
        fs.st.borrow_mut().files.remove("/etc/euc.conf");
        assert!(e.err("user_edit_save", save("c", &r["sha"])).await.contains("없어져"));
        assert!(!fs.st.borrow().files.keys().any(|k| k.contains("nineterm")), "임시 파일이나 백업이 남지 않는다");
        let left: Vec<_> = std::fs::read_dir(&e.b.ai.temp.root).unwrap().flatten().filter(|x| x.path().is_file()).map(|x| x.file_name()).collect();
        assert!(!left.iter().any(|n| n.to_string_lossy().contains("euc")), "{left:?}");

        // 내 PC는 바로 저장한다
        let p = file(&e, "pc/a.txt", b"1\n");
        let v = e.ok("user_edit_open", json!([t.sid, "local", p])).await;
        let local = |text: &str| json!([t.sid, {"side": "local", "path": p, "sha": v["sha"], "enc": "utf-8"}, text, "e2"]);
        e.ok("user_edit_save", local("2\n")).await;
        assert_eq!(std::fs::read(&p).unwrap(), b"2\n");
        assert!(e.err("user_edit_save", local("3\n")).await.contains("바뀌어"));

        t.silent();
        assert!(t.ai("proposal").is_empty(), "사용자가 하는 일에는 승인을 묻지 않는다");
        let a = e.ok("list_audit", json!([])).await["transfers"].clone();
        let n = |d: &str, r: &str| a.as_array().unwrap().iter().filter(|x| x["direction"] == d && x["result"] == r && x["decision"] == "user").count();
        assert_eq!((n("download", "done"), n("upload", "done"), n("upload", "aborted"), n("upload", "failed")), (1, 2, 2, 1));
        assert_eq!((n("edit_local", "done"), n("edit_local", "failed")), (1, 1));
    });
}

#[test]
fn edited_file_is_not_overwritten_by_an_older_ai_copy() {
    run(async {
        let (e, fs) = with_remote();
        let t = e.connect(json!({})).await;
        let ws = e.b.ai.workspace_for_test(&t.sid);
        let v = e.ok("user_edit_open", json!([t.sid, "remote", "/etc/app.conf"])).await;
        let old = v["sha"].as_str().unwrap();
        ws.remember("/etc/app.conf", old);
        e.ok("user_edit_save", json!([t.sid, {"side": "remote", "path": "/etc/app.conf", "sha": old, "enc": "utf-8"}, "new", "e"])).await;
        assert_eq!(remote(&fs, "/etc/app.conf").unwrap(), b"new");
        assert_eq!(ws.known_sha("/etc/app.conf", std::path::Path::new("x")).as_deref(), Some(old), "AI가 받아 둔 사본은 예전 내용으로 남아야 한다");
    });
}

#[test]
fn unsaved_edit_is_asked_before_exit() {
    run(async {
        let e = Env::new();
        e.call("edit_unsaved", json!([true])).await;
        assert_eq!(e.b.call("host_ask_exit", vec![]).await, json!(true));
        assert!(e.sink.events.borrow().iter().any(|x| x["type"] == "editExit"));
        e.call("edit_unsaved", json!([false])).await;
        assert_eq!(e.b.call("host_ask_exit", vec![]).await, json!(false));
    });
}

// ---------------------------------------------------------------- 코어 스레드

struct NullSink;
impl OutputSink for NullSink {
    fn send_output(&self, _: &str, _: &[u8]) {}
    fn send_event(&self, _: Value) {}
}

#[test]
fn core_thread_answers_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let make = move || {
        let dlg = Rc::new(FakeDialogs(None.into(), RefCell::default(), RefCell::default(), Cell::default(), RefCell::default()));
        Bridge::new(Deps::new(&home, Rc::new(MemoryKeyring::default()), Rc::new(NullSink), dlg))
    };
    let core = Core::start(make).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    rt.block_on(async {
        assert_eq!(core.call("list_connections", vec![]).await, json!({"ok": true, "items": []}));
        assert_eq!(core.call("shutdown", vec![]).await, Value::Null, "목록에 없는 이름은 부르지 못한다");
        assert_eq!(core.call("local_list", vec!["".into()]).await["ok"], true);
    });
    core.stop();
    assert_eq!(rt.block_on(core.call("list_connections", vec![])), Value::Null);
    assert!(Core::start(|| anyhow::bail!("데이터 폴더를 만들 수 없음")).is_err());
}
