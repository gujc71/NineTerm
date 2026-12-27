//! russh 기반 SSH Transport.
//!
//! 호스트 키 검증 흐름
//! 1. 저장된 키가 없으면 서버 키를 먼저 받아 지문을 사용자에게 보여 주고 확인받는다.
//! 2. 실제 접속은 항상 신뢰한 키로만 검증한다. 검증을 건너뛰는 경로는 없다.
//! 3. 저장된 키와 서버 키가 다르면 접속을 막고 HostKeyChanged를 돌려준다.
//!
//! 비밀번호와 키 암호는 접속하는 동안 메모리에만 두고, 로그나 오류 메시지에 넣지 않는다.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::ssh_key::{Error as KeyError, PublicKey};
use russh::keys::{self, Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{AlgorithmKind, ChannelMsg, ChannelReadHalf, Disconnect, MethodKind, MethodSet, Preferred};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;

use crate::lang::tr;
use super::base::{AskAuth, AuthQuestion, ClosedCallback, ConnectError, HostKeyInfo, OutputCallback, Transport};
use super::tunnel::{self, Forwards};
use crate::store::ext::Tunnel;
use crate::files::sftp::{Sftp, SftpClient};

pub const DEFAULT_PORT: u16 = 22;
const TERM_TYPE: &str = "xterm-256color";
fn lost_msg() -> &'static str {
    tr("연결이 끊어졌습니다.", "The connection was lost.")
}
fn not_fetched_msg() -> &'static str {
    tr("(가져오지 못함)", "(not retrieved)")
}

#[derive(Default)]
pub struct SshParams {
    /// 저장된 접속의 번호와 이름(점프 호스트에서 실패했을 때 알린다)
    pub conn_id: i64,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    /// true면 키 파일, false면 비밀번호
    pub use_key: bool,
    pub password: Option<String>,
    pub key_path: Option<String>,
    pub passphrase: Option<String>,
    /// 키 파일 대신 SSH 에이전트의 키를 쓴다
    pub agent: bool,
    /// 단계(접속, 인증 한 번)마다의 제한 시간. 사용자가 답을 치는 시간은 세지 않는다
    pub connect_timeout: f64,
    /// 이만큼 받은 것이 없으면 확인 신호를 보낸다(초). 0이면 보내지 않는다
    pub keepalive: u32,
    /// 차례로 거쳐 갈 서버(먼저 접속하는 것이 앞)
    pub jumps: Vec<SshParams>,
    /// 일회용 코드 등을 사용자에게 묻는다. 없으면 빈 답을 보낸다
    pub ask: Option<AskAuth>,
}

impl std::fmt::Debug for SshParams {
    /// 비밀은 찍지 않는다.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SshParams({}@{}:{})", self.username, self.host, self.port)
    }
}

impl SshParams {
    fn limit(&self) -> Duration {
        Duration::from_secs_f64(self.connect_timeout)
    }

    fn forget(&mut self) {
        self.password = None;
        self.passphrase = None;
        self.jumps.iter_mut().for_each(SshParams::forget);
    }
}

fn timeout_msg() -> ConnectError {
    ConnectError::msg(tr("접속 시간이 초과되었습니다.", "The connection timed out."))
}

async fn within<T, E>(limit: Duration, f: impl Future<Output = Result<T, E>>) -> Result<T, Fail>
where
    Fail: From<E>,
{
    match tokio::time::timeout(limit, f).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(timeout_msg().into()),
    }
}

/// 비밀번호를 묻는 질문인가. 일회용 코드나 새 비밀번호를 묻는 질문에는 저장된 비밀번호를 보내지 않는다.
fn asks_password(prompt: &str) -> bool {
    let p = prompt.to_lowercase();
    (p.contains("password") || p.contains("암호") || p.contains("비밀번호"))
        && !["one-time", "one time", "otp", "token", "verification", "new ", "retype", "일회용", "새 "].iter().any(|w| p.contains(w))
}

pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

fn same_key(a: &PublicKey, b: &PublicKey) -> bool {
    a.key_data() == b.key_data()
}

/// 앱 전용 known_hosts 파일(OpenSSH 형식). 사용자의 ~/.ssh/known_hosts는 건드리지 않는다.
#[derive(Clone)]
pub struct HostKeyStore {
    pub path: PathBuf,
}

impl HostKeyStore {
    pub fn new(path: &Path) -> Self {
        HostKeyStore { path: path.to_path_buf() }
    }

    fn pattern(host: &str, port: u16) -> String {
        let host = host.to_lowercase();
        if port == DEFAULT_PORT { host } else { format!("[{host}]:{port}") }
    }

    /// 읽지 못하면 '저장된 키 없음'으로 넘기지 않고 접속을 막는다(바뀐 키를 새 키로 착각하지 않게).
    fn read_text(&self) -> Result<String, ConnectError> {
        match std::fs::read_to_string(&self.path) {
            Ok(s) => Ok(s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(_) => Err(ConnectError::msg(tr("저장된 호스트 키 파일을 읽지 못해 접속을 막았습니다.", "The connection was blocked because the saved host key file could not be read."))),
        }
    }

    pub fn lookup(&self, host: &str, port: u16) -> Result<Vec<PublicKey>, ConnectError> {
        let text = self.read_text()?;
        let find = |pat: &str| -> Result<Vec<PublicKey>, ConnectError> {
            let mut out = Vec::new();
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(['#', '@'])) {
                let mut f = line.split_whitespace();
                if !f.next().unwrap_or("").split(',').any(|p| p.eq_ignore_ascii_case(pat) || p.to_lowercase() == pat) {
                    continue;
                }
                let key = format!("{} {}", f.next().unwrap_or(""), f.next().unwrap_or(""));
                out.push(PublicKey::from_openssh(&key).map_err(|_| {
                    ConnectError::msg(tr("저장된 호스트 키를 읽을 수 없어 접속을 막았습니다.", "The connection was blocked because the saved host key could not be read."))
                })?);
            }
            Ok(out)
        };
        let found = find(&Self::pattern(host, port))?;
        // 포트를 붙인 항목이 없으면 포트 없는 항목으로 다시 찾는다(OpenSSH와 같음)
        if found.is_empty() && port != DEFAULT_PORT { find(&Self::pattern(host, DEFAULT_PORT)) } else { Ok(found) }
    }

    pub fn add(&self, host: &str, port: u16, key: &PublicKey) -> Result<(), ConnectError> {
        let fail = |_| ConnectError::msg(tr("호스트 키를 저장하지 못했습니다.", "Could not save the host key."));
        let ssh = key.to_openssh().map_err(|_| ConnectError::msg(tr("호스트 키를 저장하지 못했습니다.", "Could not save the host key.")))?;
        let fields: Vec<&str> = ssh.split_whitespace().take(2).collect();
        let mut text = self.read_text()?;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("{} {}\n", Self::pattern(host, port), fields.join(" ")));
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(fail)?;
        }
        self.write_text(&text)
    }

    fn write_text(&self, text: &str) -> Result<(), ConnectError> {
        let fail = |_| ConnectError::msg(tr("호스트 키를 저장하지 못했습니다.", "Could not save the host key."));
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(fail)?;
        std::fs::rename(&tmp, &self.path).map_err(fail)
    }

    /// 저장된 키 목록(설정 창에 보인다): (서버, 키 종류, 지문, 줄의 해시)
    pub fn list(&self) -> Result<Vec<(String, String, String, String)>, ConnectError> {
        let text = self.read_text()?;
        let mut out = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(['#', '@'])) {
            let f: Vec<&str> = line.split_whitespace().take(3).collect();
            let [host, alg, body] = f[..] else { continue };
            let fp = PublicKey::from_openssh(&format!("{alg} {body}")).map(|k| fingerprint(&k));
            out.push((host.into(), alg.into(), fp.unwrap_or_else(|_| tr("(읽을 수 없음)", "(unreadable)").into()), crate::util::sha256_hex(line.as_bytes())));
        }
        Ok(out)
    }

    /// 목록에서 고른 줄 하나를 지운다. 지운 서버는 다음에 접속할 때 지문을 다시 확인받는다.
    pub fn remove(&self, line_hash: &str) -> Result<bool, ConnectError> {
        let text = self.read_text()?;
        let keep: String =
            text.split_inclusive('\n').filter(|l| crate::util::sha256_hex(l.trim().as_bytes()) != line_hash).collect();
        if keep.len() == text.len() {
            return Ok(false);
        }
        self.write_text(&keep).map(|()| true)
    }

    /// 이 서버에 접속할 때 쓰는 키를 모두 지운다(바뀐 키 경고 창에서 사용자가 확인한 뒤).
    pub fn forget(&self, host: &str, port: u16) -> Result<usize, ConnectError> {
        let text = self.read_text()?;
        let has = |line: &str, pat: &str| {
            let l = line.trim();
            !l.starts_with(['#', '@']) && l.split_whitespace().next().is_some_and(|h| h.split(',').any(|p| p.to_lowercase() == pat))
        };
        let own = Self::pattern(host, port);
        // lookup과 같이, 포트를 붙인 항목이 없으면 포트 없는 항목을 본다
        let pat = if text.lines().any(|l| has(l, &own)) { own } else { Self::pattern(host, DEFAULT_PORT) };
        let gone = text.lines().filter(|l| has(l, &pat)).count();
        let keep: String = text.split_inclusive('\n').filter(|l| !has(l, &pat)).collect();
        self.write_text(&keep).map(|()| gone)
    }
}

/// 서버 키를 신뢰 목록과 비교한다. 목록이 비면 항상 거부하고 키만 기록한다.
pub struct Verifier {
    trusted: Vec<PublicKey>,
    seen: Arc<Mutex<Option<PublicKey>>>,
    forwards: Forwards,
}
pub type SshHandle = Rc<Handle<Verifier>>;

impl client::Handler for Verifier {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else { return Ok(false) };
        *self.seen.lock().unwrap() = Some(key.clone());
        Ok(self.trusted.iter().any(|t| same_key(t, key)))
    }

    /// 사용자가 켠 원격 터널의 포트로 온 연결만 받아들인다. 그 밖에는 reply를 놓아 거부한다.
    async fn server_channel_open_forwarded_tcpip(
        &mut self, channel: russh::Channel<client::Msg>, _: &str, port: u32, _: &str, _: u32,
        reply: client::ChannelOpenHandle, _: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let target = self.forwards.lock().unwrap().get(&port).cloned();
        if let Some(f) = target {
            reply.accept().await;
            tokio::spawn(tunnel::serve_remote(channel, f));
        }
        Ok(())
    }
}

type Confirm = Box<dyn Fn(HostKeyInfo) -> std::pin::Pin<Box<dyn Future<Output = bool>>>>;

enum WriterMsg {
    Data(Vec<u8>),
    Resize(u16, u16),
}

struct Live {
    handle: SshHandle,
    /// 거쳐 온 점프 호스트(먼저 접속한 것이 앞)
    jumps: Vec<SshHandle>,
    tx: mpsc::UnboundedSender<WriterMsg>,
    tasks: Vec<AbortHandle>,
}

impl Live {
    /// 대상 서버부터 거꾸로 끊는다.
    async fn disconnect(self) {
        for h in std::iter::once(&self.handle).chain(self.jumps.iter().rev()) {
            let _ = h.disconnect(Disconnect::ByApplication, "", "").await;
        }
    }
}

/// 인증에 쓸 열쇠
enum Key {
    None,
    File(PrivateKey),
    Agent,
}

pub struct SshTransport {
    params: RefCell<SshParams>,
    store: HostKeyStore,
    confirm: Confirm,
    size: Cell<(u16, u16)>,
    callbacks: RefCell<Option<(OutputCallback, ClosedCallback)>>,
    live: RefCell<Option<Live>>,
    forwards: Forwards,
    tunnels: RefCell<std::collections::HashMap<u32, tunnel::Running>>,
    paused: watch::Sender<bool>,
    closed: Cell<bool>,
    me: std::rc::Weak<SshTransport>,
}

enum Fail {
    Connect(ConnectError),
    Ssh(russh::Error),
}

impl Fail {
    fn into_error(self) -> ConnectError {
        match self {
            Fail::Connect(e) => e,
            Fail::Ssh(e) => user_error(e),
        }
    }
}

impl From<ConnectError> for Fail {
    fn from(e: ConnectError) -> Self {
        Fail::Connect(e)
    }
}
impl From<russh::Error> for Fail {
    fn from(e: russh::Error) -> Self {
        Fail::Ssh(e)
    }
}

/// 운영체제 오류 문구. 끝의 "(os error N)"은 뺀다.
pub fn os_error(e: &std::io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or(&s).trim().trim_end_matches('.').to_string()
}

fn user_error(e: russh::Error) -> ConnectError {
    match e {
        russh::Error::IO(e) => ConnectError::Other(trf!("서버에 접속할 수 없습니다: {}", "Cannot connect to the server: {}", os_error(&e))),
        russh::Error::ConnectionTimeout | russh::Error::Elapsed(_) => ConnectError::msg(tr("접속 시간이 초과되었습니다.", "The connection timed out.")),
        russh::Error::HUP | russh::Error::Disconnect | russh::Error::SendError | russh::Error::RecvError => {
            ConnectError::msg(tr("SSH 오류: 서버가 연결을 끊었습니다.", "SSH error: the server closed the connection."))
        }
        e => ConnectError::Other(trf!("SSH 오류: {e}", "SSH error: {e}")),
    }
}

/// 저장된 키 종류만 제시한다. 서버가 다른 종류의 키로 바뀌어도 신뢰한 키로만 검증하기 위해서다.
/// 오래된 장비를 위해 SHA-1 방식은 맨 뒤에 둔다(다른 방식을 하나라도 지원하면 쓰지 않는다).
fn preferred_for(trusted: &[PublicKey]) -> Preferred {
    let base = Preferred::DEFAULT;
    let mut kex = base.kex.to_vec();
    kex.push(russh::kex::DH_G14_SHA1);
    let mut mac = base.mac.to_vec();
    mac.push(russh::mac::HMAC_SHA1);
    let base = Preferred { kex: Cow::Owned(kex), mac: Cow::Owned(mac), ..base };
    if trusted.is_empty() {
        return base;
    }
    let mut algs: Vec<Algorithm> = Vec::new();
    for k in trusted {
        let a = k.algorithm();
        let list = if a.clone().is_rsa() {
            vec![
                Algorithm::Rsa { hash: Some(HashAlg::Sha512) },
                Algorithm::Rsa { hash: Some(HashAlg::Sha256) },
                Algorithm::Rsa { hash: None },
            ]
        } else {
            vec![a]
        };
        for a in list {
            if !algs.contains(&a) {
                algs.push(a);
            }
        }
    }
    Preferred { key: Cow::Owned(algs), ..base }
}

fn load_key(path: &str, passphrase: Option<&str>) -> Result<PrivateKey, ConnectError> {
    use keys::Error as E;
    let bad = || ConnectError::msg(tr("키 파일을 읽을 수 없습니다. 키 암호가 맞는지, 지원하는 형식인지 확인하세요.", "The key file cannot be read. Check that the passphrase is right and the format is supported."));
    let text = std::fs::read_to_string(path).map_err(|_| bad())?;
    let encrypted = |e: &E| matches!(e, E::KeyIsEncrypted | E::SshKey(KeyError::Encrypted));
    match keys::decode_secret_key(&text, None) {
        // 암호 없는 키면 준 암호는 쓰지 않는다
        Ok(k) if !k.is_encrypted() => return Ok(k),
        Ok(_) => {}
        Err(e) if encrypted(&e) => {}
        // PuTTY 형식 등은 암호 없이 열 때 다른 오류가 날 수 있어 암호가 있으면 한 번 더 시도한다
        Err(_) if passphrase.is_some() => {}
        Err(_) => return Err(if looks_encrypted(&text) { ConnectError::NeedPassphrase } else { bad() }),
    }
    let Some(pass) = passphrase else { return Err(ConnectError::NeedPassphrase) };
    match keys::decode_secret_key(&text, Some(pass)) {
        Ok(k) if !k.is_encrypted() => Ok(k),
        Ok(_) => Err(ConnectError::WrongPassphrase),
        Err(E::SshKey(KeyError::Crypto) | E::Unpad(_) | E::Pkcs8(_)) => Err(ConnectError::WrongPassphrase),
        Err(_) if looks_encrypted(&text) => Err(ConnectError::WrongPassphrase),
        Err(_) => Err(bad()),
    }
}

/// 인증에 쓸 열쇠를 준비한다.
async fn load_client_key(p: &SshParams) -> Result<Key, ConnectError> {
    if p.agent {
        return Ok(Key::Agent);
    }
    if !p.use_key {
        return Ok(Key::None);
    }
    let (path, pass) = (p.key_path.clone().unwrap_or_default(), p.passphrase.clone().filter(|s| !s.is_empty()));
    if path.is_empty() {
        return Err(ConnectError::msg(tr("키 파일을 선택하세요.", "Choose a key file.")));
    }
    if !Path::new(&path).is_file() {
        return Err(ConnectError::msg(tr("키 파일을 찾을 수 없습니다.", "Key file not found.")));
    }
    // 키 암호 풀기는 일부러 느리다. 화면이 멈추지 않게 다른 스레드에서 한다
    tokio::task::spawn_blocking(move || load_key(&path, pass.as_deref()))
        .await
        .unwrap_or_else(|_| Err(ConnectError::msg(tr("키 파일을 읽을 수 없습니다.", "The key file cannot be read."))))
        .map(Key::File)
}

/// SSH 에이전트(Windows의 OpenSSH, 없으면 Pageant)에 있는 키로 인증한다. 서명만 부탁하며 개인 키는 앱에 오지 않는다.
async fn agent_auth(h: &mut Handle<Verifier>, p: &SshParams) -> Result<AuthResult, Fail> {
    use keys::agent::{client::AgentClient, AgentIdentity};
    /// 서버가 인증 실패로 세므로 너무 많이 내밀지 않는다(OpenSSH 서버의 기본 한도는 6)
    const MAX_KEYS: usize = 6;
    let none = || ConnectError::msg(tr("SSH 에이전트를 찾을 수 없거나 등록된 키가 없습니다. Windows의 OpenSSH Authentication Agent 서비스나 Pageant에 키를 넣었는지 확인하세요.", "No SSH agent was found, or it has no keys. Check that a key is loaded in the Windows OpenSSH Authentication Agent service or in Pageant."));
    let mut found = None;
    let pipe = tokio::time::timeout(Duration::from_secs(3), AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent"));
    if let Ok(Ok(a)) = pipe.await {
        let mut a = a.dynamic();
        if let Ok(Ok(ids)) = tokio::time::timeout(p.limit(), a.request_identities()).await {
            found = Some((a, ids)).filter(|(_, ids)| !ids.is_empty());
        }
    }
    if found.is_none() && let Ok(Ok(a)) = tokio::time::timeout(Duration::from_secs(3), AgentClient::connect_pageant()).await {
        let mut a = a.dynamic();
        if let Ok(Ok(ids)) = tokio::time::timeout(p.limit(), a.request_identities()).await {
            found = Some((a, ids)).filter(|(_, ids)| !ids.is_empty());
        }
    }
    let (mut agent, ids) = found.ok_or_else(none)?;
    let keys = ids.into_iter().filter_map(|i| match i {
        AgentIdentity::PublicKey { key, .. } => Some(key),
        _ => None,
    });
    let mut last = Err(none().into());
    for key in keys.take(MAX_KEYS) {
        let hash = if key.algorithm().is_rsa() {
            within(p.limit(), h.best_supported_rsa_hash()).await?.flatten().or(Some(HashAlg::Sha512))
        } else {
            None
        };
        // 에이전트가 사용자에게 확인을 물을 수 있어(하드웨어 키 등) 넉넉히 기다린다
        let auth = h.authenticate_publickey_with(p.username.clone(), key, hash, &mut agent);
        let r = match tokio::time::timeout(Duration::from_secs(60), auth).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => return Err(ConnectError::msg(tr("SSH 에이전트가 서명하지 못했습니다.", "The SSH agent could not sign the request.")).into()),
            Err(_) => return Err(timeout_msg().into()),
        };
        if matches!(r, AuthResult::Success | AuthResult::Failure { partial_success: true, .. }) {
            return Ok(r);
        }
        last = Ok(r);
    }
    last
}

fn looks_encrypted(text: &str) -> bool {
    text.contains("ENCRYPTED")
        || text.lines().any(|l| l.strip_prefix("Encryption: ").is_some_and(|v| v.trim() != "none"))
}

impl SshTransport {
    pub fn new<F, Fut>(params: SshParams, store: HostKeyStore, confirm: F, cols: u16, rows: u16) -> Rc<Self>
    where
        F: Fn(HostKeyInfo) -> Fut + 'static,
        Fut: Future<Output = bool> + 'static,
    {
        Rc::new_cyclic(|me| SshTransport {
            params: RefCell::new(params),
            store,
            confirm: Box::new(move |i| Box::pin(confirm(i))),
            size: Cell::new((cols, rows)),
            callbacks: RefCell::new(None),
            live: RefCell::new(None),
            forwards: Forwards::default(),
            tunnels: RefCell::default(),
            paused: watch::Sender::new(false),
            closed: Cell::new(false),
            me: me.clone(),
        })
    }

    /// SSH 연결 하나를 연다. via가 있으면 그 서버를 거쳐 간다.
    async fn dial(
        &self, p: &SshParams, via: Option<&SshHandle>, trusted: Vec<PublicKey>, forwards: Forwards,
    ) -> (Result<Handle<Verifier>, Fail>, Option<PublicKey>) {
        let seen = Arc::new(Mutex::new(None));
        let mut cfg = client::Config::default();
        cfg.preferred = preferred_for(&trusted);
        // 화면이 출력을 따라오지 못하는 동안에도 입력(Ctrl+C)이 막히지 않게 여유를 둔다
        cfg.channel_buffer_size = 1024;
        cfg.nodelay = true;
        // 세 번 이어서 답이 없으면 연결이 끊긴 것으로 본다
        cfg.keepalive_interval = (p.keepalive > 0).then(|| Duration::from_secs(p.keepalive.into()));
        let handler = Verifier { trusted, seen: seen.clone(), forwards };
        let r = async {
            let cfg = Arc::new(cfg);
            match via {
                None => {
                    let tcp = tokio::net::TcpStream::connect((p.host.as_str(), p.port)).await.map_err(russh::Error::IO)?;
                    let _ = tcp.set_nodelay(true);
                    Ok(client::connect_stream(cfg, tcp, handler).await?)
                }
                Some(h) => {
                    let ch = h.channel_open_direct_tcpip(p.host.clone(), p.port.into(), "127.0.0.1", 0).await.map_err(|_| {
                        ConnectError::Other(trf!("점프 호스트에서 {}:{}에 연결하지 못했습니다.", "The jump host could not connect to {}:{}.", p.host, p.port))
                    })?;
                    Ok(client::connect_stream(cfg, ch.into_stream(), handler).await?)
                }
            }
        }
        .await;
        let key = seen.lock().unwrap().take();
        (r, key)
    }

    /// 인증하지 않고 서버의 호스트 키만 받는다(신뢰 목록이 비어 있어 연결은 항상 거부로 끝난다).
    async fn server_key(&self, p: &SshParams, via: Option<&SshHandle>) -> Result<Option<PublicKey>, Fail> {
        let dial = self.dial(p, via, Vec::new(), Forwards::default());
        let (r, key) = tokio::time::timeout(p.limit(), dial).await.map_err(|_| timeout_msg())?;
        match (key, r) {
            (Some(k), _) => Ok(Some(k)),
            (None, Err(e)) => Err(e),
            (None, Ok(_)) => Ok(None),
        }
    }

    async fn changed(&self, p: &SshParams, via: Option<&SshHandle>, trusted: &[PublicKey], seen: Option<PublicKey>) -> ConnectError {
        let key = match seen {
            Some(k) => Some(k),
            None => self.server_key(p, via).await.ok().flatten(),
        };
        log::warn!("host key mismatch");
        ConnectError::HostKeyChanged {
            info: HostKeyInfo {
                host: p.host.clone(),
                port: p.port,
                algorithm: key.as_ref().map(|k| k.algorithm().to_string()).unwrap_or_default(),
                fingerprint: key.as_ref().map(fingerprint).unwrap_or(not_fetched_msg().into()),
                known_fingerprints: trusted.iter().map(fingerprint).collect(),
            },
            store_path: self.store.path.clone(),
        }
    }

    /// 인증한다. 서버가 하나로 부족하다고 하면(키 + 일회용 코드 등) 남은 방법으로 이어 간다.
    async fn authenticate(&self, h: &mut Handle<Verifier>, p: &SshParams, key: Key) -> Result<(), Fail> {
        let mut methods = MethodSet::from(&[MethodKind::KeyboardInteractive, MethodKind::Password][..]);
        let first = match key {
            Key::None => None,
            Key::File(k) => Some(self.key_auth(h, p, k).await?),
            Key::Agent => Some(agent_auth(h, p).await?),
        };
        match first {
            Some(AuthResult::Success) => return Ok(()),
            Some(AuthResult::Failure { remaining_methods, partial_success: true }) => methods = remaining_methods,
            Some(_) => return Err(ConnectError::AuthFailed.into()),
            None => {}
        }
        let (mut asked, mut tried) = (false, false);
        for _ in 0..6 {
            let r = if methods.contains(&MethodKind::KeyboardInteractive) && !asked {
                asked = true;
                self.interactive(h, p).await?
            } else if methods.contains(&MethodKind::Password) && !tried {
                tried = true;
                let pw = match p.password.clone() {
                    Some(pw) => pw,
                    None => self.ask(p, "", "", vec![(tr("비밀번호", "Password").into(), false)]).await?.pop().unwrap_or_default(),
                };
                within(p.limit(), h.authenticate_password(p.username.clone(), pw)).await?
            } else {
                break;
            };
            match r {
                AuthResult::Success => return Ok(()),
                AuthResult::Failure { remaining_methods, partial_success } => {
                    methods = remaining_methods;
                    asked &= !partial_success; // 하나를 통과했으면 남은 질문을 다시 받는다
                }
            }
        }
        Err(ConnectError::AuthFailed.into())
    }

    async fn key_auth(&self, h: &mut Handle<Verifier>, p: &SshParams, key: PrivateKey) -> Result<AuthResult, Fail> {
        let hash = if key.algorithm().is_rsa() { within(p.limit(), h.best_supported_rsa_hash()).await?.flatten() } else { None };
        // 서버가 알려 주지 않으면 SHA-1 대신 rsa-sha2-512를 쓴다
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash.or(Some(HashAlg::Sha512)));
        within(p.limit(), h.authenticate_publickey(p.username.clone(), key)).await
    }

    async fn ask(&self, p: &SshParams, name: &str, instructions: &str, prompts: Vec<(String, bool)>) -> Result<Vec<String>, Fail> {
        let n = prompts.len();
        let Some(ask) = &p.ask else { return Ok(vec![String::new(); n]) };
        let q = AuthQuestion {
            server: format!("{}@{}", p.username, p.host), name: name.into(), instructions: instructions.into(), prompts,
        };
        let mut answers = ask(q).await.ok_or(ConnectError::Cancelled)?;
        answers.resize(n, String::new());
        Ok(answers)
    }

    /// 키보드 대화형 인증. 저장했거나 입력한 비밀번호는 비밀번호를 묻는 질문 하나에만, 한 번만 보낸다.
    async fn interactive(&self, h: &mut Handle<Verifier>, p: &SshParams) -> Result<AuthResult, Fail> {
        use KeyboardInteractiveAuthResponse as R;
        let mut r = within(p.limit(), h.authenticate_keyboard_interactive_start(p.username.clone(), None)).await?;
        let mut sent: Option<String> = None;
        for _ in 0..10 {
            let (name, instructions, prompts) = match r {
                R::Success => return Ok(AuthResult::Success),
                R::Failure { remaining_methods, partial_success } => {
                    return Ok(AuthResult::Failure { remaining_methods, partial_success });
                }
                R::InfoRequest { name, instructions, prompts } => (name, instructions, prompts),
            };
            let one = (prompts.len() == 1).then(|| prompts[0].prompt.clone()).filter(|q| asks_password(q));
            let reply = match (one, &p.password) {
                (Some(q), _) if sent.as_ref() == Some(&q) => return Err(ConnectError::AuthFailed.into()), // 틀려서 다시 묻는다
                (Some(q), Some(pw)) if sent.is_none() => {
                    sent = Some(q);
                    vec![pw.clone()]
                }
                _ if prompts.is_empty() => vec![],
                _ => {
                    let list = prompts.iter().map(|x| (x.prompt.clone(), x.echo)).collect();
                    self.ask(p, &name, &instructions, list).await?
                }
            };
            r = within(p.limit(), h.authenticate_keyboard_interactive_respond(reply)).await?;
        }
        Err(ConnectError::AuthFailed.into())
    }

    /// 서버 하나에 접속해 인증까지 마친다. 호스트 키 확인은 거치는 서버마다 따로 한다.
    async fn open_hop(&self, p: &SshParams, via: Option<&SshHandle>, forwards: Forwards) -> Result<SshHandle, Fail> {
        let (host, port) = (p.host.as_str(), p.port);
        let key = load_client_key(p).await?;
        let mut trusted = self.store.lookup(host, port)?;
        let mut new_key = None;
        if trusted.is_empty() {
            let Some(k) = self.server_key(p, via).await? else {
                return Err(ConnectError::msg(tr("서버의 호스트 키를 받지 못했습니다.", "Could not get the server's host key.")).into());
            };
            let info = HostKeyInfo {
                host: host.into(),
                port,
                algorithm: k.algorithm().to_string(),
                fingerprint: fingerprint(&k),
                known_fingerprints: vec![],
            };
            if !(self.confirm)(info).await {
                return Err(ConnectError::HostKeyRejected.into());
            }
            trusted = vec![k.clone()];
            new_key = Some(k);
        }
        let dial = self.dial(p, via, trusted.clone(), forwards);
        let (r, seen) = tokio::time::timeout(p.limit(), dial).await.map_err(|_| timeout_msg())?;
        let mut handle = match r {
            Ok(h) => h,
            Err(e) => {
                // 저장된 키 종류를 서버가 더 이상 제시하지 않는 경우도 키가 바뀐 것으로 본다
                let no_common = matches!(e, Fail::Ssh(russh::Error::NoCommonAlgo { kind: AlgorithmKind::Key, .. }));
                let mismatch = seen.as_ref().is_some_and(|k| !trusted.iter().any(|t| same_key(t, k)));
                if mismatch || no_common {
                    return Err(self.changed(p, via, &trusted, seen.filter(|_| mismatch)).await.into());
                }
                return Err(e);
            }
        };
        self.authenticate(&mut handle, p, key).await?;
        if let Some(k) = new_key {
            self.store.add(host, port, &k)?;
        }
        Ok(Rc::new(handle))
    }

    async fn connect_inner(&self, p: &SshParams) -> Result<(), Fail> {
        let mut jumps: Vec<SshHandle> = Vec::new();
        for j in &p.jumps {
            let h = self.open_hop(j, jumps.last(), Forwards::default()).await.map_err(|e| ConnectError::Via {
                conn_id: j.conn_id, name: j.name.clone(), error: Box::new(e.into_error()),
            })?;
            jumps.push(h);
        }
        let handle = self.open_hop(p, jumps.last(), self.forwards.clone()).await?;
        let (cols, rows) = self.size.get();
        let ch = within(p.limit(), async {
            let ch = handle.channel_open_session().await?;
            ch.request_pty(true, TERM_TYPE, cols.into(), rows.into(), 0, 0, &[]).await?;
            ch.request_shell(true).await?;
            Ok::<_, russh::Error>(ch)
        })
        .await?;
        let (rd, wr) = ch.split();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let writer = tokio::task::spawn_local(async move {
            while let Some(m) = rx.recv().await {
                let r = match m {
                    WriterMsg::Data(d) => wr.data_bytes(d).await,
                    WriterMsg::Resize(c, r) => wr.window_change(c.into(), r.into(), 0, 0).await,
                };
                if r.is_err() {
                    break;
                }
            }
            let _ = wr.close().await;
        });
        let me = self.me.upgrade().expect("SshTransport는 Rc로만 만든다");
        let reader = tokio::task::spawn_local(me.read_loop(rd, self.paused.subscribe()));
        *self.live.borrow_mut() =
            Some(Live { handle, jumps, tx, tasks: vec![writer.abort_handle(), reader.abort_handle()] });
        if self.size.get() != (cols, rows) {
            let (c, r) = self.size.get();
            self.resize(c, r);
        }
        Ok(())
    }

    async fn read_loop(self: Rc<Self>, mut rd: ChannelReadHalf, mut paused: watch::Receiver<bool>) {
        let mut clean = false;
        loop {
            if paused.wait_for(|p| !p).await.is_err() {
                break;
            }
            match rd.wait().await {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    let cb = self.callbacks.borrow().as_ref().map(|c| c.0.clone());
                    if let Some(cb) = cb {
                        cb(&data);
                    }
                }
                Some(ChannelMsg::Failure) => {
                    // 셸을 열지 못했다. 아무것도 나오지 않는 탭으로 남겨 두지 않는다
                    log::warn!("pty or shell request refused");
                    break;
                }
                Some(ChannelMsg::Eof | ChannelMsg::Close) => {
                    clean = true;
                    break;
                }
                Some(ChannelMsg::ExitStatus { .. } | ChannelMsg::ExitSignal { .. }) => clean = true,
                Some(_) => {}
                None => break,
            }
        }
        // 셸이 끝나면 SSH 연결도 닫는다. 남겨 두면 연결이 샌다
        let live = self.live.borrow_mut().take();
        if let Some(l) = live {
            l.tasks[0].abort();
            tokio::task::spawn_local(l.disconnect());
        }
        self.tunnels.borrow_mut().clear();
        self.report_closed((!clean).then(|| lost_msg().to_string()));
    }

    fn report_closed(&self, reason: Option<String>) {
        if self.closed.replace(true) {
            return;
        }
        let cb = self.callbacks.borrow().as_ref().map(|c| c.1.clone());
        if let Some(cb) = cb {
            cb(reason);
        }
    }
}

#[async_trait(?Send)]
impl Transport for SshTransport {
    fn set_callbacks(&self, on_output: OutputCallback, on_closed: ClosedCallback) {
        *self.callbacks.borrow_mut() = Some((on_output, on_closed));
    }

    async fn connect(&self) -> Result<(), ConnectError> {
        let mut p = std::mem::take(&mut *self.params.borrow_mut());
        let r = self.connect_inner(&p).await;
        // 인증이 끝나면 비밀은 더 필요 없다
        p.forget();
        *self.params.borrow_mut() = p;
        r.map_err(Fail::into_error)
    }

    fn write(&self, data: &[u8]) {
        if let Some(l) = &*self.live.borrow() {
            let _ = l.tx.send(WriterMsg::Data(data.to_vec()));
        }
    }

    fn resize(&self, cols: u16, rows: u16) {
        self.size.set((cols, rows));
        if let Some(l) = &*self.live.borrow() {
            let _ = l.tx.send(WriterMsg::Resize(cols, rows));
        }
    }

    async fn close(&self) {
        let live = self.live.borrow_mut().take();
        let Some(l) = live else { return };
        for t in &l.tasks {
            t.abort();
        }
        self.report_closed(None);
        self.tunnels.borrow_mut().clear();
        let _ = tokio::time::timeout(Duration::from_secs(2), l.disconnect()).await;
    }

    fn pause_reading(&self) {
        self.paused.send_replace(true);
    }

    fn resume_reading(&self) {
        self.paused.send_replace(false);
    }

    fn supports_sftp(&self) -> bool {
        true
    }

    async fn open_sftp(&self) -> Result<Rc<dyn Sftp>, ConnectError> {
        let handle = self.live.borrow().as_ref().map(|l| l.handle.clone()).ok_or(ConnectError::msg(lost_msg()))?;
        let mut ch = handle.channel_open_session().await.map_err(user_error)?;
        ch.request_subsystem(true, "sftp").await.map_err(user_error)?;
        loop {
            match ch.wait().await {
                Some(ChannelMsg::Success) => break,
                Some(ChannelMsg::WindowAdjusted { .. }) => {}
                _ => return Err(ConnectError::msg(tr("서버가 SFTP를 지원하지 않습니다.", "The server does not support SFTP."))),
            }
        }
        let c = SftpClient::start(ch.into_stream()).await.map_err(|e| ConnectError::Other(e.to_string()))?;
        Ok(Rc::new(c))
    }

    async fn tunnel_start(&self, id: u32, t: &Tunnel) -> Result<(), ConnectError> {
        let handle = self.live.borrow().as_ref().map(|l| l.handle.clone()).ok_or(ConnectError::msg(lost_msg()))?;
        let run = tunnel::start(&handle, &self.forwards, t).await?;
        self.tunnels.borrow_mut().insert(id, run);
        Ok(())
    }

    async fn tunnel_stop(&self, id: u32) {
        let run = self.tunnels.borrow_mut().remove(&id);
        let handle = self.live.borrow().as_ref().map(|l| l.handle.clone());
        if let (Some(r), Some(h)) = (run, handle) {
            tunnel::stop(&h, &self.forwards, r).await;
        }
    }
}

#[cfg(test)]
#[path = "ssh_tests.rs"]
mod tests;
