//! SSH 터널(포트 전달). 사용자가 접속에 저장하거나 터널 창에서 직접 켠 것만 연다. AI 도구가 아니다.
//!
//! - 로컬과 동적(SOCKS5) 터널은 내 PC의 127.0.0.1에서만 받는다. 다른 PC에서는 쓸 수 없다.
//! - 원격 터널은 서버의 localhost에서만 받도록 요청하고, 사용자가 켠 포트로 온 연결만 받아들인다.
//! - 멈추면 그 터널로 이어져 있던 연결도 함께 끊는다.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::base::ConnectError;
use super::ssh::{os_error, SshHandle};
use crate::lang::tr;
use crate::store::ext::{Tunnel, TunnelKind};

const LOCALHOST: &str = "127.0.0.1";
/// 터널 하나에서 동시에 잇는 연결 수
const MAX_CONNS: usize = 256;
const DIAL_TIMEOUT: Duration = Duration::from_secs(15);

/// 서버가 보낸 연결을 이을 곳. 서버 쪽 포트로 찾는다.
#[derive(Clone)]
pub struct Forward {
    pub host: String,
    pub port: u16,
    pub stop: watch::Receiver<bool>,
}
pub type Forwards = Arc<Mutex<HashMap<u32, Forward>>>;

/// 놓으면 터널이 멈춘다.
pub struct Running {
    pub spec: Tunnel,
    _stop: watch::Sender<bool>,
}

/// 멈추라는 신호가 오거나 보내는 쪽이 없어질 때까지 기다린다.
async fn stopped(mut rx: watch::Receiver<bool>) {
    let _ = rx.wait_for(|s| *s).await;
}

/// 터널을 연다. 받을 준비가 끝난 뒤 돌아온다.
pub async fn start(h: &SshHandle, forwards: &Forwards, t: &Tunnel) -> Result<Running, ConnectError> {
    let (tx, rx) = watch::channel(false);
    if t.kind == TunnelKind::Remote {
        let port = u32::from(t.port);
        if forwards.lock().unwrap().contains_key(&port) {
            return Err(ConnectError::msg(tr("같은 포트의 터널이 이미 있습니다.", "A tunnel on the same port already exists.")));
        }
        // 서버가 허락하자마자 연결이 올 수 있어 먼저 등록한다
        forwards.lock().unwrap().insert(port, Forward { host: t.host.clone(), port: t.to_port, stop: rx });
        if h.tcpip_forward("localhost", port).await.is_err() {
            forwards.lock().unwrap().remove(&port);
            return Err(ConnectError::Other(trf!("서버가 포트 {port}을(를) 열지 못하게 했습니다. 이미 쓰는 포트이거나 서버 설정에서 막았을 수 있습니다.", "The server refused to open port {port}. It may be in use or blocked by the server settings.")));
        }
        return Ok(Running { spec: t.clone(), _stop: tx });
    }
    let l = TcpListener::bind((LOCALHOST, t.port)).await.map_err(|e| {
        ConnectError::Other(trf!("내 PC의 포트 {}을(를) 열지 못했습니다: {}", "Could not open port {} on this PC: {}", t.port, os_error(&e)))
    })?;
    let (h, spec) = (h.clone(), t.clone());
    tokio::task::spawn_local(async move {
        let mut conns = tokio::task::JoinSet::new();
        let stop = stopped(rx);
        tokio::pin!(stop);
        loop {
            tokio::select! {
                _ = &mut stop => break,
                Some(_) = conns.join_next() => {}
                r = l.accept() => match r {
                    Ok((s, _)) if conns.len() < MAX_CONNS => {
                        conns.spawn_local(serve(h.clone(), spec.clone(), s));
                    }
                    Ok(_) => log::warn!("too many tunnel connections"),
                    Err(e) => {
                        log::warn!("tunnel accept failed: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            }
        }
        // JoinSet을 놓으면 이어져 있던 연결도 끊긴다
    });
    Ok(Running { spec: t.clone(), _stop: tx })
}

/// 멈춘다. 원격 터널은 서버에도 알린다.
pub async fn stop(h: &SshHandle, forwards: &Forwards, r: Running) {
    if r.spec.kind == TunnelKind::Remote {
        let port = u32::from(r.spec.port);
        forwards.lock().unwrap().remove(&port);
        let cancel = h.cancel_tcpip_forward("localhost", port);
        let _ = tokio::time::timeout(Duration::from_secs(5), cancel).await;
    }
}

async fn serve(h: SshHandle, t: Tunnel, mut s: TcpStream) {
    let _ = s.set_nodelay(true);
    let from = s.peer_addr().map_or(0, |a| a.port());
    let socks = t.kind == TunnelKind::Dynamic;
    let (host, port) = if socks {
        match tokio::time::timeout(DIAL_TIMEOUT, socks_request(&mut s)).await {
            Ok(Ok(Some(x))) => x,
            _ => return,
        }
    } else {
        (t.host, t.to_port)
    };
    let opened = tokio::time::timeout(DIAL_TIMEOUT, h.channel_open_direct_tcpip(host, port.into(), LOCALHOST, from.into())).await;
    let Ok(Ok(ch)) = opened else {
        if socks {
            let _ = s.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await; // 연결 거부
        }
        return;
    };
    if socks && s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.is_err() {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut s, &mut ch.into_stream()).await;
}

/// SOCKS5 요청을 읽는다(인증 없음, CONNECT만). 이름은 풀지 않고 서버에 그대로 넘긴다.
async fn socks_request(s: &mut TcpStream) -> std::io::Result<Option<(String, u16)>> {
    if s.read_u8().await? != 5 {
        return Ok(None);
    }
    let mut methods = vec![0u8; s.read_u8().await?.into()];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Ok(None);
    }
    s.write_all(&[5, 0]).await?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await?;
    let host = match head[3] {
        1 => std::net::Ipv4Addr::from(s.read_u32().await?).to_string(),
        4 => std::net::Ipv6Addr::from(s.read_u128().await?).to_string(),
        3 => {
            let mut name = vec![0u8; s.read_u8().await?.into()];
            s.read_exact(&mut name).await?;
            match String::from_utf8(name) {
                Ok(n) if !n.is_empty() && !n.chars().any(char::is_control) => n,
                _ => return Ok(None),
            }
        }
        _ => {
            s.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            return Ok(None);
        }
    };
    let port = s.read_u16().await?;
    if head[0] != 5 || head[1] != 1 {
        s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(None);
    }
    Ok(Some((host, port)))
}

/// 서버에서 온 연결을 내 PC에서 본 주소에 잇는다.
pub async fn serve_remote(ch: russh::Channel<russh::client::Msg>, f: Forward) {
    let work = async {
        let dial = TcpStream::connect((f.host.as_str(), f.port));
        if let Ok(Ok(mut s)) = tokio::time::timeout(DIAL_TIMEOUT, dial).await {
            let _ = s.set_nodelay(true);
            let _ = tokio::io::copy_bidirectional(&mut s, &mut ch.into_stream()).await;
        }
    };
    tokio::select! {
        _ = stopped(f.stop.clone()) => {}
        _ = work => {}
    }
}
