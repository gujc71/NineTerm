//! 파일 탭 메뉴의 서버·내 PC 작업: 증표 없이는 서버를 바꾸지 않음, 덮어쓰지 않음, 링크를 따라가지 않음.

use super::*;
use crate::files::transfer::delete_remote;
use crate::session::encoding::Charset;
use crate::testing::{run, FakeRemoteFs, FakeSink, FakeTransport};

struct Env {
    t: Rc<FakeTransport>,
    s: Rc<Session>,
    fs: Rc<FakeRemoteFs>,
}

fn env() -> Env {
    let t = FakeTransport::new();
    let s = Session::new("s1".into(), "web-01".into(), t.clone(), Charset::Utf8, Rc::new(FakeSink::default()), false);
    let fs = FakeRemoteFs::new(&[("/srv/d/a.log", b"aaaa"), ("/srv/d/sub/b.log", b"bb"), ("/srv/keep", b"k")]);
    {
        let mut st = fs.st.borrow_mut();
        st.dirs.extend(["/srv/d", "/srv/d/sub", "/srv/d/empty"].map(String::from));
        st.links.insert("/srv/d/link".into(), true);
    }
    Env { t, s, fs }
}

impl Env {
    fn grant(&self) -> Rc<TransferGrant> {
        self.s.ctl(|c| c.start_user_manage(json!({}))).unwrap()
    }
    async fn op(&self, v: Value) -> Vec<&'static str> {
        let g = self.grant();
        let op = FileOp::parse(true, &v).unwrap();
        let r = run_remote(&*self.fs, &op, &self.s, &g, &|_| {}).await;
        self.s.ctl(|c| c.transfer_finished(&g));
        r.iter().map(|r| r.status).collect()
    }
}

fn strs(v: &Value, key: &str) -> Vec<String> {
    let mut out: Vec<String> = v.as_array().unwrap().iter().map(|x| x[key].as_str().unwrap().to_string()).collect();
    out.sort();
    out
}

#[test]
fn remote_ops_never_overwrite() {
    run(async {
        let e = env();
        assert_eq!(e.op(json!({"op": "mkdir", "path": "/srv/new"})).await, ["done"]);
        assert_eq!(e.op(json!({"op": "mkdir", "path": "/srv/new"})).await, ["failed"]);
        assert_eq!(e.op(json!({"op": "mkdir", "path": "/srv/new", "existOk": true})).await, ["done"]);
        assert_eq!(e.op(json!({"op": "mkdir", "path": "/srv/keep", "existOk": true})).await, ["failed"], "파일이 있으면 실패");
        assert_eq!(e.op(json!({"op": "mkfile", "path": "/srv/keep"})).await, ["failed"]);
        assert_eq!(e.op(json!({"op": "mkfile", "path": "/srv/empty.txt"})).await, ["done"]);
        assert_eq!(e.op(json!({"op": "rename", "path": "/srv/empty.txt", "name": "keep"})).await, ["failed"]);
        assert_eq!(e.op(json!({"op": "rename", "path": "/srv/empty.txt", "name": "새 이름.txt"})).await, ["done"]);
        assert_eq!(e.op(json!({"op": "chmod", "paths": ["/srv/keep", "/srv/d/link", "/none"], "mode": 0o640})).await, ["done", "skipped", "failed"]);
        let st = e.fs.st.borrow();
        assert_eq!(st.files["/srv/keep"], b"k");
        assert!(st.files.contains_key("/srv/새 이름.txt") && !st.files.contains_key("/srv/empty.txt"));
        assert_eq!(st.modes["/srv/keep"], 0o100640);
        assert_eq!(st.called("chmod"), ["/srv/keep"], "링크의 대상은 건드리지 않는다");
        assert!(e.t.written().is_empty());
    });
}

#[test]
fn remote_ops_need_a_manage_grant() {
    run(async {
        let e = env();
        let op = FileOp::parse(true, &json!({"op": "mkdir", "path": "/srv/x"})).unwrap();
        let g = e.s.ctl(|c| c.start_user_delete(json!({}))).unwrap();
        assert_eq!(run_remote(&*e.fs, &op, &e.s, &g, &|_| {}).await[0].status, "cancelled", "다른 증표로는 안 된다");
        e.s.ctl(|c| c.transfer_finished(&g));
        let g = e.grant();
        assert!(e.s.ctl(|c| c.start_user_manage(json!({}))).is_err(), "한 번에 하나만");
        e.s.user_input("x", false);
        assert_eq!(run_remote(&*e.fs, &op, &e.s, &g, &|_| {}).await[0].status, "cancelled");
        assert!(e.fs.st.borrow().calls.is_empty());
        // AI 작업 중에는 시작할 수 없다
        e.s.ctl(|c| c.begin_task()).unwrap();
        assert!(e.s.ctl(|c| c.start_user_manage(json!({}))).is_err());
    });
}

#[test]
fn bad_operations_are_refused() {
    for v in [
        json!({"op": "mkdir", "path": "rel"}), json!({"op": "mkdir", "path": "/"}), json!({"op": "mkdir", "path": "/a/../b"}),
        json!({"op": "rename", "path": "/a", "name": "x/y"}), json!({"op": "rename", "path": "/a", "name": ".."}),
        json!({"op": "rename", "path": "/a", "name": "a\nb"}), json!({"op": "rename", "path": "/a", "name": " "}),
        json!({"op": "chmod", "paths": ["/a"], "mode": 0o10000}), json!({"op": "chmod", "paths": ["/a"], "mode": -1}),
        json!({"op": "chmod", "paths": [], "mode": 0}), json!({"op": "exec", "path": "/a"}), json!(null),
    ] {
        assert!(FileOp::parse(true, &v).is_err(), "{v}");
    }
    for v in [
        json!({"op": "mkdir", "path": "rel"}), json!({"op": "mkdir", "path": "C:\\"}), json!({"op": "mkfile", "path": "C:\\a\\b:c"}),
        json!({"op": "mkfile", "path": "C:\\a\\NUL"}), json!({"op": "rename", "path": "C:\\a", "name": "..\\b"}),
        json!({"op": "rename", "path": "C:\\a", "name": "x."}), json!({"op": "chmod", "paths": ["C:\\a"], "mode": 0}),
    ] {
        assert!(FileOp::parse(false, &v).is_err(), "{v}");
    }
}

#[test]
fn remote_tree_lists_everything_without_following_links() {
    run(async {
        let e = env();
        let t = tree_remote(&*e.fs, &["/srv/d".into()], &Exclude::default()).await.unwrap().to_json();
        assert_eq!(strs(&t["dirs"], "path"), ["/srv/d", "/srv/d/empty", "/srv/d/sub"]);
        assert_eq!(strs(&t["files"], "path"), ["/srv/d/a.log", "/srv/d/link", "/srv/d/sub/b.log"]);
        assert_eq!(strs(&t["files"], "rel"), ["d\\a.log", "d\\link", "d\\sub\\b.log"]);
        assert_eq!(strs(&t["files"], "kind"), ["file", "file", "link"]);
        for bad in ["/srv/keep", "/srv/d/link", "/none", "rel"] {
            assert!(tree_remote(&*e.fs, &[bad.into()], &Exclude::default()).await.is_err(), "{bad}");
        }
        // Windows에서 벗어나는 경로가 될 수 있는 이름은 안전한 이름으로 바꾼다
        e.fs.st.borrow_mut().files.insert("/srv/d/..\\..\\x".into(), vec![]);
        let t = tree_remote(&*e.fs, &["/srv/d".into()], &Exclude::default()).await.unwrap().to_json();
        assert!(strs(&t["files"], "rel").contains(&"d\\.._.._x".to_string()), "{t}");
        for i in 0..=MAX_TREE {
            e.fs.st.borrow_mut().files.insert(format!("/srv/d/empty/{i}"), vec![]);
        }
        assert!(tree_remote(&*e.fs, &["/srv/d".into()], &Exclude::default()).await.is_err_and(|m| m.contains("넘어")));
    });
}

#[test]
fn folder_delete_removes_only_the_confirmed_list() {
    run(async {
        let e = env();
        let t = tree_remote(&*e.fs, &["/srv/d".into()], &Exclude::default()).await.unwrap().to_json();
        let (files, dirs) = (strs(&t["files"], "path"), strs(&t["dirs"], "path"));
        // 확인한 뒤 새 파일이 생겼다
        e.fs.st.borrow_mut().files.insert("/srv/d/sub/late".into(), b"new".to_vec());
        let g = e.s.ctl(|c| c.start_user_delete(json!({}))).unwrap();
        let r = delete_remote(&*e.fs, &files, &dirs, &e.s, &g, &|_| {}).await;
        let failed: Vec<&str> = r.iter().filter(|x| x.status == "failed").map(|x| x.path.as_str()).collect();
        assert_eq!(failed, ["/srv/d/sub", "/srv/d"], "확인하지 않은 파일이 든 폴더는 남긴다");
        {
            let mut st = e.fs.st.borrow_mut();
            assert!(st.files.contains_key("/srv/d/sub/late") && st.files.contains_key("/srv/keep"));
            assert!(!st.dirs.contains("/srv/d/empty") && !st.files.contains_key("/srv/d/a.log"));
            st.files.remove("/srv/d/sub/late");
        }
        let r = delete_remote(&*e.fs, &[], &dirs, &e.s, &g, &|_| {}).await;
        assert_eq!(r.iter().filter(|x| x.status == "done").count(), 2);
        assert!(!e.fs.st.borrow().dirs.contains("/srv/d"));
        // 폴더 목록에 든 링크는 지우지 않는다
        e.fs.st.borrow_mut().links.insert("/srv/l".into(), true);
        assert_eq!(delete_remote(&*e.fs, &[], &["/srv/l".into()], &e.s, &g, &|_| {}).await[0].status, "skipped");
    });
}

#[test]
fn local_ops_never_overwrite() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n).to_str().unwrap().to_string();
    let op = |v: Value| run_local(&FileOp::parse(false, &v).unwrap()).status;
    fs::write(p("a.txt"), "a").unwrap();
    fs::write(p("b.txt"), "b").unwrap();
    assert_eq!(op(json!({"op": "mkdir", "path": p("새 폴더")})), "done");
    assert_eq!(op(json!({"op": "mkdir", "path": p("새 폴더")})), "failed");
    assert_eq!(op(json!({"op": "mkdir", "path": p("새 폴더"), "existOk": true})), "done");
    assert_eq!(op(json!({"op": "mkdir", "path": p("a.txt"), "existOk": true})), "failed");
    assert_eq!(op(json!({"op": "mkfile", "path": p("a.txt")})), "failed");
    assert_eq!(op(json!({"op": "mkfile", "path": p("없는 폴더\\c")})), "failed");
    assert_eq!(op(json!({"op": "mkfile", "path": p("c.txt")})), "done");
    assert_eq!(op(json!({"op": "rename", "path": p("a.txt"), "name": "b.txt"})), "failed");
    assert_eq!(op(json!({"op": "rename", "path": p("a.txt"), "name": "A.TXT"})), "done");
    assert_eq!(op(json!({"op": "rename", "path": p("새 폴더"), "name": "폴더2"})), "done");
    assert_eq!(fs::read_to_string(p("b.txt")).unwrap(), "b");
    assert!(Path::new(&p("폴더2")).is_dir());
}

#[test]
fn local_tree_and_recycle_do_not_follow_junctions() {
    let d = tempfile::tempdir().unwrap();
    let p = |n: &str| d.path().join(n).to_str().unwrap().to_string();
    fs::create_dir_all(p("top\\sub")).unwrap();
    fs::create_dir_all(p("outside")).unwrap();
    fs::write(p("outside\\secret"), "x").unwrap();
    fs::write(p("top\\sub\\f.txt"), "abc").unwrap();
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J", &p("top\\j"), &p("outside")]).output().unwrap();
    assert!(made.status.success());
    let t = tree_local(&[p("top")], &Exclude::default()).unwrap().to_json();
    assert_eq!(strs(&t["dirs"], "rel"), ["top", "top/sub"]);
    assert_eq!(strs(&t["files"], "rel"), ["top/j", "top/sub/f.txt"]);
    assert_eq!(strs(&t["files"], "kind"), ["file", "link"]);
    assert!(tree_local(&[p("top\\j")], &Exclude::default()).is_err() && tree_local(&["C:\\".into()], &Exclude::default()).is_err() && tree_local(&["rel".into()], &Exclude::default()).is_err());

    let gone = std::cell::RefCell::new(vec![]);
    let recycle = |x: &str| -> Result<(), String> {
        gone.borrow_mut().push(x.to_string());
        Ok(())
    };
    let dirs = [p("top"), p("top\\j"), "C:\\".into(), p("none")];
    let r = crate::files::browse::delete_local(&[], &dirs, &|_| {}, &recycle);
    assert_eq!(r.iter().map(|x| x.status).collect::<Vec<_>>(), ["done", "skipped", "skipped", "skipped"]);
    assert_eq!(*gone.borrow(), [p("top")]);
}

#[test]
fn view_shows_text_only() {
    run(async {
        let e = env();
        {
            let mut st = e.fs.st.borrow_mut();
            st.files.insert("/srv/t".into(), "가나\r\n둘째".into());
            st.files.insert("/srv/bin".into(), vec![0, 1, 2]);
            st.files.insert("/srv/fifo".into(), vec![]);
            st.modes.insert("/srv/fifo".into(), 0o010644);
        }
        let v = view_remote(&*e.fs, "/srv/t").await.unwrap();
        assert_eq!((&v["rows"], &v["truncated"]), (&json!(["가나", "둘째"]), &json!(false)));
        for bad in ["/srv/bin", "/srv/fifo", "/srv", "/none", "rel"] {
            assert!(view_remote(&*e.fs, bad).await.is_err(), "{bad}");
        }
        assert!(!e.fs.st.borrow().called("read").contains(&"/srv/fifo".to_string()), "파이프는 열지 않는다");
    });
    // 한글 중간에서 잘려도 깨지지 않는다(UTF-8, CP949)
    let v = view_json("x", "가".repeat(MAX_VIEW_BYTES).into_bytes(), 0).unwrap();
    assert!(v["truncated"] == true && v["rows"][0].as_str().unwrap().chars().all(|c| c == '가'));
    let mut cp = b"a".to_vec();
    cp.extend(b"\xb0\xa1".repeat(MAX_VIEW_BYTES));
    assert!(view_json("x", cp, 0).unwrap()["rows"][0].as_str().unwrap().ends_with('가'));
    let v = view_json("x", "\n".repeat(MAX_VIEW_LINES + 5).into_bytes(), 0).unwrap();
    assert!(v["rows"].as_array().unwrap().len() == MAX_VIEW_LINES && v["truncated"] == true);
    assert!(view_local("rel").is_err() && view_local("C:\\").is_err());
}

#[test]
fn excluded_names_are_skipped_the_same_way_on_both_sides() {
    let x = Exclude::parse(" .git, node_modules ,*.LOG,/conf/local?.d/,, ");
    for hit in [".git", "a/.git", "a\\node_modules", "x.log", "a/B.Log", "conf/local1.d", "conf\\LOCAL2.d"] {
        assert!(x.hit(hit), "{hit}");
    }
    for keep in [".gitignore", "log", "x.log.1", "a/conf/local1.d", "conf/local.d", "conf"] {
        assert!(!x.hit(keep), "{keep}");
    }
    assert!(!Exclude::default().hit("a") && !Exclude::parse(" , ").hit(""));
    assert!(wild("a*b*c", "a__b_bc") && !wild("a*b", "a_bc") && wild("*", "") && !wild("?", ""));

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("top");
    fs::create_dir_all(root.join("node_modules/x")).unwrap();
    fs::write(root.join("node_modules/x/a.js"), b"1").unwrap();
    fs::write(root.join("a.log"), b"1").unwrap();
    fs::write(root.join("keep"), b"12").unwrap();
    let t = tree_local(&[root.to_str().unwrap().into()], &x).unwrap().to_json();
    assert_eq!((strs(&t["files"], "rel"), &t["excluded"]), (vec!["top/keep".to_string()], &json!(2)));
    assert!(t["files"][0]["mtime"].as_i64().unwrap() > 1_600_000_000);
}
