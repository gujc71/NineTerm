//! 임시 폴더와 채팅별 파일 목록: 목록에 없는 파일, 밖으로 나가는 이름, 비밀 파일, 링크 거부. 시작·종료 때 비우기.

use super::*;

fn ws() -> (tempfile::TempDir, Workspace) {
    let d = tempfile::tempdir().unwrap();
    let w = Workspace::new(TempStore::open(d.path()).unwrap(), "u@web");
    (d, w)
}

fn put(d: &tempfile::TempDir, rel: &str, data: &[u8]) -> String {
    let p = d.path().join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, data).unwrap();
    p.to_string_lossy().into_owned()
}

#[test]
fn rejects_paths_that_leave_or_confuse() {
    let (_d, ws) = ws();
    for bad in [
        "../outside.txt", "a/../../outside.txt", "..\\outside.txt", "a/./b.txt", "/etc/passwd", "\\Windows\\win.ini",
        "C:\\Windows\\win.ini", "C:relative.txt", "\\\\server\\share\\x", "file.txt:secret", "file.txt::$DATA", "CON",
        "con.txt", "NUL", "nul.log", "COM1", "lpt9.txt", "COM¹", "AUX.tar.gz", "name.", "name ", " lead", "a\0b",
        "a\x1bb", "a\u{202e}b.txt", "a\u{200b}b", "x<y", "x>y", "x|y", "x?y", "x*y", "x\"y", "", "   ",
    ] {
        assert!(ws.write_target(bad).is_err() && ws.existing(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn rejects_secret_names() {
    let (_d, ws) = ws();
    for bad in [
        ".env", ".env.production", "prod.env", "id_rsa", "ID_ED25519", "server.pem", "tls.key", "cert.pfx", "putty.ppk",
        ".ssh/config", "sub/.aws/credentials", ".netrc", ".git-credentials", "credentials.json",
    ] {
        assert!(ws.write_target(bad).is_err() && ws.download_target(bad, "/x", true).is_err(), "{bad}");
    }
}

#[test]
fn only_files_of_this_chat_are_visible() {
    let (d, web) = ws();
    let db = Workspace::new(web.store.clone(), "u@db");
    let a = web.add("app.log", b"web");
    let b = db.add("app.log", b"db");
    assert_eq!((a.parent(), b.parent()), (Some(&*web.store.root), Some(&*web.store.root)), "하위 폴더 없이 한 폴더에 둔다");
    assert_ne!(a, b);
    assert_eq!(fs::read(web.existing("APP.log").unwrap().path).unwrap(), b"web");
    assert_eq!(fs::read(db.existing("app.log").unwrap().path).unwrap(), b"db");
    // 다른 채팅의 실제 파일 이름이나 폴더에 그냥 있는 파일은 쓸 수 없다
    let other = b.file_name().unwrap().to_string_lossy().into_owned();
    put(&d, "temp/loose.txt", b"x");
    for n in [other.as_str(), "loose.txt", "none.txt"] {
        assert!(web.existing(n).is_err(), "{n}");
    }
    let t = web.write_target("loose.txt").unwrap();
    assert!(t.source.is_none() && t.path != d.path().join("temp/loose.txt"), "모르는 파일을 덮어쓰지 않는다");
}

#[test]
fn originals_are_read_in_place_and_never_written() {
    let (d, ws) = ws();
    let a = put(&d, "a/app.conf", b"one");
    let real = check_original(&a).unwrap();
    assert_eq!((ws.attach(&real), ws.attach(&real)), ("app.conf".into(), "app.conf".into()));
    assert_eq!(ws.attach(&check_original(&put(&d, "b/app.conf", b"two")).unwrap()), "app-2.conf");
    assert_eq!(fs::read_dir(&ws.store.root).unwrap().count(), 0, "복사하지 않는다");
    // 내려받기는 원본을 덮어쓰지 않는다
    let (n, p, over) = ws.download_target("app.conf", "/etc/app.conf", true).unwrap();
    assert!(n == "app-3.conf" && p.starts_with(&ws.store.root) && !over);
    // 고치면 사본을 만들고, 그 뒤로는 사본을 쓴다
    let t = ws.write_target("app.conf").unwrap();
    assert!(t.copied && t.source.as_deref() == Some(&*real) && t.path.starts_with(&ws.store.root));
    ws.add("app.conf", b"new");
    assert_eq!((fs::read(&real).unwrap(), fs::read(ws.existing("app.conf").unwrap().path).unwrap()), (b"one".to_vec(), b"new".to_vec()));
    for bad in [
        put(&d, ".env", b"A=1"), put(&d, ".ssh/config", b"Host x"), put(&d, "note.txt", b"-----BEGIN OPENSSH PRIVATE KEY-----\n"),
        d.path().join("a").to_string_lossy().into(), d.path().join("none").to_string_lossy().into(), "app.conf".into(),
    ] {
        assert!(check_original(&bad).is_err(), "{bad}");
    }
}

#[test]
fn finds_paths_typed_in_text() {
    let d = tempfile::tempdir().unwrap();
    let (war, log, sp) = (put(&d, "app-1.0.war", b"PK"), put(&d, "app.log", b"x"), put(&d, "내 문서/my file.txt", b"x"));
    let ok = |t: &str| typed_files(t, 20).into_iter().filter(|(_, r)| r.is_ok()).map(|(p, _)| p).collect::<Vec<_>>();
    for t in [format!("\"{war}\" 파일을 톰캣에 배포"), format!("'{war}'을 배포"), format!("{war} 파일을 배포"), format!("{war}를 배포"), format!("파일은 {war}.")] {
        assert_eq!(ok(&t), [war.clone()], "{t}");
    }
    assert_eq!(ok(&format!("{sp} 와 {log}, {war}\n{log}")), [sp.clone(), log.clone(), war.clone()]);
    assert_eq!(ok(&war.replace('\\', "/")).len(), 1);
    assert_eq!(typed_files(&format!("{log} {war}"), 1).len(), 1);
    // 비슷한 이름의 다른 파일을 고르지 않는다
    for t in [format!("{log}.1 분석"), format!("{log}2"), format!("\"{log} x\"")] {
        assert!(ok(&t).is_empty(), "{t}");
        assert_eq!(typed_files(&t, 20).len(), 1, "붙이지 못한 경로도 알린다");
    }
    for t in ["http://a.b/c", r"\\server\share\a.txt", "D:", "10:/x 비율", "", "가나다:\\"] {
        assert!(typed_files(t, 20).is_empty(), "{t}");
    }
    assert!(typed_files(&put(&d, ".env", b"A=1"), 20)[0].1.is_err());
}

#[test]
fn private_key_content_is_blocked() {
    let (_d, ws) = ws();
    let p = ws.add("notes.txt", b"ok");
    assert!(ws.existing("notes.txt").is_ok());
    fs::write(p, "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n").unwrap();
    assert!(ws.existing("notes.txt").is_err());
}

#[test]
fn downloads_do_not_replace_edits_or_other_files() {
    let (_d, ws) = ws();
    let (n, p, _) = ws.download_target("a.log", "/x/a.log", false).unwrap();
    fs::write(&p, "1").unwrap();
    ws.downloaded(&n, &p, "/x/a.log", "s1");
    assert_eq!(ws.download_target("a.log", "/x/a.log", false).unwrap(), ("a.log".into(), p.clone(), true), "같은 파일은 다시 받는다");
    assert_eq!(ws.download_target("a.log", "/y/a.log", false).unwrap().0, "a-2.log");
    ws.add("a.log", b"edited");
    assert_eq!(ws.store.unsent(), [p.clone()]);
    assert_eq!(ws.download_target("a.log", "/x/a.log", false).unwrap().0, "a-2.log", "고친 파일은 덮어쓰지 않는다");
    // 비교할 해시: 올릴 파일이 바탕으로 한 것, 없으면 이 서버에서 마지막으로 안 것
    ws.remember("/x/a.log", "s2");
    assert_eq!(ws.known_sha("/x/a.log", &p).as_deref(), Some("s1"));
    assert_eq!(ws.known_sha("/x/a.log", Path::new("C:/other")).as_deref(), Some("s2"));
    assert!(Workspace::new(ws.store.clone(), "u@db").known_sha("/x/a.log", Path::new("C:/other")).is_none(), "다른 서버");
    ws.uploaded(&p, "/x/a.log", "s3");
    assert!(ws.store.unsent().is_empty() && ws.known_sha("/x/a.log", &p).as_deref() == Some("s3"));
}

#[test]
fn temp_folder_is_emptied_only_when_no_other_app_runs() {
    let d = tempfile::tempdir().unwrap();
    put(&d, "temp/left.log", b"x");
    put(&d, "temp/.orig/abc", b"x");
    let keep = [put(&d, "workspaces/connection-1/old.log", b"x"), put(&d, "nineterm.db", b"x"), put(&d, "outside/f.txt", b"x")];
    let link = |from: PathBuf| {
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(from).arg(d.path().join("outside")).output();
        assert!(ok.unwrap().status.success(), "정션을 만들지 못했습니다");
    };
    link(d.path().join("temp").join("jn"));
    let count = || fs::read_dir(d.path().join("temp")).unwrap().count();
    let first = TempStore::open(d.path()).unwrap();
    assert_eq!(count(), 0, "시작할 때 비운다");
    assert!(keep.iter().all(|p| Path::new(p).exists()), "정션 너머와 다른 폴더는 그대로");
    let a = Workspace::new(first.clone(), "s").add("a.log", b"1");
    let second = TempStore::open(d.path()).unwrap();
    assert!(a.exists(), "다른 앱이 실행 중이면 비우지 않는다");
    assert_ne!(Workspace::new(second.clone(), "s").write_target("b.log").unwrap().path.file_name().unwrap(), "b.log");
    second.close();
    assert!(a.exists());
    first.close();
    assert_eq!(count(), 0, "마지막 앱이 끝날 때 비운다");
    // 임시 폴더 자리가 링크이면 따라가서 비우지 않는다
    fs::remove_dir(d.path().join("temp")).unwrap();
    link(d.path().join("temp"));
    assert!(TempStore::open(d.path()).is_err() && Path::new(&keep[2]).exists());
}

#[test]
fn replaced_by_a_link_is_rejected() {
    let (d, ws) = ws();
    let p = ws.add("a.txt", b"x");
    let outside = put(&d, "o.txt", b"outside");
    fs::remove_file(&p).unwrap();
    if std::os::windows::fs::symlink_file(outside, &p).is_err() {
        return eprintln!("심볼릭 링크를 만들 권한이 없어 건너뜀");
    }
    assert!(ws.existing("a.txt").is_err() && ws.write_target("a.txt").is_err());
}

#[test]
fn safe_names() {
    for (name, want, changed) in [
        ("app.log", "app.log", false), ("a:b.log", "a_b.log", true), ("CON", "_CON", true), ("nul.txt", "_nul.txt", true),
        ("bad<>|?*.txt", "bad_____.txt", true), ("trail. ", "trail", true), ("..", "download", true),
        ("ctl\x07.log", "ctl_.log", true),
    ] {
        assert_eq!(safe_local_name(name), (want.to_string(), changed), "{name}");
    }
    let (long, _) = safe_local_name(&format!("{}.log", "가".repeat(300)));
    assert!(clen(&long) == 200 && long.ends_with(".log"));
}
