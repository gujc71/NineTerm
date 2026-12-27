//! SFTP(버전 3) 클라이언트.
//!
//! 같은 SSH 연결에서 연 채널 위에서 동작한다. 파일 이름을 바이트 그대로 받아 UTF-8이 아닌 이름을 가려낼 수
//! 있고, 새 파일은 '이미 있으면 실패 + 소유자만 읽기·쓰기'로 만든다. 읽기와 쓰기는 요청을 여러 개 겹쳐 보낸다.
//! files/transfer.rs, files/manage.rs, files/compare.rs(읽기만)만 이 모듈을 쓴다.

use crate::lang::tr;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::rc::Rc;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

/// 한 번에 읽고 쓰는 크기
pub const BLOCK: usize = 32 * 1024;
/// 겹쳐 보내는 요청 수
const WINDOW: usize = 32;
const MAX_PACKET: usize = 1024 * 1024;

/// 사용자에게 보여 줄 수 있는 서버 쪽 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteError {
    NotFound,
    Permission,
    Unsupported,
    Other(String),
}

impl RemoteError {
    pub fn msg(s: impl Into<String>) -> Self {
        RemoteError::Other(s.into())
    }
    pub fn lost() -> Self {
        Self::msg(tr("연결이 끊어졌습니다.", "The connection was lost."))
    }
}

impl fmt::Display for RemoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RemoteError::NotFound => tr("서버에 파일이나 폴더가 없습니다.", "The file or folder does not exist on the server."),
            RemoteError::Permission => tr("권한이 없습니다.", "Permission denied."),
            RemoteError::Unsupported => tr("서버가 지원하지 않는 작업입니다.", "The server does not support this operation."),
            RemoteError::Other(s) => s,
        })
    }
}
impl std::error::Error for RemoteError {}

pub type RResult<T> = Result<T, RemoteError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RStat {
    pub size: u64,
    pub mode: Option<u32>,
    pub is_dir: bool,
    pub is_link: bool,
    /// 수정 시각(초). 전송하는 동안 파일이 바뀌었는지 볼 때 쓴다
    pub mtime: Option<i64>,
    /// 소유자와 그룹 번호. 편집한 파일의 소유자를 유지할 때 쓴다
    pub ids: Option<(u32, u32)>,
}

/// 서버 폴더 목록의 한 항목. bad이면 이름을 UTF-8로 해석하지 못해 전송할 수 없다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct REntry {
    pub name: String,
    pub st: RStat,
    pub mtime: Option<i64>,
    /// 소유자와 그룹. 서버가 이름을 알려 주지 않으면 번호, 그것도 없으면 빈 글자
    pub owner: String,
    pub group: String,
    pub bad: bool,
}

#[async_trait(?Send)]
pub trait RemoteReader {
    /// 다음 조각. 끝이면 None.
    async fn read(&mut self) -> RResult<Option<Vec<u8>>>;
}

#[async_trait(?Send)]
pub trait RemoteWriter {
    async fn write(&mut self, data: &[u8]) -> RResult<()>;
    /// 보낸 것이 모두 받아들여졌는지 확인하고 닫는다. 쓴 크기를 돌려준다.
    async fn finish(self: Box<Self>) -> RResult<u64>;
}

/// 서버 파일 시스템. 테스트에서는 메모리 위의 가짜로 바꾼다.
#[async_trait(?Send)]
pub trait Sftp {
    /// 없으면 None. 링크를 따라가지 않는다.
    async fn lstat(&self, path: &str) -> RResult<Option<RStat>>;
    /// 없으면 None. 링크를 따라간다.
    async fn stat(&self, path: &str) -> RResult<Option<RStat>>;
    async fn open_read(&self, path: &str) -> RResult<Box<dyn RemoteReader>>;
    /// 새 파일을 만든다(이미 있으면 실패). 처음에는 소유자만 읽고 쓰게 만든다.
    async fn create_new(&self, path: &str) -> RResult<Box<dyn RemoteWriter>>;
    async fn rename_over(&self, src: &str, dst: &str) -> RResult<()>;
    /// 대상이 이미 있으면 실패한다.
    async fn rename_new(&self, src: &str, dst: &str) -> RResult<()>;
    async fn remove(&self, path: &str) -> RResult<()>;
    async fn mkdir(&self, path: &str) -> RResult<()>;
    /// 빈 폴더만 지운다.
    async fn rmdir(&self, path: &str) -> RResult<()>;
    /// 빈 파일을 서버의 기본 권한으로 만든다(이미 있으면 실패).
    async fn create_empty(&self, path: &str) -> RResult<()>;
    async fn chmod(&self, path: &str, mode: u32) -> RResult<()>;
    async fn chown(&self, path: &str, ids: (u32, u32)) -> RResult<()>;
    /// 폴더 목록('.', '..' 제외). limit개를 넘으면 그 뒤는 읽지 않는다.
    async fn listdir(&self, path: &str, limit: usize) -> RResult<Vec<REntry>>;
    async fn realpath(&self, path: &str) -> RResult<String>;
    fn close(&self);
}

// ---------------------------------------------------------------- 패킷

const INIT: u8 = 1;
const VERSION: u8 = 2;
const OPEN: u8 = 3;
const CLOSE: u8 = 4;
const READ: u8 = 5;
const WRITE: u8 = 6;
const LSTAT: u8 = 7;
const SETSTAT: u8 = 9;
const OPENDIR: u8 = 11;
const READDIR: u8 = 12;
const REMOVE: u8 = 13;
const MKDIR: u8 = 14;
const RMDIR: u8 = 15;
const REALPATH: u8 = 16;
const STAT: u8 = 17;
const RENAME: u8 = 18;
const STATUS: u8 = 101;
const HANDLE: u8 = 102;
const DATA: u8 = 103;
const NAME: u8 = 104;
const ATTRS: u8 = 105;
const EXTENDED: u8 = 200;

const FLAG_READ: u32 = 0x1;
const FLAG_WRITE_CREAT_EXCL: u32 = 0x2 | 0x8 | 0x20;
const ATTR_UIDGID: u32 = 0x2;
const ATTR_PERMISSIONS: u32 = 0x4;
const POSIX_RENAME: &str = "posix-rename@openssh.com";

#[derive(Default)]
struct Enc(Vec<u8>);

impl Enc {
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn u64(mut self, v: u64) -> Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn bytes(self, b: &[u8]) -> Self {
        let mut s = self.u32(b.len() as u32);
        s.0.extend(b);
        s
    }
}

fn enc() -> Enc {
    Enc::default()
}

struct Dec<'a>(&'a [u8]);

fn malformed() -> RemoteError {
    RemoteError::msg(tr("SFTP 오류: 서버의 응답을 해석할 수 없습니다.", "SFTP error: the server's response could not be interpreted."))
}

impl<'a> Dec<'a> {
    fn take(&mut self, n: usize) -> RResult<&'a [u8]> {
        if self.0.len() < n {
            return Err(malformed());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u32(&mut self) -> RResult<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> RResult<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn bytes(&mut self) -> RResult<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    /// (정보, 수정 시각, 소유자·그룹 번호)
    fn attrs(&mut self) -> RResult<(RStat, Option<i64>, Option<(u32, u32)>)> {
        let flags = self.u32()?;
        let mut st = RStat::default();
        let mut mtime = None;
        let mut ids = None;
        if flags & 0x1 != 0 {
            st.size = self.u64()?;
        }
        if flags & ATTR_UIDGID != 0 {
            ids = Some((self.u32()?, self.u32()?));
        }
        if flags & ATTR_PERMISSIONS != 0 {
            let mode = self.u32()?;
            st.mode = Some(mode);
            st.is_dir = mode & 0o170000 == 0o040000;
            st.is_link = mode & 0o170000 == 0o120000;
        }
        if flags & 0x8 != 0 {
            self.take(4)?;
            mtime = Some(self.u32()? as i64);
        }
        if flags & 0x8000_0000 != 0 {
            for _ in 0..self.u32()? {
                self.bytes()?;
                self.bytes()?;
            }
        }
        st.mtime = mtime;
        st.ids = ids;
        Ok((st, mtime, ids))
    }
}

/// `ls -l` 모양의 설명에서 소유자와 그룹 이름을 꺼낸다. SFTP 버전 3은 이름을 따로 주지 않는다.
/// 그룹 이름에 공백이 있을 수 있어(예: domain users) 크기 앞까지를 그룹으로 본다. 다른 모양이면 None.
fn owner_names(long: &[u8], size: u64) -> Option<(String, String)> {
    let long = String::from_utf8_lossy(long);
    let f: Vec<&str> = long.split_whitespace().collect();
    if f.len() < 6 || f[0].len() < 10 || !f[0].starts_with(['-', 'd', 'l', 'b', 'c', 'p', 's']) {
        return None;
    }
    let size = size.to_string();
    let end = f.iter().skip(4).position(|x| *x == size).map_or(4, |i| i + 4);
    Some((f[2].to_string(), f[3..end].join(" ")))
}

struct Reply {
    kind: u8,
    body: Vec<u8>,
}

impl Reply {
    /// STATUS 응답을 해석한다. (EOF이면 Ok(false), 성공이면 Ok(true))
    fn status(&self) -> RResult<bool> {
        if self.kind != STATUS {
            return Err(malformed());
        }
        let mut d = Dec(&self.body);
        let code = d.u32()?;
        let text = d.bytes().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        match code {
            0 => Ok(true),
            1 => Ok(false),
            2 | 10 => Err(RemoteError::NotFound),
            3 => Err(RemoteError::Permission),
            6 | 7 => Err(RemoteError::lost()),
            8 => Err(RemoteError::Unsupported),
            14 => Err(RemoteError::msg(tr("서버 디스크 공간이 부족합니다.", "The server is out of disk space."))),
            _ => Err(RemoteError::msg(trf!("SFTP 오류: {}", "SFTP error: {}", if text.is_empty() { tr("실패", "failure") } else { &text }))),
        }
    }

    fn done(&self) -> RResult<()> {
        self.status()?.then_some(()).ok_or_else(malformed)
    }

    fn expect(&self, kind: u8) -> RResult<Dec<'_>> {
        if self.kind == kind {
            return Ok(Dec(&self.body));
        }
        self.status()?;
        Err(malformed())
    }
}

// ---------------------------------------------------------------- 클라이언트

struct Shared {
    out: RefCell<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    waiting: RefCell<HashMap<u32, oneshot::Sender<Reply>>>,
    next_id: Cell<u32>,
}

type Pending = oneshot::Receiver<Reply>;

impl Shared {
    /// 요청을 보내고 응답을 받을 곳을 돌려준다. 보내는 순서는 부른 순서와 같다.
    fn send(&self, kind: u8, body: Enc) -> Pending {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        let (tx, rx) = oneshot::channel();
        let mut pkt = Vec::with_capacity(body.0.len() + 9);
        pkt.extend((body.0.len() as u32 + 5).to_be_bytes());
        pkt.push(kind);
        pkt.extend(id.to_be_bytes());
        pkt.extend(body.0);
        if let Some(out) = self.out.borrow().as_ref() {
            if out.send(pkt).is_ok() {
                self.waiting.borrow_mut().insert(id, tx);
            }
        }
        rx
    }

    fn shut(&self) {
        *self.out.borrow_mut() = None;
        self.waiting.borrow_mut().clear(); // 기다리던 요청은 '연결이 끊어졌습니다'로 끝난다
    }
}

async fn reply(p: Pending) -> RResult<Reply> {
    p.await.map_err(|_| RemoteError::lost())
}

/// 놓으면 서버의 파일 핸들도 닫는다.
struct Handle {
    sh: Rc<Shared>,
    id: Option<Vec<u8>>,
}

impl Handle {
    fn id(&self) -> &[u8] {
        self.id.as_deref().unwrap_or_default()
    }
    async fn close(mut self) -> RResult<()> {
        let id = self.id.take().unwrap_or_default();
        reply(self.sh.send(CLOSE, enc().bytes(&id))).await?.done()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            drop(self.sh.send(CLOSE, enc().bytes(&id)));
        }
    }
}

pub struct SftpClient {
    sh: Rc<Shared>,
    posix_rename: bool,
}

impl SftpClient {
    /// SFTP 서브시스템이 시작된 채널 위에서 버전을 맞춘다.
    pub async fn start<S: AsyncRead + AsyncWrite + 'static>(stream: S) -> RResult<Self> {
        let (mut rd, mut wr) = tokio::io::split(stream);
        let lost = |_| RemoteError::lost();
        wr.write_all(&[0, 0, 0, 5, INIT, 0, 0, 0, 3]).await.map_err(lost)?;
        wr.flush().await.map_err(lost)?;
        let (kind, body) = read_packet(&mut rd).await.ok_or_else(RemoteError::lost)?;
        if kind != VERSION {
            return Err(malformed());
        }
        let mut d = Dec(&body);
        d.u32()?;
        let mut posix_rename = false;
        while !d.0.is_empty() {
            let name = d.bytes()?;
            d.bytes()?;
            posix_rename |= name == POSIX_RENAME.as_bytes();
        }
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let sh = Rc::new(Shared {
            out: RefCell::new(Some(tx)),
            waiting: RefCell::default(),
            next_id: Cell::new(1),
        });
        tokio::task::spawn_local(async move {
            while let Some(pkt) = rx.recv().await {
                if wr.write_all(&pkt).await.is_err() || wr.flush().await.is_err() {
                    return;
                }
            }
            let _ = wr.shutdown().await;
        });
        let weak = Rc::downgrade(&sh);
        tokio::task::spawn_local(async move {
            while let Some((kind, body)) = read_packet(&mut rd).await {
                let Some(sh) = weak.upgrade() else { return };
                let Ok(id) = Dec(&body).u32() else { break };
                // 기다리는 쪽이 이미 없으면(취소됨) 버린다
                let tx = sh.waiting.borrow_mut().remove(&id);
                if let Some(tx) = tx {
                    let _ = tx.send(Reply { kind, body: body[4..].to_vec() });
                }
            }
            if let Some(sh) = weak.upgrade() {
                sh.shut();
            }
        });
        Ok(SftpClient { sh, posix_rename })
    }

    async fn call(&self, kind: u8, body: Enc) -> RResult<Reply> {
        reply(self.sh.send(kind, body)).await
    }

    async fn attrs(&self, kind: u8, path: &str) -> RResult<Option<RStat>> {
        let r = self.call(kind, enc().bytes(path.as_bytes())).await?;
        match r.expect(ATTRS) {
            Ok(mut d) => Ok(Some(d.attrs()?.0)),
            Err(RemoteError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn handle(&self, kind: u8, body: Enc) -> RResult<Handle> {
        let r = self.call(kind, body).await?;
        let id = r.expect(HANDLE)?.bytes()?.to_vec();
        Ok(Handle { sh: self.sh.clone(), id: Some(id) })
    }
}

async fn read_packet<R: AsyncRead + Unpin>(rd: &mut R) -> Option<(u8, Vec<u8>)> {
    let len = rd.read_u32().await.ok()? as usize;
    if !(1..=MAX_PACKET).contains(&len) {
        return None;
    }
    let kind = rd.read_u8().await.ok()?;
    let mut body = vec![0; len - 1];
    rd.read_exact(&mut body).await.ok()?;
    Some((kind, body))
}

struct Reader {
    h: Handle,
    /// 순서대로 보낸 읽기 요청(위치, 크기, 응답)
    queue: VecDeque<(u64, usize, Pending)>,
    next: u64,
    eof: bool,
}

impl Reader {
    fn request(&self, off: u64, len: usize) -> (u64, usize, Pending) {
        (off, len, self.h.sh.send(READ, enc().bytes(self.h.id()).u64(off).u32(len as u32)))
    }
}

#[async_trait(?Send)]
impl RemoteReader for Reader {
    async fn read(&mut self) -> RResult<Option<Vec<u8>>> {
        if self.eof {
            return Ok(None);
        }
        while self.queue.len() < WINDOW {
            let r = self.request(self.next, BLOCK);
            self.queue.push_back(r);
            self.next += BLOCK as u64;
        }
        let (off, len, p) = self.queue.pop_front().unwrap();
        let r = reply(p).await?;
        if r.kind == STATUS && !r.status()? {
            self.eof = true;
            self.queue.clear();
            return Ok(None);
        }
        let data = r.expect(DATA)?.bytes()?.to_vec();
        if data.is_empty() || data.len() > len {
            return Err(malformed());
        }
        if data.len() < len {
            // 요청보다 적게 왔다: 빠진 부분을 먼저 읽는다
            let r = self.request(off + data.len() as u64, len - data.len());
            self.queue.push_front(r);
        }
        Ok(Some(data))
    }
}

struct Writer {
    h: Handle,
    queue: VecDeque<Pending>,
    off: u64,
}

#[async_trait(?Send)]
impl RemoteWriter for Writer {
    async fn write(&mut self, data: &[u8]) -> RResult<()> {
        for part in data.chunks(BLOCK) {
            let p = self.h.sh.send(WRITE, enc().bytes(self.h.id()).u64(self.off).bytes(part));
            self.queue.push_back(p);
            self.off += part.len() as u64;
            while self.queue.len() >= WINDOW {
                reply(self.queue.pop_front().unwrap()).await?.done()?;
            }
        }
        Ok(())
    }

    async fn finish(mut self: Box<Self>) -> RResult<u64> {
        while let Some(p) = self.queue.pop_front() {
            reply(p).await?.done()?;
        }
        self.h.close().await?;
        Ok(self.off)
    }
}

#[async_trait(?Send)]
impl Sftp for SftpClient {
    async fn lstat(&self, path: &str) -> RResult<Option<RStat>> {
        self.attrs(LSTAT, path).await
    }

    async fn stat(&self, path: &str) -> RResult<Option<RStat>> {
        self.attrs(STAT, path).await
    }

    async fn open_read(&self, path: &str) -> RResult<Box<dyn RemoteReader>> {
        let h = self.handle(OPEN, enc().bytes(path.as_bytes()).u32(FLAG_READ).u32(0)).await?;
        Ok(Box::new(Reader { h, queue: VecDeque::new(), next: 0, eof: false }))
    }

    async fn create_new(&self, path: &str) -> RResult<Box<dyn RemoteWriter>> {
        let body = enc().bytes(path.as_bytes()).u32(FLAG_WRITE_CREAT_EXCL).u32(ATTR_PERMISSIONS).u32(0o600);
        let h = self.handle(OPEN, body).await?;
        Ok(Box::new(Writer { h, queue: VecDeque::new(), off: 0 }))
    }

    async fn rename_over(&self, src: &str, dst: &str) -> RResult<()> {
        let pair = |e: Enc| e.bytes(src.as_bytes()).bytes(dst.as_bytes());
        if self.posix_rename {
            match self.call(EXTENDED, pair(enc().bytes(POSIX_RENAME.as_bytes()))).await?.done() {
                Err(RemoteError::Unsupported) => {}
                other => return other,
            }
        }
        // posix-rename을 지원하지 않는 서버: 기존 파일을 옆 이름으로 비켜 둔 뒤 이름을 바꾼다.
        // 바꾸지 못하면 기존 파일을 되돌린다(백업이 없는 업로드도 있으므로 먼저 지우지 않는다).
        if self.stat(dst).await?.is_none() {
            return self.call(RENAME, pair(enc())).await?.done();
        }
        let side = format!("{dst}.nineterm-old-{}", crate::util::random_hex(4));
        self.rename_new(dst, &side).await?;
        match self.call(RENAME, pair(enc())).await.and_then(|r| r.done()) {
            Ok(()) => {
                let _ = self.remove(&side).await; // 못 지워도 새 파일은 이미 제자리에 있다
                Ok(())
            }
            Err(e) => {
                let _ = self.rename_new(&side, dst).await;
                Err(e)
            }
        }
    }

    async fn rename_new(&self, src: &str, dst: &str) -> RResult<()> {
        self.call(RENAME, enc().bytes(src.as_bytes()).bytes(dst.as_bytes())).await?.done()
    }

    async fn mkdir(&self, path: &str) -> RResult<()> {
        self.call(MKDIR, enc().bytes(path.as_bytes()).u32(0)).await?.done()
    }

    async fn rmdir(&self, path: &str) -> RResult<()> {
        self.call(RMDIR, enc().bytes(path.as_bytes())).await?.done()
    }

    async fn create_empty(&self, path: &str) -> RResult<()> {
        self.handle(OPEN, enc().bytes(path.as_bytes()).u32(FLAG_WRITE_CREAT_EXCL).u32(0)).await?.close().await
    }

    async fn remove(&self, path: &str) -> RResult<()> {
        self.call(REMOVE, enc().bytes(path.as_bytes())).await?.done()
    }

    async fn chmod(&self, path: &str, mode: u32) -> RResult<()> {
        self.call(SETSTAT, enc().bytes(path.as_bytes()).u32(ATTR_PERMISSIONS).u32(mode)).await?.done()
    }

    async fn chown(&self, path: &str, (uid, gid): (u32, u32)) -> RResult<()> {
        self.call(SETSTAT, enc().bytes(path.as_bytes()).u32(ATTR_UIDGID).u32(uid).u32(gid)).await?.done()
    }

    async fn listdir(&self, path: &str, limit: usize) -> RResult<Vec<REntry>> {
        let h = self.handle(OPENDIR, enc().bytes(path.as_bytes())).await?;
        let mut out = Vec::new();
        while out.len() <= limit {
            let r = self.call(READDIR, enc().bytes(h.id())).await?;
            if r.kind == STATUS && !r.status()? {
                break;
            }
            let mut d = r.expect(NAME)?;
            for _ in 0..d.u32()? {
                let raw = d.bytes()?;
                let long = d.bytes()?;
                let (st, mtime, ids) = d.attrs()?;
                if raw == b"." || raw == b".." {
                    continue;
                }
                let name = String::from_utf8_lossy(raw).into_owned();
                let (owner, group) = owner_names(long, st.size)
                    .or_else(|| ids.map(|(u, g)| (u.to_string(), g.to_string())))
                    .unwrap_or_default();
                out.push(REntry { bad: std::str::from_utf8(raw).is_err(), name, st, mtime, owner, group });
            }
        }
        out.truncate(limit + 1);
        Ok(out)
    }

    async fn realpath(&self, path: &str) -> RResult<String> {
        let r = self.call(REALPATH, enc().bytes(path.as_bytes())).await?;
        let mut d = r.expect(NAME)?;
        if d.u32()? == 0 {
            return Err(malformed());
        }
        Ok(String::from_utf8_lossy(d.bytes()?).into_owned())
    }

    fn close(&self) {
        *self.sh.out.borrow_mut() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_and_group_from_long_name() {
        let get = |l: &str, n| owner_names(l.as_bytes(), n);
        let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(get("-rw-r--r--    1 root     adm          1234 Jan  1 00:00 a.txt", 1234), pair("root", "adm"));
        assert_eq!(get("drwxr-xr-x    ? 1000     1000         4096 Jan  1  2020 4096", 4096), pair("1000", "1000"));
        assert_eq!(get("-rw-r--r--    1 kim      domain users       12 Jan  1 00:00 b", 12), pair("kim", "domain users"));
        // 크기가 맞지 않으면 한 단어만
        assert_eq!(get("-rw-r--r--    1 kim      staff       12 Jan  1 00:00 b", 0), pair("kim", "staff"));
        for bad in ["", "a.txt", "rw 1 2 3 4 5 6 7"] {
            assert_eq!(get(bad, 0), None, "{bad}");
        }
    }

    #[test]
    fn attrs_give_numeric_ids() {
        let b = enc().u32(0x2 | ATTR_PERMISSIONS).u32(1000).u32(50).u32(0o100644).0;
        let (st, mtime, ids) = Dec(&b).attrs().unwrap();
        assert_eq!((st.mode, mtime, ids), (Some(0o100644), None, Some((1000, 50))));
    }
}
