//! Transport 인터페이스.
//!
//! 터미널 세션(PTY)을 하나 나타낸다. 바이트를 쓰는 쪽은 control.rs 하나뿐이어야 한다.

use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

use async_trait::async_trait;

use crate::lang::tr;
use crate::files::sftp::Sftp;
use crate::store::ext::Tunnel;

pub type OutputCallback = Rc<dyn Fn(&[u8])>;
pub type ClosedCallback = Rc<dyn Fn(Option<String>)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKeyInfo {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    pub known_fingerprints: Vec<String>,
}

/// 사용자에게 그대로 보여 줄 수 있는 접속 실패. 메시지에 비밀 정보를 넣지 않는다.
#[derive(Debug, Clone)]
pub enum ConnectError {
    HostKeyRejected,
    HostKeyChanged { info: HostKeyInfo, store_path: PathBuf },
    AuthFailed,
    WrongPassphrase,
    /// 키 파일에 암호가 걸려 있는데 암호가 주어지지 않았다.
    NeedPassphrase,
    /// 사용자가 인증 질문 창에서 취소했다
    Cancelled,
    /// 점프 호스트(저장된 접속 conn_id)에서 실패했다
    Via { conn_id: i64, name: String, error: Box<ConnectError> },
    Other(String),
}

/// 서버가 인증 중에 묻는 것(일회용 코드 등). 문구는 서버가 정하므로 신뢰하지 않고 글자로만 보여 준다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthQuestion {
    pub server: String,
    pub name: String,
    pub instructions: String,
    /// (문구, 입력을 화면에 보여도 되는가)
    pub prompts: Vec<(String, bool)>,
}

/// 사용자에게 묻고 답을 받는다. 취소하면 None. 답은 저장하거나 기록하지 않는다.
pub type AskAuth = Rc<dyn Fn(AuthQuestion) -> std::pin::Pin<Box<dyn Future<Output = Option<Vec<String>>>>>>;

impl ConnectError {
    pub fn msg(s: impl Into<String>) -> Self {
        ConnectError::Other(s.into())
    }
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ConnectError::HostKeyRejected => tr("호스트 키를 신뢰하지 않아 접속을 취소했습니다.", "The connection was canceled because the host key was not trusted."),
            ConnectError::HostKeyChanged { .. } => {
                tr("경고: 서버의 호스트 키가 저장된 키와 다릅니다. 중간자 공격일 수 있어 접속을 막았습니다.", "Warning: the server's host key differs from the saved key. The connection was blocked because this could be a man-in-the-middle attack.")
            }
            ConnectError::AuthFailed => tr("인증에 실패했습니다. 사용자 이름과 비밀번호 또는 키를 확인하세요.", "Authentication failed. Check the user name and the password or key."),
            ConnectError::WrongPassphrase => tr("키 암호가 맞지 않습니다.", "The key passphrase is wrong."),
            ConnectError::NeedPassphrase => tr("키 파일에 암호가 걸려 있습니다. 키 암호를 입력하세요.", "The key file is protected by a passphrase. Enter the key passphrase."),
            ConnectError::Cancelled => tr("접속을 취소했습니다.", "The connection was canceled."),
            ConnectError::Via { name, error, .. } => {
                return f.write_str(&trf!("점프 호스트 '{name}': {error}", "Jump host '{name}': {error}"));
            }
            ConnectError::Other(s) => s,
        })
    }
}

impl std::error::Error for ConnectError {}

/// 서버와의 터미널 연결 하나.
///
/// 출력은 on_output, 연결 종료는 on_closed(이유 또는 None)로 알린다.
/// 두 콜백 모두 코어 스레드에서 호출된다.
#[async_trait(?Send)]
pub trait Transport {
    /// 콜백을 등록한다. connect() 전에 한 번 부른다.
    fn set_callbacks(&self, on_output: OutputCallback, on_closed: ClosedCallback);

    /// 접속하고 PTY 셸을 연다.
    async fn connect(&self) -> Result<(), ConnectError>;

    /// PTY에 바이트를 쓴다. control.rs에서만 호출한다.
    fn write(&self, data: &[u8]);

    /// 터미널 크기를 바꾼다.
    fn resize(&self, cols: u16, rows: u16);

    /// 연결을 닫는다. 여러 번 불러도 안전해야 한다.
    async fn close(&self);

    /// 출력 흐름 조절: 서버에서 읽기를 잠시 멈춘다.
    fn pause_reading(&self) {}

    /// 출력 흐름 조절: 읽기를 다시 시작한다.
    fn resume_reading(&self) {}

    /// 같은 연결로 파일을 주고받을 수 있는가(텔넷은 아니다).
    fn supports_sftp(&self) -> bool {
        false
    }

    /// 같은 SSH 연결에서 SFTP 채널을 연다(files/transfer.rs만 부른다).
    async fn open_sftp(&self) -> Result<Rc<dyn Sftp>, ConnectError> {
        Err(ConnectError::msg(tr("이 접속에서는 파일을 전송할 수 없습니다.", "Files cannot be transferred on this connection.")))
    }

    /// 같은 SSH 연결에 터널을 연다. 사용자가 켠 것만 연다(bridge.rs).
    async fn tunnel_start(&self, _id: u32, _t: &Tunnel) -> Result<(), ConnectError> {
        Err(ConnectError::msg(tr("이 접속에서는 터널을 쓸 수 없습니다.", "Tunnels are not available on this connection.")))
    }

    async fn tunnel_stop(&self, _id: u32) {}
}
