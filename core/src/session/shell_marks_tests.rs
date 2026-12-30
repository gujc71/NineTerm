//! OSC 133 해석, 명령별 출력·종료 코드 분리, 완료 판단, 설정 줄.

use std::cell::Cell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::*;

const N: &str = "0123456789abcdef";

fn m(body: &str) -> String {
    format!("\x1b]133;{body};nt={N}\x07")
}

fn parse_all<'a>(chunks: impl IntoIterator<Item = &'a str>) -> (String, Vec<(char, Option<i32>)>) {
    let mut p = MarkParser::new(N);
    let (mut text, mut marks) = (String::new(), vec![]);
    for c in chunks {
        for s in p.feed(c) {
            match s {
                Seg::Text(t) => text += &t,
                Seg::Mark(m) => marks.push((m.kind, m.exit_code)),
                Seg::Cwd(_) => {}
            }
        }
    }
    (text + &p.take_partial(), marks)
}

fn stream() -> (String, String, Vec<(char, Option<i32>)>) {
    let s = [
        "\x1b[32mWelcome\x1b[0m\r\n", &m("A"), "user$ ", &m("B"), "ls\r\n", &m("C"), "a.txt  한글.txt\r\n", &m("D;0"),
        &m("A"), "user$ ", &m("B"), "false\r\n", &m("C"), &format!("\x1b]133;D;1;nt={N}\x1b\\"), &m("A"), "user$ ",
    ]
    .concat();
    let v = "\x1b[32mWelcome\x1b[0m\r\nuser$ ls\r\na.txt  한글.txt\r\nuser$ false\r\nuser$ ".to_string();
    let k = [('A', None), ('B', None), ('C', None), ('D', Some(0)), ('A', None), ('B', None), ('C', None), ('D', Some(1)), ('A', None)];
    (s, v, k.to_vec())
}

#[test]
fn marks_split_at_every_position() {
    let (s, visible, kinds) = stream();
    assert_eq!(parse_all([s.as_str()]), (visible.clone(), kinds.clone()));
    for (i, _) in s.char_indices().skip(1) {
        assert_eq!(parse_all([&s[..i], &s[i..]]), (visible.clone(), kinds.clone()), "{i}");
    }
    let chars: Vec<String> = s.chars().map(String::from).collect();
    assert_eq!(parse_all(chars.iter().map(String::as_str)), (visible, kinds));
}

#[test]
fn fake_marks_are_ignored_and_shown() {
    for fake in [
        "\x1b]133;D;0;nt=ffffffffffffffff\x07".to_string(), // 다른 세션 값
        "\x1b]133;D;0\x07".into(),                          // 값 없음
        "\x1b]133;A\x07".into(),
        format!("\x1b]133;D;0;nt={N};nt={N}\x07"), // 값 두 번
        m("D;0;x=1"),                              // 모르는 항목
        m("D;abc"),                                // 종료 코드가 숫자가 아님
        m("D;1234"),
        m("Z"),                               // 모르는 종류
        format!("\x1b]133;D;0;nt={N}\x1b[0m"), // 다른 ESC가 끼어듦
    ] {
        let s = format!("before {fake} after");
        assert_eq!(parse_all([s.as_str()]), (s.clone(), vec![]));
    }
}

#[test]
fn other_escapes_and_overlong_pass_through() {
    let s = "\x1b]0;title\x07\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\\x1b[1;31mred\x1b[0m";
    assert_eq!(parse_all([s]), (s.to_string(), vec![]));
    let s = format!("\x1b]133;{} tail", "x".repeat(1000));
    assert_eq!(parse_all([s.as_str()]), (s.clone(), vec![]));
}

#[test]
fn trailing_partial_is_held() {
    let mut p = MarkParser::new(N);
    assert_eq!(p.feed("abc\x1b]13"), [Seg::Text("abc".into())]);
    assert!(p.has_partial());
    assert_eq!(
        p.feed(&format!("3;C;nt={N}\x07def")),
        [Seg::Mark(Mark { kind: 'C', exit_code: None }), Seg::Text("def".into())]
    );
    assert_eq!(p.feed("x\x1b"), [Seg::Text("x".into())]);
    assert_eq!(p.take_partial(), "\x1b");
    assert!(!p.has_partial());
}

#[test]
fn nonce_and_last_line() {
    assert!(!valid_nonce("short") && !valid_nonce("ZZZZZZZZZZZZZZZZ"));
    assert!(valid_nonce(&new_nonce()) && new_nonce() != new_nonce());
    assert_eq!(strip_ansi("\x1b[1;32muser@h\x1b[0m:\x1b]0;t\x07~$ "), "user@h:~$ ");
    assert_eq!(last_line("out\r\n\x1b[32muser$\x1b[0m "), "user$ ");
    assert_eq!(last_line("progress 10%\rprogress 100%\r"), "progress 100%");
}

#[test]
fn pager_shapes() {
    for s in ["--More--", "-- More --", "<--- More --->", "(END)", ":", "--More--(45%)", "lines 1-20/300", "lines 1-20 (END)", "Press any key to continue"] {
        assert!(PAGER_RE.is_match(s), "{s}");
        assert_eq!(input_prompt(s), Some(InputKind::Pager), "{s}");
    }
    for s in ["$ ", "user: ", "more", "sw-01>"] {
        assert!(!PAGER_RE.is_match(s), "{s}");
    }
}

#[test]
fn input_prompt_shapes() {
    use InputKind::*;
    for (s, k) in [
        ("(R)etry/(C)ancel: ", Choice), ("(Y)es/(N)o: ", Choice), ("Do you want to continue? [Y/n] ", Choice), ("Proceed (y/N)? ", Choice),
        ("Are you sure you want to continue connecting (yes/no/[fingerprint])? ", Choice), ("Is this ok [y/d/N]: ", Choice),
        ("Overwrite? (y/n) [n]: ", Choice), ("Press [ENTER] to continue or Ctrl-c to cancel.", Choice),
        ("[sudo] password for kim: ", Secret), ("Enter passphrase for key '/x': ", Secret), ("AWS Secret Access Key [None]: ", Secret),
        ("GitHub token: ", Secret), ("Verification code: ", Secret),
        ("Enter file in which to save the key (/root/.ssh/id_rsa): ", Loose), ("Common Name []:", Loose), ("계속할까요? ", Loose),
    ] {
        assert_eq!(input_prompt(s), Some(k), "{s}");
    }
    for s in ["", "  ", "$ ", "tester@test:~$ ", "sw-01>", "root@x:/# ", "Downloading 45%", "a (b) c"] {
        assert_eq!(input_prompt(s), None, "{s}");
    }
}

#[test]
fn dialog_commands_and_waits() {
    for c in ["nc localhost 25", "telnet mail 25", "timeout 60 nc -C -w 5 mail 25", "cd /tmp && /usr/bin/ncat --ssl m 465",
        "openssl s_client -connect m:465 -quiet", "sudo nc m 25 | tee log"] {
        assert!(is_dialog_command(c), "{c}");
    }
    for c in ["nc -zv localhost 25", "nc -l 9000", "printf 'QUIT\\r\\n' | nc localhost 25", "nc m 25 < mail.txt", "nc m 25 &",
        "openssl x509 -in a", "echo nc", "systemctl status telnet", ""] {
        assert!(!is_dialog_command(c), "{c}");
    }
    for (l, want) in [("* BYE Disconnected for inactivity.", true), ("421 4.4.2 timeout", true), ("221 2.0.0 Bye", true),
        ("* OK ready", false), ("a1 OK done", false), ("4210 x", false), ("", false),
        ("* BYE Logging out\r\na4 OK Logout completed.\r\n", true), ("a2 OK done\r\na3 OK done\r\n", false), ("* BYE\r\nx\r\na4 OK y", false)] {
        assert_eq!(peer_closed(l), want, "{l}");
    }
    use InputKind::*;
    for (out, line, typing, want) in [
        ("220 mail ESMTP\r\n", "", false, Some((Dialog, 1.0))),
        ("250-SIZE\r\n", "", false, Some((Dialog, 3.0))),
        ("354 End\r\nSubject: a\r\n", "", false, Some((Dialog, 3.0))),
        ("334 UGFzc3dvcmQ6\r\n", "", false, Some((Secret, 0.5))),
        ("", "", false, Some((Loose, 3.0))),
        ("Trying 10.0.0.1...\r\n", "", false, None),
        ("220 ok\r\nHEL", "HEL", false, None),
        ("220 ok\r\nHEL", "HEL", true, Some((Dialog, 3.0))),
        ("x\r\n--More--", "--More--", false, None),
    ] {
        assert_eq!(dialog_wait(out, line, typing), want, "{out:?}");
    }
}

// ---------------------------------------------------------------- 추적

struct Tk {
    t: CommandTracker,
    clock: Rc<Cell<f64>>,
}
fn tracker() -> Tk {
    let clock = Rc::new(Cell::new(0.0));
    let c = clock.clone();
    Tk { t: CommandTracker::with_clock(N, Rc::new(move || c.get())), clock }
}
impl Tk {
    fn feed(&mut self, s: &str) {
        self.t.feed(s);
    }
    fn tick(&self, d: f64) {
        self.clock.set(self.clock.get() + d);
    }
    fn hist(&self) -> Vec<(Status, Option<i32>, String)> {
        self.t.history.iter().map(|r| {
            let mut r = r.borrow_mut();
            (r.status.unwrap(), r.exit_code, r.output())
        }).collect()
    }
}

#[test]
fn separates_output_and_exit_codes() {
    let mut k = tracker();
    assert_eq!(k.t.mode(), Mode::Heuristic);
    k.feed(&stream().0);
    assert_eq!(k.t.mode(), Mode::Marks);
    assert_eq!(k.hist(), [
        (Status::Done, Some(0), "a.txt  한글.txt\r\n".to_string()),
        (Status::Done, Some(1), String::new()), // 출력 없는 명령
    ]);
    let ev = k.t.take_events();
    assert_eq!(ev.iter().map(|e| e["phase"].as_str().unwrap()).collect::<Vec<_>>(), ["start", "end", "start", "end"]);
    assert_eq!((&ev[1]["exitCode"], &ev[3]["exitCode"]), (&json!(0), &json!(1)));
}

#[test]
fn uncertain_ends_are_unknown() {
    let mut k = tracker();
    k.feed(&[&m("A"), "$ ", &m("D;0"), &m("A"), "$ "].concat());
    assert!(k.hist().is_empty() && !k.t.running());
    k.feed(&[&m("C"), "partial", &m("A"), "$ ", &m("C"), "x", &m("D"), &m("A")].concat());
    let h = k.hist();
    assert_eq!(h.len(), 2);
    assert!(h.iter().all(|r| r.0 == Status::Unknown && r.1.is_none()));
}

#[test]
fn fake_mark_does_not_end_command() {
    let mut k = tracker();
    let fake = "\x1b]133;D;0;nt=ffffffffffffffff\x07\x1b]133;A\x07";
    k.feed(&[&m("C"), "cat file\r\n", fake, "more"].concat());
    assert!(k.t.running() && k.hist().is_empty());
    k.feed(&[m("D;3"), m("A")].concat());
    assert_eq!(k.hist(), [(Status::Done, Some(3), format!("cat file\r\n{fake}more"))]);
}

#[test]
fn output_limit_keeps_tail() {
    let mut k = tracker();
    k.feed(&m("C"));
    let chunk = "가".repeat(1000);
    for _ in 0..MAX_OUTPUT_CHARS / 1000 * 3 {
        k.feed(&chunk);
    }
    k.feed(&format!("END{}", m("D;0")));
    let h = k.hist();
    assert!(k.t.history[0].borrow().truncated() && h[0].2.ends_with("END") && clen(&h[0].2) <= MAX_OUTPUT_CHARS);
}

#[test]
fn masked_output_is_not_recorded() {
    let mut k = tracker();
    k.feed(&m("C"));
    k.t.mask_active = true;
    k.feed("secret1");
    k.feed("secret2");
    k.t.mask_active = false;
    k.feed("ok");
    k.feed(&m("D;0"));
    assert_eq!(k.hist()[0].2, "[가려짐]\nok");
}

fn check(k: &Tk, e: &Expectation) -> Option<Completion> {
    k.t.check(e, 1.0, &DEFAULT_PROMPT_RE)
}

#[test]
fn check_marks() {
    let mut k = tracker();
    k.feed(&[&m("A"), "$ "].concat());
    let e = k.t.expect();
    assert_eq!(e.mode, Mode::Marks);
    k.feed("some output without marks\r\n$ ");
    k.tick(5.0);
    assert!(check(&k, &e).is_none());
    // 표시가 동작 중인데 C가 안 오면(셸이 아닌 프로그램이 입력을 받음) 판단 불가
    let r = k.t.timed_out(&e);
    assert!(r.status == Status::Unknown && r.exit_code.is_none() && !r.succeeded());
    k.feed(&[&m("C"), "working...\r\n$ "].concat());
    k.tick(5.0);
    assert!(check(&k, &e).is_none(), "프롬프트처럼 보이는 출력이 있어도 끝이 아니다");
    let r = k.t.timed_out(&e);
    assert!(!r.succeeded() && r.output == "working...\r\n$ ");
    k.feed(&m("D;0"));
    let r = check(&k, &e).unwrap();
    assert!(r.succeeded() && r.output == "working...\r\n$ ");
}

#[test]
fn rejected_line_is_not_run() {
    // 실제 bash 5.3의 출력: 기록 확장 오류는 B만, 문법 오류는 C 없이 D와 A, B가 온다
    let hist = ["echo \"!x\"\r\n\x1b[?2004l\rbash: !x: event not found\r\n\x1b[?2004h$ ", &m("B")].concat();
    let syntax = ["if fi\r\nbash: syntax error\r\n", &m("D;2"), &m("A"), "$ ", &m("B")].concat();
    for (out, err) in [(&hist, "event not found"), (&syntax, "syntax error")] {
        let mut k = tracker();
        k.feed(&[&m("A"), "$ ", &m("B")].concat());
        let e = k.t.expect();
        k.feed(out);
        assert!(check(&k, &e).is_none(), "아직 조용하지 않다");
        k.tick(1.0);
        let r = check(&k, &e).unwrap();
        assert!(r.status == Status::NotRun && r.exit_code.is_none() && !r.succeeded() && r.output.contains(err));
    }
}

#[test]
fn redrawn_prompt_is_not_a_rejection() {
    let start = |after: &str| {
        let mut k = tracker();
        k.feed(&[&m("A"), "$ ", &m("B")].concat());
        let e = k.t.expect();
        k.feed(after);
        k.tick(5.0);
        (k, e)
    };
    // 줄이 넘어가기 전에 다시 그린 프롬프트(창 크기 변경)
    let (k, e) = start(&["\r$ ", &m("B")].concat());
    assert!(check(&k, &e).is_none());
    // histverify: 펼친 명령이 입력 줄에 남아 있다
    let (k, e) = start(&["!ls\r\n$ ", &m("B"), "ls -al"].concat());
    assert!(check(&k, &e).is_none());
    // 뒤늦게 시작 표시가 오면 평소처럼 끝 표시로 판단한다
    let (mut k, e) = start(&["ls\r\n$ ", &m("B")].concat());
    k.feed(&[&m("C"), "a\r\n"].concat());
    k.tick(5.0);
    assert!(check(&k, &e).is_none());
    k.feed(&m("D;0"));
    assert!(check(&k, &e).unwrap().succeeded());
}

#[test]
fn check_heuristic() {
    let mut k = tracker();
    k.feed("$ ");
    let e = k.t.expect();
    assert_eq!(e.mode, Mode::Heuristic);
    k.tick(5.0);
    assert!(check(&k, &e).is_none(), "아무 출력도 없으면 끝이 아니다");
    k.feed("uptime\r\n--More--");
    k.tick(5.0);
    assert!(check(&k, &e).is_none(), "출력이 멈췄지만 프롬프트가 아니다");
    assert!(!k.t.timed_out(&e).succeeded());
    k.feed("\r 10:00 up 3 days\r\nuser@sw-01> ");
    assert!(check(&k, &e).is_none(), "아직 조용하지 않다");
    k.tick(1.5);
    let r = check(&k, &e).unwrap();
    assert!(r.status == Status::Estimated && r.exit_code.is_none() && !r.succeeded());
    assert!(r.output.contains("up 3 days"));
}

// ---------------------------------------------------------------- 설정 줄

#[test]
fn setup_line_shape() {
    let line = setup_line(N);
    assert!(line.starts_with(' ') && line.ends_with('\r') && line.is_ascii());
    assert!(!line.contains('\n') && line.matches('\r').count() == 1);
    assert!(line.contains(&format!("__nt_n={N};")) && line.contains("BASH_VERSION") && line.contains("ZSH_VERSION"));
    assert!(!line.contains('!'), "bash 히스토리 확장을 피한다");
    assert!(!BASH.contains('\'') && !ZSH.contains('\''));
    // 서버 파일을 고치는 코드가 없어야 한다
    for bad in [">>", "> ~", ".bashrc", ".zshrc", "/etc/", "export "] {
        assert!(!line.contains(bad), "{bad}");
    }
    // 서버로 보내는 줄이 모르는 사이에 바뀌지 않았는지 확인한다
    assert_eq!(crate::util::sha256_hex(line.as_bytes()), "f150ac524326c8cd1f886b5d2e4ad43a5e734d047205aeb8e489f8eb17d8fec2");
}

fn find_bash() -> Option<PathBuf> {
    let env = std::env::var_os("NINETERM_TEST_BASH").map(PathBuf::from);
    let known = [r"C:\Program Files\Git\bin\bash.exe", "/bin/bash"].map(PathBuf::from);
    env.into_iter().chain(known).find(|p| p.is_file())
}

/// 대화형 bash에 줄을 넣고 표준 출력과 표준 오류를 합쳐 돌려준다.
fn run_bash(bash: &Path, home: &Path, lines: &[&str]) -> String {
    let mut ch = Command::new(bash)
        .args(["-c", "exec bash --norc --noprofile -i 2>&1"])
        .env_clear()
        .envs([("TERM", "dumb"), ("HISTFILE", "")])
        .env("HOME", home)
        .env("PATH", bash.parent().unwrap().parent().unwrap().join("usr/bin"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    ch.stdin.take().unwrap().write_all((lines.join("\n") + "\n").as_bytes()).unwrap();
    String::from_utf8_lossy(&ch.wait_with_output().unwrap().stdout).into_owned()
}

#[test]
fn real_bash_exit_codes_and_no_files() {
    let Some(bash) = find_bash() else { return eprintln!("bash를 찾지 못해 건너뜀") };
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join(".bashrc"), "# original\n").unwrap();
    let line = setup_line(N);
    let out = run_bash(&bash, home.path(), &[
        line.trim_end(), "true", "false", "(exit 7)", "echo 'hi there'", "",
        r"printf '\033]133;D;0;nt=ffffffffffffffff\007fake\n'", "exit",
    ]);
    let mut k = tracker();
    k.feed(&out);
    let got: Vec<_> = k.hist().into_iter().map(|(s, c, o)| (s, c, strip_ansi(&o))).collect();
    let done = |c, s: &str| (Status::Done, Some(c), s.to_string());
    assert_eq!(got, [done(0, ""), done(1, ""), done(7, ""), done(0, "hi there\n"), done(0, "fake\n")], "{out:?}");
    // 설정은 현재 셸에만 적용된다: HOME 아래에 파일이 생기거나 바뀌지 않는다
    let files: Vec<_> = std::fs::read_dir(home.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(files, [".bashrc"]);
    assert_eq!(std::fs::read_to_string(home.path().join(".bashrc")).unwrap(), "# original\n");
}

#[test]
fn real_bash_preserves_prompt_command_and_status() {
    let Some(bash) = find_bash() else { return eprintln!("bash를 찾지 못해 건너뜀") };
    let line = setup_line(N);
    let setup = line.trim_end();
    for (pc, words) in [
        ("PROMPT_COMMAND='echo pc_$?;'", &["pc_1", "pc_3"][..]), // ';'로 끝나는 기존 값
        ("PROMPT_COMMAND=('echo a1_$?' 'echo a2_$?')", &["a1_1", "a2_1", "a1_3", "a2_3"]), // 배열
        ("PROMPT_COMMAND=", &[]),
    ] {
        let home = tempfile::tempdir().unwrap();
        let out = run_bash(&bash, home.path(), &[
            "PS1='[$?]$ '", pc, setup, setup, "false", "(exit 3)", "declare -p PROMPT_COMMAND", "exit",
        ]);
        let plain = strip_ansi(&out);
        // bash 5.1 전에는 배열의 첫 항목만 실행한다(이 앱과 관계없는 bash의 동작)
        let first_only = pc.contains('(') && ["bash-4.", "bash-5.0"].iter().any(|v| plain.contains(v));
        for w in words.iter().filter(|w| !first_only || !w.starts_with("a2_")) {
            assert!(plain.contains(w), "{w}: {plain}");
        }
        // PS1의 $?도 원래 종료 코드를 본다
        assert!(plain.contains("[1]$ (exit 3)") && plain.contains("[3]$ declare"), "{plain}");
        // 두 번 적용해도 한 번만 감싼다
        let from = plain.rfind("declare -").unwrap();
        assert_eq!(plain[from..].matches("__nt_pre").count(), 1, "{plain}");
        assert_eq!(plain[from..].matches("__nt_post").count(), 1, "{plain}");
        let mut k = tracker();
        k.feed(&out);
        // 두 번째 설정 줄도 하나의 명령(종료 코드 0)으로 기록된다
        assert_eq!(k.hist().iter().take(3).map(|r| (r.0, r.1)).collect::<Vec<_>>(), [
            (Status::Done, Some(0)), (Status::Done, Some(1)), (Status::Done, Some(3)),
        ]);
    }
}

#[test]
fn current_folder_is_reported_only_with_our_nonce() {
    let mut p = MarkParser::new(N);
    let mark = |path: &str| format!("\x1b]133;P;nt={N};{path}\x07");
    assert_eq!(p.feed(&mark("/srv/한글 a;b")), [Seg::Cwd("/srv/한글 a;b".into())]);
    // 다른 값, 상대 경로, 제어 문자는 받아들이지 않고 화면에 그대로 둔다
    for bad in ["\x1b]133;P;nt=ffffffffffffffff;/etc\x07".to_string(), mark("etc"), mark("/a\nb"), format!("\x1b]133;P;nt={N}\x07")] {
        assert_eq!(p.feed(&bad), [Seg::Text(bad.clone())]);
    }
    let Some(bash) = find_bash() else { return eprintln!("bash를 찾지 못해 건너뜀") };
    let home = tempfile::tempdir().unwrap();
    let line = setup_line(N);
    let out = run_bash(&bash, home.path(), &[line.trim_end(), "cd /usr/bin", "exit"]);
    let folders: Vec<_> = MarkParser::new(N).feed(&out).into_iter().filter_map(|s| match s {
        Seg::Cwd(p) => Some(p),
        _ => None,
    }).collect();
    assert!(folders.len() >= 2 && folders.last().unwrap() == "/usr/bin", "{folders:?}");
}

#[test]
fn setup_echo_is_stripped_even_when_wrapped() {
    let line = setup_line(N);
    let line = line.trim_end();
    // readline처럼 80칸마다 " \r"을 끼워 넣은 메아리. 넣는 위치가 nonce를 가르는 경우까지 본다
    for width in 40..100 {
        let chars: Vec<char> = line.chars().collect();
        let wrapped = chars.chunks(width).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" \r");
        let text = format!("{wrapped}\r\n[u@h ~]$ ll");
        assert_eq!(strip_setup_echo(&text, N).as_deref(), Some("[u@h ~]$ ll"), "width {width}");
    }
    // 커널과 셸이 두 번 메아리친 경우, 사이의 다른 출력은 남긴다
    let text = format!("{line}\r\nerror: x\r\n$ {line}\r\n$ ");
    assert_eq!(strip_setup_echo(&text, N).as_deref(), Some("error: x\r\n$ "));
    // 메아리가 없거나 줄이 끝나지 않았으면 그대로 둔다
    assert_eq!(strip_setup_echo("hello\r\n$ ", N), None);
    assert_eq!(strip_setup_echo(line, N), None);
}
