//! 로컬 테스트 서버(WSL의 sshd, telnetd 등)에 실제로 접속해 확인한다. 평소에는 건너뛴다.
//! **운영 서버에 쓰지 않는다.** 실행 방법은 docs/development.md의 "실서버 확인"에 있다. AI는 가짜로 대체한다.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use async_trait::async_trait;
use nineterm_core::ai::provider::{Entry, Provider, ProviderError, ToolCall, Turn};
use nineterm_core::ai::tools::ToolSpec;
use nineterm_core::bridge::{Bridge, Deps, Dialogs, Pick};
use nineterm_core::session::manager::OutputSink;
use nineterm_core::store::secrets::{Backend, Unavailable};
use serde_json::{json, Value};

struct NoVault;
impl Backend for NoVault {
    fn get(&self, _: &str) -> Result<Option<String>, Unavailable> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str) -> Result<(), Unavailable> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), Unavailable> {
        Ok(())
    }
}

struct NoDialogs;
#[async_trait(?Send)]
impl Dialogs for NoDialogs {
    async fn pick(&self, _: Pick) -> Option<String> {
        None
    }
}

#[derive(Default)]
struct Screen {
    out: RefCell<Vec<u8>>,
    total: Cell<usize>,
    pending: Cell<usize>,
    events: RefCell<Vec<Value>>,
}
impl OutputSink for Screen {
    fn send_output(&self, _: &str, d: &[u8]) {
        self.out.borrow_mut().extend(d);
        self.total.set(self.total.get() + d.len());
        self.pending.set(self.pending.get() + d.len());
    }
    fn send_event(&self, e: Value) {
        self.events.borrow_mut().push(e);
    }
}

#[derive(Default)]
struct Script {
    turns: RefCell<VecDeque<Turn>>,
    last: RefCell<String>,
}
#[async_trait(?Send)]
impl Provider for Script {
    async fn complete(&self, _: &str, log: &[Entry], _: &[ToolSpec]) -> Result<Turn, ProviderError> {
        *self.last.borrow_mut() = format!("{log:?}");
        Ok(self.turns.borrow_mut().pop_front().unwrap_or(Turn { text: "끝".into(), ..Default::default() }))
    }
}

struct Env {
    b: Rc<Bridge>,
    screen: Rc<Screen>,
    script: Rc<Script>,
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (screen, script) = (Rc::new(Screen::default()), Rc::new(Script::default()));
        let mut d = Deps::new(&dir.path().join("home"), Rc::new(NoVault), screen.clone(), Rc::new(NoDialogs));
        let p = script.clone();
        d.factory = Rc::new(move |_, _| Ok(p.clone() as Rc<dyn Provider>));
        Env { b: Bridge::new(d).unwrap(), screen, script, dir }
    }
    async fn call(&self, m: &str, a: Value) -> Value {
        self.b.call(m, a.as_array().unwrap().clone()).await
    }
    async fn ok(&self, m: &str, a: Value) -> Value {
        let r = self.call(m, a).await;
        assert_eq!(r["ok"], true, "{m}: {r}");
        r
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.screen.out.borrow()).into_owned()
    }
    fn events(&self, t: &str) -> Vec<Value> {
        self.screen.events.borrow().iter().filter(|e| e["type"] == t).cloned().collect()
    }
    fn ai(&self, k: &str) -> Vec<Value> {
        self.events("ai").into_iter().filter(|e| e["kind"] == k).collect()
    }
    async fn until(&self, what: &str, f: impl Fn() -> bool) {
        for _ in 0..1500 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{what}: 시간 초과\n{}\n{:?}", self.text(), self.screen.events.borrow().last());
    }
    /// 명령을 치고 결과 이벤트의 종료 코드를 돌려준다.
    async fn run(&self, sid: &Value, cmd: &str) -> Value {
        let n = self.done();
        self.call("send_input", json!([sid, format!("{cmd}\r")])).await;
        self.until(cmd, || self.done() > n).await;
        // 출력은 약 16ms씩 모아 보내므로 완료 이벤트보다 늦게 온다
        tokio::time::sleep(Duration::from_millis(80)).await;
        self.events("command").into_iter().rfind(|e| e["phase"] == "end").unwrap()["exitCode"].clone()
    }
    fn done(&self) -> usize {
        self.events("command").iter().filter(|e| e["phase"] == "end").count()
    }
}

fn run<F: Future>(f: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    tokio::task::LocalSet::new().block_on(&rt, f)
}

fn var(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("환경 변수 {k}가 필요합니다"))
}

fn tool(name: &str, args: Value) -> Turn {
    Turn { calls: vec![ToolCall { id: name.into(), name: name.into(), args }], ..Default::default() }
}

/// 호스트 키 확인을 거쳐 접속한다.
async fn ssh(e: &Env) -> Value {
    let item = e.ok("save_connection", json!([{
        "name": "wsl", "host": "127.0.0.1", "port": var("NINETERM_LIVE_SSH_PORT"), "username": var("NINETERM_LIVE_USER"),
        "auth": "key", "keyPath": var("NINETERM_LIVE_KEY"),
    }])).await["item"].clone();
    let (b, id) = (e.b.clone(), item["id"].clone());
    let job = tokio::task::spawn_local(async move { b.call("connect", vec![id, json!({"cols": 100, "rows": 30})]).await });
    e.until("호스트 키 확인", || !e.events("hostKeyConfirm").is_empty()).await;
    e.call("answer_host_key", json!([e.events("hostKeyConfirm")[0]["requestId"], true])).await;
    let r = job.await.unwrap();
    assert_eq!(r["ok"], true, "{r}");
    e.until("완료 표시", || e.events("marks").iter().any(|m| m["state"] == "active")).await;
    r["sid"].clone()
}

#[test]
#[ignore = "로컬 sshd가 필요함"]
fn live_ssh_terminal_ai_and_files() {
    run(async {
        let e = Env::new();
        let sid = ssh(&e).await;
        // 명령별 종료 코드, 한글, 창 크기
        assert_eq!(e.run(&sid, "echo 한글출력").await, 0);
        assert!(e.text().contains("한글출력"));
        assert_eq!(e.run(&sid, "false").await, 1);
        assert_eq!(e.run(&sid, "(exit 7)").await, 7);
        e.call("resize", json!([sid, 132, 43])).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        e.run(&sid, "stty size").await;
        assert!(e.text().contains("43 132"), "{}", e.text());

        // 많은 출력: 화면이 처리한 만큼만 받는다(흐름 조절)
        const SEQ: usize = 25_888_896; // seq 1..3000000 (줄 끝 CR LF)
        let before = e.screen.total.get();
        e.call("ack", json!([sid, e.screen.pending.take()])).await;
        e.call("send_input", json!([sid, "seq 1 3000000\r"])).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(e.screen.pending.get() < 3 * 1024 * 1024, "읽기를 멈춰야 한다: {}", e.screen.pending.get());
        let n = e.done();
        for _ in 0..6000 {
            e.call("ack", json!([sid, e.screen.pending.take()])).await;
            if e.done() > n && e.screen.total.get() - before >= SEQ {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(e.screen.total.get() - before >= SEQ && e.text().contains("\n3000000\r"), "{}", e.screen.total.get());
        e.call("ack", json!([sid, e.screen.pending.take()])).await;

        // 전체 화면 프로그램
        e.call("send_input", json!([sid, "vim -u NONE /tmp/nt-none\r"])).await;
        e.until("vim", || e.text().contains("\x1b[?1049h")).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(e.call("ai_start", json!([sid, "x"])).await["ok"] == false);
        e.call("send_input", json!([sid, ":q!\r"])).await;
        e.until("vim 종료", || e.text().contains("\x1b[?1049l")).await;
        tokio::time::sleep(Duration::from_millis(300)).await;

        // AI: 제안 → 승인 → 실행 → 결과, 그리고 SFTP 다운로드·수정·업로드
        e.ok("save_ai_settings", json!([{"provider": "ollama", "model": "fake"}])).await;
        e.ok("ai_consent", json!(["ollama"])).await;
        e.run(&sid, "mkdir -p /tmp/nt-live && printf 'port=80\\n' > /tmp/nt-live/a.conf && chmod 640 /tmp/nt-live/a.conf").await;
        e.script.turns.borrow_mut().extend([
            tool("propose_command", json!({"command": "df -h /", "reason": "용량", "risk": "low"})),
            tool("wait_result", json!({"timeout_sec": 10})),
            tool("download_file", json!({"remote_path": "/tmp/nt-live/a.conf", "reason": "수정"})),
            tool("edit_file", json!({"path": "a.conf", "old_text": "80", "new_text": "8080"})),
            tool("upload_file", json!({"local_path": "a.conf", "remote_path": "/tmp/nt-live/a.conf", "reason": "반영"})),
        ]);
        let shown = e.text().len();
        e.ok("ai_start", json!([sid, "디스크와 설정"])).await;
        for i in 1..=3 {
            e.until("제안", || e.ai("proposal").len() == i).await;
            let p = e.ai("proposal")[i - 1].clone();
            tokio::time::sleep(Duration::from_millis(700)).await;
            assert!(i > 1 || e.text().len() == shown, "승인 전에는 서버로 아무것도 보내지 않는다");
            e.ok("ai_approve", json!([sid, p["id"]])).await;
        }
        e.until("작업 끝", || e.ai("busy").iter().any(|b| b["on"] == false)).await;
        let last = e.script.last.borrow().clone();
        assert!(last.contains("Mounted on") && last.contains("종료 코드: 0"), "{last}");
        let r: Vec<Value> = e.ai("transferResult").iter().map(|r| r["status"].clone()).collect();
        assert_eq!(r, ["done", "done"], "{:?}", e.ai("transferStep"));
        e.run(&sid, "cat /tmp/nt-live/a.conf; stat -c %a /tmp/nt-live/a.conf; ls /tmp/nt-live; cat /tmp/nt-live/*bak*").await;
        let t = e.text();
        assert!(t.contains("port=8080") && t.contains("640") && t.contains("a.conf.nineterm-bak-"), "{t}");

        // 파일 탭: 큰 파일 왕복, 목록, 삭제
        let big: Vec<u8> = (0..20_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        let f = e.dir.path().join("큰 파일.bin");
        std::fs::write(&f, &big).unwrap();
        e.ok("user_upload", json!([sid, f, "/tmp/nt-live/큰 파일.bin"])).await;
        e.until("업로드", || e.ai("transferResult").len() == 3).await;
        let back = e.dir.path().join("back");
        std::fs::create_dir(&back).unwrap();
        e.ok("user_download", json!([sid, "/tmp/nt-live/큰 파일.bin", back])).await;
        e.until("다운로드", || e.ai("transferResult").len() == 4).await;
        assert!(e.ai("transferResult").iter().all(|r| r["status"] == "done"), "{:?}", e.ai("transferResult"));
        assert!(std::fs::read(back.join("큰 파일.bin")).unwrap() == big, "내용이 같아야 한다");
        let l = e.ok("remote_list", json!([sid, "/tmp/nt-live"])).await;
        let names: Vec<&str> = l["entries"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"큰 파일.bin"), "{names:?}");
        let all: Vec<String> = names.iter().map(|n| format!("/tmp/nt-live/{n}")).collect();
        assert_eq!(e.ok("user_delete_remote", json!([sid, all])).await["done"], all.len());
        assert_eq!(e.ok("remote_list", json!([sid, "/tmp/nt-live"])).await["entries"], json!([]));
        e.run(&sid, "rmdir /tmp/nt-live").await;

        // 파일 탭의 오른쪽 클릭 메뉴: 만들기, 이름 바꾸기, 권한, 보기, 폴더째 훑고 지우기
        let op = async |v: Value| e.call("user_file_op", json!([sid, "remote", v])).await["ok"] == true;
        assert!(op(json!({"op": "mkdir", "path": "/tmp/nt-live"})).await && op(json!({"op": "mkdir", "path": "/tmp/nt-live/하위"})).await);
        assert!(!op(json!({"op": "mkdir", "path": "/tmp/nt-live"})).await);
        assert!(op(json!({"op": "mkdir", "path": "/tmp/nt-live", "existOk": true})).await);
        assert!(op(json!({"op": "mkfile", "path": "/tmp/nt-live/하위/a"})).await && op(json!({"op": "mkfile", "path": "/tmp/nt-live/b"})).await);
        assert!(!op(json!({"op": "mkfile", "path": "/tmp/nt-live/b"})).await);
        assert!(!op(json!({"op": "rename", "path": "/tmp/nt-live/b", "name": "하위"})).await);
        assert!(op(json!({"op": "rename", "path": "/tmp/nt-live/b", "name": "새 이름"})).await);
        assert!(op(json!({"op": "rename", "path": "/tmp/nt-live/하위", "name": "sub"})).await);
        assert!(op(json!({"op": "chmod", "paths": ["/tmp/nt-live/새 이름", "/tmp/nt-live/sub"], "mode": 0o750})).await);
        e.run(&sid, "stat -c '%a %n' /tmp/nt-live/* && printf 'v1\\nv2' > /tmp/nt-live/sub/a && ln -s /etc /tmp/nt-live/etc && mkfifo /tmp/nt-live/pipe").await;
        assert!(e.text().contains("750 /tmp/nt-live/sub") && e.text().contains("750 /tmp/nt-live/새 이름"), "{}", e.text());
        assert_eq!(e.ok("user_view", json!([sid, "remote", "/tmp/nt-live/sub/a"])).await["rows"], json!(["v1", "v2"]));
        assert_eq!(e.call("user_view", json!([sid, "remote", "/tmp/nt-live/pipe"])).await["ok"], false);
        // 소유자·그룹 이름
        let l = e.ok("remote_list", json!([sid, "/tmp/nt-live"])).await;
        let own = l["entries"].as_array().unwrap().iter().find(|x| x["name"] == "새 이름").unwrap().clone();
        assert_eq!(own["owner"], json!(var("NINETERM_LIVE_USER")), "{own}");
        assert!(!own["group"].as_str().unwrap().is_empty(), "{own}");
        // 서버에서 보기: Enter를 누르기 전에는 실행되지 않는다
        e.run(&sid, "printf 'less-ok\\n' > \"/tmp/nt-live/sub/it's \\$(id) 가\"").await;
        let (n, alt) = (e.done(), e.text().matches("\x1b[?1049h").count());
        e.ok("user_less", json!([sid, "/tmp/nt-live/sub/it's $(id) 가"])).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(e.done() == n && e.text().matches("\x1b[?1049h").count() == alt, "Enter 전에 실행되면 안 된다");
        e.call("send_input", json!([sid, "\r"])).await;
        e.until("less", || e.text().matches("\x1b[?1049h").count() > alt && e.text().contains("less-ok")).await;
        e.call("send_input", json!([sid, "q"])).await;
        e.until("less 종료", || e.done() > n).await;
        e.run(&sid, "rm /tmp/nt-live/sub/it*").await;
        let t = e.ok("user_tree", json!([sid, "remote", ["/tmp/nt-live"]])).await;
        let list = |k: &str| t[k].as_array().unwrap().iter().map(|x| x["path"].clone()).collect::<Vec<_>>();
        assert_eq!((list("files").len(), list("dirs").len()), (4, 2), "{t}");
        let r = e.call("user_delete_remote", json!([sid, [], ["/tmp/nt-live"]])).await;
        assert_eq!(r["failed"], 1, "비어 있지 않은 폴더는 지워지지 않는다: {r}");
        assert_eq!(e.ok("user_delete_remote", json!([sid, list("files"), list("dirs")])).await["done"], 6);
        assert_eq!(e.run(&sid, "test ! -e /tmp/nt-live && test -e /etc/passwd").await, 0);

        e.call("disconnect", json!([sid])).await;
        assert_eq!(e.events("closed").len(), 1);
        // 같은 호스트 키면 다시 묻지 않는다
        let id = e.ok("list_connections", json!([])).await["items"][0]["id"].clone();
        let r = e.ok("connect", json!([id, {}])).await;
        assert_eq!(e.events("hostKeyConfirm").len(), 1);
        e.call("disconnect", json!([r["sid"]])).await;
    });
}

/// 실행한 명령이 질문하면 AI에 바로 알리고, 승인한 답과 사용자가 친 암호가 프로그램에 전달되어 작업이 이어진다.
#[test]
#[ignore = "로컬 sshd가 필요함"]
fn live_program_waits_for_input() {
    run(async {
        let e = Env::new();
        let sid = ssh(&e).await;
        e.ok("save_ai_settings", json!([{"provider": "ollama", "model": "fake"}])).await;
        e.ok("ai_consent", json!(["ollama"])).await;
        let cmd = "read -p '(R)etry/(C)ancel: ' a; read -s -p 'Password: ' b; echo; echo got-$a-${#b}; (exit 3)";
        e.script.turns.borrow_mut().extend([
            tool("propose_command", json!({"command": cmd, "reason": "확인", "risk": "low"})),
            tool("wait_result", json!({"timeout_sec": 600})),
            tool("propose_input", json!({"input": "C", "reason": "취소", "risk": "low"})),
            tool("wait_result", json!({"timeout_sec": 1})),
        ]);
        e.ok("ai_start", json!([sid, "보기"])).await;
        for i in 1..=2 {
            e.until("제안", || e.ai("proposal").len() == i).await;
            tokio::time::sleep(Duration::from_millis(700)).await;
            e.ok("ai_approve", json!([sid, e.ai("proposal")[i - 1]["id"]])).await;
        }
        e.until("암호 대기", || e.events("inputwait").last().is_some_and(|w| w["on"] == true && w["secret"] == true)).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        for k in ["h", "unter", "2", "\r"] {
            e.call("send_input", json!([sid, k])).await;
        }
        e.until("작업 끝", || e.ai("busy").iter().any(|b| b["on"] == false)).await;
        let last = e.script.last.borrow().clone();
        assert!(last.contains("got-C-7") && last.contains("종료 코드: 3") && !last.contains("hunter2"), "{last}");
        assert!(e.ai("notice").is_empty(), "{:?}", e.ai("notice"));
        e.call("disconnect", json!([sid])).await;
    });
}

#[test]
#[ignore = "로컬 telnetd가 필요함"]
fn live_telnet() {
    run(async {
        let e = Env::new();
        let item = e.ok("save_connection", json!([{
            "name": "tel", "protocol": "telnet", "host": "127.0.0.1", "port": var("NINETERM_LIVE_TELNET_PORT"), "username": "",
        }])).await["item"].clone();
        let r = e.ok("connect", json!([item["id"], {"cols": 91, "rows": 27}])).await;
        assert!(r["telnetWarning"].is_string() && r["transfer"] == false);
        let sid = r["sid"].clone();
        e.until("완료 표시", || e.events("marks").iter().any(|m| m["state"] == "active")).await;
        assert_eq!(e.run(&sid, "echo 한글").await, 0);
        assert_eq!(e.run(&sid, "false").await, 1);
        e.run(&sid, "stty size").await;
        assert!(e.text().contains("27 91"), "창 크기 협상: {}", e.text());
        // 페이저에서 멈추면 끝난 것으로 보지 않고 사용자에게 넘긴다
        e.ok("save_ai_settings", json!([{"provider": "ollama", "model": "fake"}])).await;
        e.ok("ai_consent", json!(["ollama"])).await;
        e.script.turns.borrow_mut().extend([
            tool("propose_command", json!({"command": "more /etc/services", "reason": "확인", "risk": "low"})),
            tool("wait_result", json!({"timeout_sec": 10})),
        ]);
        e.ok("ai_start", json!([sid, "보기"])).await;
        e.until("제안", || !e.ai("proposal").is_empty()).await;
        tokio::time::sleep(Duration::from_millis(700)).await;
        e.ok("ai_approve", json!([sid, e.ai("proposal")[0]["id"]])).await;
        e.until("작업 끝", || e.ai("busy").iter().any(|b| b["on"] == false)).await;
        assert_eq!(e.ai("result").last().unwrap()["status"], "pager");
        e.call("send_input", json!([sid, "q"])).await;
        e.call("disconnect", json!([sid])).await;
    });
}
