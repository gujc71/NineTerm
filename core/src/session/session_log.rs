//! 세션 로그: 터미널에 보인 글자를 사용자가 고른 파일에 줄 단위로 남긴다.
//!
//! - 기본은 꺼짐이고 탭마다 사용자가 직접 켠다. AI 도구가 아니며 내용을 AI에 보내지 않는다.
//! - 비밀번호를 묻는 줄의 답, 'AI 가리기' 중의 화면, 전체 화면 프로그램(vim 등)의 내용은 남기지 않는다.
//!   사용자의 키 입력은 기록하지 않고, 서버가 화면에 보인 것만 남긴다.
//! - 느린 디스크가 화면을 멈추지 않게 다른 스레드에서 쓴다.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc};

use super::screen::ScreenText;

/// 한 번에 넘기는 줄 수(ScreenText가 보관하는 줄보다 적어야 한다)
const LINES_AT_ONCE: usize = 1000;

pub struct SessionLog {
    pub path: PathBuf,
    time: bool,
    text: ScreenText,
    tx: Option<mpsc::Sender<String>>,
    failed: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SessionLog {
    /// 파일을 새로 만든다(덮어쓸지는 저장 창이 이미 물었다).
    pub fn create(path: &Path, title: &str, time: bool) -> std::io::Result<Self> {
        let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
        f.write_all(b"\xef\xbb\xbf")?;
        writeln!(f, "# {title} {}\r", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"))?;
        f.flush()?;
        let (tx, rx) = mpsc::channel::<String>();
        let failed = Arc::new(AtomicBool::new(false));
        let bad = failed.clone();
        let thread = std::thread::spawn(move || {
            while let Ok(first) = rx.recv() {
                let r = std::iter::once(first).chain(rx.try_iter()).try_for_each(|s| f.write_all(s.as_bytes()));
                if r.and_then(|()| f.flush()).is_err() {
                    bad.store(true, Relaxed);
                    return;
                }
            }
        });
        Ok(SessionLog { path: path.into(), time, text: ScreenText::new(), tx: Some(tx), failed, thread: Some(thread) })
    }

    fn send(&self, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        let stamp = if self.time { chrono::Local::now().format("[%H:%M:%S] ").to_string() } else { String::new() };
        let text: String = lines.iter().map(|l| format!("{stamp}{l}\r\n")).collect();
        if let Some(tx) = &self.tx {
            let _ = tx.send(text);
        }
    }

    /// 화면에 보인 글자. 쓰지 못하게 됐으면 false(디스크가 찼거나 파일이 없어짐).
    pub fn feed(&mut self, text: &str, masked: bool) -> bool {
        self.text.masked = masked;
        let mut rest = text;
        while !rest.is_empty() {
            let cut = rest.match_indices('\n').nth(LINES_AT_ONCE - 1).map_or(rest.len(), |(i, _)| i + 1);
            self.text.feed(&rest[..cut]);
            rest = &rest[cut..];
            let lines = self.text.take_lines();
            self.send(lines);
        }
        !self.failed.load(Relaxed)
    }

    /// 프롬프트가 다시 나왔다: 비밀번호 입력 상태를 푼다.
    pub fn clear_sensitive(&mut self) {
        self.text.clear_sensitive();
    }
}

impl Drop for SessionLog {
    /// 끝나지 않은 줄까지 쓰고 파일을 닫는다.
    fn drop(&mut self) {
        let last = self.text.current_line();
        if !last.trim().is_empty() {
            self.send(vec![last.trim_end().to_string()]);
        }
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_lines_without_secrets_or_full_screen_programs() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.log");
        let mut l = SessionLog::create(&p, "web-01", false).unwrap();
        for part in [
            "\x1b[32m$\x1b[0m ls\r\n한", "글.txt\r\n", "50%\r100%\r\n", "[sudo] password for u: ", "hunter2-secret\r\n", "root\r\n",
            "\x1b[?1049h", "VIM SCREEN\r\n", "\x1b[?1049l", "$ ex",
        ] {
            assert!(l.feed(part, false));
        }
        l.feed("\r\n", false);
        l.feed("HIDDEN\r\n", true);
        l.feed("$ exit", false);
        drop(l);
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.starts_with("\u{feff}# web-01 "));
        for want in ["$ ls\r\n한글.txt\r\n100%\r\n", "root\r\n", "$ ex\r\n", "$ exit\r\n"] {
            assert!(s.contains(want), "{want:?} in {s:?}");
        }
        for bad in ["hunter2", "VIM", "HIDDEN", "\x1b", "50%"] {
            assert!(!s.contains(bad), "{bad}");
        }
    }

    #[test]
    fn many_lines_in_one_chunk_are_all_written() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("b.log");
        let mut l = SessionLog::create(&p, "x", true).unwrap();
        l.feed(&(0..5000).map(|i| format!("{i}\n")).collect::<String>(), false);
        drop(l);
        let s = std::fs::read_to_string(&p).unwrap();
        assert_eq!(s.lines().count(), 5001);
        assert!(s.trim_end().ends_with("] 4999"));
        assert!(SessionLog::create(&dir.path().join("no/such/x.log"), "x", false).is_err());
    }
}
