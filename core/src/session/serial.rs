//! 시리얼(COM 포트) Transport. 네트워크 장비의 콘솔에 쓴다.
//!
//! - Windows의 동기 핸들은 읽기와 쓰기를 동시에 하지 못하므로, 스레드 하나가 짧은 제한 시간의 읽기와 쓰기를 번갈아 한다.
//! - 로그인은 사용자가 터미널에서 직접 한다. 파일 전송과 터널은 없다.

use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc as std_mpsc, Arc};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::mpsc;
use windows_sys::Win32::Devices::Communication as com;
use windows_sys::Win32::Storage::FileSystem::QueryDosDeviceW;

use super::base::{ClosedCallback, ConnectError, OutputCallback, Transport};
use super::ssh::os_error;
use crate::lang::tr;
use crate::store::ext::{com_port, Serial};

const READ_SIZE: usize = 4096;
/// 받은 것이 없을 때 쓰기를 확인하기까지의 시간(ms)
const READ_WAIT: u32 = 15;
/// 상대가 흐름 제어로 막고 있을 때 쓰기를 포기하는 시간(ms)
const WRITE_WAIT: u32 = 1000;

pub struct SerialParams {
    pub port: String,
    pub set: Serial,
}

enum Event {
    Data(Vec<u8>),
    Lost,
}

pub struct SerialTransport {
    params: SerialParams,
    callbacks: RefCell<Option<(OutputCallback, ClosedCallback)>>,
    tx: RefCell<Option<std_mpsc::Sender<Vec<u8>>>>,
    paused: Arc<AtomicBool>,
    closed: Cell<bool>,
    me: Weak<SerialTransport>,
}

/// DCB의 비트 필드. 이진 모드는 항상 켠다.
pub fn dcb_flags(s: &Serial) -> u32 {
    const BINARY: u32 = 1;
    const PARITY: u32 = 1 << 1;
    const CTS_FLOW: u32 = 1 << 2;
    const DTR_ENABLE: u32 = 1 << 4;
    const OUT_X: u32 = 1 << 8;
    const IN_X: u32 = 1 << 9;
    const RTS_ENABLE: u32 = 1 << 12;
    const RTS_HANDSHAKE: u32 = 2 << 12;
    let parity = if s.parity == "none" { 0 } else { PARITY };
    BINARY | DTR_ENABLE | parity | match s.flow.as_str() {
        "hardware" => CTS_FLOW | RTS_HANDSHAKE,
        "software" => OUT_X | IN_X | RTS_ENABLE,
        _ => RTS_ENABLE,
    }
}

fn open(p: &SerialParams) -> std::io::Result<std::fs::File> {
    let name = com_port(&p.port).ok_or(std::io::ErrorKind::InvalidInput)?;
    let f = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\{name}"))?;
    let h = f.as_raw_handle();
    let ok = |r: i32| if r == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) };
    // SAFETY: 살아 있는 핸들과 크기를 채운 구조체를 넘긴다
    unsafe {
        let mut dcb: com::DCB = std::mem::zeroed();
        dcb.DCBlength = size_of::<com::DCB>() as u32;
        ok(com::GetCommState(h as _, &mut dcb))?;
        dcb.BaudRate = p.set.baud;
        dcb.ByteSize = p.set.data;
        dcb.Parity = match p.set.parity.as_str() {
            "odd" => com::ODDPARITY,
            "even" => com::EVENPARITY,
            _ => com::NOPARITY,
        };
        dcb.StopBits = if p.set.stop == 2 { com::TWOSTOPBITS } else { com::ONESTOPBIT };
        dcb._bitfield = dcb_flags(&p.set);
        (dcb.XonChar, dcb.XoffChar, dcb.XonLim, dcb.XoffLim) = (0x11, 0x13, 512, 512);
        ok(com::SetCommState(h as _, &dcb))?;
        // 받은 것이 있으면 바로, 없으면 READ_WAIT까지만 기다린다
        let t = com::COMMTIMEOUTS {
            ReadIntervalTimeout: u32::MAX,
            ReadTotalTimeoutMultiplier: u32::MAX,
            ReadTotalTimeoutConstant: READ_WAIT,
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: WRITE_WAIT,
        };
        ok(com::SetCommTimeouts(h as _, &t))?;
    }
    Ok(f)
}

/// 읽기와 쓰기를 번갈아 한다. 쓰는 쪽이 닫히거나 장치가 없어지면 끝난다.
fn pump(mut f: impl Read + Write, rx: std_mpsc::Receiver<Vec<u8>>, paused: Arc<AtomicBool>, out: mpsc::UnboundedSender<Event>) {
    let mut buf = vec![0u8; READ_SIZE];
    let mut left: Vec<u8> = Vec::new();
    loop {
        loop {
            match rx.try_recv() {
                Ok(d) => left.extend(d),
                Err(std_mpsc::TryRecvError::Empty) => break,
                Err(std_mpsc::TryRecvError::Disconnected) => return,
            }
        }
        if !left.is_empty() {
            match f.write(&left) {
                // 0바이트: 흐름 제어로 막혀 있다. 버리지 않고 다음에 이어서 쓴다
                Ok(n) => drop(left.drain(..n)),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
                Err(_) => break,
            }
        }
        if paused.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(READ_WAIT.into()));
            continue;
        }
        match f.read(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                if out.send(Event::Data(buf[..n].to_vec())).is_err() {
                    return;
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
            Err(_) => break,
        }
    }
    let _ = out.send(Event::Lost);
}

/// 지금 있는 COM 포트 이름(번호 순).
pub fn ports() -> Vec<String> {
    let mut buf = vec![0u16; 64 * 1024];
    // SAFETY: 이름 없이 부르면 모든 장치 이름을 buf 크기 안에서 채운다
    let n = unsafe { QueryDosDeviceW(std::ptr::null(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let mut out: Vec<String> = buf[..n.min(buf.len())]
        .split(|c| *c == 0)
        .filter_map(|w| com_port(&String::from_utf16_lossy(w)))
        .collect();
    out.sort_by_key(|p| p[3..].parse::<u32>().unwrap_or(0));
    out.dedup();
    out
}

impl SerialTransport {
    pub fn new(params: SerialParams) -> Rc<Self> {
        Rc::new_cyclic(|me| SerialTransport {
            params,
            callbacks: RefCell::new(None),
            tx: RefCell::new(None),
            paused: Arc::default(),
            closed: Cell::new(false),
            me: me.clone(),
        })
    }

    fn run(&self, f: impl Read + Write + Send + 'static) {
        let (tx, rx) = std_mpsc::channel();
        let (out, mut events) = mpsc::unbounded_channel();
        let paused = self.paused.clone();
        std::thread::spawn(move || pump(f, rx, paused, out));
        *self.tx.borrow_mut() = Some(tx);
        let me = self.me.clone();
        tokio::task::spawn_local(async move {
            while let Some(ev) = events.recv().await {
                let Some(t) = me.upgrade() else { return };
                match ev {
                    Event::Data(d) => {
                        let cb = t.callbacks.borrow().as_ref().map(|c| c.0.clone());
                        if let (Some(cb), false) = (cb, t.closed.get()) {
                            cb(&d);
                        }
                    }
                    Event::Lost => t.report_closed(Some(tr("시리얼 포트와의 연결이 끊어졌습니다.", "The connection to the serial port was lost.").into())),
                }
            }
        });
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
impl Transport for SerialTransport {
    fn set_callbacks(&self, on_output: OutputCallback, on_closed: ClosedCallback) {
        *self.callbacks.borrow_mut() = Some((on_output, on_closed));
    }

    async fn connect(&self) -> Result<(), ConnectError> {
        let p = SerialParams { port: self.params.port.clone(), set: self.params.set.clone() };
        let name = p.port.clone();
        let f = tokio::task::spawn_blocking(move || open(&p))
            .await
            .unwrap_or_else(|_| Err(std::io::ErrorKind::Other.into()))
            .map_err(|e| ConnectError::Other(trf!("{name}을(를) 열 수 없습니다: {}", "Cannot open {name}: {}", os_error(&e))))?;
        self.run(f);
        Ok(())
    }

    fn write(&self, data: &[u8]) {
        if let Some(tx) = &*self.tx.borrow() {
            let _ = tx.send(data.to_vec());
        }
    }

    fn resize(&self, _cols: u16, _rows: u16) {}

    async fn close(&self) {
        self.report_closed(None);
    }

    fn pause_reading(&self) {
        self.paused.store(true, Relaxed);
    }

    fn resume_reading(&self) {
        self.paused.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{run_real, wait_for};
    use std::sync::Mutex;

    /// 쓴 것을 그대로 돌려주는 가짜 포트. fail이면 읽기가 실패한다(장치를 뽑은 것)
    #[derive(Clone, Default)]
    struct Loop(Arc<Mutex<Vec<u8>>>, Arc<AtomicBool>);

    impl Read for Loop {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.1.load(Relaxed) {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            let mut d = self.0.lock().unwrap();
            let n = d.len().min(b.len());
            b[..n].copy_from_slice(&d[..n]);
            d.drain(..n);
            drop(d);
            if n == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(n)
        }
    }
    impl Write for Loop {
        /// 한 번에 3바이트만 받는다(나눠 써도 순서대로 모두 가는지)
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let n = b.len().min(3);
            self.0.lock().unwrap().extend(&b[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn bytes_go_both_ways_and_unplugging_is_reported() {
        run_real(async {
            let t = SerialTransport::new(SerialParams { port: "COM1".into(), set: Serial::default() });
            let (got, closed) = (Rc::new(RefCell::new(Vec::<u8>::new())), Rc::new(RefCell::new(None)));
            let (g, c) = (got.clone(), closed.clone());
            t.set_callbacks(Rc::new(move |d| g.borrow_mut().extend(d)), Rc::new(move |r| *c.borrow_mut() = Some(r)));
            let port = Loop::default();
            t.run(port.clone());
            t.write(b"show version\r");
            wait_for("시리얼 응답", || got.borrow().as_slice() == b"show version\r").await;
            port.1.store(true, Relaxed);
            wait_for("끊김", || closed.borrow().is_some()).await;
            assert!(closed.borrow().clone().unwrap().is_some());
        });
    }

    #[test]
    fn flags_follow_settings() {
        let set = |flow: &str, parity: &str| Serial { flow: flow.into(), parity: parity.into(), ..Serial::default() };
        assert_eq!(dcb_flags(&set("none", "none")), 1 | 1 << 4 | 1 << 12);
        assert_eq!(dcb_flags(&set("hardware", "even")), 1 | 1 << 1 | 1 << 2 | 1 << 4 | 2 << 12);
        assert_eq!(dcb_flags(&set("software", "none")), 1 | 1 << 4 | 1 << 8 | 1 << 9 | 1 << 12);
        assert!(ports().iter().all(|p| p.starts_with("COM")));
    }
}
