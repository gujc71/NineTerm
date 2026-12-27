//! 텔넷 Transport.
//!
//! - 텔넷은 암호화되지 않는다. 화면에 항상 경고를 표시한다(bridge/app.js).
//! - 로그인은 사용자가 터미널에서 직접 한다. 앱은 텔넷 비밀번호를 저장하거나 대신 입력하지 않는다.
//! - 파일 전송(SFTP)은 제공하지 않는다(supports_sftp가 false).
//! - 바이트 단위로 주고받는다. 문자 디코딩은 manager.rs의 증분 디코더가 한다.
//! - IAC(0xFF) 이스케이프와 NVT의 CR 처리(CR → CR NUL)는 텔넷 규약의 틀일 뿐 보내는 문자열은 같다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;

use crate::lang::tr;
use super::base::{ClosedCallback, ConnectError, OutputCallback, Transport};
use super::ssh::os_error;

const READ_SIZE: usize = 16 * 1024;
const TERM_TYPE: &str = "xterm-256color";
/// 옵션 협상 묶음의 최대 길이. 넘는 부분은 버린다
const MAX_SB: usize = 4096;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const NOP: u8 = 241;
const SE: u8 = 240;

const BINARY: u8 = 0;
const ECHO: u8 = 1;
const SGA: u8 = 3;
const TTYPE: u8 = 24;
const NAWS: u8 = 31;
const TSPEED: u8 = 32;
const XDISPLOC: u8 = 35;
const NEW_ENVIRON: u8 = 39;
const CHARSET: u8 = 42;

const IS: u8 = 0;
const SEND: u8 = 1;

enum St {
    Data,
    Iac,
    Opt(u8),
    Sub,
    SubIac,
}

/// 텔넷 규약 해석기. 받은 바이트에서 데이터만 골라내고, 보낼 협상 응답을 만든다.
pub struct Protocol {
    st: St,
    sb: Vec<u8>,
    /// 내가 켠 옵션(WILL), 상대가 켠 옵션(DO)
    local: HashMap<u8, bool>,
    remote: HashMap<u8, bool>,
    size: (u16, u16),
}

fn escape(data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(data.len() + 4);
    for &b in data {
        v.push(b);
        if b == IAC {
            v.push(IAC);
        }
    }
    v
}

fn sub(opt: u8, body: &[u8]) -> Vec<u8> {
    [&[IAC, SB, opt][..], &escape(body), &[IAC, SE]].concat()
}

impl Protocol {
    pub fn new(size: (u16, u16)) -> Self {
        Protocol { st: St::Data, sb: vec![], local: HashMap::new(), remote: HashMap::new(), size }
    }

    fn on(m: &HashMap<u8, bool>, opt: u8) -> bool {
        m.get(&opt) == Some(&true)
    }

    fn naws(&self) -> Vec<u8> {
        let (c, r) = self.size;
        sub(NAWS, &[c.to_be_bytes(), r.to_be_bytes()].concat())
    }

    /// 창 크기가 바뀌었다. 상대가 NAWS를 켰으면 알릴 바이트를 돌려준다.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Option<Vec<u8>> {
        self.size = (cols, rows);
        Self::on(&self.local, NAWS).then(|| self.naws())
    }

    /// 사용자·승인된 명령의 바이트를 텔넷 규약에 맞게 감싼다.
    pub fn encode(&self, data: &[u8]) -> Vec<u8> {
        let mut out = escape(data);
        if !Self::on(&self.local, BINARY) {
            // NVT: 줄바꿈 없는 CR은 CR NUL로 보낸다
            let mut v = Vec::with_capacity(out.len() + 4);
            for (i, &b) in out.iter().enumerate() {
                v.push(b);
                if b == b'\r' && out.get(i + 1) != Some(&b'\n') {
                    v.push(0);
                }
            }
            out = v;
        }
        out
    }

    /// 받은 바이트를 (화면에 보일 데이터, 보낼 응답)으로 나눈다. 묶음이 어디서 나뉘어도 된다.
    pub fn feed(&mut self, data: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let (mut out, mut reply) = (Vec::with_capacity(data.len()), Vec::new());
        for &b in data {
            match self.st {
                St::Data if b == IAC => self.st = St::Iac,
                St::Data => out.push(b),
                St::Iac => {
                    self.st = match b {
                        IAC => {
                            out.push(IAC);
                            St::Data
                        }
                        WILL | WONT | DO | DONT => St::Opt(b),
                        SB => {
                            self.sb.clear();
                            St::Sub
                        }
                        _ => St::Data, // NOP, GA, AYT 등
                    }
                }
                St::Opt(cmd) => {
                    self.st = St::Data;
                    self.option(cmd, b, &mut reply);
                }
                St::Sub if b == IAC => self.st = St::SubIac,
                St::Sub => self.push_sb(b),
                St::SubIac => {
                    self.st = St::Sub;
                    if b == IAC {
                        self.push_sb(b);
                    } else {
                        self.st = St::Data;
                        if b == SE {
                            self.subnegotiation(&mut reply);
                        }
                    }
                }
            }
        }
        (out, reply)
    }

    fn push_sb(&mut self, b: u8) {
        if self.sb.len() < MAX_SB {
            self.sb.push(b);
        }
    }

    fn option(&mut self, cmd: u8, opt: u8, reply: &mut Vec<u8>) {
        let (map, want, yes, no, ok) = match cmd {
            DO | DONT => {
                let known = [BINARY, SGA, TTYPE, NAWS, TSPEED, XDISPLOC, NEW_ENVIRON, CHARSET].contains(&opt);
                (&mut self.local, cmd == DO, WILL, WONT, known)
            }
            _ => (&mut self.remote, cmd == WILL, DO, DONT, [BINARY, ECHO, SGA, CHARSET].contains(&opt)),
        };
        let new = want && ok;
        // 상태가 그대로면 답하지 않는다(서로 끝없이 되묻는 일을 막는다)
        if map.get(&opt) == Some(&new) || (!want && !map.contains_key(&opt)) {
            return;
        }
        map.insert(opt, new);
        reply.extend([IAC, if new { yes } else { no }, opt]);
        if cmd == DO && new && opt == NAWS {
            reply.extend(self.naws());
        }
    }

    fn subnegotiation(&mut self, reply: &mut Vec<u8>) {
        let sb = std::mem::take(&mut self.sb);
        let (Some(&opt), kind) = (sb.first(), sb.get(1).copied()) else { return };
        if !Self::on(&self.local, opt) && !(opt == CHARSET && Self::on(&self.remote, opt)) {
            return;
        }
        let is = |s: &str| [&[IS][..], s.as_bytes()].concat();
        match (opt, kind) {
            (TTYPE, Some(SEND)) => reply.extend(sub(TTYPE, &is(TERM_TYPE))),
            (TSPEED, Some(SEND)) => reply.extend(sub(TSPEED, &is("38400,38400"))),
            (XDISPLOC, Some(SEND)) => reply.extend(sub(XDISPLOC, &is(""))),
            (NEW_ENVIRON, Some(SEND)) => {
                let (cols, rows) = (self.size.0.to_string(), self.size.1.to_string());
                let vars = [("TERM", TERM_TYPE), ("LANG", "C"), ("COLUMNS", &cols), ("LINES", &rows), ("COLORTERM", "truecolor")];
                // 요청한 이름만 답한다. 이름 없이 요청하면 모두 답한다
                let asked: Vec<&[u8]> = sb[2..].split(|b| *b == 0 || *b == 3).filter(|n| !n.is_empty()).collect();
                let mut body = vec![IS];
                for (k, v) in vars {
                    if asked.is_empty() || asked.contains(&k.as_bytes()) {
                        body.push(0); // VAR
                        body.extend(k.as_bytes());
                        body.push(1); // VALUE
                        body.extend(v.as_bytes());
                    }
                }
                reply.extend(sub(NEW_ENVIRON, &body));
            }
            (CHARSET, Some(1)) => {
                // REQUEST <구분자> 이름...: UTF-8이 있으면 받아들이고, 없으면 거절한다
                let Some(&sep) = sb.get(2) else { return };
                let utf8 = sb[3..].split(|b| *b == sep).find(|n| {
                    let n = String::from_utf8_lossy(n).to_uppercase();
                    n == "UTF-8" || n == "UTF8"
                });
                reply.extend(match utf8 {
                    Some(n) => sub(CHARSET, &[&[2][..], n].concat()),
                    None => sub(CHARSET, &[3]),
                });
            }
            _ => {}
        }
    }
}

pub struct TelnetParams {
    pub host: String,
    pub port: u16,
    pub connect_timeout: f64,
    /// 이만큼 보낸 것이 없으면 NOP를 보내 연결을 유지한다(초). 0이면 보내지 않는다
    pub keepalive: u32,
}

pub struct TelnetTransport {
    params: TelnetParams,
    proto: RefCell<Protocol>,
    callbacks: RefCell<Option<(OutputCallback, ClosedCallback)>>,
    tx: RefCell<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    reader: RefCell<Option<AbortHandle>>,
    paused: watch::Sender<bool>,
    closed: Cell<bool>,
    me: Weak<TelnetTransport>,
}

impl TelnetTransport {
    pub fn new(params: TelnetParams, cols: u16, rows: u16) -> Rc<Self> {
        Rc::new_cyclic(|me| TelnetTransport {
            params,
            proto: RefCell::new(Protocol::new((cols, rows))),
            callbacks: RefCell::new(None),
            tx: RefCell::new(None),
            reader: RefCell::new(None),
            paused: watch::Sender::new(false),
            closed: Cell::new(false),
            me: me.clone(),
        })
    }

    fn send(&self, data: Vec<u8>) {
        if let (Some(tx), false) = (&*self.tx.borrow(), data.is_empty()) {
            let _ = tx.send(data);
        }
    }

    async fn read_loop(self: Rc<Self>, mut rd: tokio::net::tcp::OwnedReadHalf) {
        let mut paused = self.paused.subscribe();
        let mut buf = vec![0u8; READ_SIZE];
        while paused.wait_for(|p| !p).await.is_ok() {
            let n = match rd.read(&mut buf).await {
                Ok(n) if n > 0 => n,
                _ => break,
            };
            let (data, reply) = self.proto.borrow_mut().feed(&buf[..n]);
            self.send(reply);
            let cb = self.callbacks.borrow().as_ref().map(|c| c.0.clone());
            if let (Some(cb), false) = (cb, data.is_empty()) {
                cb(&data);
            }
        }
        self.report_closed(Some(tr("연결이 끊어졌습니다.", "The connection was lost.").into()));
    }

    fn report_closed(&self, reason: Option<String>) {
        if self.closed.replace(true) {
            return;
        }
        self.tx.borrow_mut().take();
        let cb = self.callbacks.borrow().as_ref().map(|c| c.1.clone());
        if let Some(cb) = cb {
            cb(reason);
        }
    }
}

#[async_trait(?Send)]
impl Transport for TelnetTransport {
    fn set_callbacks(&self, on_output: OutputCallback, on_closed: ClosedCallback) {
        *self.callbacks.borrow_mut() = Some((on_output, on_closed));
    }

    async fn connect(&self) -> Result<(), ConnectError> {
        let p = &self.params;
        let dial = tokio::net::TcpStream::connect((p.host.as_str(), p.port));
        let tcp = tokio::time::timeout(Duration::from_secs_f64(p.connect_timeout), dial)
            .await
            .map_err(|_| ConnectError::msg(tr("접속 시간이 초과되었습니다.", "The connection timed out.")))?
            .map_err(|e| ConnectError::Other(trf!("서버에 접속할 수 없습니다: {}", "Cannot connect to the server: {}", os_error(&e))))?;
        let _ = tcp.set_nodelay(true);
        let (rd, mut wr) = tcp.into_split();
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let idle = Duration::from_secs(if p.keepalive == 0 { 365 * 24 * 3600 } else { p.keepalive.into() });
        tokio::task::spawn_local(async move {
            loop {
                let d = match tokio::time::timeout(idle, rx.recv()).await {
                    Ok(Some(d)) => d,
                    Ok(None) => break,
                    // 터미널 입력이 아니라 텔넷 규약의 빈 명령이다
                    Err(_) => vec![IAC, NOP],
                };
                if wr.write_all(&d).await.is_err() {
                    break;
                }
            }
            let _ = wr.shutdown().await;
        });
        *self.tx.borrow_mut() = Some(tx);
        let me = self.me.upgrade().expect("TelnetTransport는 Rc로만 만든다");
        *self.reader.borrow_mut() = Some(tokio::task::spawn_local(me.read_loop(rd)).abort_handle());
        Ok(())
    }

    fn write(&self, data: &[u8]) {
        let d = self.proto.borrow().encode(data);
        self.send(d);
    }

    fn resize(&self, cols: u16, rows: u16) {
        let d = self.proto.borrow_mut().resize(cols, rows);
        self.send(d.unwrap_or_default());
    }

    async fn close(&self) {
        self.tx.borrow_mut().take();
        if let Some(t) = self.reader.borrow_mut().take() {
            t.abort();
        }
        self.report_closed(None);
    }

    fn pause_reading(&self) {
        self.paused.send_replace(true);
    }

    fn resume_reading(&self) {
        self.paused.send_replace(false);
    }
}

#[cfg(test)]
#[path = "telnet_tests.rs"]
mod tests;
