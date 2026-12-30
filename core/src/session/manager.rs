//! 세션 소유와 출력 분배.
//!
//! - 서버 출력은 접속 인코딩의 증분 디코더로 풀고(한글이 두 묶음으로 나뉘어도 깨지지 않게),
//!   UTF-8로 다시 묶어 약 16ms마다 화면으로 보낸다.
//! - 화면이 쓰기를 끝냈다고 알려 온 양(ack)을 세어, 밀린 양이 많으면 서버 읽기를 멈춘다.
//! - 사용자 입력은 InputControl을 거쳐서만 서버로 간다.
//! - 명령 완료 감지(OSC 133): 출력에서 이 세션의 표시를 골라내 명령별 출력과 종료 코드를 가린다.
//!   접속 직후 셸 프롬프트가 보이고 사용자가 아직 아무것도 치지 않았으면 현재 셸에 설정 한 줄을
//!   입력한다(control.rs를 거쳐서). 그 줄이 화면에 메아리치는 부분은 표시가 확인될 때까지 잡아 두었다가
//!   버리고, 확인되지 않으면 설정 줄의 메아리만 빼고 보여 준다.
//!
//! 이 모듈의 객체는 모두 코어 스레드(LocalSet) 안에서만 쓴다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::rc::{Rc, Weak};
use std::time::Duration;

use regex::Regex;
use serde_json::{json, Value};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::lang::tr;
use super::base::{ConnectError, Transport};
use super::control::{fill_password, ControlState, InputControl, InputKind, InputWait, Kind, Origin, TransferGrant};
use super::encoding::{Charset, IncrementalDecoder};
use super::screen::ScreenText;
use super::session_log::SessionLog;
use super::shell_marks::{
    dialog_wait, input_prompt, is_dialog_command, last_line, looks_like_shell, new_nonce, setup_line, strip_setup_echo, CommandTracker, Completion, Expectation,
    Mark, Mode, Seg, DEFAULT_PROMPT_RE, UNIX_PROMPT_RE,
};
use crate::util;

const FLUSH_INTERVAL: Duration = Duration::from_millis(16);
/// 마지막 키의 메아리를 기다리는 시간(초)
const ECHO_WAIT: f64 = 0.3;
pub const HIGH_WATER: usize = 256 * 1024;
pub const LOW_WATER: usize = 64 * 1024;

// 명령 완료 감지 설정 시점
/// 접속 후 출력이 이만큼 멈추면 프롬프트가 나온 것으로 본다
const SETUP_QUIET: f64 = 0.4;
/// 출력이 계속 나와도 이 시간이 지나면 판단한다
const SETUP_MAX_WAIT: f64 = 5.0;
/// 설정 줄을 보낸 뒤 표시가 이 안에 안 오면 추정 모드
const SETUP_TIMEOUT: Duration = Duration::from_secs(3);
/// 끝이 잘린 표시 후보를 보관하는 최대 시간
const PARTIAL_HOLD: Duration = Duration::from_millis(200);

pub fn setup_notice_msg() -> &'static str {
    tr("\x1b[2m[NineTerm] 명령 완료 감지를 이 셸에만 적용했습니다. \
서버 파일은 바꾸지 않았습니다.\x1b[0m\r\n", "\x1b[2m[NineTerm] Command tracking was applied to this shell only. No server files were changed.\x1b[0m\r\n")
}

/// 명령 완료 감지 상태
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarksState {
    /// 접속 설정에서 끔
    Off,
    /// 프롬프트 기다리는 중
    Waiting,
    /// 설정 줄을 보내고 표시 기다리는 중
    Applying,
    /// 표시 동작 중
    Active,
    /// 셸 프롬프트를 못 찾았거나 표시가 안 옴(추정 모드)
    Unavailable,
    /// 설정 전에 사용자가 입력해서 자동 적용을 건너뜀
    Skipped,
}

impl MarksState {
    pub fn as_str(self) -> &'static str {
        match self {
            MarksState::Off => "off",
            MarksState::Waiting => "waiting",
            MarksState::Applying => "applying",
            MarksState::Active => "active",
            MarksState::Unavailable => "unavailable",
            MarksState::Skipped => "skipped",
        }
    }
}

/// 화면으로 보내는 통로. 블로킹하지 않아야 한다.
pub trait OutputSink {
    /// UTF-8 바이트를 화면으로 보낸다.
    fn send_output(&self, sid: &str, data: &[u8]);
    /// 세션 상태 변화 등 이벤트를 화면으로 보낸다.
    fn send_event(&self, event: Value);
}

pub type ControlListener = Rc<dyn Fn(ControlState, ControlState, &str)>;

/// 놓으면 취소되는 작업/타이머.
struct Task(JoinHandle<()>);

impl Task {
    fn spawn(f: impl Future<Output = ()> + 'static) -> Self {
        Task(tokio::task::spawn_local(f))
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Flow {
    pending: Vec<u8>,
    unacked: usize,
    paused: bool,
}

pub struct Session {
    pub sid: String,
    pub name: String,
    pub transport: Rc<dyn Transport>,
    control: RefCell<InputControl>,
    /// AI가 읽는 화면
    pub screen: RefCell<ScreenText>,
    pub tracker: RefCell<CommandTracker>,
    listeners: RefCell<Vec<(u64, ControlListener)>>,
    next_listener: Cell<u64>,
    /// 프롬프트에 사용자가 치다 만 글자가 있을 수 있음
    typed_since_prompt: Cell<bool>,
    /// 새 줄에서 친 글자 수. 방향키, Tab, 한글 등으로 셀 수 없게 되면 None
    typed_count: Cell<Option<usize>>,
    last_typed: Cell<f64>,
    /// Auto 모드: 경고 없는 AI 명령과 sudo 조회를 묻지 않고 실행. 접속할 때마다 꺼진 상태로 시작한다.
    auto_mode: Cell<bool>,
    decoder: RefCell<IncrementalDecoder>,
    sink: Rc<dyn OutputSink>,
    flow: RefCell<Flow>,
    closed: Cell<bool>,
    // 명령 완료 감지
    shell_integration: bool,
    pub nonce: String,
    marks_state: Cell<MarksState>,
    user_typed: Cell<bool>,
    got_output: Cell<bool>,
    typed_while_applying: Cell<bool>,
    /// 표시가 없는 안쪽 셸(sudo su 등)의 프롬프트에 있는 것 같다
    inner_shell: Cell<bool>,
    inner_task: RefCell<Option<Task>>,
    /// 설정 줄의 시간 제한. 다시 적용하면 이전 타이머가 새 적용을 끝내지 않게 바꿔 넣는다
    apply_task: RefCell<Option<Task>>,
    hold: RefCell<Option<String>>,
    flush_task: RefCell<Option<Task>>,
    partial_task: RefCell<Option<Task>>,
    tasks: RefCell<Vec<Task>>,
    pub last_expectation: RefCell<Option<Rc<Expectation>>>,
    /// 마지막으로 보낸 AI 명령이 상대와 한 줄씩 주고받는 프로그램이다(nc, telnet 등)
    dialog: Cell<bool>,
    /// 승인 창에서 보낸 비밀번호. 터미널에 메아리로 보이므로 AI에 보내기 전에 가린다(메모리에만)
    secrets: RefCell<Vec<String>>,
    /// 사용자가 켠 세션 로그
    log: RefCell<Option<SessionLog>>,
    /// 셸이 마지막으로 알린 현재 폴더(사용자의 파일 탭에만 쓴다. AI에 보내지 않음)
    cwd: RefCell<String>,
    me: Weak<Session>,
}

impl Session {
    pub fn new(
        sid: String, name: String, transport: Rc<dyn Transport>, charset: Charset, sink: Rc<dyn OutputSink>,
        shell_integration: bool,
    ) -> Rc<Self> {
        let nonce = new_nonce();
        Rc::new_cyclic(|me| Session {
            sid,
            name,
            control: RefCell::new(InputControl::new(transport.clone(), charset)),
            transport,
            screen: RefCell::new(ScreenText::new()),
            tracker: RefCell::new(CommandTracker::new(&nonce)),
            listeners: RefCell::default(),
            next_listener: Cell::new(1),
            typed_since_prompt: Cell::new(false),
            typed_count: Cell::new(Some(0)),
            last_typed: Cell::new(0.0),
            auto_mode: Cell::new(false),
            decoder: RefCell::new(charset.decoder()),
            sink,
            flow: RefCell::new(Flow { pending: Vec::new(), unacked: 0, paused: false }),
            closed: Cell::new(false),
            shell_integration,
            nonce,
            marks_state: Cell::new(if shell_integration { MarksState::Waiting } else { MarksState::Off }),
            user_typed: Cell::new(false),
            got_output: Cell::new(false),
            typed_while_applying: Cell::new(false),
            inner_shell: Cell::new(false),
            inner_task: RefCell::new(None),
            apply_task: RefCell::new(None),
            hold: RefCell::new(None),
            flush_task: RefCell::new(None),
            partial_task: RefCell::new(None),
            tasks: RefCell::default(),
            last_expectation: RefCell::new(None),
            dialog: Cell::new(false),
            secrets: RefCell::default(),
            log: RefCell::default(),
            cwd: RefCell::default(),
            me: me.clone(),
        })
    }

    // ---- 상태 조회

    pub fn closed(&self) -> bool {
        self.closed.get()
    }
    pub fn auto_mode(&self) -> bool {
        self.auto_mode.get()
    }
    /// 마지막 AI 명령이 nc, telnet처럼 한 줄씩 주고받는 프로그램인가
    pub fn dialog(&self) -> bool {
        self.dialog.get()
    }
    pub fn marks_state(&self) -> MarksState {
        self.marks_state.get()
    }
    pub fn paused(&self) -> bool {
        self.flow.borrow().paused
    }
    pub fn unacked(&self) -> usize {
        self.flow.borrow().unacked
    }
    pub fn state(&self) -> ControlState {
        self.control.borrow().state()
    }
    pub fn task_id(&self) -> u64 {
        self.control.borrow().task_id()
    }
    pub fn grant_valid(&self, grant: &Rc<TransferGrant>) -> bool {
        self.control.borrow().grant_valid(grant)
    }

    /// 입력 제어를 바꾸는 유일한 길. 빌림을 놓은 뒤 상태 변화를 화면과 AI 작업에 알린다.
    pub fn ctl<R>(&self, f: impl FnOnce(&mut InputControl) -> R) -> R {
        let (res, changes, wait) = {
            let mut c = self.control.borrow_mut();
            let id = |c: &InputControl| c.input_wait().map(|w| w.seq);
            let before = id(&c);
            let res = f(&mut c);
            let wait = (id(&c) != before).then(|| c.input_wait().map(|w| w.kind));
            (res, c.take_changes(), wait)
        };
        if let Some(kind) = wait {
            self.event(json!({"type": "inputwait", "on": kind.is_some(), "secret": kind == Some(InputKind::Secret)}));
        }
        for ch in changes {
            self.event(json!({
                "type": "control", "state": ch.new.as_str(), "reason": ch.reason, "origin": ch.origin.as_str(),
            }));
            let listeners: Vec<ControlListener> = self.listeners.borrow().iter().map(|(_, f)| f.clone()).collect();
            for l in listeners {
                l(ch.old, ch.new, &ch.reason);
            }
        }
        res
    }

    pub fn add_control_listener(&self, f: ControlListener) -> u64 {
        let id = self.next_listener.get();
        self.next_listener.set(id + 1);
        self.listeners.borrow_mut().push((id, f));
        id
    }

    pub fn remove_control_listener(&self, id: u64) {
        self.listeners.borrow_mut().retain(|(i, _)| *i != id);
    }

    // ---- 출력

    pub fn on_output(&self, data: &[u8]) {
        if self.closed() {
            return;
        }
        let text = self.decoder.borrow_mut().decode(data, false);
        if text.is_empty() {
            return;
        }
        self.got_output.set(true);
        // 비밀 입력은 그 줄이 끝날 때까지만 가린다. 줄바꿈 뒤의 명령 출력이 같은 묶음으로 와도 AI가 볼 수 있게 나눈다.
        let cut = match text.find('\n') {
            Some(i) if self.screen.borrow().sensitive => i + 1,
            _ => 0,
        };
        let (secret, rest) = text.split_at(cut);
        for part in [secret, rest] {
            if !part.is_empty() {
                self.on_text(part);
            }
        }
        self.schedule_partial_release();
    }

    fn on_text(&self, text: &str) {
        let mut moved_on = false;
        for seg in self.track(|t| t.feed(text)) {
            match seg {
                Seg::Mark(m) => {
                    moved_on = true;
                    self.on_mark(m)
                }
                Seg::Cwd(p) => {
                    if self.cwd.replace(p.clone()) != p {
                        self.event(json!({"type": "cwd", "path": p}));
                    }
                }
                Seg::Text(s) => {
                    moved_on |= s.contains('\n');
                    self.show_or_hold(s)
                }
            }
        }
        self.settle_input(moved_on);
        self.watch_inner_shell();
    }

    // ---- 안쪽 셸(sudo su, bash, ssh 등)

    /// 표시가 동작하던 셸 안에서 표시 없는 다른 셸이 프롬프트를 띄운 모양인가.
    /// 바깥 셸이 보기에는 그 셸을 연 명령이 아직 실행 중이다.
    fn at_inner_prompt(&self) -> bool {
        let t = self.tracker.borrow();
        let s = self.screen.borrow();
        self.marks_state() == MarksState::Active && t.running() && !s.alt_screen && !s.sensitive
            && looks_like_shell(&last_line(t.tail()))
    }

    /// 사용자가 허락하면 완료 감지를 적용할 수 있는 안쪽 셸의 프롬프트 줄. 치다 만 글자가 있으면 None.
    pub fn inner_prompt(&self) -> Option<String> {
        let ok = self.shell_integration && self.state() == ControlState::User && self.at_inner_prompt() && !self.line_dirty();
        ok.then(|| last_line(self.tracker.borrow().tail()).trim().to_string())
    }

    /// 완료 감지를 적용하고, 이 셸에서 동작하는지 확인될 때까지 기다린다.
    pub async fn apply_and_wait(&self) -> bool {
        if !self.apply_integration() {
            return false;
        }
        while !self.closed() && self.marks_state() == MarksState::Applying {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        !self.closed() && self.marks_state() == MarksState::Active && !self.tracker.borrow().running()
    }

    fn set_inner_shell(&self, on: bool) {
        if self.inner_shell.replace(on) != on && !self.closed() {
            self.event(json!({"type": "innershell", "on": on}));
        }
    }

    /// 안쪽 셸의 프롬프트에서 출력이 멈추면 화면에 알려 [완료 감지 적용]을 보이게 한다. 저절로 적용하지는 않는다.
    fn watch_inner_shell(&self) {
        if !self.at_inner_prompt() {
            *self.inner_task.borrow_mut() = None;
            self.set_inner_shell(false);
        } else if !self.inner_shell.get() {
            let me = self.me.clone();
            *self.inner_task.borrow_mut() = Some(Task::spawn(async move {
                tokio::time::sleep(Duration::from_secs_f64(SETUP_QUIET)).await;
                if let Some(s) = me.upgrade() {
                    s.set_inner_shell(s.at_inner_prompt());
                }
            }));
        }
    }

    // ---- 실행 중인 프로그램의 입력 대기

    /// 새 출력이 왔다. 줄이 넘어갔거나, 승인을 기다리는 사이 질문이 달라졌으면 대기가 끝난 것이다.
    fn settle_input(&self, moved_on: bool) {
        let over = {
            let c = self.control.borrow();
            c.input_wait().is_some_and(|w| {
                moved_on
                    || c.state() == ControlState::AwaitingApproval && last_line(self.tracker.borrow().tail()) != w.line
            })
        };
        if over {
            self.ctl(|c| c.close_input());
        }
    }

    /// 실행 중인 명령이 입력을 기다리는지 본다. 감지하면 control.rs에 알려, 사용자가 답해도 AI 작업이 이어지게 한다.
    ///
    /// typing: 사용자가 지금 키를 눌렀다. 출력이 멈춘 시간을 거의 따지지 않는다(이어지는 질문에 빨리 답하는 경우).
    pub fn poll_input_wait(&self, typing: bool) -> Option<InputWait> {
        let found = {
            let c = self.control.borrow();
            if c.input_wait().is_some() || c.state() != ControlState::AiRunning {
                return c.input_wait().cloned();
            }
            let t = self.tracker.borrow();
            if t.mode() == Mode::Marks && !t.running() {
                return None;
            }
            let line = last_line(t.tail());
            let (kind, need) = match input_prompt(&line) {
                // wait_result의 가장 짧은 제한 시간(1초) 안에 감지되어야 한다
                Some(k) => (k, if k == InputKind::Loose { 3.0 } else { 0.5 }),
                None if self.dialog.get() => {
                    if t.mode() == Mode::Heuristic && DEFAULT_PROMPT_RE.is_match(&line) {
                        return None; // 끝나고 셸 프롬프트로 돌아온 것일 수 있다
                    }
                    let out = self.last_expectation.borrow().as_ref().map(|e| e.so_far()).unwrap_or_default();
                    dialog_wait(&out, &line, typing)?
                }
                None => return None,
            };
            let need = match kind {
                InputKind::Loose if typing => 0.3,
                _ if typing => 0.0,
                _ => need,
            };
            // 방금 답을 보냈으면 메아리가 오기 전의 같은 줄을 새 질문으로 보지 않는다
            let since = if typing { t.last_output } else { t.last_output.max(c.input_closed()) };
            if util::monotonic() - since < need {
                return None;
            }
            // 가린 화면의 질문은 AI가 볼 수 없으므로 사용자만 답한다
            (if self.screen.borrow().masked { InputKind::Secret } else { kind }, line)
        };
        self.ctl(|c| {
            c.open_input(found.0, &found.1);
            c.input_wait().cloned()
        })
    }

    /// tracker를 바꾸고, 생긴 명령 이벤트를 화면에 보낸다.
    fn track<R>(&self, f: impl FnOnce(&mut CommandTracker) -> R) -> R {
        let (res, events) = {
            let mut t = self.tracker.borrow_mut();
            let res = f(&mut t);
            (res, t.take_events())
        };
        if !self.closed() {
            for ev in events {
                self.event(ev);
            }
        }
        res
    }

    fn show_or_hold(&self, s: String) {
        if let Some(h) = self.hold.borrow_mut().as_mut() {
            h.push_str(&s);
            return;
        }
        self.queue(&s);
    }

    fn queue(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.feed_screen(text);
        self.flow.borrow_mut().pending.extend_from_slice(text.as_bytes());
        self.update_flow();
        let mut slot = self.flush_task.borrow_mut();
        if slot.is_none() {
            let me = self.me.clone();
            *slot = Some(Task::spawn(async move {
                tokio::time::sleep(FLUSH_INTERVAL).await;
                if let Some(s) = me.upgrade() {
                    s.flush();
                }
            }));
        }
    }

    /// 끝이 잘린 표시 후보가 PARTIAL_HOLD 안에 완성되지 않으면 일반 출력으로 내보낸다.
    fn schedule_partial_release(&self) {
        let has = self.tracker.borrow().has_partial();
        let me = self.me.clone();
        *self.partial_task.borrow_mut() = has.then(|| {
            Task::spawn(async move {
                tokio::time::sleep(PARTIAL_HOLD).await;
                if let Some(s) = me.upgrade() {
                    let text = s.track(|t| t.flush_partial());
                    s.show_or_hold(text);
                }
            })
        });
    }

    // ---- 명령 완료 감지

    /// 이 세션의 이벤트를 화면으로 보낸다(sid를 붙인다).
    pub fn event(&self, mut ev: Value) {
        ev["sid"] = json!(self.sid);
        self.sink.send_event(ev);
    }

    fn set_marks_state(&self, state: MarksState) {
        if self.marks_state.replace(state) != state {
            self.event(json!({"type": "marks", "state": state.as_str()}));
        }
    }

    fn on_mark(&self, mark: Mark) {
        if mark.kind == 'A' {
            // 새 프롬프트: 치다 만 글자도, 비밀번호 입력 상태도 없다
            self.typed_since_prompt.set(false);
            self.typed_count.set(Some(0));
            self.screen.borrow_mut().clear_sensitive();
            if let Some(l) = self.log.borrow_mut().as_mut() {
                l.clear_sensitive();
            }
            self.update_mask();
        }
        if mark.kind == 'B' {
            self.screen.borrow_mut().mark_prompt();
        }
        let state = self.marks_state();
        if matches!(state, MarksState::Active | MarksState::Off) {
            return;
        }
        if state == MarksState::Applying && mark.kind != 'A' {
            return; // 설정 직후의 D 등. 새 프롬프트(A)가 나와야 적용된 것으로 본다
        }
        let hold = self.hold.borrow_mut().take();
        if let Some(hold) = hold {
            if self.typed_while_applying.get() {
                // 그 사이 사용자가 친 글자의 메아리가 섞였을 수 있어 설정 줄만 뺀다
                self.queue_without_echo(&hold);
            } else {
                // 설정 줄의 메아리를 버리고, 이전 프롬프트 줄을 지운 뒤 안내 한 줄을 쓴다
                self.queue(&format!("\r\x1b[K{}", setup_notice_msg()));
            }
        }
        self.set_marks_state(MarksState::Active);
    }

    // ---- 사용자 입력

    pub fn user_input(&self, text: &str, paste: bool) {
        if text.is_empty() {
            return;
        }
        let proposal = {
            let c = self.control.borrow();
            (c.state() == ControlState::AwaitingApproval && !paste).then(|| c.proposal()).flatten()
        };
        if let Some(p) = proposal {
            if text == "\r" {
                // 파일 전송은 [전송] 버튼으로만 승인한다. Enter는 서버로도 보내지 않는다.
                if !p.kind.is_transfer() {
                    // 승인 키: 결과 추적을 먼저 걸고 보낸다
                    self.approve(p.id, false);
                }
                return;
            }
            if text == "\x1b" {
                // 승인 대기 중의 Esc는 거부로만 쓰이고 서버로 가지 않는다
                self.ctl(|c| c.user_input(text, paste));
                return;
            }
        }
        self.poll_input_wait(true);
        self.note_typed(text);
        self.ctl(|c| c.user_input(text, paste));
    }

    pub fn user_binary(&self, data: &[u8]) {
        if !data.is_empty() {
            self.note_typed("");
        }
        self.ctl(|c| c.user_binary(data));
    }

    fn note_typed(&self, text: &str) {
        self.user_typed.set(true);
        if self.marks_state() == MarksState::Applying {
            self.typed_while_applying.set(true);
        }
        // Enter, Ctrl+C, Ctrl+U로 끝나면 줄이 비워진 것으로 본다
        let cleared = text.ends_with(['\r', '\x03', '\x15']);
        self.typed_since_prompt.set(!cleared);
        self.last_typed.set(util::monotonic());
        self.typed_count.set(match self.typed_count.get() {
            _ if cleared => Some(0),
            Some(n) if matches!(text, "\x7f" | "\x08") => Some(n.saturating_sub(1)),
            Some(n) if !text.is_empty() && text.bytes().all(|b| matches!(b, b' '..=b'~')) => Some(n + text.len()),
            _ => None,
        });
    }

    /// 프롬프트에 치다 만 글자가 있을 수 있는가. 비었다고 확인할 수 있을 때만 false.
    fn line_dirty(&self) -> bool {
        if !self.typed_since_prompt.get() {
            return false;
        }
        let count = self.typed_count.get();
        if count.is_some_and(|n| n > 0) {
            return true;
        }
        match self.screen.borrow().only_prompt() {
            // 친 글자를 셀 수 없으면 화면으로 판단한다. 메아리가 아직 안 왔을 수 있으므로
            // 마지막 키 뒤에 서버의 반응이 있었고 잠시 지난 경우만 믿는다.
            Some(true) if count.is_none() => {
                let typed = self.last_typed.get();
                self.tracker.borrow().last_output < typed || util::monotonic() - typed < ECHO_WAIT
            }
            Some(only_prompt) => !only_prompt,
            // 표시가 없는 셸, 텔넷: 친 만큼 지웠을 때만 빈 줄로 본다
            None => count != Some(0),
        }
    }

    // ---- AI용 화면, 제어 상태

    fn feed_screen(&self, text: &str) {
        self.feed_log(text);
        let changes = self.screen.borrow_mut().feed(text);
        self.update_mask();
        if changes.last() == Some(&true) && self.state() != ControlState::User {
            self.ctl(|c| c.force_user(tr("전체 화면 프로그램(vim, top 등)이 켜져 AI를 멈췄습니다.", "a full-screen program (vim, top, etc.) started, so the AI was stopped.")));
        }
    }

    // ---- 세션 로그 (사용자가 탭마다 직접 켠다)

    pub fn start_log(&self, path: &std::path::Path, time: bool) -> Result<(), String> {
        if self.closed() {
            return Err(tr("연결이 끊어졌습니다.", "The connection was lost.").into());
        }
        self.stop_log("");
        let l = SessionLog::create(path, &self.name, time)
            .map_err(|e| trf!("로그 파일을 만들지 못했습니다: {}", "Could not create the log file: {}", super::ssh::os_error(&e)))?;
        *self.log.borrow_mut() = Some(l);
        self.event(json!({"type": "log", "on": true, "path": path.to_string_lossy()}));
        Ok(())
    }

    pub fn stop_log(&self, error: &str) {
        let old = self.log.borrow_mut().take();
        if let Some(l) = old {
            self.event(json!({"type": "log", "on": false, "path": l.path.to_string_lossy(), "error": error}));
        }
    }

    fn feed_log(&self, text: &str) {
        let masked = self.screen.borrow().masked;
        let ok = self.log.borrow_mut().as_mut().is_none_or(|l| l.feed(text, masked));
        if !ok {
            self.stop_log(tr("세션 로그를 쓰지 못해 멈췄습니다. 디스크 여유와 파일 위치를 확인하세요.", "The session log was stopped because it could not be written. Check free disk space and the file location."));
        }
    }

    fn update_mask(&self) {
        let s = self.screen.borrow();
        self.tracker.borrow_mut().mask_active = s.masked || s.sensitive;
    }

    pub fn set_ai_mask(&self, on: bool) {
        self.screen.borrow_mut().masked = on;
        self.update_mask();
        self.event(json!({"type": "mask", "on": on}));
    }

    /// AI 작업을 시작하면 안 되는 이유. 없으면 None.
    pub fn busy_reason(&self) -> Option<&'static str> {
        if self.closed() {
            return Some(tr("연결이 끊어졌습니다.", "The connection was lost."));
        }
        let c = self.control.borrow();
        if c.state() != ControlState::User {
            return Some(if c.origin() == Origin::User {
                tr("파일 전송이 진행 중입니다.", "A file transfer is in progress.")
            } else {
                tr("AI 작업이 이미 진행 중입니다.", "An AI task is already in progress.")
            });
        }
        if self.screen.borrow().alt_screen {
            return Some(tr("전체 화면 프로그램(vim, top 등)이 실행 중입니다. 끝낸 뒤 요청하세요.", "A full-screen program (vim, top, etc.) is running. Quit it, then make the request."));
        }
        let t = self.tracker.borrow();
        if t.mode() == Mode::Marks && t.running() {
            if self.at_inner_prompt() {
                return Some(tr(
                    "sudo su, bash, ssh 등으로 연 안쪽 셸로 보입니다. 이 셸에는 완료 감지가 없어 명령의 끝을 알 수 없습니다. 빈 프롬프트에서 상태 표시줄의 [완료 감지 적용]을 누른 뒤 다시 하세요.",
                    "This looks like an inner shell opened with sudo su, bash, ssh, etc. Command tracking is not set up in it, so the end of commands cannot be detected. At an empty prompt, click [Enable command tracking] in the status bar and try again.",
                ));
            }
            return Some(tr("셸에서 다른 프로그램이 실행 중입니다. 끝난 뒤 요청하세요.", "Another program is running in the shell. Make the request after it finishes."));
        }
        if self.line_dirty() {
            return Some(tr("프롬프트에 치다 만 글자가 있습니다. 지우거나 Enter를 누른 뒤 요청하세요.", "There is unfinished text at the prompt. Clear it or press Enter, then make the request."));
        }
        None
    }

    /// 앱이 사용자 대신 프롬프트에 글자를 넣으면 안 되는 이유. 없으면 None.
    pub fn type_blocker(&self) -> Option<&'static str> {
        self.busy_reason().or_else(|| {
            self.screen.borrow().sensitive.then_some(tr("터미널이 암호 입력을 기다리는 것 같습니다. 끝낸 뒤 다시 하세요.", "The terminal seems to be waiting for a password. Finish that and try again."))
        })
    }

    pub fn set_auto_mode(&self, on: bool) {
        self.auto_mode.set(on);
        self.event(json!({"type": "aimode", "auto": on}));
    }

    /// 승인. 결과를 기다릴 표(Expectation)를 먼저 만든 뒤 control.rs가 명령을 쓴다.
    /// 프로그램에 보낼 입력이면 이미 실행 중인 명령의 표를 그대로 쓴다.
    /// 비밀번호가 든 입력을 보낸다. password가 None이면 AI가 적은 줄 그대로.
    pub fn approve_secret(&self, proposal_id: u64, password: Option<&str>) -> bool {
        let Some(p) = self.control.borrow().proposal().filter(|p| p.id == proposal_id) else { return false };
        let Some(s) = &p.secret else { return false };
        let filled = password.map(|pw| fill_password(&p.command, pw));
        let known = match (&filled, password) {
            (Some((_, value)), Some(pw)) => vec![pw.to_string(), value.clone()],
            _ => s.given.iter().filter_map(|g| g.split_whitespace().last()).map(|v| v.trim_matches('"').to_string()).collect(),
        };
        // 메아리가 오기 전에 가릴 값을 먼저 등록한다
        self.secrets.borrow_mut().extend(known.into_iter().filter(|v| !v.is_empty()));
        self.ctl(|c| c.approve_secret(proposal_id, filled.as_ref().map(|f| f.0.as_str())))
    }

    /// 승인 창에서 보낸 비밀번호를 지운다. 짧은 값은 다른 글자까지 지울 수 있어 낱말 전체가 같을 때만 지운다.
    pub fn hide_secrets(&self, text: &str) -> String {
        let mut out = text.to_string();
        for s in self.secrets.borrow().iter().rev() {
            out = if s.chars().count() >= 4 {
                out.replace(s.as_str(), super::screen::mask_text_msg())
            } else {
                out.split_inclusive(char::is_whitespace)
                    .map(|w| if w.trim_end() == s { w.replacen(s.as_str(), super::screen::mask_text_msg(), 1) } else { w.to_string() })
                    .collect()
            };
        }
        out
    }

    pub fn approve(&self, proposal_id: u64, auto: bool) -> Option<Rc<Expectation>> {
        if self.control.borrow().proposal().is_some_and(|p| p.id == proposal_id && p.kind == Kind::Input) {
            let ok = self.ctl(|c| c.approve(proposal_id, auto));
            return ok.then(|| self.last_expectation.borrow().clone()).flatten();
        }
        let exp = self.tracker.borrow_mut().expect();
        let prev = self.last_expectation.replace(Some(exp.clone()));
        let dialog = self.control.borrow().proposal().is_some_and(|p| is_dialog_command(&p.command));
        let prev_dialog = self.dialog.replace(dialog);
        if self.ctl(|c| c.approve(proposal_id, auto)) {
            return Some(exp);
        }
        *self.last_expectation.borrow_mut() = prev;
        self.dialog.set(prev_dialog);
        self.tracker.borrow_mut().cancel(&exp);
        None
    }

    /// 명령 결과를 기다린다. 시간 안에 판단하지 못하면 Status::Unknown(성공 아님)을 돌려준다.
    /// 취소되면 None.
    pub async fn wait_completion(
        &self, exp: &Rc<Expectation>, timeout: f64, quiet: f64, prompt_re: &Regex, cancel: &CancellationToken,
    ) -> Option<Completion> {
        struct Untrack<'a>(&'a Session, &'a Rc<Expectation>);
        impl Drop for Untrack<'_> {
            fn drop(&mut self) {
                self.0.tracker.borrow_mut().cancel(self.1);
            }
        }
        let _untrack = Untrack(self, exp);
        let deadline = self.tracker.borrow().now() + timeout;
        loop {
            {
                let t = self.tracker.borrow();
                if let Some(res) = t.check(exp, quiet, prompt_re) {
                    return Some(res);
                }
                if t.now() >= deadline {
                    return Some(t.timed_out(exp));
                }
            }
            tokio::select! {
                _ = cancel.cancelled() => return None,
                _ = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
        }
    }

    /// 접속 직후 부른다. 꺼져 있으면 상태만 알리고, 켜져 있으면 자동 적용을 시도한다.
    pub fn start_integration(&self) {
        self.event(json!({"type": "marks", "state": self.marks_state().as_str()}));
        if self.marks_state() == MarksState::Waiting {
            let me = self.me.clone();
            self.tasks.borrow_mut().push(Task::spawn(async move {
                let start = util::monotonic();
                loop {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    let Some(s) = me.upgrade() else { return };
                    if s.closed() || s.auto_apply_step(start) {
                        return;
                    }
                }
            }));
        }
    }

    /// 자동 적용을 한 번 판단한다. 끝났으면 true.
    fn auto_apply_step(&self, start: f64) -> bool {
        if self.user_typed.get() {
            self.set_marks_state(MarksState::Skipped);
            return true;
        }
        if self.marks_state() != MarksState::Waiting {
            return true;
        }
        let now = util::monotonic();
        let quiet = self.got_output.get() && now - self.tracker.borrow().last_output >= SETUP_QUIET;
        if !quiet && now - start < SETUP_MAX_WAIT {
            return false;
        }
        if UNIX_PROMPT_RE.is_match(&last_line(self.tracker.borrow().tail())) {
            self.apply_integration();
        } else {
            // bash/zsh 같은 유닉스 셸 프롬프트가 아니면 셸 코드를 보내지 않는다
            self.set_marks_state(MarksState::Unavailable);
        }
        true
    }

    /// 설정 줄을 현재 셸에 보낸다. 사용자가 상태 표시줄 버튼으로 다시 시도하거나 안쪽 셸에 적용할 때도 쓴다.
    pub fn apply_integration(&self) -> bool {
        if self.closed() || !self.shell_integration {
            return false;
        }
        let inner = self.at_inner_prompt() && !self.line_dirty();
        if !inner && !matches!(self.marks_state(), MarksState::Waiting | MarksState::Unavailable | MarksState::Skipped) {
            return false;
        }
        // 안쪽 셸에 적용하지 못해도 바깥 셸의 표시는 그대로 동작한다
        let fallback = if inner { MarksState::Active } else { MarksState::Unavailable };
        *self.hold.borrow_mut() = Some(String::new());
        self.typed_while_applying.set(false);
        self.set_marks_state(MarksState::Applying);
        self.watch_inner_shell();
        let line = setup_line(&self.nonce);
        if !self.ctl(|c| c.send_shell_setup(line.as_bytes())) {
            *self.hold.borrow_mut() = None;
            self.set_marks_state(fallback);
            self.watch_inner_shell();
            return false;
        }
        let me = self.me.clone();
        *self.apply_task.borrow_mut() = Some(Task::spawn(async move {
            tokio::time::sleep(SETUP_TIMEOUT).await;
            if let Some(s) = me.upgrade() {
                s.apply_timed_out(fallback);
            }
        }));
        true
    }

    fn apply_timed_out(&self, fallback: MarksState) {
        if self.closed() || self.marks_state() != MarksState::Applying {
            return;
        }
        let hold = self.hold.borrow_mut().take();
        // 숨겼던 출력(셸의 오류 등)을 보여 주되, 앱이 넣은 설정 줄의 메아리는 뺀다
        self.queue_without_echo(&hold.unwrap_or_default());
        self.set_marks_state(fallback);
        self.watch_inner_shell();
    }

    /// 잡아 둔 출력에서 설정 줄의 메아리를 빼고 화면에 보낸다.
    fn queue_without_echo(&self, hold: &str) {
        match strip_setup_echo(hold, &self.nonce) {
            // 메아리가 있던 자리(이전 프롬프트 줄)를 지우고 이어서 쓴다
            Some(rest) => self.queue(&format!("\r\x1b[K{rest}")),
            None => self.queue(hold),
        }
    }

    // ---- 화면으로 보내기, 흐름 조절

    pub fn flush(&self) {
        // 자기 자신(flush 타이머)이 부르고 있을 수 있으므로 타이머를 중단하지 않고 놓기만 한다.
        // 이미 await를 지난 뒤라 abort는 영향이 없다.
        let _done = self.flush_task.borrow_mut().take();
        let data = {
            let mut f = self.flow.borrow_mut();
            let data = std::mem::take(&mut f.pending);
            f.unacked += data.len();
            data
        };
        if !data.is_empty() {
            self.sink.send_output(&self.sid, &data);
        }
    }

    pub fn ack(&self, n: usize) {
        {
            let mut f = self.flow.borrow_mut();
            f.unacked = f.unacked.saturating_sub(n);
        }
        self.update_flow();
    }

    fn update_flow(&self) {
        let change = {
            let mut f = self.flow.borrow_mut();
            let level = f.unacked + f.pending.len();
            let want = if f.paused { level > LOW_WATER } else { level >= HIGH_WATER };
            (std::mem::replace(&mut f.paused, want) != want).then_some(want)
        };
        match change {
            Some(true) => self.transport.pause_reading(),
            Some(false) => self.transport.resume_reading(),
            None => {}
        }
    }

    /// 연결이 끝났을 때 디코더에 남은 바이트까지 내보낸다.
    pub fn finish(&self) {
        if self.closed() {
            return;
        }
        self.tasks.borrow_mut().clear();
        *self.apply_task.borrow_mut() = None;
        *self.inner_task.borrow_mut() = None;
        *self.partial_task.borrow_mut() = None;
        let mut rest = self.hold.borrow_mut().take().unwrap_or_default();
        let end = self.decoder.borrow_mut().decode(b"", true);
        if !end.is_empty() {
            for seg in self.track(|t| t.feed(&end)) {
                if let Seg::Text(s) = seg {
                    rest.push_str(&s);
                }
            }
        }
        rest += &self.track(|t| t.flush_partial());
        self.flow.borrow_mut().pending.extend_from_slice(rest.as_bytes());
        self.flush();
        self.feed_log(&rest);
        self.stop_log("");
        self.closed.set(true);
        self.ctl(|c| c.close());
    }
}

pub struct SessionManager {
    sink: Rc<dyn OutputSink>,
    sessions: RefCell<HashMap<String, Rc<Session>>>,
    me: Weak<SessionManager>,
}

impl SessionManager {
    pub fn new(sink: Rc<dyn OutputSink>) -> Rc<Self> {
        Rc::new_cyclic(|me| SessionManager { sink, sessions: RefCell::default(), me: me.clone() })
    }

    pub fn get(&self, sid: &str) -> Option<Rc<Session>> {
        self.sessions.borrow().get(sid).cloned()
    }

    /// Transport를 접속시키고 세션을 돌려준다.
    pub async fn open_session(
        &self, transport: Rc<dyn Transport>, name: &str, encoding: &str, shell_integration: bool,
    ) -> Result<Rc<Session>, ConnectError> {
        let charset = Charset::parse(encoding).ok_or_else(|| ConnectError::msg(tr("지원하지 않는 인코딩입니다.", "This encoding is not supported.")))?;
        let sid = util::random_hex(16);
        let session = Session::new(
            sid.clone(), name.to_string(), transport.clone(), charset, self.sink.clone(), shell_integration,
        );
        let (out, me, id) = (Rc::downgrade(&session), self.me.clone(), sid.clone());
        transport.set_callbacks(
            Rc::new(move |data| {
                if let Some(s) = out.upgrade() {
                    s.on_output(data);
                }
            }),
            Rc::new(move |reason| {
                if let Some(m) = me.upgrade() {
                    m.on_closed(&id, reason);
                }
            }),
        );
        self.sessions.borrow_mut().insert(sid.clone(), session.clone());
        if let Err(e) = transport.connect().await {
            self.sessions.borrow_mut().remove(&sid);
            session.closed.set(true);
            return Err(e);
        }
        if session.closed() {
            return Err(ConnectError::msg(tr("접속 직후 연결이 끊어졌습니다.", "The connection was lost right after connecting.")));
        }
        session.start_integration();
        Ok(session)
    }

    fn on_closed(&self, sid: &str, reason: Option<String>) {
        let Some(session) = self.sessions.borrow_mut().remove(sid) else { return };
        session.finish();
        self.sink.send_event(json!({"type": "closed", "sid": sid, "reason": reason.unwrap_or_default()}));
    }

    pub fn resize(&self, sid: &str, cols: u16, rows: u16) {
        if let Some(s) = self.get(sid) {
            s.transport.resize(cols, rows);
        }
    }

    pub async fn close_session(&self, sid: &str) {
        if let Some(s) = self.get(sid) {
            s.transport.close().await;
            self.on_closed(sid, None);
        }
    }

    pub async fn close_all(&self) {
        let sids: Vec<String> = self.sessions.borrow().keys().cloned().collect();
        for sid in sids {
            self.close_session(&sid).await;
        }
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
