//! SSH: 호스트 키 확인·변경 감지, 비밀번호·키 인증, PTY 입출력. 같은 프로세스의 russh 서버로 확인한다.

use std::collections::HashMap;

use russh::keys::ssh_key::LineEnding;
use russh::server::{self, Auth, Msg, Session as SrvSession};
use russh::{Channel, ChannelId, MethodSet, Pty};
use tokio::net::TcpListener;

use super::*;
use crate::session::manager::{Session, SessionManager};
use crate::testing::{run_real, wait_for, FakeSink};

const USER: &str = "tester";
const PW: &str = "test-pw-1";

fn gen_key(a: Algorithm) -> PrivateKey {
    PrivateKey::random(&mut rand::rng(), a).unwrap()
}

#[derive(Default)]
struct State {
    passwords: Vec<String>,
    pubkeys: usize,
    authorized: Option<PublicKey>,
    kbdint: bool,
    /// 첫 인증을 통과한 뒤 일회용 코드를 더 묻는다
    otp: bool,
    codes: Vec<String>,
    direct: Vec<(String, u32)>,
    received: Vec<u8>,
    sizes: Vec<(u32, u32)>,
    out: Option<(server::Handle, ChannelId)>,
}

#[derive(Clone)]
struct Srv(Arc<Mutex<State>>, Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>, bool);

fn reject() -> Auth {
    Auth::Reject { proceed_with_methods: None, partial_success: false }
}

impl Srv {
    fn check(&mut self, user: &str, pw: &str) -> Auth {
        self.0.lock().unwrap().passwords.push(pw.into());
        if user == USER && pw == PW { self.first_ok() } else { reject() }
    }
    fn first_ok(&mut self) -> Auth {
        if !self.0.lock().unwrap().otp {
            return Auth::Accept;
        }
        self.2 = true;
        Auth::Reject { proceed_with_methods: Some(MethodSet::from(&[MethodKind::KeyboardInteractive][..])), partial_success: true }
    }
}

impl server::Handler for Srv {
    type Error = russh::Error;
    async fn auth_password(&mut self, user: &str, pw: &str) -> Result<Auth, Self::Error> {
        Ok(self.check(user, pw))
    }
    async fn auth_publickey(&mut self, _: &str, key: server::VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let ok = {
            let mut s = self.0.lock().unwrap();
            s.pubkeys += 1;
            s.authorized.as_ref().is_some_and(|k| same_key(k, key.public_key))
        };
        Ok(if ok { self.first_ok() } else { reject() })
    }
    async fn auth_keyboard_interactive<'a>(
        &'a mut self, user: &str, _: &str, response: Option<server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        if self.2 {
            return Ok(match response.and_then(|mut r| r.next()) {
                None => Auth::Partial {
                    name: "2FA".into(), instructions: "Use your app".into(), prompts: vec![("Verification code: ".into(), true)].into(),
                },
                Some(b) => {
                    self.0.lock().unwrap().codes.push(String::from_utf8_lossy(&b).into());
                    if &b[..] == b"123456" { Auth::Accept } else { reject() }
                }
            });
        }
        if !self.0.lock().unwrap().kbdint {
            return Ok(reject());
        }
        match response.and_then(|mut r| r.next()) {
            None => Ok(Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![("Password: ".into(), false)].into(),
            }),
            Some(b) => Ok(self.check(user, &String::from_utf8_lossy(&b))),
        }
    }
    async fn channel_open_session(
        &mut self, ch: Channel<Msg>, reply: server::ChannelOpenHandle, _: &mut SrvSession,
    ) -> Result<(), Self::Error> {
        self.1.lock().unwrap().insert(ch.id(), ch);
        reply.accept().await;
        Ok(())
    }
    async fn channel_open_direct_tcpip(
        &mut self, ch: Channel<Msg>, host: &str, port: u32, _: &str, _: u32, reply: server::ChannelOpenHandle, _: &mut SrvSession,
    ) -> Result<(), Self::Error> {
        self.0.lock().unwrap().direct.push((host.into(), port));
        let Ok(mut s) = tokio::net::TcpStream::connect(("127.0.0.1", port as u16)).await else { return Ok(()) };
        reply.accept().await;
        tokio::spawn(async move { drop(tokio::io::copy_bidirectional(&mut s, &mut ch.into_stream()).await) });
        Ok(())
    }
    async fn tcpip_forward(&mut self, addr: &str, port: &mut u32, _: &mut SrvSession) -> Result<bool, Self::Error> {
        assert_eq!(addr, "localhost", "서버에서도 바깥에는 열지 않는다");
        Ok(*port != 1)
    }
    async fn cancel_tcpip_forward(&mut self, _: &str, _: u32, _: &mut SrvSession) -> Result<bool, Self::Error> {
        Ok(true)
    }
    async fn pty_request(
        &mut self, ch: ChannelId, term: &str, c: u32, r: u32, _: u32, _: u32, _: &[(Pty, u32)], s: &mut SrvSession,
    ) -> Result<(), Self::Error> {
        assert_eq!(term, "xterm-256color");
        self.0.lock().unwrap().sizes.push((c, r));
        s.channel_success(ch)
    }
    async fn window_change_request(
        &mut self, _: ChannelId, c: u32, r: u32, _: u32, _: u32, _: &mut SrvSession,
    ) -> Result<(), Self::Error> {
        self.0.lock().unwrap().sizes.push((c, r));
        Ok(())
    }
    async fn shell_request(&mut self, ch: ChannelId, s: &mut SrvSession) -> Result<(), Self::Error> {
        self.0.lock().unwrap().out = Some((s.handle(), ch));
        s.channel_success(ch)?;
        s.data(ch, "WELCOME\r\n".as_bytes().to_vec())
    }
    async fn data(&mut self, ch: ChannelId, data: &[u8], s: &mut SrvSession) -> Result<(), Self::Error> {
        if !self.1.lock().unwrap().contains_key(&ch) {
            return Ok(()); // 터널 채널은 스트림으로 따로 다룬다
        }
        self.0.lock().unwrap().received.extend(data);
        if data == b"\x04" {
            s.exit_status_request(ch, 0)?;
            s.eof(ch)?;
            return s.close(ch);
        }
        s.data(ch, [b"ECHO:", data].concat())
    }
}

struct Server {
    port: u16,
    key: PublicKey,
    st: Arc<Mutex<State>>,
    task: tokio::task::JoinHandle<()>,
}

impl Server {
    async fn start(key: PrivateKey, port: u16) -> Self {
        let l = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        let port = l.local_addr().unwrap().port();
        let st = Arc::new(Mutex::new(State::default()));
        let (public, s2) = (key.public_key().clone(), st.clone());
        let mut cfg = server::Config::default();
        cfg.keys = vec![key];
        cfg.auth_rejection_time = Duration::ZERO;
        cfg.methods = MethodSet::server_supported();
        let cfg = Arc::new(cfg);
        let task = tokio::task::spawn_local(async move {
            while let Ok((s, _)) = l.accept().await {
                let (cfg, h) = (cfg.clone(), Srv(s2.clone(), Default::default(), false));
                tokio::spawn(async move {
                    if let Ok(r) = server::run_stream(cfg, s, h).await {
                        let _ = r.await;
                    }
                });
            }
        });
        Server { port, key: public, st, task }
    }
    async fn ed25519() -> Self {
        Self::start(gen_key(Algorithm::Ed25519), 0).await
    }
    fn passwords(&self) -> Vec<String> {
        self.st.lock().unwrap().passwords.clone()
    }
    async fn stop(self) -> u16 {
        self.task.abort();
        let _ = self.task.await;
        self.port
    }
}

struct Fix {
    _dir: tempfile::TempDir,
    store: HostKeyStore,
    asked: Rc<RefCell<Vec<HostKeyInfo>>>,
    sink: Rc<FakeSink>,
    m: Rc<SessionManager>,
}

fn fix() -> Fix {
    let dir = tempfile::tempdir().unwrap();
    let store = HostKeyStore::new(&dir.path().join("known_hosts"));
    let sink = Rc::new(FakeSink::default());
    Fix { _dir: dir, store, asked: Default::default(), m: SessionManager::new(sink.clone()), sink }
}

fn params(port: u16) -> SshParams {
    SshParams {
        host: "127.0.0.1".into(), port, username: USER.into(), password: Some(PW.into()), connect_timeout: 10.0,
        ..Default::default()
    }
}

impl Fix {
    fn transport(&self, p: SshParams, answer: bool) -> Rc<SshTransport> {
        let asked = self.asked.clone();
        let confirm = move |i| {
            asked.borrow_mut().push(i);
            async move { answer }
        };
        SshTransport::new(p, self.store.clone(), confirm, 100, 30)
    }
    async fn open(&self, p: SshParams, answer: bool) -> Result<Rc<Session>, ConnectError> {
        self.m.open_session(self.transport(p, answer), "t", "utf-8", false).await
    }
}

#[test]
fn first_connect_asks_and_stores_then_never_asks() {
    run_real(async {
        let (srv, f) = (Server::ed25519().await, fix());
        f.open(params(srv.port), true).await.unwrap();
        {
            let a = f.asked.borrow();
            assert!(a.len() == 1 && a[0].fingerprint == fingerprint(&srv.key) && a[0].algorithm == "ssh-ed25519");
            assert!(a[0].fingerprint.starts_with("SHA256:"));
        }
        assert!(same_key(&f.store.lookup("127.0.0.1", srv.port).unwrap()[0], &srv.key));
        wait_for("서버 응답", || f.sink.text().contains("WELCOME")).await;
        assert_eq!(srv.st.lock().unwrap().sizes[0], (100, 30));
        f.m.close_all().await;
        f.open(params(srv.port), false).await.unwrap();
        assert_eq!(f.asked.borrow().len(), 1);
        f.m.close_all().await;
    });
}

#[test]
fn rejecting_host_key_aborts_before_auth() {
    run_real(async {
        let (srv, f) = (Server::ed25519().await, fix());
        assert!(matches!(f.open(params(srv.port), false).await, Err(ConnectError::HostKeyRejected)));
        assert!(f.store.lookup("127.0.0.1", srv.port).unwrap().is_empty() && srv.passwords().is_empty());
    });
}

#[test]
fn changed_host_key_blocks_without_sending_password() {
    for other in [Algorithm::Ed25519, Algorithm::Ecdsa { curve: russh::keys::EcdsaCurve::NistP256 }] {
        run_real(async {
            let (srv, f) = (Server::ed25519().await, fix());
            f.open(params(srv.port), true).await.unwrap();
            f.m.close_all().await;
            let old = fingerprint(&srv.key);
            let port = srv.stop().await;
            let bad = Server::start(gen_key(other), port).await;
            let Err(ConnectError::HostKeyChanged { info, .. }) = f.open(params(port), true).await else {
                panic!("막아야 한다")
            };
            assert_eq!(f.asked.borrow().len(), 1, "키가 바뀌면 신뢰 여부를 묻지 않고 막는다");
            assert!(bad.passwords().is_empty());
            assert_eq!((info.fingerprint, info.known_fingerprints), (fingerprint(&bad.key), vec![old.clone()]));
            assert_eq!(fingerprint(&f.store.lookup("127.0.0.1", port).unwrap()[0]), old, "저장된 키는 그대로");
        });
    }
}

#[test]
fn password_and_keyboard_interactive() {
    run_real(async {
        let (srv, f) = (Server::ed25519().await, fix());
        let mut p = params(srv.port);
        p.password = Some("WRONG-SECRET-123".into());
        assert!(!format!("{p:?}").contains("WRONG"));
        let e = f.open(p, true).await.err().unwrap();
        assert!(matches!(e, ConnectError::AuthFailed) && !format!("{e} {e:?}").contains("WRONG"));
        srv.st.lock().unwrap().kbdint = true;
        srv.st.lock().unwrap().passwords.clear();
        let t = f.transport(params(srv.port), true);
        f.m.open_session(t.clone(), "t", "utf-8", false).await.unwrap();
        assert_eq!(srv.passwords(), [PW], "키보드 대화형 인증에서 한 번만 보낸다");
        assert!(t.params.borrow().password.is_none(), "인증 뒤 비밀을 지운다");
        f.m.close_all().await;
    });
}

/// 미리 정한 답을 돌려주는 질문 창. 물어본 것을 기록한다.
fn asker(answer: Option<&str>) -> (Option<AskAuth>, Rc<RefCell<Vec<AuthQuestion>>>) {
    let seen: Rc<RefCell<Vec<AuthQuestion>>> = Default::default();
    let (s, a) = (seen.clone(), answer.map(|x| vec![x.to_string()]));
    let ask: AskAuth = Rc::new(move |q| {
        s.borrow_mut().push(q);
        let a = a.clone();
        Box::pin(async move { a })
    });
    (Some(ask), seen)
}

#[test]
fn one_time_code_after_password_or_key() {
    run_real(async {
        let (srv, f) = (Server::ed25519().await, fix());
        srv.st.lock().unwrap().otp = true;
        for kbdint in [false, true] {
            srv.st.lock().unwrap().kbdint = kbdint;
            srv.st.lock().unwrap().codes.clear();
            let (ask, seen) = asker(Some("123456"));
            f.open(SshParams { ask, ..params(srv.port) }, true).await.unwrap();
            let q = seen.borrow()[0].clone();
            assert_eq!((q.name.as_str(), q.instructions.as_str(), &q.prompts[0]), ("2FA", "Use your app", &("Verification code: ".to_string(), true)));
            assert_eq!((seen.borrow().len(), q.server), (1, format!("{USER}@127.0.0.1")));
            assert_eq!(srv.st.lock().unwrap().codes, ["123456"], "코드 질문에 비밀번호를 보내지 않는다");
            f.m.close_all().await;
        }
        // 틀린 코드, 취소, 물을 수 없는 경우
        let (ask, _) = asker(Some("000000"));
        assert!(matches!(f.open(SshParams { ask, ..params(srv.port) }, true).await, Err(ConnectError::AuthFailed)));
        let (ask, _) = asker(None);
        assert!(matches!(f.open(SshParams { ask, ..params(srv.port) }, true).await, Err(ConnectError::Cancelled)));
        assert!(matches!(f.open(params(srv.port), true).await, Err(ConnectError::AuthFailed)));
        // 키 + 일회용 코드
        let dir = tempfile::tempdir().unwrap();
        let (key, path) = (gen_key(Algorithm::Ed25519), dir.path().join("id"));
        std::fs::write(&path, key.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
        srv.st.lock().unwrap().authorized = Some(key.public_key().clone());
        let (ask, seen) = asker(Some("123456"));
        let p = SshParams { ask, use_key: true, password: None, key_path: path.to_str().map(String::from), ..params(srv.port) };
        f.open(p, true).await.unwrap();
        assert_eq!(seen.borrow().len(), 1);
        f.m.close_all().await;
    });
}

#[test]
fn only_password_prompts_get_the_password() {
    for yes in ["Password: ", "tester@host's password:", "암호: "] {
        assert!(asks_password(yes), "{yes}");
    }
    for no in ["Verification code: ", "One-time password: ", "Password token:", "New password: ", "Enter PASSCODE:", "Passcode or option (1-3): "] {
        assert!(!asks_password(no), "{no}");
    }
}

#[test]
fn jump_host_checks_both_keys_and_reports_which_failed() {
    run_real(async {
        let (jump, srv, f) = (Server::ed25519().await, Server::ed25519().await, fix());
        let via = |pw: &str| SshParams {
            jumps: vec![SshParams { conn_id: 7, name: "gw".into(), password: Some(pw.into()), ..params(jump.port) }],
            ..params(srv.port)
        };
        match f.open(via("bad-SECRET"), true).await {
            Err(ConnectError::Via { conn_id: 7, name, error }) => assert!(name == "gw" && matches!(*error, ConnectError::AuthFailed)),
            r => panic!("{:?}", r.err()),
        }
        assert!(srv.passwords().is_empty(), "점프 호스트에서 실패하면 대상에 접속하지 않는다");
        let s = f.open(via(PW), true).await.unwrap();
        assert_eq!(jump.st.lock().unwrap().direct.last().unwrap(), &("127.0.0.1".to_string(), u32::from(srv.port)));
        assert!(jump.st.lock().unwrap().sizes.is_empty(), "점프 호스트에는 셸을 열지 않는다");
        wait_for("서버 응답", || f.sink.text().contains("WELCOME")).await;
        s.user_input("hi\r", false);
        wait_for("서버 응답", || f.sink.text().contains("ECHO:hi")).await;
        for x in [&jump, &srv] {
            assert!(f.asked.borrow().iter().any(|a| a.fingerprint == fingerprint(&x.key)), "두 서버의 지문을 모두 확인받는다");
        }
        f.m.close_all().await;
        // 대상의 키가 바뀌면 점프 호스트를 거쳐도 막는다
        f.store.forget("127.0.0.1", srv.port).unwrap();
        f.store.add("127.0.0.1", srv.port, gen_key(Algorithm::Ed25519).public_key()).unwrap();
        let sent = srv.passwords().len();
        assert!(matches!(f.open(via(PW), true).await, Err(ConnectError::HostKeyChanged { .. })));
        assert_eq!(srv.passwords().len(), sent);
    });
}

/// 받은 것을 대문자로 돌려주는 서버
async fn upper() -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::task::spawn_local(async move {
        while let Ok((mut s, _)) = l.accept().await {
            tokio::task::spawn_local(async move {
                let mut b = [0u8; 64];
                while let Ok(n @ 1..) = s.read(&mut b).await {
                    let _ = s.write_all(&b[..n].to_ascii_uppercase()).await;
                }
            });
        }
    });
    port
}

#[test]
fn tunnels_local_dynamic_and_remote() {
    use crate::store::ext::TunnelKind as K;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    async fn free() -> u16 {
        TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port()
    }
    async fn talk(s: &mut (impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin), text: &[u8]) -> Vec<u8> {
        s.write_all(text).await.unwrap();
        let mut b = vec![0; text.len()];
        s.read_exact(&mut b).await.unwrap();
        b
    }
    run_real(async {
        let (srv, f, app) = (Server::ed25519().await, fix(), upper().await);
        let t = f.transport(params(srv.port), true);
        let spec = |kind, port| Tunnel { kind, port, host: "app.internal".into(), to_port: app };
        assert!(t.tunnel_start(1, &spec(K::Local, 1)).await.is_err(), "접속 전에는 열 수 없다");
        f.m.open_session(t.clone(), "t", "utf-8", false).await.unwrap();
        wait_for("셸 시작", || srv.st.lock().unwrap().out.is_some()).await;

        let port = free().await;
        t.tunnel_start(1, &spec(K::Local, port)).await.unwrap();
        assert!(t.tunnel_start(2, &spec(K::Local, port)).await.unwrap_err().to_string().contains(&port.to_string()));
        let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        assert_eq!(talk(&mut c, b"abc").await, b"ABC");
        assert_eq!(srv.st.lock().unwrap().direct.last().unwrap(), &("app.internal".to_string(), u32::from(app)), "이름은 서버가 푼다");
        t.tunnel_stop(1).await;
        assert_eq!(c.read(&mut [0; 8]).await.unwrap_or(0), 0, "멈추면 이어져 있던 연결도 끊는다");
        wait_for_refused(port).await;

        let port = free().await;
        t.tunnel_start(3, &spec(K::Dynamic, port)).await.unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        c.write_all(&[5, 1, 0]).await.unwrap();
        let mut r = [0u8; 2];
        c.read_exact(&mut r).await.unwrap();
        assert_eq!(r, [5, 0]);
        let mut req = vec![5, 1, 0, 3, 7];
        req.extend(b"db.test");
        req.extend(app.to_be_bytes());
        c.write_all(&req).await.unwrap();
        let mut r = [0u8; 10];
        c.read_exact(&mut r).await.unwrap();
        assert_eq!(r[..2], [5, 0]);
        assert_eq!(talk(&mut c, b"xyz").await, b"XYZ");
        assert_eq!(srv.st.lock().unwrap().direct.last().unwrap().0, "db.test");

        // 원격: 켠 포트로 온 연결만 받는다
        assert!(t.tunnel_start(4, &spec(K::Remote, 1)).await.is_err(), "서버가 거부");
        let to_pc = Tunnel { host: "127.0.0.1".into(), ..spec(K::Remote, 9000) };
        t.tunnel_start(5, &to_pc).await.unwrap();
        let (h, _) = srv.st.lock().unwrap().out.clone().unwrap();
        assert!(h.channel_open_forwarded_tcpip("localhost", 9001, "x", 1).await.is_err(), "켜지 않은 포트는 거부");
        let mut ch = h.channel_open_forwarded_tcpip("localhost", 9000, "x", 1).await.unwrap().into_stream();
        assert_eq!(talk(&mut ch, b"remote").await, b"REMOTE");
        t.tunnel_stop(5).await;
        assert!(h.channel_open_forwarded_tcpip("localhost", 9000, "x", 1).await.is_err());

        // 연결이 끝나면 내 PC의 포트도 닫힌다
        f.m.close_all().await;
        wait_for_refused(port).await;
    });
}

async fn wait_for_refused(port: u16) {
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err() {
            return;
        }
        crate::testing::sleep(0.02).await;
    }
    panic!("포트가 닫히지 않았다");
}

#[test]
fn key_file_auth() {
    run_real(async {
        let (srv, f) = (Server::ed25519().await, fix());
        let dir = tempfile::tempdir().unwrap();
        let key = gen_key(Algorithm::Ed25519);
        srv.st.lock().unwrap().authorized = Some(key.public_key().clone());
        let enc = key.encrypt(&mut rand::rng(), "kp-secret").unwrap();
        let path = dir.path().join("id_test");
        std::fs::write(&path, enc.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
        let plain = dir.path().join("id_plain");
        std::fs::write(&plain, key.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
        std::fs::write(dir.path().join("junk"), "not a key").unwrap();
        let with = |name: &str, pass: Option<&str>| SshParams {
            use_key: true,
            password: None,
            key_path: Some(dir.path().join(name).to_str().unwrap().into()),
            passphrase: pass.map(String::from),
            ..params(srv.port)
        };
        assert!(matches!(f.open(with("id_test", None), true).await, Err(ConnectError::NeedPassphrase)));
        let e = f.open(with("id_test", Some("wrong")), true).await.err().unwrap();
        assert!(matches!(e, ConnectError::WrongPassphrase), "{e:?}");
        for bad in ["nope", "junk", ""] {
            assert!(matches!(f.open(with(bad, None), true).await, Err(ConnectError::Other(_))), "{bad}");
        }
        f.open(with("id_test", Some("kp-secret")), true).await.unwrap();
        f.open(with("id_plain", None), true).await.unwrap();
        assert!(srv.st.lock().unwrap().pubkeys >= 1 && srv.passwords().is_empty());
        f.m.close_all().await;
        srv.st.lock().unwrap().authorized = None;
        assert!(matches!(f.open(with("id_plain", None), true).await, Err(ConnectError::AuthFailed)));
    });
}

#[test]
fn connection_refused_and_timeout() {
    run_real(async {
        let f = fix();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        // 연결은 받지만 아무 말도 하지 않는 서버
        let p = SshParams { connect_timeout: 0.3, ..params(port) };
        let e = f.open(p, true).await.err().unwrap().to_string();
        assert_eq!(e, "접속 시간이 초과되었습니다.");
        drop(l);
        let e = f.open(params(port), true).await.err().unwrap().to_string();
        assert!(e.starts_with("서버에 접속할 수 없습니다: "), "{e}");
    });
}

#[test]
fn pty_roundtrip_resize_korean_and_exit() {
    run_real(async {
        let (srv, f) = (Server::ed25519().await, fix());
        let s = f.open(params(srv.port), true).await.unwrap();
        wait_for("서버 응답", || f.sink.text().contains("WELCOME")).await;
        s.user_input("echo 한글\r", false);
        wait_for("서버 응답", || f.sink.text().contains("ECHO:echo 한글\r")).await;
        assert_eq!(srv.st.lock().unwrap().received, "echo 한글\r".as_bytes());
        f.m.resize(&s.sid, 132, 43);
        wait_for("서버 응답", || srv.st.lock().unwrap().sizes.contains(&(132, 43))).await;
        let (h, ch) = srv.st.lock().unwrap().out.take().unwrap();
        let raw = "가나다".as_bytes();
        h.data(ch, raw[..4].to_vec()).await.unwrap();
        crate::testing::sleep(0.05).await;
        h.data(ch, raw[4..].to_vec()).await.unwrap();
        wait_for("서버 응답", || f.sink.text().contains("가나다")).await;
        assert!(!f.sink.text().contains('\u{fffd}'));
        s.user_input("\x04", false);
        wait_for("서버 응답", || !f.sink.of_type("closed").is_empty()).await;
        assert_eq!(f.sink.of_type("closed")[0]["reason"], "", "셸이 정상으로 끝났다");
        assert!(f.m.get(&s.sid).is_none());
        // 서버가 갑자기 끊는 경우
        f.open(params(srv.port), true).await.unwrap();
        wait_for("셸 시작", || srv.st.lock().unwrap().out.is_some()).await;
        let (h, _) = srv.st.lock().unwrap().out.take().unwrap();
        h.disconnect(Disconnect::ByApplication, "".into(), "".into()).await.unwrap();
        wait_for("서버 응답", || f.sink.of_type("closed").len() == 2).await;
        assert_eq!(f.sink.of_type("closed")[1]["reason"], lost_msg());
    });
}

#[test]
fn store_file_format() {
    let f = fix();
    let (a, b) = (gen_key(Algorithm::Ed25519), gen_key(Algorithm::Ed25519));
    f.store.add("Example.COM", 22, a.public_key()).unwrap();
    f.store.add("example.com", 2222, b.public_key()).unwrap();
    let text = std::fs::read_to_string(&f.store.path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("example.com ssh-ed25519 ") && lines[1].starts_with("[example.com]:2222 ssh-ed25519 "));
    let get = |h: &str, p| f.store.lookup(h, p).unwrap().iter().map(fingerprint).collect::<Vec<_>>();
    assert_eq!(get("example.com", 22), [fingerprint(a.public_key())]);
    assert_eq!(get("EXAMPLE.com", 2222), [fingerprint(b.public_key())]);
    assert_eq!(get("example.com", 2200), [fingerprint(a.public_key())], "포트 없는 항목으로도 확인한다");
    assert!(get("other.com", 22).is_empty());
    // 목록에서 하나 지우기, 바뀐 키 지우기
    let l = f.store.list().unwrap();
    assert_eq!((l.len(), l[1].0.as_str(), l[0].2.clone()), (2, "[example.com]:2222", fingerprint(a.public_key())));
    assert!(!f.store.remove("nope").unwrap() && f.store.remove(&l[1].3).unwrap());
    assert_eq!(f.store.list().unwrap().len(), 1);
    assert_eq!(f.store.forget("EXAMPLE.com", 2222).unwrap(), 1, "접속할 때 쓰는 항목을 지운다");
    assert!(get("example.com", 22).is_empty());
    std::fs::write(&f.store.path, "example.com ssh-ed25519 broken\n").unwrap();
    assert!(f.store.lookup("example.com", 22).is_err(), "읽을 수 없는 키를 '없음'으로 보지 않는다");
}
