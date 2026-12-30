//! 출력 디코딩, 묶음 전송, 흐름 조절, 입력 경로, 명령 완료 감지의 자동 적용.

use super::*;
use crate::testing::{run, sleep, wait_for, FakeShell, FakeSink, FakeTransport};

struct T {
    m: Rc<SessionManager>,
    t: Rc<FakeTransport>,
    sink: Rc<FakeSink>,
    s: Rc<Session>,
}

async fn open_with(t: Rc<FakeTransport>, enc: &str, marks: bool) -> T {
    let sink = Rc::new(FakeSink::default());
    let m = SessionManager::new(sink.clone());
    let s = m.open_session(t.clone(), "test", enc, marks).await.unwrap();
    T { m, t, sink, s }
}
async fn open(enc: &str) -> T {
    open_with(FakeTransport::new(), enc, false).await
}
async fn shell(sh: FakeShell) -> T {
    open_with(FakeTransport::with_shell(sh, 1), "utf-8", true).await
}

impl T {
    fn states(&self) -> Vec<String> {
        self.sink.of_type("marks").iter().map(|e| e["state"].as_str().unwrap().to_string()).collect()
    }
    fn ends(&self) -> Vec<(String, Value)> {
        self.sink.of_type("command").iter().filter(|e| e["phase"] == "end")
            .map(|e| (e["status"].as_str().unwrap().to_string(), e["exitCode"].clone())).collect()
    }
    async fn until(&self, st: MarksState) {
        wait_for(st.as_str(), || self.s.marks_state() == st).await;
    }
}

#[test]
fn korean_split_at_every_byte() {
    for enc in ["utf-8", "cp949"] {
        run(async {
            let x = open(enc).await;
            let text = "한글 출력 테스트: 가나다라 ㄱㄴㄷ 똠방각하\r\n";
            for b in Charset::parse(enc).unwrap().encode_strict(text).unwrap() {
                x.t.output(&[b]);
            }
            sleep(0.05).await;
            assert_eq!(x.sink.text(), text);
            // 반쪽만 온 상태에서 묶음 시간이 지나도 깨진 글자를 보내지 않는다
            let raw = Charset::parse(enc).unwrap().encode_strict("가").unwrap();
            x.t.output(&raw[..1]);
            sleep(0.05).await;
            assert_eq!(x.sink.text(), text);
            x.t.output(&raw[1..]);
            sleep(0.05).await;
            assert!(x.sink.text().ends_with('가'));
        });
    }
}

#[test]
fn output_is_batched() {
    run(async {
        let x = open("utf-8").await;
        for _ in 0..100 {
            x.t.output(b"x");
        }
        sleep(0.05).await;
        assert_eq!(x.sink.text(), "x".repeat(100));
        assert!(x.sink.outputs.borrow().len() < 5);
    });
}

#[test]
fn flow_control_pauses_and_resumes() {
    run(async {
        let x = open("utf-8").await;
        for _ in 0..HIGH_WATER / 65536 + 1 {
            x.t.output(&[b'a'; 65536]);
        }
        assert!(x.t.paused.get() && x.s.paused(), "밀린 양이 상한을 넘으면 읽기를 멈춰야 한다");
        sleep(0.05).await;
        x.s.ack(x.s.unacked() - LOW_WATER - 1);
        assert!(x.t.paused.get(), "하한보다 많이 밀려 있으면 아직 멈춘 상태");
        x.s.ack(2);
        assert!(!x.t.paused.get());
        assert_eq!((x.t.pause_calls.get(), x.t.resume_calls.get()), (1, 1));
    });
}

#[test]
fn user_input_goes_through_control_exactly() {
    run(async {
        let x = open("utf-8").await;
        x.s.user_input("ls -al\r", false);
        x.s.user_input("한글", false);
        x.s.user_binary(b"\x1b[M !!");
        assert_eq!(x.t.written(), ["ls -al\r한글".as_bytes(), b"\x1b[M !!"].concat());
        let x = open("cp949").await;
        x.s.user_input("한글", false);
        assert_eq!(x.t.written(), b"\xc7\xd1\xb1\xdb");
    });
}

#[test]
fn resize_and_close_event() {
    run(async {
        let x = open("utf-8").await;
        x.m.resize(&x.s.sid, 120, 40);
        assert_eq!(*x.t.sizes.borrow(), [(120, 40)]);
        x.m.close_session(&x.s.sid).await;
        assert!(x.t.closed.get());
        assert_eq!(x.sink.of_type("closed"), [json!({"type": "closed", "sid": x.s.sid, "reason": ""})]);
        x.s.user_input("x", false);
        assert!(x.t.written().is_empty() && x.m.get(&x.s.sid).is_none(), "닫힌 세션에는 더 이상 쓰지 않는다");
    });
}

#[test]
fn remote_close_flushes_pending_output() {
    run(async {
        let x = open("utf-8").await;
        x.t.output(b"last words\xea");
        x.t.lost(Some("연결이 끊어졌습니다."));
        assert_eq!(x.sink.text(), "last words\u{fffd}");
        assert_eq!(x.sink.of_type("closed")[0]["reason"], "연결이 끊어졌습니다.");
    });
}

#[test]
fn unknown_encoding_rejected() {
    run(async {
        let m = SessionManager::new(Rc::new(FakeSink::default()));
        assert!(m.open_session(FakeTransport::new(), "x", "latin-1", false).await.is_err());
    });
}

#[test]
fn session_log_keeps_screen_text_but_no_password() {
    run(async {
        let x = open("utf-8").await;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.log");
        x.t.output(b"before\r\n");
        x.s.start_log(&p, false).unwrap();
        x.t.output("한글 출력\r\nPassword: ".as_bytes());
        x.t.output(b"echoed-secret\r\nLast login\r\n$ ");
        x.s.user_input("typed-only", false);
        x.t.lost(None);
        let ev = x.sink.of_type("log");
        assert!(ev.len() == 2 && ev[0]["on"] == true && ev[1]["on"] == false && ev[1]["error"] == "");
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.contains("한글 출력\r\nPassword:") && s.contains("Last login\r\n$"), "{s}");
        assert!(!s.contains("secret") && !s.contains("typed-only") && !s.contains("before"), "{s}");
        assert!(x.s.start_log(&p, false).is_err(), "끊긴 뒤에는 시작하지 않는다");
    });
}

// ---------------------------------------------------------------- 명령 완료 감지

#[test]
fn auto_apply_sends_exact_line_and_hides_echo() {
    run(async {
        let x = shell(FakeShell::default()).await;
        x.until(MarksState::Active).await;
        assert_eq!(*x.t.writes.borrow(), [setup_line(&x.s.nonce).into_bytes()]);
        assert_eq!(x.states(), ["waiting", "applying", "active"]);
        sleep(0.05).await;
        let shown = x.sink.text();
        assert!(!shown.contains("__nt_n"), "설정 줄 메아리는 화면에 보이지 않아야 한다");
        assert!(shown.contains("명령 완료 감지를 이 셸에만 적용했습니다"));
        assert!(!shown.contains("\x1b]133;"), "이 세션의 표시는 화면으로 보내지 않는다");
        assert!(shown.ends_with("tester@test:~$ "));

        for cmd in ["echo 안녕", "false", "(exit 42)", "", "fakemark", "nosuch"] {
            x.s.user_input(&format!("{cmd}\r"), false);
            sleep(0.05).await;
        }
        let want = [0, 1, 42, 0, 127].map(|c| ("done".to_string(), json!(c)));
        assert_eq!(x.ends(), want);
        let outs: Vec<String> = x.s.tracker.borrow().history.iter().map(|r| r.borrow_mut().output()).collect();
        assert_eq!(outs[0], "안녕\r\n");
        assert!(outs[3].contains("fake\r\n"), "가짜 표시는 출력으로 남는다");
        let shown = x.sink.text();
        assert!(!shown.contains(&format!("nt={}", x.s.nonce)) && shown.contains("nt=0000000000000000"));
    });
}

#[test]
fn typing_first_skips_auto_apply_then_manual_apply() {
    run(async {
        let x = shell(FakeShell::default()).await;
        x.s.user_input("l", false);
        sleep(1.0).await;
        assert_eq!(x.s.marks_state(), MarksState::Skipped);
        assert_eq!(*x.t.writes.borrow(), [b"l".to_vec()], "사용자가 치던 줄에 설정을 섞어 보내지 않는다");
        x.s.user_input("\x15", false);
        assert!(x.s.apply_integration());
        x.until(MarksState::Active).await;
        assert_eq!(x.t.writes.borrow().last().unwrap(), setup_line(&x.s.nonce).as_bytes());
    });
}

#[test]
fn non_unix_prompt_or_silence_gets_no_shell_code() {
    run(async {
        let sw = FakeShell { prompt: "sw-01>".into(), greeting: "Cisco-like CLI\r\n".into(), ..Default::default() };
        let x = shell(sw).await;
        x.until(MarksState::Unavailable).await;
        assert!(x.t.written().is_empty(), "유닉스 셸 프롬프트가 아니면 아무것도 보내지 않는다");
        let x = open_with(FakeTransport::new(), "utf-8", true).await;
        x.until(MarksState::Unavailable).await;
        assert!(x.t.written().is_empty());
    });
}

#[test]
fn shell_without_marks_falls_back_and_hides_only_setup_echo() {
    run(async {
        let x = shell(FakeShell::without_marks()).await;
        x.until(MarksState::Applying).await;
        x.until(MarksState::Unavailable).await;
        sleep(0.05).await;
        let shown = x.sink.text();
        assert!(!shown.contains("__nt_") && !shown.contains("BASH_VERSION"), "설정 줄은 보이지 않아야 한다: {shown:?}");
        assert!(shown.contains("sh: syntax error"), "셸이 낸 다른 출력은 보여 준다");
        assert!(shown.ends_with("$ "), "새 프롬프트가 보여야 한다: {shown:?}");
        assert_eq!(x.s.tracker.borrow().mode(), Mode::Heuristic);
    });
}

#[test]
fn inner_shell_is_reported_and_tracked_after_user_applies() {
    run(async {
        let x = shell(FakeShell::default()).await;
        x.until(MarksState::Active).await;
        assert!(!x.s.apply_integration(), "이미 동작 중인 셸에는 다시 보내지 않는다");
        x.s.user_input("su -\r", false);
        wait_for("안쪽 셸 알림", || x.s.inner_shell.get()).await;
        assert!(x.s.busy_reason().unwrap().contains("완료 감지 적용"));
        assert_eq!(x.t.writes.borrow().last().unwrap(), b"su -\r", "저절로 적용하지 않는다");
        // 치다 만 글자가 있으면 보내지 않는다
        x.s.user_input("l", false);
        sleep(0.05).await;
        assert!(!x.s.apply_integration());
        x.s.user_input("\x15", false);
        sleep(0.05).await;
        assert!(x.s.apply_integration());
        x.until(MarksState::Active).await;
        sleep(0.05).await;
        assert_eq!((x.s.busy_reason(), x.s.inner_shell.get()), (None, false));
        assert!(!x.sink.text().contains("__nt_n"));
        x.s.user_input("false\r", false);
        sleep(0.05).await;
        assert_eq!(x.ends().last().unwrap(), &("done".to_string(), json!(1)));
        // 바깥 셸로 돌아와도 이어서 동작한다
        x.s.user_input("exit\r", false);
        x.s.user_input("(exit 7)\r", false);
        sleep(0.05).await;
        assert_eq!(x.ends().last().unwrap(), &("done".to_string(), json!(7)));
        assert_eq!(x.s.busy_reason(), None);
    });
}

#[test]
fn inner_shell_without_marks_keeps_outer_tracking() {
    run(async {
        let x = shell(FakeShell::default()).await;
        x.until(MarksState::Active).await;
        x.s.user_input("su dash\r", false);
        wait_for("안쪽 셸 알림", || x.s.inner_shell.get()).await;
        assert!(x.s.apply_integration());
        assert_eq!(x.s.marks_state(), MarksState::Applying);
        x.until(MarksState::Active).await;
        assert!(x.s.busy_reason().is_some(), "끝을 알 수 없는 셸에서는 여전히 시작하지 않는다");
        x.s.user_input("exit\r", false);
        sleep(0.05).await;
        assert_eq!((x.s.busy_reason(), x.s.inner_shell.get()), (None, false));
    });
}

#[test]
fn other_programs_do_not_look_like_a_shell() {
    for line in ["root@h:/var# ", "[root@h ~]# ", "web01% ", "$ ", "~/a-b$ "] {
        assert!(looks_like_shell(line), "{line}");
    }
    for line in ["postgres=# ", "db-# ", "db(# ", "db=*# ", "45%", "Progress: 12.5%", "mysql> ", ">>> ", "Compiling:"] {
        assert!(!looks_like_shell(line), "{line}");
    }
}

#[test]
fn disabled_sends_nothing() {
    run(async {
        let x = open_with(FakeTransport::with_shell(FakeShell::default(), 1), "utf-8", false).await;
        sleep(6.0).await;
        assert_eq!(x.states(), ["off"]);
        assert!(x.t.written().is_empty() && !x.s.apply_integration());
    });
}

#[test]
fn typing_while_applying_keeps_output_visible() {
    run(async {
        let x = open_with(FakeTransport::with_shell(FakeShell::default(), 200), "utf-8", true).await;
        x.until(MarksState::Applying).await;
        x.s.user_input("x", false);
        x.until(MarksState::Active).await;
        sleep(0.05).await;
        let shown = x.sink.text();
        assert!(!shown.contains("__nt_n=") && !shown.contains("명령 완료 감지를 이 셸에만 적용했습니다"));
        assert_eq!(x.t.writes.borrow().last().unwrap(), b"x");
    });
}

#[test]
fn marks_split_byte_by_byte_through_session() {
    run(async {
        let x = open("utf-8").await;
        let n = &x.s.nonce;
        let raw = format!("\x1b]133;C;nt={n}\x07한글 출력\r\n\x1b]133;D;5;nt={n}\x1b\\\x1b]133;A;nt={n}\x07$ ");
        for b in raw.bytes() {
            x.t.output(&[b]);
        }
        sleep(0.05).await;
        assert_eq!(x.sink.text(), "한글 출력\r\n$ ");
        assert_eq!(x.ends(), [("done".to_string(), json!(5))]);
    });
}

#[test]
fn stale_partial_is_released() {
    run(async {
        let x = open("utf-8").await;
        x.t.output(b"abc\x1b]13"); // 표시의 앞부분처럼 보이지만 끝이 오지 않는다
        sleep(0.05).await;
        assert_eq!(x.sink.text(), "abc");
        sleep(0.3).await;
        assert_eq!(x.sink.text(), "abc\x1b]13");
    });
}

#[test]
fn close_during_apply_flushes_hidden_output() {
    run(async {
        let x = shell(FakeShell::without_marks()).await;
        x.until(MarksState::Applying).await;
        sleep(0.05).await;
        x.t.lost(Some("끊김"));
        assert!(x.sink.text().contains("__nt_n="));
    });
}

// ---------------------------------------------------------------- AI와 함께 쓰는 규칙

#[test]
fn enter_approves_command_but_never_transfer() {
    run(async {
        let x = open("utf-8").await;
        let tid = x.s.ctl(|c| c.begin_task()).unwrap();
        x.s.ctl(|c| c.propose_transfer(tid, Kind::Upload, "a", "", json!({}), vec![])).unwrap();
        sleep(1.0).await;
        x.s.user_input("\r", false);
        assert_eq!(x.s.state(), ControlState::AwaitingApproval);
        x.s.user_input("\x1b", false);
        assert_eq!(x.s.state(), ControlState::User);
        assert!(x.t.written().is_empty());

        let tid = x.s.ctl(|c| c.begin_task()).unwrap();
        x.s.ctl(|c| c.propose(tid, "df -h", "", "low", vec![])).unwrap();
        x.s.user_input("\r", false);
        assert!(x.t.written().is_empty() && x.s.last_expectation.borrow().is_none(), "보호 시간");
        sleep(1.0).await;
        x.s.user_input("\r", false);
        assert_eq!(x.t.written(), b"df -h\r");
        assert!(x.s.last_expectation.borrow().is_some());
        assert_eq!(x.s.state(), ControlState::AiRunning);
    });
}

#[test]
fn alt_screen_stops_ai_and_listener_can_reenter() {
    run(async {
        let x = open("utf-8").await;
        let seen = Rc::new(RefCell::new(vec![]));
        let (s2, log) = (Rc::downgrade(&x.s), seen.clone());
        let id = x.s.add_control_listener(Rc::new(move |_, new, _| {
            // 알림을 받는 중에 다시 세션을 불러도 안전해야 한다
            log.borrow_mut().push((new, s2.upgrade().unwrap().ctl(|c| c.state())));
        }));
        x.s.ctl(|c| c.begin_task()).unwrap();
        x.t.output(b"\x1b[?10");
        x.t.output(b"49h");
        assert_eq!(x.s.state(), ControlState::User);
        assert_eq!(seen.borrow().last(), Some(&(ControlState::User, ControlState::User)));
        assert!(x.s.busy_reason().unwrap().contains("전체 화면"));
        x.t.output(b"\x1b[?1049l$ ");
        assert_eq!(x.s.busy_reason(), None);
        x.s.user_input("l", false);
        assert!(x.s.busy_reason().unwrap().contains("치다 만"));
        x.s.user_input("\x15", false);
        assert_eq!(x.s.busy_reason(), None);
        x.s.remove_control_listener(id);
    });
}

#[test]
fn erased_input_is_not_partial_input() {
    run(async {
        // 표시가 없는 셸: 친 만큼 지웠을 때만 빈 줄로 본다
        let x = open("utf-8").await;
        for (key, dirty) in [("ls", true), ("\x7f", true), ("\x7f", false), ("\x7f", false), ("\x1b[A", true), ("\x7f", true), ("\r", false)] {
            x.s.user_input(key, false);
            assert_eq!(x.s.busy_reason().is_some(), dirty, "{key:?}");
        }

        // 표시가 있는 셸: 셀 수 없는 키는 화면에 프롬프트만 남았는지로 판단한다
        let x = shell(FakeShell::default()).await;
        x.until(MarksState::Active).await;
        // (키, 서버의 반응, 치다 만 글자가 있는가). FakeShell의 메아리 대신 셸의 줄 편집기 출력을 흉내 낸다
        for (key, out, dirty) in [
            ("\x1b[A", "ls -l", true),
            ("\x1b[B", "\x08\x08\x08\x08\x08\x1b[K", false),
            ("한", "한", true),
            ("\x7f", "\x08\x08\x1b[K", false),
            ("\x1b[D", "\x07", false),
            ("\x1b", "", true), // 반응이 없으면 비었다고 보지 않는다
        ] {
            x.s.note_typed(key);
            assert!(x.s.busy_reason().is_some(), "메아리를 기다린다: {key:?}");
            x.t.output(out.as_bytes());
            sleep(ECHO_WAIT + 0.05).await;
            assert_eq!(x.s.busy_reason().is_some(), dirty, "{key:?}");
        }
    });
}
