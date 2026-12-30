//! OSC 133 해석과 명령 완료 판단.
//!
//! 표시 형식(이 앱이 현재 셸에 넣는 설정이 내보낸다):
//!     ESC ] 133 ; A ; nt=<세션 값> BEL        프롬프트 시작
//!     ESC ] 133 ; B ; nt=<세션 값> BEL        입력 시작
//!     ESC ] 133 ; C ; nt=<세션 값> BEL        실행 시작
//!     ESC ] 133 ; D ; <종료코드> ; nt=<세션 값> BEL   실행 끝
//!     ESC ] 133 ; P ; nt=<세션 값> ; <폴더> BEL        프롬프트가 나올 때의 현재 폴더(이 앱만의 표시)
//! 종료 문자는 BEL 또는 ST(ESC \)를 받는다.
//!
//! - 세션마다 임의의 값(nonce)을 정해 표시에 넣는다. 값이 맞지 않는 표시(파일 내용 등 일반 출력에
//!   섞인 가짜 표시)는 무시하고 화면에 그대로 넘긴다.
//! - 표시가 여러 묶음에 나뉘어 도착해도 처리한다(끝이 잘린 표시는 다음 묶음까지 잠시 보관).
//! - 표시가 없는 셸에서는 프롬프트 정규식과 출력이 멈춘 시간으로 추정하고 종료 코드는 알 수 없음으로 둔다.
//! - 판단할 수 없으면 성공으로 보지 않는다(Status::Unknown).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::lang::tr;
use super::control::{Clock, InputKind};
use crate::util::{self, clen, tail};

const OSC133: &str = "\x1b]133;";
/// 이보다 긴 OSC 133은 표시로 보지 않는다
pub const MAX_MARK_LEN: usize = 1024;
pub const MAX_OUTPUT_CHARS: usize = 256 * 1024;
const TAIL_CHARS: usize = 4096;
const HISTORY: usize = 50;

fn re(s: &str) -> Regex {
    Regex::new(s).expect("정규식")
}

static ANSI_RE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\x1b\[[0-?]*[ -/]*[@-~]",             // CSI
        r"|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?", // OSC
        r"|\x1b[PX^_][^\x1b]*(?:\x1b\\)?",      // DCS 등
        r"|\x1b[@-Z\\-_]",                      // 그 밖의 ESC 하나
        r"|[\x00-\x08\x0b-\x0c\x0e-\x1f\x7f]",
    ))
});

/// 표시가 없을 때 쓰는 기본 프롬프트 모양: 줄 끝이 $ # % > 중 하나(뒤 공백 허용)
pub static DEFAULT_PROMPT_RE: LazyLock<Regex> = LazyLock::new(|| re(r"[$#%>]\s?$"));
/// 자동 적용 전에 확인하는 유닉스 셸 프롬프트 모양. '>'는 넣지 않는다
/// (네트워크 장비, Windows cmd/PowerShell 프롬프트에 셸 코드를 보내지 않기 위해).
pub static UNIX_PROMPT_RE: LazyLock<Regex> = LazyLock::new(|| re(r"[$#%]\s?$"));
/// UNIX_PROMPT_RE에 맞지만 셸이 아닌 것: 진행률(45%), psql 프롬프트(db=#, db-#, db(#, db=*#)
static NOT_SHELL_RE: LazyLock<Regex> = LazyLock::new(|| re(r#"(?:(?:^|[^\w.-])\d+(?:\.\d+)?%|[=(*'"^!-]#)\s?$"#));

/// 명령이 실행 중인데 마지막 줄이 셸 프롬프트 모양인가(sudo su, bash, ssh로 연 안쪽 셸).
/// 추정일 뿐이므로 사용자에게 알리는 데만 쓰고, 이것만으로 셸 코드를 보내지 않는다.
pub fn looks_like_shell(line: &str) -> bool {
    UNIX_PROMPT_RE.is_match(line) && !NOT_SHELL_RE.is_match(line)
}

/// 출력이 페이저에서 멈춘 모양(--More--, less의 (END)/:, 장비의 'Press any key'). 끝난 것으로 보지 않는다.
pub static PAGER_RE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?:-{1,2}\s?[Mm]ore\s?-{1,2}|<-+\s?More\s?-+>|\(END\)|Press any key to continue|",
        r"-{1,2}\s?More\s?-{0,2}\s?\(\d+%\)(?:\s?-{1,2})?|^:\s?$|lines \d+-\d+(?:/\d+)?(?: \(END\))?)\s*$",
    ))
});

/// 답할 수 있는 선택지나 키가 적힌 질문: (y/N), [Y/n], (yes/no/[fingerprint])?, (R)etry/(C)ancel:, Press Enter …
static CHOICE_RE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)(?:[(\[]\s*y(?:es)?\s*[/|][^()\n]{0,40}[)\]](?:\s*[(\[][^()\[\]\n]{0,40}[)\]])?\s*[?:>]?",
        r"|\(\w\)\w*(?:\s*[/,|]\s*(?:or\s+)?\(\w\)\w*)+\s*[?:]?",
        r"|\b(?:press|hit)\b[^\n]{0,40}\b(?:enter|return|key)\b[^\n]{0,60})\s*$",
    ))
});
static LOOSE_RE: LazyLock<Regex> = LazyLock::new(|| re(r"[^\s:：?？][^\n]*[:：?？]\s*$"));

/// 끝나지 않은 마지막 줄이 입력을 묻는 모양인가. 모양으로 추정할 뿐이다.
pub fn input_prompt(line: &str) -> Option<InputKind> {
    if line.trim().is_empty() || clen(line) > 400 {
        None
    } else if PAGER_RE.is_match(line) {
        Some(InputKind::Pager)
    } else if super::screen::asks_secret(line) {
        Some(InputKind::Secret)
    } else if CHOICE_RE.is_match(line) {
        Some(InputKind::Choice)
    } else {
        LOOSE_RE.is_match(line).then_some(InputKind::Loose)
    }
}

/// 명령 앞에 붙어 다른 프로그램을 실행하는 것들
const WRAPPERS: [&str; 7] = ["sudo", "env", "timeout", "stdbuf", "rlwrap", "busybox", "command"];

/// 상대와 한 줄씩 주고받는 접속 프로그램을 키보드 입력으로 쓰는 명령인가(nc, telnet, openssl s_client 등).
/// 입력을 파이프나 파일로 받는 것, 포트 검사(nc -z), 기다리기(nc -l)는 아니다.
pub fn is_dialog_command(command: &str) -> bool {
    let command = command.trim();
    if command.contains('<') || command.ends_with('&') {
        return false;
    }
    command.replace("&&", ";").replace("||", ";").split(';').any(|part| {
        // 파이프의 뒤쪽은 키보드가 아니라 앞 명령의 출력을 읽는다
        let mut words = part.split('|').next().unwrap_or("").split_whitespace().skip_while(|w| {
            WRAPPERS.contains(w) || w.starts_with('-') || w.contains('=') || w.starts_with(|c: char| c.is_ascii_digit())
        });
        let program = words.next().unwrap_or("");
        match program.rsplit('/').next().unwrap_or("") {
            "nc" | "ncat" | "netcat" => !words.any(|w| {
                w == "--listen" || w.starts_with('-') && !w.starts_with("--") && w.contains(['z', 'l', 'd'])
            }),
            "telnet" | "ftp" => true,
            "openssl" => words.next() == Some("s_client"),
            _ => false,
        }
    })
}

/// 상대가 암호나 계정을 묻는 응답: SMTP 334, FTP 331. 답은 사용자만 친다
static SECRET_REPLY_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:334|331)(?:\s|$)"));
/// 응답이 끝난 줄: SMTP/FTP의 '250 OK'('250-'는 이어짐), POP3의 +OK/-ERR
static REPLY_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:\d{3}(?:\s|$)|\+OK|-ERR)"));

/// 상대가 접속을 끝냈다는 응답: IMAP BYE, SMTP/FTP 221·421. 그 뒤에도 nc는 Enter를 한 번 받아야 끝난다
static BYE_RE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?i:\* BYE\b|(?:221|421)(?:\s|$)|-ERR Disconnected)"));

/// 출력의 끝이 상대가 접속을 끝냈다는 응답인가. IMAP은 LOGOUT에 '* BYE' 다음 'a4 OK Logout completed'로 답한다.
pub fn peer_closed(out: &str) -> bool {
    static TAGGED_OK: LazyLock<Regex> = LazyLock::new(|| re(r"^[A-Za-z0-9.]+ OK\b"));
    let text = strip_ansi(out);
    let mut lines = text.lines().rev().map(str::trim).filter(|l| !l.is_empty());
    let last = lines.next().unwrap_or("");
    BYE_RE.is_match(last) || TAGGED_OK.is_match(last) && lines.next().is_some_and(|l| l.starts_with("* BYE"))
}

/// is_dialog_command인 명령이 다음 줄을 기다리는가. 종류와, 출력이 멈춰 있어야 하는 시간(초)을 돌려준다.
/// out: 이 명령의 지금까지의 출력, line: 마지막 줄, typing: 사용자가 지금 키를 눌렀다
pub fn dialog_wait(out: &str, line: &str, typing: bool) -> Option<(InputKind, f64)> {
    let last = last_filled_line(out);
    if PAGER_RE.is_match(line) || last.starts_with("Trying ") {
        return None; // 페이저는 input_prompt가 찾고, 접속 중이면 아직 입력을 받지 않는다
    }
    if SECRET_REPLY_RE.is_match(&last) {
        return Some((InputKind::Secret, 0.5));
    }
    if !typing && !line.trim().is_empty() && !DEFAULT_PROMPT_RE.is_match(line) {
        return None; // 줄이 아직 끝나지 않았다
    }
    Some(match last.as_str() {
        // 아무 말도 없으면 접속 중일 수도, 이쪽이 먼저 말하기를 기다리는 것(HTTP 등)일 수도 있다
        "" => (InputKind::Loose, 3.0),
        l if REPLY_RE.is_match(l) => (InputKind::Dialog, 1.0),
        // 보낸 줄에 대한 응답이 늦는 것일 수 있어 더 기다린다(메일 본문처럼 응답이 없는 줄도 있다)
        _ => (InputKind::Dialog, 3.0),
    })
}

/// 비어 있지 않은 마지막 줄(제어 문자 제외). 없으면 빈 글자.
pub fn last_filled_line(text: &str) -> String {
    strip_ansi(text).lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string()
}

pub fn new_nonce() -> String {
    util::random_hex(8)
}

fn valid_nonce(n: &str) -> bool {
    (16..=64).contains(&n.len()) && n.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn strip_ansi(text: &str) -> String {
    ANSI_RE.replace_all(text, "").into_owned()
}

/// 제어 문자를 뺀 마지막 줄. 줄 안의 \r은 커서를 줄 처음으로 돌리므로 그 뒤만 본다.
pub fn last_line(text: &str) -> String {
    let line = text.rsplit('\n').next().unwrap_or("");
    strip_ansi(line.rsplit('\r').find(|p| !p.is_empty()).unwrap_or(""))
}

// ---------------------------------------------------------------- 표시 해석

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// 'A' | 'B' | 'C' | 'D'
    pub kind: char,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Text(String),
    Mark(Mark),
    /// 셸의 현재 폴더
    Cwd(String),
}

/// 문자열 흐름에서 이 세션의 OSC 133 표시를 골라낸다.
///
/// feed()의 결과 중 문자열은 화면에 보낼 내용이고, 올바른 표시는 빠진다.
/// 끝이 잘린 표시 후보는 다음 feed()까지 보관한다.
pub struct MarkParser {
    nonce: String,
    held: String,
}

enum End {
    /// 끝이 아직 없다
    Missing,
    /// 종료 문자의 위치와 길이
    At(usize, usize),
    /// 다른 ESC가 끼어든 깨진 표시
    Broken(usize),
}

impl MarkParser {
    pub fn new(nonce: &str) -> Self {
        assert!(valid_nonce(nonce), "nonce 형식이 올바르지 않습니다.");
        MarkParser { nonce: nonce.to_string(), held: String::new() }
    }

    pub fn has_partial(&self) -> bool {
        !self.held.is_empty()
    }

    /// 보관 중인 미완성 조각을 표시가 아닌 것으로 보고 돌려준다.
    pub fn take_partial(&mut self) -> String {
        std::mem::take(&mut self.held)
    }

    pub fn feed(&mut self, text: &str) -> Vec<Seg> {
        let buf = std::mem::take(&mut self.held) + text;
        let mut out = Vec::new();
        let mut start = 0; // 아직 내보내지 않은 문자열의 시작
        let mut pos = 0;
        while let Some(i) = buf[pos..].find('\x1b').map(|k| k + pos) {
            let rest = &buf[i..];
            if rest.len() < OSC133.len() {
                if OSC133.starts_with(rest) {
                    // 표시의 앞부분일 수 있다: 보관
                    emit(&mut out, &buf[start..i]);
                    self.held = rest.to_string();
                    return out;
                }
                pos = i + 1;
                continue;
            }
            if !rest.starts_with(OSC133) {
                pos = i + 1;
                continue;
            }
            let body = i + OSC133.len();
            match find_end(buf.as_bytes(), body) {
                End::Missing => {
                    if rest.len() <= MAX_MARK_LEN {
                        emit(&mut out, &buf[start..i]);
                        self.held = rest.to_string();
                        return out;
                    }
                    pos = i + 1; // 너무 길다: 표시가 아니다
                }
                End::Broken(at) => pos = at,
                End::At(end, len) => {
                    let mark = if end - i <= MAX_MARK_LEN { self.parse(&buf[body..end]) } else { None };
                    pos = end + len;
                    // 가짜 또는 다른 프로그램의 표시이면 화면에 그대로 둔다
                    if let Some(m) = mark {
                        emit(&mut out, &buf[start..i]);
                        out.push(m);
                        start = pos;
                    }
                }
            }
        }
        emit(&mut out, &buf[start..]);
        out
    }

    fn parse(&self, body: &str) -> Option<Seg> {
        if let Some(rest) = body.strip_prefix("P;nt=") {
            // 폴더 이름에 ;이 있을 수 있어 세션 값 뒤를 통째로 쓴다
            let path = rest.strip_prefix(&self.nonce)?.strip_prefix(';')?;
            let ok = path.starts_with('/') && !path.chars().any(char::is_control);
            return ok.then(|| Seg::Cwd(path.to_string()));
        }
        let mut parts = body.split(';');
        let kind = match parts.next()? {
            "A" => 'A',
            "B" => 'B',
            "C" => 'C',
            "D" => 'D',
            _ => return None,
        };
        let (nonces, others): (Vec<&str>, Vec<&str>) = parts.partition(|p| p.starts_with("nt="));
        if nonces.len() != 1 || nonces[0][3..] != self.nonce {
            return None;
        }
        match (kind, others.as_slice()) {
            (k, []) => Some(Seg::Mark(Mark { kind: k, exit_code: None })),
            ('D', [code]) if (1..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit()) => {
                Some(Seg::Mark(Mark { kind: 'D', exit_code: code.parse().ok() }))
            }
            _ => None,
        }
    }
}

fn emit(out: &mut Vec<Seg>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(Seg::Text(t)) = out.last_mut() {
        t.push_str(s);
    } else {
        out.push(Seg::Text(s.to_string()));
    }
}

/// BEL 또는 ST(ESC \)의 위치를 찾는다.
fn find_end(buf: &[u8], from: usize) -> End {
    let limit = buf.len().min(from + MAX_MARK_LEN);
    for k in from..limit {
        match buf[k] {
            0x07 => return End::At(k, 1),
            0x1b => {
                return match buf.get(k + 1) {
                    None => End::Missing, // ESC 뒤가 아직 안 옴
                    Some(b'\\') => End::At(k, 2),
                    Some(_) => End::Broken(k),
                };
            }
            _ => {}
        }
    }
    End::Missing
}

// ---------------------------------------------------------------- 명령 추적

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 표시로 확인
    Done,
    /// 프롬프트와 멈춘 시간으로 추정
    Estimated,
    /// 셸이 명령을 실행하지 않고 프롬프트로 돌아왔다(`!` 기록 확장 오류, 문법 오류)
    NotRun,
    /// 판단 불가
    Unknown,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Done => "done",
            Status::Estimated => "estimated",
            Status::NotRun => "not_run",
            Status::Unknown => "unknown",
        }
    }
}

/// 명령 하나의 결과.
#[derive(Debug, Clone)]
pub struct Completion {
    pub status: Status,
    pub exit_code: Option<i32>,
    pub output: String,
    pub truncated: bool,
    pub reason: String,
}

impl Completion {
    /// 표시로 끝을 확인했고 종료 코드가 0일 때만 참. 추정이나 판단 불가는 성공이 아니다.
    pub fn succeeded(&self) -> bool {
        self.status == Status::Done && self.exit_code == Some(0)
    }

    fn unknown(output: String, truncated: bool, reason: &str) -> Self {
        Completion { status: Status::Unknown, exit_code: None, output, truncated, reason: reason.to_string() }
    }
}

/// 뒷부분만 남기는 출력 버퍼.
#[derive(Debug, Default)]
struct OutBuf {
    text: String,
    chars: usize,
    truncated: bool,
}

impl OutBuf {
    fn append(&mut self, s: &str) {
        self.text.push_str(s);
        self.chars += clen(s);
        if self.chars > MAX_OUTPUT_CHARS * 2 {
            self.compact();
        }
    }

    fn compact(&mut self) {
        if self.chars > MAX_OUTPUT_CHARS {
            self.text = tail(&self.text, MAX_OUTPUT_CHARS).to_string();
            self.chars = MAX_OUTPUT_CHARS;
            self.truncated = true;
        }
    }

    fn get(&mut self) -> String {
        self.compact();
        self.text.clone()
    }
}

#[derive(Debug)]
pub struct CommandRecord {
    pub id: u64,
    pub started: f64,
    pub ended: Option<f64>,
    pub exit_code: Option<i32>,
    /// None이면 실행 중
    pub status: Option<Status>,
    pub reason: String,
    out: OutBuf,
}

impl CommandRecord {
    pub fn output(&mut self) -> String {
        self.out.get()
    }
    pub fn truncated(&self) -> bool {
        self.out.truncated
    }
}

type Record = Rc<RefCell<CommandRecord>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Marks,
    Heuristic,
}

/// 곧 보낼 명령 하나의 결과를 기다리기 위한 표. CommandTracker::expect()로 만든다.
#[derive(Debug)]
pub struct Expectation {
    pub mode: Mode,
    pub started: f64,
    record: RefCell<Option<Record>>,
    /// 추정 모드의 출력. 표시 모드에서는 시작 표시(C)가 오기 전까지의 출력
    heur: RefCell<OutBuf>,
    /// 표시 모드: 시작 표시 없이 다시 나온 프롬프트 뒤의 글자. 비어 있어야 입력 줄이 빈 것이다
    reprompt: RefCell<Option<String>>,
}

impl Expectation {
    pub fn record(&self) -> Option<Record> {
        self.record.borrow().clone()
    }
    /// 추정 모드에서 명령을 보낸 뒤(표시 모드에서는 시작 표시가 오기 전까지) 모인 출력.
    pub fn heuristic_output(&self) -> String {
        self.heur.borrow_mut().get()
    }
    /// 이 명령이 지금까지 낸 출력.
    pub fn so_far(&self) -> String {
        match self.mode {
            Mode::Marks => self.record().map(|r| r.borrow_mut().output()).unwrap_or_default(),
            Mode::Heuristic => self.heuristic_output(),
        }
    }
}

/// 세션 하나의 출력에서 명령의 시작과 끝, 출력, 종료 코드를 가려낸다.
///
/// feed()가 돌려준 조각 중 문자열은 화면으로, 표시는 이미 처리된 것이다(화면에는 보내지 않는다).
pub struct CommandTracker {
    parser: MarkParser,
    clock: Clock,
    events: Vec<Value>,
    /// 올바른 표시를 한 번이라도 받았는가
    pub marks_seen: bool,
    running: bool,
    pub current: Option<Record>,
    pub history: VecDeque<Record>,
    next_id: u64,
    tail: String,
    pub last_output: f64,
    waiting: Vec<Rc<Expectation>>,
    /// AI 가리기 또는 비밀번호 입력 중: 명령 출력 기록에 원문 대신 표시만 남긴다
    pub mask_active: bool,
    masked_run: bool,
}

impl CommandTracker {
    pub fn new(nonce: &str) -> Self {
        Self::with_clock(nonce, Rc::new(util::monotonic))
    }

    pub fn with_clock(nonce: &str, clock: Clock) -> Self {
        let now = clock();
        CommandTracker {
            parser: MarkParser::new(nonce),
            clock,
            events: Vec::new(),
            marks_seen: false,
            running: false,
            current: None,
            history: VecDeque::new(),
            next_id: 1,
            tail: String::new(),
            last_output: now,
            waiting: Vec::new(),
            mask_active: false,
            masked_run: false,
        }
    }

    pub fn has_partial(&self) -> bool {
        self.parser.has_partial()
    }

    pub fn mode(&self) -> Mode {
        if self.marks_seen { Mode::Marks } else { Mode::Heuristic }
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn tail(&self) -> &str {
        &self.tail
    }

    pub fn now(&self) -> f64 {
        (self.clock)()
    }

    /// 화면에 보낼 명령 시작/끝 이벤트를 꺼낸다.
    pub fn take_events(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.events)
    }

    // ---- 출력 처리

    pub fn feed(&mut self, text: &str) -> Vec<Seg> {
        let segs = self.parser.feed(text);
        for seg in &segs {
            match seg {
                Seg::Text(s) => self.text(s),
                Seg::Mark(m) => self.mark(*m),
                Seg::Cwd(_) => {}
            }
        }
        segs
    }

    /// 미완성 조각을 일반 출력으로 내보낸다(오래 끝이 안 오거나 연결이 끝날 때).
    pub fn flush_partial(&mut self) -> String {
        let s = self.parser.take_partial();
        if !s.is_empty() {
            self.text(&s);
        }
        s
    }

    fn text(&mut self, s: &str) {
        self.last_output = (self.clock)();
        self.tail.push_str(s);
        if self.tail.len() > TAIL_CHARS {
            self.tail = tail(&self.tail, TAIL_CHARS).to_string();
        }
        // 가린 표시 뒤의 출력은 새 줄에서 시작한다(redact가 'Password: [가려짐]결과'의 결과까지 비밀로 보지 않게)
        let resumed;
        let s = if self.mask_active {
            if self.masked_run {
                return;
            }
            self.masked_run = true;
            super::screen::mask_text_msg()
        } else if std::mem::take(&mut self.masked_run) {
            resumed = format!("\n{s}");
            &resumed
        } else {
            s
        };
        if let Some(rec) = &self.current {
            rec.borrow_mut().out.append(s);
        }
        for exp in &self.waiting {
            if exp.mode == Mode::Heuristic || exp.record.borrow().is_none() {
                exp.heur.borrow_mut().append(s);
                if let Some(after) = exp.reprompt.borrow_mut().as_mut().filter(|a| a.len() < TAIL_CHARS) {
                    after.push_str(s);
                }
            }
        }
    }

    fn mark(&mut self, m: Mark) {
        self.marks_seen = true;
        match m.kind {
            'A' => {
                // 끝 표시 없이 새 프롬프트가 나왔으면 종료 코드를 알 수 없다
                self.finish(Status::Unknown, None, tr("끝 표시 없이 프롬프트가 나타났습니다.", "A prompt appeared without an end mark."));
                self.running = false;
                self.tail.clear();
            }
            'C' => {
                self.finish(Status::Unknown, None, tr("끝 표시 없이 다음 명령이 시작됐습니다.", "The next command started without an end mark."));
                self.masked_run = false; // 새 명령의 출력에는 가린 표시를 다시 남긴다
                let id = self.next_id;
                self.next_id += 1;
                let rec = Rc::new(RefCell::new(CommandRecord {
                    id,
                    started: (self.clock)(),
                    ended: None,
                    exit_code: None,
                    status: None,
                    reason: String::new(),
                    out: OutBuf::default(),
                }));
                self.current = Some(rec.clone());
                self.running = true;
                if let Some(exp) =
                    self.waiting.iter().find(|e| e.mode == Mode::Marks && e.record.borrow().is_none())
                {
                    *exp.record.borrow_mut() = Some(rec);
                }
                self.events.push(json!({"type": "command", "phase": "start", "id": id}));
            }
            'D' => {
                // 실행 중이 아닐 때의 D는 빈 Enter 등으로 다시 그린 프롬프트다: 무시
                match m.exit_code {
                    None => self.finish(Status::Unknown, None, tr("종료 코드가 표시에 없습니다.", "The mark has no exit code.")),
                    code => self.finish(Status::Done, code, ""),
                }
                self.running = false;
            }
            _ => {
                // B(입력 시작): 명령을 보내 줄이 넘어갔는데 C 없이 프롬프트가 다시 나왔으면 실행되지 않은 것이다.
                // bash는 기록 확장 오류(`!x: event not found`)에서 A와 D도 없이 PS1만 다시 그린다.
                if let Some(exp) =
                    self.waiting.iter().find(|e| e.mode == Mode::Marks && e.record.borrow().is_none())
                    && exp.heur.borrow().text.contains('\n')
                {
                    *exp.reprompt.borrow_mut() = Some(String::new());
                }
            }
        }
    }

    fn finish(&mut self, status: Status, exit_code: Option<i32>, reason: &str) {
        let Some(rec) = self.current.take() else { return };
        let now = (self.clock)();
        {
            let mut r = rec.borrow_mut();
            r.ended = Some(now);
            r.status = Some(status);
            r.exit_code = exit_code;
            r.reason = reason.to_string();
            self.events.push(json!({
                "type": "command", "phase": "end", "id": r.id, "status": status.as_str(),
                "exitCode": exit_code, "durationMs": ((now - r.started) * 1000.0) as i64,
            }));
        }
        if self.history.len() >= HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(rec);
    }

    // ---- 결과 기다리기

    /// 명령을 보내기 직전에 부른다. 표시가 동작 중이면 다음 C 표시를, 아니면 이후 출력을 묶는다.
    pub fn expect(&mut self) -> Rc<Expectation> {
        let exp = Rc::new(Expectation {
            mode: self.mode(),
            started: (self.clock)(),
            record: RefCell::new(None),
            heur: RefCell::new(OutBuf::default()),
            reprompt: RefCell::new(None),
        });
        self.waiting.push(exp.clone());
        self.masked_run = false;
        exp
    }

    pub fn cancel(&mut self, exp: &Rc<Expectation>) {
        self.waiting.retain(|e| !Rc::ptr_eq(e, exp));
    }

    /// 지금 판단할 수 있으면 결과를, 아직이면 None을 돌려준다.
    pub fn check(&self, exp: &Expectation, quiet: f64, prompt_re: &Regex) -> Option<Completion> {
        if exp.mode == Mode::Marks {
            let Some(rec) = exp.record() else { return self.check_not_run(exp, quiet) };
            let mut r = rec.borrow_mut();
            let status = r.status?;
            return Some(Completion {
                status,
                exit_code: r.exit_code,
                output: r.output(),
                truncated: r.truncated(),
                reason: r.reason.clone(),
            });
        }
        // 추정: 무언가 출력이 있었고, quiet초 동안 조용하고, 마지막 줄이 프롬프트처럼 보임
        let mut heur = exp.heur.borrow_mut();
        if heur.chars == 0
            || (self.clock)() - self.last_output < quiet
            || !prompt_re.is_match(&last_line(&self.tail))
        {
            return None;
        }
        Some(Completion {
            status: Status::Estimated,
            exit_code: None,
            output: heur.get(),
            truncated: heur.truncated,
            reason: tr("프롬프트 모양과 출력이 멈춘 시간으로 추정했습니다. 종료 코드는 알 수 없습니다.", "Estimated from the shape of the prompt and how long output has been idle. The exit code is unknown.").into(),
        })
    }

    /// 시작 표시 없이 빈 프롬프트로 돌아와 조용하면 셸이 명령을 실행하지 않은 것이다.
    /// 프롬프트 뒤에 글자가 있으면(histverify가 되돌려 놓은 명령 등) 판단하지 않는다. 다음 명령이 그 뒤에 붙을 수 있다.
    fn check_not_run(&self, exp: &Expectation, quiet: f64) -> Option<Completion> {
        let empty = exp.reprompt.borrow().as_ref().is_some_and(|s| strip_ansi(s).trim().is_empty());
        // wait_result의 가장 짧은 제한 시간(1초) 안에 판단되어야 한다
        if !empty || (self.clock)() - self.last_output < quiet.min(0.5) {
            return None;
        }
        let mut heur = exp.heur.borrow_mut();
        Some(Completion {
            status: Status::NotRun,
            exit_code: None,
            output: heur.get(),
            truncated: heur.truncated,
            reason: tr("셸이 명령을 실행하지 않고 프롬프트로 돌아왔습니다.", "The shell returned to the prompt without running the command.").into(),
        })
    }

    /// 시간 안에 판단하지 못했을 때의 결과(성공 아님).
    pub fn timed_out(&self, exp: &Expectation) -> Completion {
        if exp.mode == Mode::Marks {
            return match exp.record() {
                None => Completion::unknown(
                    String::new(),
                    false,
                    tr("명령 시작 표시가 오지 않았습니다. 셸이 아닌 프로그램이 입력을 받았을 수 있습니다.", "No command start mark arrived. A program other than the shell may have received the input."),
                ),
                Some(rec) => {
                    let mut r = rec.borrow_mut();
                    let out = r.output();
                    let cut = r.truncated();
                    Completion::unknown(out, cut, tr("시간 안에 명령이 끝나지 않았습니다(아직 실행 중일 수 있음).", "The command did not finish in time (it may still be running)."))
                }
            };
        }
        let mut heur = exp.heur.borrow_mut();
        let out = heur.get();
        Completion::unknown(out, heur.truncated, tr("시간 안에 끝났는지 판단하지 못했습니다.", "Could not determine in time whether it finished."))
    }
}

// ---------------------------------------------------------------- 현재 셸 설정

/// bash 4.4 이상: PS0(실행 시작)과 PROMPT_COMMAND(실행 끝, 프롬프트 시작)를 쓴다.
/// - 기존 PROMPT_COMMAND(문자열이든 배열이든)를 앞뒤로 감싸 보존한다. 줄바꿈으로 이어 붙여
///   기존 값이 ';'로 끝나도 문법 오류가 나지 않게 한다.
/// - 배열은 bash 5.1부터 모두 실행된다. 그 전 버전은 첫 항목만 실행하므로 문자열로 감싼다.
/// - 프롬프트마다 현재 폴더를 알린다(파일 탭이 따라갈 때만 쓴다. 제어 문자가 있거나 긴 이름은 뺀다).
/// - $?는 __nt_pre에서 받아 두고 두 함수가 그 값으로 return해, 사용자 PROMPT_COMMAND와 PS1이
///   원래 종료 코드를 보게 한다.
/// - 같은 셸에 두 번 적용해도 한 번만 감싼다.
/// - 홑따옴표와 '!'를 쓰지 않는다(바깥 eval '...' 안에 들어가고, 히스토리 확장을 피하려고).
const BASH: &str = include_str!("setup_bash.txt");
/// zsh: preexec(실행 시작)과 precmd(실행 끝, 프롬프트 시작). 우리 precmd를 맨 앞에 두어
/// 다른 precmd보다 먼저 원래 $?를 받는다.
const ZSH: &str = include_str!("setup_zsh.txt");

/// 현재 셸에 입력할 설정 한 줄(끝의 Enter 포함).
///
/// - 앞에 공백을 두어 HISTCONTROL=ignorespace 등이 켜진 셸에서는 기록에 남지 않게 한다.
/// - bash/zsh 코드는 eval '...' 안에 넣어, 다른 sh 계열 셸이 문법 오류 없이 건너뛰게 한다.
/// - 서버의 .bashrc 같은 파일은 건드리지 않는다. 이 셸이 끝나면 설정도 사라진다.
pub fn setup_line(nonce: &str) -> String {
    assert!(valid_nonce(nonce), "nonce 형식이 올바르지 않습니다.");
    let bash = BASH.trim_end().replace("@N@", nonce);
    let zsh = ZSH.trim_end().replace("@N@", nonce);
    format!(
        " if [ -n \"${{BASH_VERSION-}}\" ]; then eval '{bash}'; \
         elif [ -n \"${{ZSH_VERSION-}}\" ]; then eval '{zsh}'; fi\r"
    )
}

/// 출력에서 설정 줄이 메아리친 줄만 뺀다. 메아리가 없으면 None.
///
/// 셸의 줄 편집기는 화면 너비마다 공백과 \r 등을 끼워 넣으므로 제어 문자와 공백을 빼고 비교한다.
/// 줄바꿈으로 끝난 줄만 뺀다(끝나지 않은 줄에는 다른 내용이 이어질 수 있다).
pub fn strip_setup_echo(text: &str, nonce: &str) -> Option<String> {
    const MIN_PIECE: usize = 16; // 이보다 짧은 조각은 우연히 같을 수 있어 남긴다
    let squeeze = |s: &str| strip_ansi(s).split_whitespace().collect::<String>();
    let setup = squeeze(&setup_line(nonce));
    let mut found = false;
    let rest = text
        .split_inclusive('\n')
        .filter(|line| {
            let key = squeeze(line);
            let echo = line.ends_with('\n')
                && (key.contains(nonce) || key.len() >= MIN_PIECE && setup.contains(&key));
            found |= echo;
            !echo
        })
        .collect();
    found.then_some(rest)
}

#[cfg(test)]
#[path = "shell_marks_tests.rs"]
mod tests;
