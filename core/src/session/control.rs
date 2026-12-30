//! 입력 제어 상태 기계.
//!
//! 터미널 세션에 바이트를 쓰는 곳은 이 모듈 한 곳뿐이다.
//!
//! | 상태               | 서버에 입력할 수 있는 주체          |
//! | USER               | 사용자                              |
//! | AI_THINKING        | 없음                                |
//! | AWAITING_APPROVAL  | 없음                                |
//! | AWAITING_ANSWER    | 없음 (AI의 질문에 사용자가 답하는 중) |
//! | AI_RUNNING         | 승인된 명령만. 프로그램이 입력을 기다리면 사용자의 답과 승인된 입력도 |
//! | AI_TRANSFERRING    | 없음 (승인된 AI 전송, 사용자의 서버 파일 삭제·관리, [분석]용 받기) |
//!
//! - AI가 제안한 명령은 승인 전에는 한 글자도 쓰지 않는다. 승인하면 제안 문자열 + Enter를 그대로 쓴다.
//! - 승인은 제안 번호에 묶는다. 이미 처리됐거나 바뀐 제안은 승인할 수 없다.
//! - 제안이 나타난 직후 ENTER_GUARD초 동안은 승인하지 않는다(실수 방지).
//! - 붙여넣기는 승인/거부로 쓰지 않는다. 실제 Enter 키나 버튼만 인정한다.
//! - USER가 아닌 상태에서 사용자가 키를 누르면 제어권을 사용자에게 돌리고 그 키도 서버로 보낸다.
//!   단 승인 대기 중의 Enter와 Esc는 승인/거부로만 쓴다.
//! - 예외: 실행 중인 프로그램이 입력을 기다리는 것으로 감지된 동안(input_wait) 사용자가 친 글자는 그 프로그램에
//!   답한 것으로 보고 AI 작업을 멈추지 않는다. Esc, Ctrl+C, Ctrl+Z, Ctrl+\는 이때도 제어권을 되찾는다.
//! - AI가 프로그램에 보낼 입력(Kind::Input)도 승인받는다. 자동 승인은 접속 프로그램(nc, telnet 등)이 다음 줄을
//!   기다릴 때(InputKind::Dialog)만 되고, 비밀번호가 든 줄과 (y/N) 같은 질문의 답은 안 된다. 승인 전에 프로그램이 더 기다리지 않게 되면
//!   제안을 거둔다(셸 프롬프트에 입력되어 명령으로 실행되지 않게).
//! - AI의 질문에 대한 답은 AI에만 전달한다. 이 모듈은 질문 번호만 확인하고 서버에는 아무것도 쓰지 않는다.
//! - 파일 전송 제안은 [전송] 버튼으로만 승인한다(Enter는 무시). 승인하면 전송 증표(TransferGrant)를
//!   발급하고 AI_TRANSFERRING으로 간다. files/transfer.rs는 이 증표가 유효할 때만 전송한다.
//! - 시작한 업로드·다운로드(사용자가 시작한 것, 승인된 AI 전송)는 제어권이 바뀌어도 계속한다. [전송 멈추기]와
//!   연결 끊김만 멈춘다. 사용자 전송은 터미널에 쓰지 않으므로 제어 상태를 바꾸지 않는다.
//! - 서버 파일 삭제·관리와 [분석]용 받기의 증표는 제어 상태에 묶여, 제어권이 돌아가면 즉시 무효가 된다.
//!
//! 상태 변화 알림은 콜백으로 바로 부르지 않고 쌓아 둔다. 세션(manager.rs)이 이 객체의 빌림을 놓은 뒤
//! take_changes()로 꺼내 화면과 AI 작업에 알린다(알림을 받은 쪽이 다시 이 객체를 불러도 안전하도록).

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::lang::tr;
use super::base::Transport;
use super::encoding::Charset;
use crate::util;

pub const ENTER_GUARD: f64 = 0.5;
pub const CTRL_C: &[u8] = b"\x03";
/// 입력 제안이 승인도 거부도 아닌 이유로 거둬졌을 때 상태 변화 이유의 앞부분
pub fn withdrawn_msg() -> &'static str {
    tr("입력 제안 취소", "Input proposal withdrawn")
}
/// 연결이 끊겨 제어권이 돌아온 이유
pub fn lost_msg() -> &'static str {
    tr("연결 끊김", "connection lost")
}
fn same_target_msg() -> &'static str {
    tr("같은 파일을 바꾸는 전송이 이미 진행 중이거나 승인을 기다리고 있습니다. 끝난 뒤 다시 하세요.", "Another transfer that changes the same file is in progress or awaiting approval. Try again after it finishes.")
}
/// 프로그램이 입력을 기다리는 동안에도 제어권을 되찾는 키(Esc, Ctrl+C, Ctrl+Z, Ctrl+\)
const TAKEOVER_KEYS: [&str; 4] = ["\x1b", "\x03", "\x1a", "\x1c"];

/// AI가 페이저에 보낼 수 있는 키: 다음 쪽, 끝내기. less의 `!명령` 같은 것은 보낼 수 없다.
const PAGER_KEYS: [&str; 2] = [" ", "q"];

pub type Clock = Rc<dyn Fn() -> f64>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlState {
    User,
    AiThinking,
    AwaitingApproval,
    /// AI가 질문하고 답을 기다린다. 작업은 끝나지 않았다
    AwaitingAnswer,
    AiRunning,
    AiTransferring,
}

impl ControlState {
    pub fn as_str(self) -> &'static str {
        match self {
            ControlState::User => "USER",
            ControlState::AiThinking => "AI_THINKING",
            ControlState::AwaitingApproval => "AWAITING_APPROVAL",
            ControlState::AwaitingAnswer => "AWAITING_ANSWER",
            ControlState::AiRunning => "AI_RUNNING",
            ControlState::AiTransferring => "AI_TRANSFERRING",
        }
    }
}

/// 비밀번호 자리를 채운 줄과, 실제로 들어간 값. IMAP LOGIN에서 특별한 글자가 있으면 따옴표로 감싼다(RFC 3501).
pub fn fill_password(template: &str, password: &str) -> (String, String) {
    let login = template.split_whitespace().nth(1).is_some_and(|w| w.eq_ignore_ascii_case("LOGIN"));
    let value = if login && password.contains([' ', '(', ')', '{', '%', '*', '"', '\\', ']']) {
        format!("\"{}\"", password.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        password.to_string()
    };
    (template.replacen(PASSWORD_SLOT, &value, 1), value)
}

/// 비밀번호가 든 입력 제안. 제안의 command에는 비밀번호 대신 PASSWORD_SLOT이 든다.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretInput {
    /// 사용자가 승인 창에 친 비밀번호로 채울 수 있다
    pub fill: bool,
    /// AI가 비밀번호까지 적어 낸 줄(채팅에서 알게 된 값). 사용자가 고를 때만 보낸다
    pub given: Option<String>,
}

/// 비밀번호 자리
pub const PASSWORD_SLOT: &str = "{password}";

impl std::fmt::Debug for SecretInput {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("SecretInput(..)") // 비밀번호가 로그에 남지 않게 한다
    }
}

/// 실행 중인 프로그램이 무엇을 기다리는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    /// 비밀번호 등. 사용자만 답할 수 있고 AI에는 묻지 않는다
    Secret,
    /// (y/N), (R)etry/(C)ancel, Press Enter 등 모양이 뚜렷한 질문
    Choice,
    /// nc, telnet처럼 상대와 한 줄씩 주고받는 프로그램이 다음 줄을 기다린다(질문 문구가 없다)
    Dialog,
    /// 출력이 페이저(--More--, less)에서 멈췄다. AI는 PAGER_KEYS만, Enter 없이 보낼 수 있다
    Pager,
    /// 줄 끝이 ':'나 '?'인 줄. 질문이 아닐 수도 있다
    Loose,
}

/// 프로그램의 입력 대기 한 건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputWait {
    /// 대기마다 새로 붙는 번호
    pub seq: u64,
    pub kind: InputKind,
    /// 감지했을 때의 마지막 줄
    pub line: String,
    /// 사용자가 답을 치기 시작했다(아직 Enter 전)
    pub typing: bool,
}

/// 진행 중인 작업을 누가 시작했는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    None,
    Ai,
    /// 사용자가 직접 시작한 파일 전송·삭제
    User,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::None => "",
            Origin::Ai => "ai",
            Origin::User => "user",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approved,
    AutoApproved,
    Rejected,
    Interrupted,
    Cancelled,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Approved => "approved",
            Decision::AutoApproved => "auto_approved",
            Decision::Rejected => "rejected",
            Decision::Interrupted => "interrupted",
            Decision::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Command,
    /// 실행 중인 프로그램의 질문에 보낼 입력 한 줄
    Input,
    Upload,
    Download,
    /// 사용자가 확인한 서버 파일 삭제. 증표에만 쓰이고 제안할 수 없다.
    Delete,
    /// 사용자가 파일 탭에서 하는 새 폴더·새 파일·이름 바꾸기·권한. 증표에만 쓰이고 제안할 수 없다.
    Manage,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Command => "command",
            Kind::Input => "input",
            Kind::Upload => "upload",
            Kind::Download => "download",
            Kind::Delete => "delete",
            Kind::Manage => "manage",
        }
    }

    pub fn is_transfer(self) -> bool {
        matches!(self, Kind::Upload | Kind::Download)
    }
}

#[derive(Debug)]
pub struct Proposal {
    pub id: u64,
    pub task_id: u64,
    pub command: String,
    pub reason: String,
    pub risk: String,
    pub warnings: Vec<String>,
    pub created: f64,
    /// 승인되면 그대로 쓸 바이트(명령 + Enter)
    payload: Vec<u8>,
    pub kind: Kind,
    /// 전송 제안의 승인 화면 정보
    pub detail: Value,
    /// 있으면 Enter나 [예]로는 보내지 않고 사용자가 고른 방법으로만 보낸다
    pub secret: Option<SecretInput>,
    decision: Cell<Option<Decision>>,
}

impl Proposal {
    pub fn decision(&self) -> Option<Decision> {
        self.decision.get()
    }
}

/// 승인된 파일 전송 한 건의 증표. 이 모듈만 만든다(생성자를 공개하지 않는다).
#[derive(Debug)]
pub struct TransferGrant {
    pub proposal_id: u64,
    pub task_id: u64,
    pub kind: Kind,
    pub detail: Value,
    /// 제어권이 사용자에게 돌아가면 무효가 된다(삭제, 관리, [분석]용 받기)
    bound: bool,
    cancel: CancellationToken,
}

impl TransferGrant {
    /// 증표가 무효가 되면 취소되는 신호.
    pub fn token(&self) -> &CancellationToken {
        &self.cancel
    }
}

/// AI 쪽 요청이 지금 상태에서 허용되지 않을 때.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlError(pub String);

impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn cerr<T>(s: &str) -> Result<T, ControlError> {
    Err(ControlError(s.to_string()))
}

/// 상태 변화 한 건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub old: ControlState,
    pub new: ControlState,
    pub reason: String,
    pub origin: Origin,
}

pub struct InputControl {
    transport: Rc<dyn Transport>,
    charset: Charset,
    clock: Clock,
    state: ControlState,
    /// 진행 중인 작업 번호(0이면 없음)
    task_id: u64,
    origin: Origin,
    proposal: Option<Rc<Proposal>>,
    next_task: u64,
    next_proposal: u64,
    /// 가장 최근 질문의 번호(AWAITING_ANSWER일 때만 유효)
    question: u64,
    /// 질문하기 전의 상태. 접속 프로그램(nc 등)이 실행 중일 때 물었으면 답한 뒤 AI_RUNNING으로 돌아간다
    asked_from: ControlState,
    /// 제어 상태에 묶인 증표(한 번에 하나)
    grant: Option<Rc<TransferGrant>>,
    /// 진행 중인 업로드·다운로드의 증표. 제어권이 바뀌어도 유효하다
    transfers: Vec<Rc<TransferGrant>>,
    /// 실행 중인 프로그램이 입력을 기다리는 것으로 감지됨. AI_RUNNING(과 입력 승인 대기)에서만 있다
    input_wait: Option<InputWait>,
    next_wait: u64,
    /// 마지막으로 답을 보냈거나 대기가 끝난 시각
    input_closed: f64,
    closed: bool,
    changes: Vec<Change>,
}

impl InputControl {
    pub fn new(transport: Rc<dyn Transport>, charset: Charset) -> Self {
        Self::with_clock(transport, charset, Rc::new(util::monotonic))
    }

    pub fn with_clock(transport: Rc<dyn Transport>, charset: Charset, clock: Clock) -> Self {
        InputControl {
            transport,
            charset,
            clock,
            state: ControlState::User,
            task_id: 0,
            origin: Origin::None,
            proposal: None,
            next_task: 1,
            next_proposal: 1,
            question: 0,
            asked_from: ControlState::AiThinking,
            grant: None,
            transfers: Vec::new(),
            input_wait: None,
            next_wait: 1,
            input_closed: 0.0,
            closed: false,
            changes: Vec::new(),
        }
    }

    pub fn state(&self) -> ControlState {
        self.state
    }
    pub fn task_id(&self) -> u64 {
        self.task_id
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn proposal(&self) -> Option<Rc<Proposal>> {
        self.proposal.clone()
    }
    pub fn closed(&self) -> bool {
        self.closed
    }
    pub fn charset(&self) -> Charset {
        self.charset
    }
    pub fn input_wait(&self) -> Option<&InputWait> {
        self.input_wait.as_ref()
    }
    pub fn input_closed(&self) -> f64 {
        self.input_closed
    }

    /// 아직 알리지 않은 상태 변화를 꺼낸다.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    // ------------------------------------------------------------ 내부

    fn decide(&self, d: Decision) {
        if let Some(p) = &self.proposal {
            if p.decision.get().is_none() {
                p.decision.set(Some(d));
            }
        }
    }

    fn drop_grant(&mut self) {
        if let Some(g) = self.grant.take() {
            g.cancel.cancel();
        }
    }

    fn set(&mut self, new: ControlState, reason: &str) {
        let old = self.state;
        self.state = new;
        if new != ControlState::AiTransferring {
            self.drop_grant();
        }
        if !matches!(new, ControlState::AiRunning | ControlState::AwaitingApproval) {
            self.input_wait = None;
        }
        if new == ControlState::User {
            self.task_id = 0;
            self.origin = Origin::None;
            self.decide(Decision::Cancelled);
            self.proposal = None;
        }
        if old != new {
            self.changes.push(Change { old, new, reason: reason.to_string(), origin: self.origin });
        }
    }

    fn raw_write(&self, data: &[u8]) {
        if !self.closed && !data.is_empty() {
            self.transport.write(data);
        }
    }

    fn next_task_id(&mut self) -> u64 {
        let id = self.next_task;
        self.next_task += 1;
        id
    }

    fn next_proposal_id(&mut self) -> u64 {
        let id = self.next_proposal;
        self.next_proposal += 1;
        id
    }

    fn issue_grant(&mut self, proposal_id: u64, task_id: u64, kind: Kind, detail: Value, bound: bool) -> Rc<TransferGrant> {
        let g = Rc::new(TransferGrant { proposal_id, task_id, kind, detail, bound, cancel: CancellationToken::new() });
        if bound {
            self.drop_grant();
            self.grant = Some(g.clone());
        } else {
            self.transfers.push(g.clone());
        }
        g
    }

    /// 같은 파일을 바꾸는 전송이 이미 진행 중이거나(pending이면) 승인을 기다리는가.
    fn same_target(&self, kind: Kind, detail: &Value, pending: bool) -> bool {
        let Some(target) = detail["target"].as_str() else { return false };
        // 내 PC 경로는 대소문자를 구분하지 않는다
        let same = |k: Kind, d: &Value| {
            k == kind
                && d["target"].as_str().is_some_and(|t| t == target || kind == Kind::Download && t.to_lowercase() == target.to_lowercase())
        };
        self.transfers.iter().any(|g| same(g.kind, &g.detail))
            || pending && self.proposal.as_ref().is_some_and(|p| same(p.kind, &p.detail))
    }

    // ------------------------------------------------------------ 사용자 입력

    /// 사용자가 터미널에서 친(또는 붙여 넣은) 문자열.
    pub fn user_input(&mut self, text: &str, paste: bool) {
        if text.is_empty() {
            return;
        }
        if self.state == ControlState::AwaitingApproval && !paste {
            if text == "\r" {
                self.approve_by_key();
                return;
            }
            if text == "\x1b" {
                let id = self.proposal.as_ref().map_or(0, |p| p.id);
                self.reject(id, tr("사용자가 Esc로 거부", "Rejected by the user with Esc"));
                return;
            }
        }
        if self.input_wait.is_some() && !TAKEOVER_KEYS.contains(&text) {
            self.user_answers(text);
        } else if self.state != ControlState::User {
            self.interrupt(tr("사용자 입력", "user input"));
        }
        self.raw_write(&self.charset.encode_lossy(text));
    }

    // ------------------------------------------------------------ 실행 중인 프로그램의 입력 대기

    /// 실행 중인 프로그램이 입력을 기다리는 것으로 감지됐다. 이미 알고 있으면 그대로 둔다.
    pub fn open_input(&mut self, kind: InputKind, line: &str) {
        if self.state == ControlState::AiRunning && self.input_wait.is_none() && !self.closed {
            self.input_wait = Some(InputWait { seq: self.next_wait, kind, line: line.to_string(), typing: false });
            self.next_wait += 1;
        }
    }

    /// 프로그램이 더 이상 입력을 기다리지 않는다. 승인을 기다리던 입력 제안은 거둔다.
    pub fn close_input(&mut self) {
        if self.input_wait.take().is_none() {
            return;
        }
        self.input_closed = (self.clock)();
        self.withdraw(Decision::Cancelled, tr("프로그램이 더 이상 입력을 기다리지 않음", "the program is no longer waiting for input"));
    }

    /// 사용자가 터미널에서 직접 답한다. AI 작업은 이어지고, 승인을 기다리던 입력 제안은 거둔다.
    fn user_answers(&mut self, text: &str) {
        self.withdraw(Decision::Interrupted, tr("사용자가 직접 입력", "the user typed the answer"));
        if text.ends_with(['\r', '\n', '\x04']) {
            self.close_input();
        } else if let Some(w) = &mut self.input_wait {
            w.typing = true;
        }
    }

    fn withdraw(&mut self, d: Decision, why: &str) {
        if self.state == ControlState::AwaitingApproval {
            self.decide(d);
            self.proposal = None;
            self.set(ControlState::AiRunning, &format!("{}: {why}", withdrawn_msg()));
        }
    }

    /// 프로그램에 보낼 입력을 제안한다. 서버에는 아무것도 쓰지 않는다. 빈 글자는 Enter만 보낸다는 뜻이다.
    pub fn propose_input(
        &mut self, task_id: u64, text: &str, reason: &str, risk: &str, warnings: Vec<String>,
    ) -> Result<Rc<Proposal>, ControlError> {
        self.check_task(task_id)?;
        let Some(w) = self.input_wait.as_ref().filter(|_| self.state == ControlState::AiRunning) else {
            return cerr(tr("지금은 입력을 기다리는 프로그램이 없습니다. wait_result로 상태를 확인하세요.", "No program is waiting for input right now. Check the state with wait_result."));
        };
        if w.kind == InputKind::Secret {
            return cerr(tr("비밀번호 같은 비밀 입력은 제안할 수 없습니다. wait_result를 부르면 사용자가 직접 입력합니다.", "Secret input such as passwords cannot be proposed. Call wait_result and the user will type it."));
        }
        if w.typing {
            return cerr(tr("사용자가 터미널에서 직접 답하는 중입니다. wait_result로 기다리세요.", "The user is answering in the terminal. Wait with wait_result."));
        }
        self.register(task_id, Kind::Input, text, reason, risk, warnings, tr("입력 제안", "Input proposal"))
    }

    /// 비밀번호가 든 입력 제안. text에는 비밀번호 자리만 있다. approve로는 보낼 수 없다.
    pub fn propose_secret_input(
        &mut self, task_id: u64, text: &str, secret: SecretInput, reason: &str, risk: &str, warnings: Vec<String>,
    ) -> Result<Rc<Proposal>, ControlError> {
        let p = self.propose_input(task_id, text, reason, risk, warnings)?;
        // 방금 만든 제안이라 다른 곳에서 쓰지 않는다. 비밀 표시를 붙여 바꿔 넣는다
        let p = Rc::new(Proposal {
            command: p.command.clone(),
            reason: p.reason.clone(),
            risk: p.risk.clone(),
            warnings: p.warnings.clone(),
            payload: Vec::new(),
            detail: Value::Null,
            secret: Some(secret),
            decision: Cell::new(None),
            ..*p
        });
        self.proposal = Some(p.clone());
        Ok(p)
    }

    /// 사용자가 고른 방법으로 비밀번호가 든 줄을 보낸다. line이 None이면 AI가 적은 줄 그대로.
    pub fn approve_secret(&mut self, proposal_id: u64, line: Option<&str>) -> bool {
        let Some(p) = self.pending(proposal_id).filter(|_| self.input_wait.is_some() && self.guard_remaining() <= 0.0) else {
            return false;
        };
        let Some(s) = &p.secret else { return false };
        let line = match (line, &s.given) {
            // 비밀번호 자리 앞은 사용자에게 보인 제안과 같아야 한다
            (Some(l), _) if s.fill && p.command.split(PASSWORD_SLOT).next().is_some_and(|head| l.starts_with(head)) => l,
            (None, Some(g)) => g,
            _ => return false,
        };
        if line.contains(char::is_control) {
            return false;
        }
        let Some(mut payload) = self.charset.encode_strict(line) else { return false };
        payload.push(b'\r');
        p.decision.set(Some(Decision::Approved));
        self.set(ControlState::AiRunning, tr("입력 승인", "Input approved"));
        self.close_input();
        self.raw_write(&payload);
        true
    }

    /// 사용자가 터미널에 직접 치기로 했다. 제안만 거두고 AI 작업과 입력 대기는 이어진다.
    pub fn type_self(&mut self, proposal_id: u64) -> bool {
        if self.pending(proposal_id).is_none_or(|p| p.kind != Kind::Input) {
            return false;
        }
        self.withdraw(Decision::Cancelled, tr("사용자가 터미널에 직접 입력하기로 함", "the user chose to type it in the terminal"));
        true
    }

    /// xterm.js가 바이너리로 보낸 입력(일부 마우스 보고 등).
    pub fn user_binary(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        if self.state != ControlState::User {
            self.interrupt(tr("사용자 입력", "user input"));
        }
        self.raw_write(data);
    }

    /// 제어권을 사용자에게 돌린다. 진행 중인 AI 작업은 취소된다. 이미 실행 중인 명령은 계속 돈다.
    pub fn interrupt(&mut self, reason: &str) -> bool {
        if self.state == ControlState::User {
            return false;
        }
        self.decide(Decision::Interrupted);
        self.set(ControlState::User, reason);
        true
    }

    /// 중지 버튼: Ctrl+C를 보내고 제어권을 사용자에게 돌린다.
    pub fn stop(&mut self) {
        self.interrupt(tr("중지 버튼", "Interrupt button"));
        self.raw_write(CTRL_C);
    }

    /// 연결 끊김, 대체 화면 등: AI 작업을 취소하고 USER로.
    pub fn force_user(&mut self, reason: &str) {
        self.interrupt(reason);
    }

    // ------------------------------------------------------------ 앱이 직접 쓰는 것

    /// 명령 완료 감지 설정 한 줄(shell_marks::setup_line)을 현재 셸에 입력한다. USER일 때만.
    pub fn send_shell_setup(&mut self, line: &[u8]) -> bool {
        if self.state != ControlState::User || line.is_empty() {
            return false;
        }
        self.raw_write(line);
        true
    }

    // ------------------------------------------------------------ AI 쪽

    pub fn begin_task(&mut self) -> Result<u64, ControlError> {
        if self.state != ControlState::User || self.closed {
            return cerr(tr("지금은 AI 작업을 시작할 수 없습니다.", "An AI task cannot be started right now."));
        }
        let tid = self.next_task_id();
        self.task_id = tid;
        self.origin = Origin::Ai;
        self.set(ControlState::AiThinking, tr("AI 작업 시작", "AI task started"));
        Ok(tid)
    }

    fn check_task(&self, task_id: u64) -> Result<(), ControlError> {
        if task_id == 0 || task_id != self.task_id {
            return cerr(tr("이미 끝났거나 취소된 작업입니다.", "This task has already ended or was canceled."));
        }
        Ok(())
    }

    /// 검증을 마친 명령 제안을 등록한다. 서버에는 아무것도 쓰지 않는다.
    pub fn propose(
        &mut self, task_id: u64, command: &str, reason: &str, risk: &str, warnings: Vec<String>,
    ) -> Result<Rc<Proposal>, ControlError> {
        self.check_task(task_id)?;
        if self.state != ControlState::AiThinking {
            return cerr(tr("지금은 명령을 제안할 수 없습니다.", "A command cannot be proposed right now."));
        }
        self.register(task_id, Kind::Command, command, reason, risk, warnings, tr("명령 제안", "Command proposal"))
    }

    /// 승인하면 그대로 쓸 한 줄(명령 또는 입력)을 제안으로 등록한다.
    #[allow(clippy::too_many_arguments)]
    fn register(
        &mut self, task_id: u64, kind: Kind, command: &str, reason: &str, risk: &str, warnings: Vec<String>, why: &str,
    ) -> Result<Rc<Proposal>, ControlError> {
        // 승인한 문자열과 보낼 문자열이 정확히 같도록, 바꿀 수 없는 문자가 있으면 거부한다
        let Some(mut payload) = self.charset.encode_strict(command) else {
            return cerr(tr("접속 인코딩으로 보낼 수 없는 문자가 있습니다.", "There are characters that cannot be sent in this connection's encoding."));
        };
        if kind == Kind::Input && self.input_wait.as_ref().is_some_and(|w| w.kind == InputKind::Pager) {
            // 키 하나로 움직이므로 Enter를 붙이지 않는다. 붙이면 페이저가 끝난 뒤 다음 프로그램이나 셸이 받는다
            if !PAGER_KEYS.contains(&command) {
                return cerr(tr("페이저에는 q(끝내기)나 공백 한 칸(다음 쪽)만 보낼 수 있습니다.", "Only q (quit) or a single space (next page) can be sent to a pager."));
            }
        } else {
            payload.push(b'\r');
        }
        let p = Rc::new(Proposal {
            id: self.next_proposal_id(),
            task_id,
            command: command.to_string(),
            reason: reason.to_string(),
            risk: risk.to_string(),
            warnings,
            created: (self.clock)(),
            payload,
            kind,
            detail: Value::Null,
            secret: None,
            decision: Cell::new(None),
        });
        self.proposal = Some(p.clone());
        self.set(ControlState::AwaitingApproval, why);
        Ok(p)
    }

    /// 파일 전송 제안을 등록한다. 서버와 파일에는 아무것도 하지 않는다.
    pub fn propose_transfer(
        &mut self, task_id: u64, kind: Kind, summary: &str, reason: &str, detail: Value, warnings: Vec<String>,
    ) -> Result<Rc<Proposal>, ControlError> {
        self.check_task(task_id)?;
        if self.state != ControlState::AiThinking {
            return cerr(tr("지금은 파일 전송을 제안할 수 없습니다.", "A file transfer cannot be proposed right now."));
        }
        if !kind.is_transfer() {
            return cerr(tr("알 수 없는 전송 방향입니다.", "Unknown transfer direction."));
        }
        if self.same_target(kind, &detail, false) {
            return cerr(same_target_msg());
        }
        let p = Rc::new(Proposal {
            id: self.next_proposal_id(),
            task_id,
            command: summary.to_string(),
            reason: reason.to_string(),
            risk: "medium".to_string(),
            warnings,
            created: (self.clock)(),
            payload: Vec::new(),
            kind,
            detail,
            secret: None,
            decision: Cell::new(None),
        });
        self.proposal = Some(p.clone());
        self.set(ControlState::AwaitingApproval, tr("파일 전송 제안", "File transfer proposal"));
        Ok(p)
    }

    /// 사용자가 파일 탭에서 직접 시작한 전송. 승인 단계 없이 바로 증표를 발급한다(사용자 합의).
    ///
    /// 제어 상태는 바꾸지 않는다. 전송 중에도 사용자는 터미널을 쓰고 AI도 작업할 수 있으며, 키 입력으로는 멈추지
    /// 않는다. [전송 멈추기](stop_transfers)나 연결 끊김이면 무효가 된다. 끝나면 transfer_finished를 부른다.
    pub fn start_user_transfer(&mut self, kind: Kind, detail: Value) -> Result<Rc<TransferGrant>, ControlError> {
        if !kind.is_transfer() {
            return cerr(tr("알 수 없는 전송 방향입니다.", "Unknown transfer direction."));
        }
        self.free_grant(kind, detail)
    }

    /// 사용자의 폴더 단위 업로드에서 대상 폴더를 만드는 증표. 전송의 일부라 전송과 같은 규칙을 따른다.
    pub fn start_user_folder(&mut self, detail: Value) -> Result<Rc<TransferGrant>, ControlError> {
        self.free_grant(Kind::Manage, detail)
    }

    fn free_grant(&mut self, kind: Kind, detail: Value) -> Result<Rc<TransferGrant>, ControlError> {
        if self.closed {
            return cerr(tr("연결이 끊어졌습니다.", "The connection was lost."));
        }
        if self.grant.as_ref().is_some_and(|g| matches!(g.kind, Kind::Delete | Kind::Manage)) {
            return cerr(tr("서버 파일을 지우거나 바꾸는 중이라 지금은 전송을 시작할 수 없습니다.", "A transfer cannot be started now because server files are being deleted or changed."));
        }
        if self.same_target(kind, &detail, true) {
            return cerr(same_target_msg());
        }
        let pid = self.next_proposal_id();
        Ok(self.issue_grant(pid, 0, kind, detail, false))
    }

    /// [분석]으로 붙인 서버 파일 받기. AI 작업의 일부라 USER → AI_TRANSFERRING으로 바꾸고 제어 상태에 묶는다.
    /// 키 입력으로 제어권이 돌아가면 남은 파일도 받지 않는다.
    pub fn start_user_fetch(&mut self, detail: Value) -> Result<Rc<TransferGrant>, ControlError> {
        if self.state != ControlState::User || self.closed {
            return cerr(tr("다른 작업(AI 또는 파일 전송)이 진행 중이라 지금은 전송을 시작할 수 없습니다.", "A transfer cannot be started now because another operation (AI or file transfer) is in progress."));
        }
        Ok(self.start_user_task(Kind::Download, detail, tr("분석할 서버 파일 받기 시작", "Started downloading server files to analyze")))
    }

    /// 사용자가 파일 탭에서 고른 서버 파일 삭제(앱에서 확인받은 뒤). AI는 이 경로를 쓸 수 없다.
    ///
    /// USER → AI_TRANSFERRING으로 바꾸고 Delete 증표를 발급한다. 파일마다 증표를 다시
    /// 확인하므로 키 입력·[전송 멈추기]·연결 끊김이면 남은 파일은 지우지 않는다.
    pub fn start_user_delete(&mut self, detail: Value) -> Result<Rc<TransferGrant>, ControlError> {
        if self.state != ControlState::User || self.closed {
            return cerr(tr("다른 작업(AI 또는 파일 전송)이 진행 중이라 지금은 삭제할 수 없습니다.", "Files cannot be deleted now because another operation (AI or file transfer) is in progress."));
        }
        Ok(self.start_user_task(Kind::Delete, detail, tr("사용자 서버 파일 삭제 시작", "User server file deletion started")))
    }

    /// 사용자가 파일 탭의 메뉴에서 하는 서버 파일 관리(새 폴더, 새 파일, 이름 바꾸기, 권한).
    /// 사용자가 직접 하는 일이라 승인은 없다. AI는 이 경로를 쓸 수 없다.
    pub fn start_user_manage(&mut self, detail: Value) -> Result<Rc<TransferGrant>, ControlError> {
        if self.state != ControlState::User || self.closed {
            return cerr(tr("다른 작업(AI 또는 파일 전송)이 진행 중이라 지금은 할 수 없습니다.", "This cannot be done now because another operation (AI or file transfer) is in progress."));
        }
        Ok(self.start_user_task(Kind::Manage, detail, tr("사용자 서버 파일 관리 시작", "User server file management started")))
    }

    fn start_user_task(&mut self, kind: Kind, detail: Value, reason: &str) -> Rc<TransferGrant> {
        let tid = self.next_task_id();
        let pid = self.next_proposal_id();
        self.proposal = None;
        self.task_id = tid;
        self.origin = Origin::User;
        self.set(ControlState::AiTransferring, reason);
        self.issue_grant(pid, tid, kind, detail, true)
    }

    fn pending(&self, proposal_id: u64) -> Option<Rc<Proposal>> {
        let p = self.proposal.clone()?;
        (self.state == ControlState::AwaitingApproval && p.id == proposal_id && p.decision.get().is_none()).then_some(p)
    }

    /// [전송] 버튼. 성공하면 증표를 발급하고 AI_TRANSFERRING으로. 자동 승인은 없다.
    pub fn approve_transfer(&mut self, proposal_id: u64) -> Option<Rc<TransferGrant>> {
        let p = self.pending(proposal_id).filter(|p| p.kind.is_transfer())?;
        if self.guard_remaining() > 0.0 {
            return None;
        }
        p.decision.set(Some(Decision::Approved));
        self.set(ControlState::AiTransferring, tr("파일 전송 승인", "File transfer approved"));
        Some(self.issue_grant(p.id, p.task_id, p.kind, p.detail.clone(), false))
    }

    /// 승인된 전송 제안의 증표. 이미 멈췄거나 끝났으면 None.
    pub fn transfer_grant(&self, proposal_id: u64) -> Option<Rc<TransferGrant>> {
        self.transfers.iter().find(|g| g.proposal_id == proposal_id).cloned()
    }

    /// 승인된 AI 전송이 아직 진행 중인가(제어권이 돌아간 뒤에도 이어진다).
    pub fn ai_transfer_active(&self) -> bool {
        self.transfers.iter().any(|g| g.task_id != 0)
    }

    pub fn grant_valid(&self, grant: &Rc<TransferGrant>) -> bool {
        if self.closed {
            return false;
        }
        if !grant.bound {
            return self.transfers.iter().any(|g| Rc::ptr_eq(g, grant));
        }
        self.grant.as_ref().is_some_and(|g| Rc::ptr_eq(g, grant))
            && self.state == ControlState::AiTransferring
            && grant.task_id == self.task_id
    }

    /// 전송(또는 삭제·관리)의 완료나 실패. 증표를 거둔다. 그 일이 제어 상태를 AI_TRANSFERRING으로 바꿨고 아직
    /// 그 작업이면 AI_THINKING(사용자가 시작한 것이면 USER)으로 간다. 제어권이 이미 돌아갔으면 상태는 그대로다.
    pub fn transfer_finished(&mut self, grant: &Rc<TransferGrant>) -> bool {
        self.transfers.retain(|g| !Rc::ptr_eq(g, grant));
        if grant.task_id == 0 || grant.task_id != self.task_id || self.state != ControlState::AiTransferring {
            return false;
        }
        self.proposal = None;
        let next = if self.origin == Origin::User { ControlState::User } else { ControlState::AiThinking };
        self.set(next, tr("파일 전송 끝", "File transfer finished"));
        true
    }

    /// [전송 멈추기]: 진행 중인 업로드·다운로드를 모두 멈춘다. 서버 파일 삭제와 [분석]용 받기도 멈춘다.
    /// AI의 전송이면 전송이 정리를 끝낸 뒤 에이전트가 작업을 끝낸다.
    pub fn stop_transfers(&mut self) {
        self.cancel_transfers();
        if self.grant.is_some() {
            self.interrupt(tr("전송 멈추기 버튼", "Stop transfer button"));
        }
    }

    fn cancel_transfers(&mut self) {
        for g in self.transfers.drain(..) {
            g.cancel.cancel();
        }
    }

    pub fn guard_remaining(&self) -> f64 {
        match &self.proposal {
            Some(p) => (ENTER_GUARD - ((self.clock)() - p.created)).max(0.0),
            None => 0.0,
        }
    }

    pub fn approve_by_key(&mut self) -> bool {
        match self.proposal.as_ref().map(|p| p.id) {
            Some(id) => self.approve(id, false),
            None => false,
        }
    }

    /// 승인(Enter 또는 실행 버튼). 성공하면 제안 바이트를 그대로 쓰고 AI_RUNNING으로.
    ///
    /// auto는 사용자가 켠 Auto 모드의 자동 승인이다(경고 없는 명령과 sudo 조회만, agent가 판단).
    /// 실수로 누른 Enter를 막는 대기 시간은 사람의 키 입력용이라 자동 승인에는 적용하지 않는다.
    /// 승인 번호 확인과 '제안한 바이트를 그대로 쓴다'는 규칙은 똑같이 지킨다.
    pub fn approve(&mut self, proposal_id: u64, auto: bool) -> bool {
        let Some(p) = self.pending(proposal_id).filter(|p| !p.kind.is_transfer()) else { return false };
        // 프로그램에 보낼 입력은 프로그램이 아직 기다릴 때만 보낸다. 자동 승인은 접속 프로그램의 다음 줄만 된다
        let is_input = p.kind == Kind::Input;
        if p.secret.is_some() {
            return false; // 비밀번호가 든 줄은 approve_secret으로만 보낸다
        }
        if is_input && !self.input_wait.as_ref().is_some_and(|w| !auto || w.kind == InputKind::Dialog && !w.typing) {
            return false;
        }
        if !auto && self.guard_remaining() > 0.0 {
            return false; // 나타난 직후의 Enter는 무시
        }
        p.decision.set(Some(if auto { Decision::AutoApproved } else { Decision::Approved }));
        self.set(ControlState::AiRunning, match (is_input, auto) {
            (_, true) => tr("자동 승인(Auto 모드)", "Auto-approved (Auto mode)"),
            (true, _) => tr("입력 승인", "Input approved"),
            _ => tr("명령 승인", "Command approved"),
        });
        self.close_input();
        self.raw_write(&p.payload);
        true
    }

    pub fn reject(&mut self, proposal_id: u64, reason: &str) -> bool {
        let Some(p) = self.pending(proposal_id) else { return false };
        p.decision.set(Some(Decision::Rejected));
        self.proposal = None;
        self.set(ControlState::User, reason);
        true
    }

    /// 승인된 명령이 끝났을 때. AI_RUNNING → AI_THINKING.
    pub fn command_finished(&mut self, task_id: u64) -> bool {
        if task_id != self.task_id || self.state != ControlState::AiRunning {
            return false;
        }
        self.proposal = None;
        self.set(ControlState::AiThinking, tr("명령 완료", "Command finished"));
        true
    }

    /// 사용자에게 질문한다. AI_THINKING → AWAITING_ANSWER. 질문 번호를 돌려준다. 서버에는 아무것도 쓰지 않는다.
    pub fn ask(&mut self, task_id: u64) -> Result<u64, ControlError> {
        self.check_task(task_id)?;
        if !matches!(self.state, ControlState::AiThinking | ControlState::AiRunning) {
            return cerr(tr("지금은 질문할 수 없습니다.", "A question cannot be asked right now."));
        }
        self.question += 1;
        self.asked_from = self.state;
        self.set(ControlState::AwaitingAnswer, tr("사용자에게 질문", "Question to the user"));
        Ok(self.question)
    }

    /// 사용자가 답했다. AWAITING_ANSWER → AI_THINKING. 이미 답했거나 끝난 질문이면 false.
    pub fn answered(&mut self, question_id: u64) -> bool {
        if self.state != ControlState::AwaitingAnswer || question_id != self.question {
            return false;
        }
        self.set(self.asked_from, tr("질문에 답함", "Question answered"));
        true
    }

    /// 작업 완료. → USER
    pub fn finish_task(&mut self, task_id: u64, reason: &str) -> bool {
        if task_id == 0 || task_id != self.task_id {
            return false;
        }
        self.set(ControlState::User, reason);
        true
    }

    /// 연결 끊김: AI 작업 취소, 이후 쓰기 없음.
    pub fn close(&mut self) {
        self.cancel_transfers();
        self.force_user(lost_msg());
        self.closed = true;
    }
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
