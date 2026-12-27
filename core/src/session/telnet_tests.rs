//! 텔넷: 규약 해석과, 같은 프로세스의 작은 장비 흉내 서버(운영 장비에 접속하지 않는다).

use super::*;
use crate::session::manager::SessionManager;
use crate::testing::{run_real, sleep, wait_for, FakeSink};
use tokio::net::TcpListener;

#[test]
fn negotiation_works_at_any_split() {
    let mut input = vec![IAC, DO, TTYPE, IAC, DO, NAWS, IAC, WILL, ECHO, IAC, DO, 200, IAC, WILL, 86];
    input.extend([IAC, SB, TTYPE, SEND, IAC, SE]);
    input.extend("가\u{ff}".as_bytes());
    input.extend([IAC, IAC, b'x']);
    let mut want: Option<(Vec<u8>, Vec<u8>)> = None;
    for step in 1..=input.len() {
        let mut p = Protocol::new((255, 24));
        let (mut out, mut rep) = (vec![], vec![]);
        for c in input.chunks(step) {
            let (o, r) = p.feed(c);
            out.extend(o);
            rep.extend(r);
        }
        let got = (out, rep);
        assert_eq!(*want.get_or_insert_with(|| got.clone()), got);
    }
    let (out, rep) = want.unwrap();
    assert_eq!(out, ["가\u{ff}".as_bytes(), &[255, b'x']].concat());
    let naws = [IAC, SB, NAWS, 0, IAC, IAC, 0, 24, IAC, SE];
    let ttype = [&[IAC, SB, TTYPE, IS][..], b"xterm-256color", &[IAC, SE]].concat();
    let start = [IAC, WILL, TTYPE, IAC, WILL, NAWS];
    assert_eq!(rep, [&start[..], &naws, &[IAC, DO, ECHO, IAC, WONT, 200, IAC, DONT, 86], &ttype].concat());
}

#[test]
fn repeated_requests_do_not_loop() {
    let mut p = Protocol::new((80, 24));
    assert!(!p.feed(&[IAC, DO, SGA]).1.is_empty());
    assert!(p.feed(&[IAC, DO, SGA, IAC, DONT, 99, IAC, WONT, 99]).1.is_empty());
    assert_eq!(p.feed(&[IAC, DONT, SGA]).1, [IAC, WONT, SGA]);
}

#[test]
fn bare_cr_and_iac_are_encoded() {
    let mut p = Protocol::new((80, 24));
    assert_eq!(p.encode(b"a\rb\r\n\xff\r"), b"a\r\0b\r\n\xff\xff\r\0");
    p.feed(&[IAC, DO, BINARY]);
    assert_eq!(p.encode(b"a\r"), b"a\r");
}

#[test]
fn environ_and_charset() {
    let mut p = Protocol::new((80, 24));
    p.feed(&[IAC, DO, NEW_ENVIRON, IAC, DO, CHARSET]);
    let r = p.feed(&[&[IAC, SB, NEW_ENVIRON, SEND, 0][..], b"TERM", &[IAC, SE]].concat()).1;
    assert_eq!(r, [&[IAC, SB, NEW_ENVIRON, IS, 0][..], b"TERM\x01xterm-256color", &[IAC, SE]].concat());
    let r = p.feed(&[&[IAC, SB, CHARSET, 1][..], b";LATIN1;UTF-8", &[IAC, SE]].concat()).1;
    assert_eq!(r, [&[IAC, SB, CHARSET, 2][..], b"UTF-8", &[IAC, SE]].concat());
    let r = p.feed(&[&[IAC, SB, CHARSET, 1][..], b";LATIN1", &[IAC, SE]].concat()).1;
    assert_eq!(r, [IAC, SB, CHARSET, 3, IAC, SE]);
}

/// 장비 CLI 흉내. 받은 바이트를 모으고, \x04를 받으면 끊는다.
async fn device() -> (u16, Rc<RefCell<Vec<u8>>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let got = Rc::new(RefCell::new(Vec::new()));
    let g = got.clone();
    tokio::task::spawn_local(async move {
        let (mut s, _) = l.accept().await.unwrap();
        s.write_all(&[IAC, DO, NAWS, IAC, WILL, ECHO, IAC, WILL, SGA]).await.unwrap();
        s.write_all(b"\r\nUser Access Verification\r\n\r\nUsername: ").await.unwrap();
        let mut b = [0u8; 1024];
        loop {
            let n = s.read(&mut b).await.unwrap_or(0);
            if n == 0 || b[..n].contains(&4) {
                return;
            }
            g.borrow_mut().extend(&b[..n]);
            if b[..n].ends_with(b"\r\0") {
                s.write_all("\r\n관리자 한글 출력\r\nR1# ".as_bytes()).await.unwrap();
            }
        }
    });
    (port, got)
}

fn has(h: &[u8], n: &[u8]) -> bool {
    h.windows(n.len()).any(|w| w == n)
}

#[test]
fn session_through_manager() {
    run_real(async {
        let (port, got) = device().await;
        let sink = Rc::new(FakeSink::default());
        let m = SessionManager::new(sink.clone());
        let t = TelnetTransport::new(TelnetParams { host: "127.0.0.1".into(), port, connect_timeout: 5.0, keepalive: 0 }, 100, 30);
        assert!(!t.supports_sftp() && t.open_sftp().await.is_err());
        let s = m.open_session(t, "sw-01", "utf-8", false).await.unwrap();
        wait_for("장비 응답", || sink.text().contains("Username:")).await;
        s.user_input("admin\r", false);
        wait_for("장비 응답", || sink.text().contains("R1# ")).await;
        assert!(sink.text().contains("관리자 한글 출력"));
        m.resize(&s.sid, 132, 40);
        wait_for("장비 응답", || has(&got.borrow(), &[IAC, SB, NAWS, 0, 132, 0, 40, IAC, SE])).await;
        assert!(has(&got.borrow(), &[IAC, SB, NAWS, 0, 100, 0, 30, IAC, SE]));
        s.user_input("\x04", false);
        wait_for("장비 응답", || !sink.of_type("closed").is_empty()).await;
        assert_eq!(sink.of_type("closed")[0]["reason"], "연결이 끊어졌습니다.");
        sleep(0.01).await;
        m.close_all().await;
    });
}

#[test]
fn idle_connection_gets_nop() {
    run_real(async {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let t = TelnetTransport::new(TelnetParams { host: "127.0.0.1".into(), port, connect_timeout: 5.0, keepalive: 1 }, 80, 24);
        t.connect().await.unwrap();
        let (mut s, _) = l.accept().await.unwrap();
        let mut b = [0u8; 2];
        s.read_exact(&mut b).await.unwrap();
        assert_eq!(b, [IAC, NOP]);
        // 상대가 보낸 NOP는 화면에 보이지 않는다
        assert_eq!(Protocol::new((80, 24)).feed(&[b'a', IAC, NOP, b'b']), (b"ab".to_vec(), vec![]));
    });
}

#[test]
fn connect_failure_is_user_message() {
    run_real(async {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        let t = TelnetTransport::new(TelnetParams { host: "127.0.0.1".into(), port, connect_timeout: 5.0, keepalive: 0 }, 80, 24);
        let e = t.connect().await.unwrap_err().to_string();
        assert!(e.starts_with("서버에 접속할 수 없습니다: ") && !e.contains("os error"), "{e}");
    });
}
