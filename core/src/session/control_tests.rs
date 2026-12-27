//! 입력 제어 상태 기계: 모든 전환, 승인 전 0바이트, 승인 번호, Enter 보호, 붙여넣기, 끼어들기.

use serde_json::json;

use super::ControlState as S;
use super::*;
use crate::testing::FakeTransport;

struct T {
    c: InputControl,
    t: Rc<FakeTransport>,
    clock: Rc<Cell<f64>>,
}

fn make_enc(cs: Charset) -> T {
    let t = FakeTransport::new();
    let clock = Rc::new(Cell::new(1000.0));
    let k = clock.clone();
    T { c: InputControl::with_clock(t.clone(), cs, Rc::new(move || k.get())), t, clock }
}
fn make() -> T {
    make_enc(Charset::Utf8)
}

impl T {
    fn tick(&self, d: f64) {
        self.clock.set(self.clock.get() + d);
    }
    fn writes(&self) -> Vec<Vec<u8>> {
        self.t.writes.borrow().clone()
    }
    fn awaiting(&mut self, cmd: &str) -> (u64, Rc<Proposal>) {
        let tid = self.c.begin_task().unwrap();
        let p = self.c.propose(tid, cmd, "디스크 확인", "low", vec![]).unwrap();
        self.tick(1.0); // Enter 보호 시간이 지나게
        (tid, p)
    }
}

// ---------------------------------------------------------------- 전환표의 모든 행

#[test]
fn user_to_thinking_on_task_request() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    assert_eq!((x.c.state(), x.c.task_id()), (S::AiThinking, tid));
    let ch = x.c.take_changes();
    assert_eq!(ch.len(), 1);
    assert_eq!((ch[0].old, ch[0].new, ch[0].reason.as_str(), ch[0].origin), (S::User, S::AiThinking, "AI 작업 시작", Origin::Ai));
    assert!(x.writes().is_empty());
}

#[test]
fn proposal_sends_nothing() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    x.c.propose(tid, "rm -rf /tmp/x", "정리", "high", vec![]).unwrap();
    assert_eq!(x.c.state(), S::AwaitingApproval);
    assert!(x.writes().is_empty(), "승인 전에는 한 글자도 보내지 않는다");
}

#[test]
fn thinking_to_user_on_finish() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    assert!(x.c.finish_task(tid, "끝"));
    assert_eq!((x.c.state(), x.c.task_id()), (S::User, 0));
    assert!(x.writes().is_empty());
}

#[test]
fn question_waits_for_answer_and_sends_nothing() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    let q = x.c.ask(tid).unwrap();
    assert_eq!((x.c.state(), x.c.task_id()), (S::AwaitingAnswer, tid));
    assert!(x.c.ask(tid).is_err() && x.c.propose(tid, "ls", "", "low", vec![]).is_err(), "답을 기다리는 동안 다른 행동은 못 한다");
    assert!(!x.c.answered(q + 1), "다른 질문의 답");
    assert!(x.c.answered(q));
    assert_eq!((x.c.state(), x.c.task_id()), (S::AiThinking, tid));
    assert!(!x.c.answered(q), "두 번 답할 수 없다");
    assert!(x.writes().is_empty());
    // 답을 기다리는 중의 키 입력(Enter, Esc 포함)은 제어권 회수이고 그 키는 서버로 간다
    for key in ["y", "\r", "\x1b"] {
        let mut x = make();
        let tid = x.c.begin_task().unwrap();
        let q = x.c.ask(tid).unwrap();
        x.c.user_input(key, false);
        assert_eq!(x.c.state(), S::User);
        assert_eq!(x.writes(), [key.as_bytes().to_vec()]);
        assert!(!x.c.answered(q) && x.c.ask(tid).is_err());
    }
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    let q = x.c.ask(tid).unwrap();
    x.c.close();
    assert_eq!(x.c.state(), S::User);
    assert!(!x.c.answered(q));
}

#[test]
fn enter_sends_exact_bytes() {
    let mut x = make();
    x.awaiting("du -sh /var/log/* | sort -h");
    x.c.user_input("\r", false);
    assert_eq!(x.c.state(), S::AiRunning);
    assert_eq!(x.writes(), [b"du -sh /var/log/* | sort -h\r".to_vec()], "승인한 문자열 + Enter와 정확히 같아야 한다");
}

#[test]
fn button_approves() {
    let mut x = make();
    let (_, p) = x.awaiting("echo 한글");
    assert!(x.c.approve(p.id, false));
    assert_eq!(x.writes(), ["echo 한글\r".as_bytes().to_vec()]);
}

#[test]
fn esc_rejects_and_sends_nothing() {
    let mut x = make();
    let (_, p) = x.awaiting("df -h");
    x.c.user_input("\x1b", false);
    assert_eq!(x.c.state(), S::User);
    assert!(x.writes().is_empty());
    assert_eq!(p.decision(), Some(Decision::Rejected));
    assert!(x.c.take_changes().last().unwrap().reason.starts_with("사용자가 Esc"));
}

#[test]
fn reject_button() {
    let mut x = make();
    let (_, p) = x.awaiting("df -h");
    assert!(x.c.reject(p.id, "사용자가 거부: 위험"));
    assert_eq!((x.c.state(), p.decision()), (S::User, Some(Decision::Rejected)));
    assert!(x.writes().is_empty());
}

#[test]
fn running_to_thinking_on_done() {
    let mut x = make();
    let (tid, p) = x.awaiting("df -h");
    x.c.approve(p.id, false);
    assert!(x.c.command_finished(tid));
    assert_eq!(x.c.state(), S::AiThinking);
    assert!(x.c.proposal().is_none());
}

/// 각 AI 상태로 보낸다.
fn enter(x: &mut T, state: S) {
    let tid = x.c.begin_task().unwrap();
    match state {
        S::AiThinking => {}
        S::AwaitingAnswer => {
            x.c.ask(tid).unwrap();
        }
        S::AwaitingApproval | S::AiRunning => {
            let p = x.c.propose(tid, "uptime", "확인", "low", vec![]).unwrap();
            x.tick(1.0);
            if state == S::AiRunning {
                assert!(x.c.approve(p.id, false));
            }
        }
        S::AiTransferring => {
            let p = x.c.propose_transfer(tid, Kind::Upload, "a → b", "", json!({}), vec![]).unwrap();
            x.tick(1.0);
            assert!(x.c.approve_transfer(p.id).is_some());
        }
        S::User => unreachable!(),
    }
    assert_eq!(x.c.state(), state);
}

const AI_STATES: [S; 5] = [S::AiThinking, S::AwaitingApproval, S::AwaitingAnswer, S::AiRunning, S::AiTransferring];

#[test]
fn user_key_in_any_ai_state_returns_control_and_forwards_key() {
    for state in AI_STATES {
        let mut x = make();
        enter(&mut x, state);
        let mut want = x.writes();
        want.push(b"q".to_vec());
        x.c.user_input("q", false);
        assert_eq!((x.c.state(), x.c.task_id()), (S::User, 0));
        assert_eq!(x.writes(), want, "끼어들 때 누른 첫 키도 서버로 보낸다");
        assert_eq!(x.c.take_changes().last().unwrap().new, S::User);
    }
}

// ---------------------------------------------------------------- 실행 중인 프로그램의 입력 대기

fn waiting(kind: InputKind) -> (T, u64) {
    let mut x = make();
    enter(&mut x, S::AiRunning);
    x.c.open_input(kind, "(R)etry/(C)ancel: ");
    x.t.writes.borrow_mut().clear();
    let tid = x.c.task_id();
    (x, tid)
}

#[test]
fn input_wait_only_opens_while_running() {
    for state in [S::AiThinking, S::AwaitingApproval, S::AwaitingAnswer, S::AiTransferring] {
        let mut x = make();
        enter(&mut x, state);
        x.c.open_input(InputKind::Choice, "(y/n) ");
        assert!(x.c.input_wait().is_none());
    }
    let (mut x, tid) = waiting(InputKind::Choice);
    assert!(x.c.command_finished(tid));
    assert!(x.c.input_wait().is_none(), "명령이 끝나면 대기도 끝난다");
}

#[test]
fn user_answers_program_and_task_continues() {
    let (mut x, tid) = waiting(InputKind::Secret);
    for k in ["p", "w", "\x7f", "\x1b[D", "\r"] {
        x.c.user_input(k, false);
        assert_eq!((x.c.state(), x.c.task_id()), (S::AiRunning, tid), "{k:?}");
    }
    assert_eq!(x.writes().concat(), b"pw\x7f\x1b[D\r");
    // 답을 보낸 뒤의 키는 다시 끼어들기다
    x.c.user_input("q", false);
    assert_eq!(x.c.state(), S::User);
}

#[test]
fn takeover_keys_still_work_while_program_waits() {
    for k in TAKEOVER_KEYS {
        let (mut x, _) = waiting(InputKind::Choice);
        x.c.user_input(k, false);
        assert_eq!((x.c.state(), x.c.input_wait()), (S::User, None));
        assert_eq!(x.writes(), [k.as_bytes().to_vec()]);
    }
    let (mut x, _) = waiting(InputKind::Choice);
    assert!(x.c.interrupt("AI 멈추기 버튼"));
    assert!(x.c.input_wait().is_none() && x.writes().is_empty());
}

#[test]
fn proposed_input_needs_approval_and_is_sent_exactly() {
    let (mut x, tid) = waiting(InputKind::Choice);
    let p = x.c.propose_input(tid, "C", "취소", "low", vec![]).unwrap();
    assert_eq!((x.c.state(), p.kind), (S::AwaitingApproval, Kind::Input));
    assert!(!x.c.approve(p.id, false), "보호 시간");
    x.tick(1.0);
    assert!(!x.c.approve(p.id, true), "질문의 답은 자동 승인하지 않는다");
    x.c.user_input("\r", true);
    assert!(x.writes() == [b"\r".to_vec()] && p.decision() == Some(Decision::Interrupted), "붙여넣기는 승인이 아니라 직접 답한 것");

    let (mut x, tid) = waiting(InputKind::Choice);
    x.c.propose_input(tid, "C", "취소", "low", vec![]).unwrap();
    x.tick(1.0);
    assert!(x.writes().is_empty());
    x.c.user_input("\r", false);
    assert_eq!((x.c.state(), x.writes()), (S::AiRunning, vec![b"C\r".to_vec()]));
    assert!(x.c.input_wait().is_none());
    assert!(x.c.propose_input(tid, "C", "", "low", vec![]).is_err(), "기다리지 않으면 제안할 수 없다");
}

#[test]
fn only_plain_dialog_line_can_be_auto_approved() {
    let (mut x, tid) = waiting(InputKind::Dialog);
    let p = x.c.propose_input(tid, "DATA", "", "low", vec![]).unwrap();
    assert!(!x.c.approve(p.id + 1, true) && x.writes().is_empty());
    assert!(x.c.approve(p.id, true), "보호 시간은 사람의 키 입력용이다");
    assert_eq!((x.c.state(), p.decision(), x.writes()), (S::AiRunning, Some(Decision::AutoApproved), vec![b"DATA\r".to_vec()]));
    assert!(!x.c.approve(p.id, true), "두 번 보내지 않는다");

    for kind in [InputKind::Choice, InputKind::Loose] {
        let (mut x, tid) = waiting(kind);
        let p = x.c.propose_input(tid, "y", "", "low", vec![]).unwrap();
        assert!(!x.c.approve(p.id, true) && x.writes().is_empty(), "{kind:?}");
    }
    // 비밀번호가 든 줄
    let (mut x, tid) = waiting(InputKind::Dialog);
    let s = SecretInput { fill: true, given: None };
    let p = x.c.propose_secret_input(tid, "PASS {password}", s, "", "low", vec![]).unwrap();
    assert!(!x.c.approve(p.id, true) && x.writes().is_empty());
    // 프로그램이 더 기다리지 않으면 셸에 입력되지 않게 보내지 않는다
    let (mut x, tid) = waiting(InputKind::Dialog);
    let p = x.c.propose_input(tid, "QUIT", "", "low", vec![]).unwrap();
    x.c.close_input();
    assert!(!x.c.approve(p.id, true) && x.writes().is_empty());
}

#[test]
fn stale_input_proposal_is_never_sent() {
    // 승인 전에 프로그램이 끝나면(시간 초과 등) 입력이 셸 명령으로 실행되지 않게 거둔다
    let (mut x, tid) = waiting(InputKind::Choice);
    let p = x.c.propose_input(tid, "reboot", "", "low", vec![]).unwrap();
    x.tick(1.0);
    x.c.close_input();
    assert_eq!((x.c.state(), p.decision()), (S::AiRunning, Some(Decision::Cancelled)));
    assert!(x.c.take_changes().last().unwrap().reason.starts_with(withdrawn_msg()));
    assert!(!x.c.approve(p.id, false) && x.writes().is_empty());
}

#[test]
fn input_proposal_refused_for_secret_or_while_user_types() {
    let (mut x, tid) = waiting(InputKind::Secret);
    assert!(x.c.propose_input(tid, "pw", "", "low", vec![]).is_err());
    let (mut x, tid) = waiting(InputKind::Choice);
    let p = x.c.propose_input(tid, "C", "", "low", vec![]).unwrap();
    x.c.user_input("R", false);
    assert_eq!((x.c.state(), p.decision()), (S::AiRunning, Some(Decision::Interrupted)));
    assert_eq!(x.writes(), [b"R".to_vec()]);
    assert!(x.c.propose_input(tid, "C", "", "low", vec![]).is_err(), "사용자가 치던 글자와 섞이지 않게");
    let (mut x, tid) = waiting(InputKind::Choice);
    x.c.propose_input(tid, "C", "", "low", vec![]).unwrap();
    x.c.user_input("\x1b", false);
    assert_eq!(x.c.state(), S::User);
    assert!(x.writes().is_empty(), "Esc는 거부");
}

#[test]
fn disconnect_in_any_state_returns_to_user() {
    for state in AI_STATES.into_iter().map(Some).chain([None]) {
        let mut x = make();
        if let Some(s) = state {
            enter(&mut x, s);
        }
        let n = x.writes().len();
        x.c.close();
        assert_eq!(x.c.state(), S::User);
        x.c.user_input("x", false);
        assert_eq!(x.writes().len(), n, "끊긴 뒤에는 쓰지 않는다");
    }
}

// ---------------------------------------------------------------- 세부 규칙

#[test]
fn enter_right_after_proposal_is_ignored() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    let p = x.c.propose(tid, "ls", "목록", "low", vec![]).unwrap();
    x.tick(ENTER_GUARD / 2.0);
    x.c.user_input("\r", false);
    assert_eq!(x.c.state(), S::AwaitingApproval);
    assert!(x.writes().is_empty());
    assert!(!x.c.approve(p.id, false), "버튼도 보호 시간 안에는 승인하지 않는다");
    x.tick(ENTER_GUARD);
    x.c.user_input("\r", false);
    assert_eq!(x.writes(), [b"ls\r".to_vec()]);
}

#[test]
fn paste_is_never_approval_or_reject() {
    for text in ["\r", "\x1b", "ls\r"] {
        let mut x = make();
        let (_, p) = x.awaiting("df -h");
        x.c.user_input(text, true);
        assert_eq!((x.c.state(), p.decision()), (S::User, Some(Decision::Interrupted)));
        assert_eq!(x.writes(), [text.as_bytes().to_vec()]);
    }
}

#[test]
fn typed_text_ending_with_enter_is_not_approval() {
    let mut x = make();
    let (_, p) = x.awaiting("df -h");
    x.c.user_input("ls\r", false);
    assert_eq!(p.decision(), Some(Decision::Interrupted));
    assert_eq!(x.writes(), [b"ls\r".to_vec()]);
}

#[test]
fn approval_bound_to_proposal_id() {
    let mut x = make();
    let (_, p) = x.awaiting("df -h");
    assert!(!x.c.approve(p.id + 1, false) && !x.c.approve(0, false));
    assert!(x.c.approve(p.id, false));
    assert!(!x.c.approve(p.id, false), "이미 처리된 제안은 다시 승인할 수 없다");
    assert_eq!(x.writes(), [b"df -h\r".to_vec()]);
}

#[test]
fn rejected_or_stale_cannot_be_approved() {
    let mut x = make();
    let (tid, p) = x.awaiting("df -h");
    x.c.reject(p.id, "사용자가 거부");
    assert!(!x.c.approve(p.id, false));
    assert!(x.c.propose(tid, "ls", "늦게 온 응답", "low", vec![]).is_err());
    let tid2 = x.c.begin_task().unwrap();
    assert!(x.c.propose(tid, "ls", "이전 작업 번호", "low", vec![]).is_err());
    assert_eq!((x.c.state(), x.c.task_id()), (S::AiThinking, tid2));
    assert!(x.c.begin_task().is_err());
    assert!(x.writes().is_empty());
}

#[test]
fn rejects_chars_not_encodable() {
    let mut x = make_enc(Charset::Cp949);
    let tid = x.c.begin_task().unwrap();
    assert!(x.c.propose(tid, "echo 😀", "이모지", "low", vec![]).is_err());
    let p = x.c.propose(tid, "echo 한글", "한글", "low", vec![]).unwrap();
    x.tick(1.0);
    x.c.approve(p.id, false);
    assert_eq!(x.writes(), [b"echo \xc7\xd1\xb1\xdb\r".to_vec()]);
}

/// 승인과 끼어들기가 거의 동시에: 먼저 처리된 쪽이 이긴다.
#[test]
fn approve_and_interrupt_race() {
    let mut x = make();
    let (_, p) = x.awaiting("df -h");
    assert!(x.c.approve(p.id, false));
    x.c.user_input("x", false);
    assert_eq!(x.writes(), [b"df -h\r".to_vec(), b"x".to_vec()]);

    let mut x = make();
    let (_, p) = x.awaiting("df -h");
    x.c.user_input("x", false);
    assert!(!x.c.approve(p.id, false) && !x.c.reject(p.id, ""));
    assert_eq!(x.writes(), [b"x".to_vec()]);
}

#[test]
fn stop_sends_ctrl_c() {
    let mut x = make();
    let (_, p) = x.awaiting("sleep 100");
    x.c.approve(p.id, false);
    x.c.stop();
    assert_eq!(x.c.state(), S::User);
    assert_eq!(x.writes(), [b"sleep 100\r".to_vec(), b"\x03".to_vec()]);
}

#[test]
fn running_accepts_no_other_ai_writes() {
    let mut x = make();
    let (tid, p) = x.awaiting("df -h");
    x.c.approve(p.id, false);
    assert!(x.c.propose(tid, "ls", "실행 중 다른 제안", "low", vec![]).is_err());
    assert!(!x.c.send_shell_setup(b"x"));
    assert!(!x.c.finish_task(tid + 1, ""));
    assert_eq!(x.writes(), [b"df -h\r".to_vec()]);
}

#[test]
fn auto_approve_skips_guard_but_checks_proposal() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    let p = x.c.propose(tid, "df -h", "확인", "low", vec![]).unwrap();
    assert!(!x.c.approve(p.id, false), "사람의 Enter는 대기 시간 동안 무시");
    assert!(!x.c.approve(p.id + 1, true), "다른 번호는 자동 승인도 불가");
    assert!(x.writes().is_empty());
    assert!(x.c.approve(p.id, true));
    assert_eq!((x.c.state(), p.decision()), (S::AiRunning, Some(Decision::AutoApproved)));
    assert!(!x.c.approve(p.id, true));
    assert_eq!(x.writes(), [b"df -h\r".to_vec()]);
}

// ---------------------------------------------------------------- 파일 전송

#[test]
fn ai_transfer_needs_button() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    assert!(x.c.propose_transfer(tid, Kind::Delete, "", "", json!({}), vec![]).is_err(), "AI는 삭제할 수 없다");
    let p = x.c.propose_transfer(tid, Kind::Upload, "a → b", "이유", json!({"target": "/b"}), vec![]).unwrap();
    assert!(x.c.approve_transfer(p.id).is_none(), "보호 시간");
    x.tick(1.0);
    x.c.user_input("\r", false);
    assert!(!x.c.approve(p.id, true), "Enter나 자동 승인으로는 전송을 시작할 수 없다");
    assert_eq!(x.c.state(), S::AwaitingApproval);
    let g = x.c.approve_transfer(p.id).unwrap();
    assert!(x.c.grant_valid(&g) && !g.token().is_cancelled() && x.c.ai_transfer_active());
    assert!(x.c.transfer_finished(&g));
    assert_eq!(x.c.state(), S::AiThinking);
    assert!(!x.c.grant_valid(&g) && !x.c.ai_transfer_active());
    assert!(x.writes().is_empty());
}

/// 승인한 AI 전송은 제어권이 돌아가도 이어지고, 끝나도 AI가 저절로 이어 가지 않는다.
#[test]
fn approved_ai_transfer_survives_takeover_but_not_stop_or_close() {
    let start = |x: &mut T| {
        let tid = x.c.begin_task().unwrap();
        let p = x.c.propose_transfer(tid, Kind::Upload, "a → b", "", json!({"target": "/b"}), vec![]).unwrap();
        x.tick(1.0);
        x.c.approve_transfer(p.id).unwrap()
    };
    let mut x = make();
    let g = start(&mut x);
    x.c.user_input("q", false);
    assert_eq!((x.c.state(), x.c.task_id(), x.writes()), (S::User, 0, vec![b"q".to_vec()]));
    assert!(x.c.grant_valid(&g) && x.c.ai_transfer_active());
    // 이어지는 동안 같은 서버 파일을 바꾸는 전송은 AI도 사용자도 시작할 수 없다
    let tid = x.c.begin_task().unwrap();
    assert!(x.c.propose_transfer(tid, Kind::Upload, "", "", json!({"target": "/b"}), vec![]).is_err());
    assert!(x.c.start_user_transfer(Kind::Upload, json!({"target": "/b"})).is_err());
    assert!(!x.c.transfer_finished(&g), "새 작업의 상태를 건드리지 않는다");
    assert_eq!((x.c.state(), x.c.task_id()), (S::AiThinking, tid));
    assert!(!x.c.grant_valid(&g));
    x.c.interrupt("");
    let g = start(&mut x);
    x.c.stop_transfers();
    assert!(!x.c.grant_valid(&g) && g.token().is_cancelled());
    assert!(x.c.transfer_finished(&g) && x.c.state() == S::AiThinking, "정리가 끝난 뒤 에이전트가 작업을 끝낸다");
    x.c.interrupt("");
    let g = start(&mut x);
    x.c.close();
    assert!(!x.c.grant_valid(&g) && g.token().is_cancelled());
}

#[test]
fn user_transfer_keeps_control_state_and_survives_keys() {
    let mut x = make();
    let g = x.c.start_user_transfer(Kind::Upload, json!({"target": "/etc/a"})).unwrap();
    assert_eq!((x.c.state(), x.c.origin()), (S::User, Origin::None));
    assert!(x.c.grant_valid(&g) && x.c.proposal().is_none() && !x.c.ai_transfer_active());
    assert!(x.c.approve_transfer(g.proposal_id).is_none() && !x.c.approve(g.proposal_id, false));
    assert!(x.writes().is_empty(), "전송은 터미널에 한 바이트도 쓰지 않는다");
    x.c.user_input("ls\r", false);
    assert_eq!(x.writes(), [b"ls\r".to_vec()]);
    // AI 작업의 시작, 끼어들기, 중지(Ctrl+C)도 사용자 전송을 멈추지 않는다
    let tid = x.c.begin_task().unwrap();
    assert!(x.c.propose_transfer(tid, Kind::Upload, "", "", json!({"target": "/etc/a"}), vec![]).is_err(), "같은 파일");
    x.c.stop();
    assert!(x.c.grant_valid(&g) && x.c.state() == S::User);
    assert!(!x.c.transfer_finished(&g) && !x.c.grant_valid(&g) && x.c.state() == S::User);
    assert!(x.c.start_user_transfer(Kind::Delete, json!({})).is_err());
}

#[test]
fn user_transfer_runs_beside_ai_but_not_onto_its_target() {
    let mut x = make();
    let tid = x.c.begin_task().unwrap();
    let g = x.c.start_user_transfer(Kind::Upload, json!({"target": "/a"})).unwrap();
    assert_eq!(x.c.state(), S::AiThinking);
    x.c.propose_transfer(tid, Kind::Download, "", "", json!({"target": "C:\\T\\a.log"}), vec![]).unwrap();
    assert!(x.c.start_user_transfer(Kind::Download, json!({"target": "c:\\t\\A.log"})).is_err(), "승인을 기다리는 전송의 대상");
    assert!(x.c.start_user_transfer(Kind::Download, json!({"target": "C:\\T\\b.log"})).is_ok());
    x.c.stop_transfers();
    assert!(!x.c.grant_valid(&g) && g.token().is_cancelled() && x.c.state() == S::AwaitingApproval, "제안은 그대로다");
    let g = x.c.start_user_transfer(Kind::Download, json!({})).unwrap();
    x.c.close();
    assert!(!x.c.grant_valid(&g) && g.token().is_cancelled());
    assert!(x.c.start_user_transfer(Kind::Download, json!({})).is_err());
}

/// 삭제와 [분석]용 받기는 제어권이 돌아가면 멈춘다.
#[test]
fn delete_and_analysis_fetch_only_from_user_state_and_key_cancels() {
    let mut x = make();
    x.c.begin_task().unwrap();
    assert!(x.c.start_user_fetch(json!({})).is_err() && x.c.start_user_delete(json!({})).is_err());
    x.c.interrupt("");
    let g = x.c.start_user_fetch(json!({})).unwrap();
    assert_eq!((g.kind, x.c.state(), x.c.origin()), (Kind::Download, S::AiTransferring, Origin::User));
    assert!(x.c.start_user_fetch(json!({})).is_err() && x.c.start_user_delete(json!({})).is_err(), "한 번에 하나만");
    x.c.user_input("x", false);
    assert!(x.c.state() == S::User && !x.c.grant_valid(&g) && g.token().is_cancelled());
    let g = x.c.start_user_delete(json!({})).unwrap();
    assert_eq!(g.kind, Kind::Delete);
    assert!(x.c.start_user_transfer(Kind::Upload, json!({})).is_err(), "지우는 동안에는 새 전송을 시작하지 않는다");
    x.c.stop_transfers();
    assert!(x.c.state() == S::User && !x.c.grant_valid(&g));
    let g = x.c.start_user_delete(json!({})).unwrap();
    assert!(x.c.transfer_finished(&g) && x.c.state() == S::User && !x.c.grant_valid(&g));
}

#[test]
fn empty_input_writes_nothing() {
    let mut x = make();
    x.c.user_input("", false);
    x.c.user_binary(b"");
    assert!(x.writes().is_empty() && x.c.state() == S::User);
}
