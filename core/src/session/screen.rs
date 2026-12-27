//! AI가 읽는 화면 텍스트.
//!
//! - 서버 출력에서 제어 문자를 빼고 줄 단위로 모은다(완전한 터미널 에뮬레이션은 아니다: \r, \b,
//!   줄 지우기, 좌우 이동, 글자 삽입·삭제 정도만 반영한다). 한글 등 넓은 글자는 두 칸으로 센다.
//! - 대체 화면(vim, top 등)이 켜지고 꺼지는 것을 감지한다. 묶음 경계에서 나뉜 표시도 처리한다.
//! - 마지막 줄이 비밀번호 입력 문구처럼 보이면 '민감' 상태로 보고, 그동안의 출력은 AI용 화면에 남기지 않는다.
//! - 사용자가 'AI 가리기'를 켜도 마찬가지로 남기지 않는다.

use crate::lang::tr;
use std::collections::VecDeque;
use std::sync::LazyLock;

use regex::{Captures, Regex};

const MAX_LINES: usize = 2000;
const MAX_LINE_CHARS: usize = 2000;
pub fn mask_text_msg() -> &'static str {
    tr("[가려짐]", "[masked]")
}
/// "\x1b[?1049h"의 길이 - 1 이상
const ALT_CARRY: usize = 10;
/// 넓은 글자의 둘째 칸
const FILL: char = '\0';

/// 터미널에서 두 칸을 차지하는 글자인가(한글, 한자, 가나, 전각, 그림 문자)
fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115f | 0x2e80..=0x303e | 0x3041..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f | 0xff00..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1f64f | 0x1f900..=0x1f9ff
        | 0x20000..=0x3fffd)
}

fn re(s: &str) -> Regex {
    Regex::new(s).expect("정규식")
}

static ALT_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\x1b\[\?(?:1049|1047|47)([hl])"));
static CSI_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\x1b\[([0-?]*)([ -/]*)([@-~])"));
static OSC_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)"));
static OTHER_ESC_RE: LazyLock<Regex> = LazyLock::new(|| re(r"\x1b[PX^_][^\x1b]*\x1b\\|\x1b[@-Z\\-_]|\x1b."));

/// 비밀번호를 묻는 문구(마지막 줄 끝에 있을 때)
static SENSITIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)(?:password|passphrase|passcode|\bpin|비밀번호|암호)[^\n]{0,40}[:：]\s*$",
        // 사용자가 AI 작업 중에 답할 수 있으므로 토큰, 키, 일회용 코드를 묻는 줄도 가린다
        r"|\b(?:secret|token|api[ _-]?key|access key|verification code|otp)\b[^\n]{0,40}[:：]\s*$",
        r"|\[sudo\][^\n]*[:：]\s*$",
        r"|enter\s+pass[^\n]*$",
    ))
});

/// 이 줄이 비밀번호, 토큰 같은 비밀을 묻는 문구인가
pub fn asks_secret(line: &str) -> bool {
    SENSITIVE_RE.is_match(line)
}

#[derive(Default)]
pub struct ScreenText {
    lines: VecDeque<String>,
    /// 현재 줄의 칸들(넓은 글자는 글자와 FILL 두 칸)
    cur: Vec<char>,
    col: usize,
    carry: String,
    pub alt_screen: bool,
    /// 사용자 'AI 가리기'
    pub masked: bool,
    /// 비밀번호 입력 문구 감지
    pub sensitive: bool,
    mask_noted: bool,
    /// 입력 시작 표시(B)가 왔을 때의 프롬프트 줄. 화면을 다 보지 못한 뒤에는 None
    prompt: Option<Vec<char>>,
}

impl ScreenText {
    pub fn new() -> Self {
        Self::default()
    }

    /// 대체 화면 감지: 이번 묶음에서 바뀐 상태 목록(true=켜짐, false=꺼짐)
    fn scan_alt(&mut self, text: &str) -> Vec<bool> {
        let buf = std::mem::take(&mut self.carry) + text;
        let mut changes = Vec::new();
        let mut last_end = 0;
        for m in ALT_RE.captures_iter(&buf) {
            changes.push(&m[1] == "h");
            last_end = m.get(0).unwrap().end();
        }
        // 끝부분에 표시의 앞부분이 걸려 있을 수 있으니 조금 남겨 둔다
        let mut start = last_end.max(buf.len().saturating_sub(ALT_CARRY));
        while !buf.is_char_boundary(start) {
            start += 1;
        }
        if let Some(i) = buf[start..].rfind('\x1b') {
            self.carry = buf[start + i..].to_string();
        }
        changes
    }

    /// 화면에 보낸 문자열을 받는다. 대체 화면 상태 변화를 돌려준다.
    pub fn feed(&mut self, text: &str) -> Vec<bool> {
        let changes = self.scan_alt(text);
        if let Some(&last) = changes.last() {
            self.alt_screen = last;
        }
        if self.alt_screen || !changes.is_empty() {
            // 대체 화면 안의 내용은 줄 단위 화면이 아니므로 기록하지 않는다
            // (켜고 끄는 표시가 든 묶음도 섞여 있으므로 건너뛴다)
            self.prompt = None;
            return changes;
        }
        if self.masked || self.sensitive {
            self.note_mask();
            if text.contains('\n') {
                // 비밀번호 입력 뒤 줄이 바뀌면 민감 상태를 푼다(사용자 가리기는 그대로)
                self.sensitive = false;
            }
            return changes;
        }
        self.mask_noted = false;
        self.write(&strip(text));
        self.check_sensitive();
        changes
    }

    fn push_line(&mut self, line: String) {
        if self.lines.len() >= MAX_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    /// 입력 시작 표시(B)가 왔다: 커서 앞까지가 프롬프트다.
    pub fn mark_prompt(&mut self) {
        let seen = !self.masked && !self.sensitive && !self.alt_screen;
        let line = &self.cur[..self.col.min(self.cur.len())];
        // 빈 프롬프트는 지워진 줄과 구분할 수 없어 쓰지 않는다
        self.prompt = (seen && line.iter().any(|c| !c.is_whitespace())).then(|| line.to_vec());
    }

    /// 현재 줄에 프롬프트만 있는가. 프롬프트를 모르면 None.
    pub fn only_prompt(&self) -> Option<bool> {
        let p = self.prompt.as_ref()?;
        (!self.masked && !self.sensitive).then(|| self.cur == *p && self.col == p.len())
    }

    fn note_mask(&mut self) {
        self.prompt = None;
        if !self.mask_noted {
            if !self.cur.is_empty() {
                self.end_line();
            }
            self.col = 0;
            self.push_line(mask_text_msg().to_string());
            self.mask_noted = true;
        }
    }

    fn check_sensitive(&mut self) {
        if SENSITIVE_RE.is_match(&self.current_line()) {
            self.sensitive = true;
        }
    }

    /// 끝난 줄을 꺼내고 비운다(세션 로그용).
    pub fn take_lines(&mut self) -> Vec<String> {
        self.lines.drain(..).collect()
    }

    pub fn clear_sensitive(&mut self) {
        self.sensitive = false;
    }

    fn end_line(&mut self) {
        let line = self.current_line().trim_end().to_string();
        self.push_line(line);
        self.cur.clear();
        self.col = 0;
    }

    fn write(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' => self.end_line(),
                '\r' => self.col = 0,
                '\u{8}' => self.col = self.col.saturating_sub(1),
                // 줄 끝까지 지우기(strip이 바꿔 넣음)
                '\u{1}' => self.cur.truncate(self.col),
                // 커서 오른쪽 이동, 글자 삭제, 빈칸 삽입(strip이 바꿔 넣음)
                '\u{2}' => self.col = (self.col + 1).min(MAX_LINE_CHARS),
                '\u{3}' if self.col < self.cur.len() => {
                    self.cur.remove(self.col);
                }
                '\u{4}' if self.col < self.cur.len() && self.cur.len() < MAX_LINE_CHARS => {
                    self.cur.insert(self.col, ' ')
                }
                '\t' => self.put(' '),
                c if c >= ' ' => self.put(c),
                _ => {}
            }
        }
    }

    fn put(&mut self, ch: char) {
        self.put_cell(ch);
        if is_wide(ch) {
            self.put_cell(FILL);
        }
        // 넓은 글자의 앞 칸만 덮었으면 남은 뒤 칸은 빈칸이다
        if self.cur.get(self.col) == Some(&FILL) {
            self.cur[self.col] = ' ';
        }
    }

    fn put_cell(&mut self, ch: char) {
        while self.cur.len() < self.col.min(MAX_LINE_CHARS) {
            self.cur.push(' ');
        }
        if self.col < self.cur.len() {
            if ch != FILL && self.cur[self.col] == FILL && self.col > 0 {
                self.cur[self.col - 1] = ' ';
            }
            self.cur[self.col] = ch;
        } else if self.col < MAX_LINE_CHARS {
            self.cur.push(ch);
        }
        self.col += 1;
    }

    /// 최근 n줄(현재 줄 포함).
    pub fn text(&self, n: usize) -> String {
        let mut lines: Vec<String> = self.lines.iter().cloned().collect();
        if !self.cur.is_empty() {
            lines.push(self.current_line().trim_end().to_string());
        }
        lines[lines.len().saturating_sub(n)..].join("\n")
    }

    pub fn current_line(&self) -> String {
        self.cur.iter().filter(|c| **c != FILL).collect()
    }
}

/// 제어 시퀀스를 뺀다. 줄 편집에 쓰는 것만 한 글자로 바꿔 남긴다:
/// 줄 지우기(CSI K, J) \x01, 왼쪽 이동 \b, 오른쪽 이동 \x02, 글자 삭제 \x03, 빈칸 삽입 \x04.
fn strip(text: &str) -> String {
    let text = text.replace(['\u{1}', '\u{2}', '\u{3}', '\u{4}'], "");
    let count = |m: &Captures| m[1].parse::<usize>().unwrap_or(1).clamp(1, 500);
    let text = OSC_RE.replace_all(&text, "");
    let text = CSI_RE.replace_all(&text, |m: &Captures| match &m[3] {
        "K" | "J" if matches!(&m[1], "" | "0") => "\u{1}".to_string(),
        "D" => "\u{8}".repeat(count(m)),
        "C" => "\u{2}".repeat(count(m)),
        "P" => "\u{3}".repeat(count(m)),
        "@" => "\u{4}".repeat(count(m)),
        _ => String::new(),
    });
    OTHER_ESC_RE.replace_all(&text, "").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_line() {
        let mut s = ScreenText::new();
        s.feed("ab\x1b[31mc\x1b[0m\x08\x08X\r\nnext\rN\x1b[K한글");
        assert_eq!(s.text(10), "aXc\nN한글");
        assert_eq!(s.text(1), "N한글");
        assert_eq!(s.text(0), "");
    }

    #[test]
    fn knows_when_only_prompt_is_left() {
        let mut s = ScreenText::new();
        assert_eq!(s.only_prompt(), None);
        s.feed("나@서버:~$ ");
        s.mark_prompt();
        assert_eq!(s.only_prompt(), Some(true));
        // (출력, 프롬프트만 남았는가)
        for (out, empty) in [
            ("ls", false),
            ("\x08\x08\x1b[K", true),
            ("한글", false),
            ("\x08\x08\x1b[K", false),
            ("\x08\x08\x1b[K", true),
            (" ", false), // 빈칸 하나도 입력이다
            ("\x08\x1b[K", true),
            ("\x07", true),
            // Home, 오른쪽 한 칸, 뒤 지우기: a가 남는다
            ("abc\x08\x08\x08\x1b[C\x1b[K", false),
            ("\x08\x1b[P", true),
            // 앞에 끼워 넣은 뒤 하나만 지우면 남는다
            ("b\x08\x1b[1@a\x1b[P", false),
            ("\x08\x1b[K", true),
        ] {
            s.feed(out);
            assert_eq!(s.only_prompt(), Some(empty), "{out:?}");
        }
        assert_eq!(s.text(1), "나@서버:~$");
        // 가리는 동안에는 줄을 보지 못하므로 판단하지 않는다
        s.masked = true;
        s.feed("x");
        s.masked = false;
        assert_eq!(s.only_prompt(), None);
    }

    #[test]
    fn alt_screen_split_and_ignored() {
        let mut s = ScreenText::new();
        assert!(s.feed("$ vim\r\n\x1b[?10").is_empty());
        assert_eq!(s.feed("49hSECRET"), vec![true]);
        assert!(s.alt_screen);
        s.feed("inside\n");
        assert_eq!(s.feed("\x1b[?1049l"), vec![false]);
        s.feed("$ ");
        assert!(!s.text(50).contains("SECRET") && !s.text(50).contains("inside"));
    }

    #[test]
    fn password_prompt_hides_until_newline() {
        for p in ["Password: ", "[sudo] password for kim: ", "암호: ", "Enter passphrase for key '/x': ", "비밀번호："] {
            let mut s = ScreenText::new();
            s.feed(p);
            assert!(s.sensitive, "{p}");
            s.feed("hunter2");
            s.feed("\r\n");
            assert!(!s.sensitive);
            s.feed("ok\r\n");
            assert!(!s.text(100).contains("hunter2"));
            assert!(s.text(100).contains(mask_text_msg()));
            assert!(s.text(100).ends_with("ok"));
        }
        let mut s = ScreenText::new();
        s.feed("the password policy\r\n$ ");
        assert!(!s.sensitive);
    }

    #[test]
    fn user_mask() {
        let mut s = ScreenText::new();
        s.masked = true;
        s.feed("secret1\nsecret2\n");
        s.masked = false;
        s.feed("shown\n");
        assert_eq!(s.text(10), "[가려짐]\nshown");
    }
}
