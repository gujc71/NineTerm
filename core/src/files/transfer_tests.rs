//! 파일 전송: 승인 증표 없이는 시작하지 않음, 서버 파일 변경 감지, 백업, 임시 이름 업로드, 끊김·취소 시 기존 파일 보존.
//! 실제 서버 대신 메모리 위의 가짜 SFTP(FakeRemoteFs)를 쓴다.

use std::cell::{Cell, RefCell};

use super::*;
use crate::files::browse;
use crate::files::workspace::TempStore;
use crate::session::control::ControlState as S;
use crate::session::encoding::Charset;
use crate::testing::{run, sleep, FakeRemoteFs, FakeSink, FakeTransport};
use crate::util::sha256_hex;

const CONF: &[u8] = b"listen 80;\nworker 4;\n";
const LIMIT: u64 = 1_000_000;

struct Env {
    dir: tempfile::TempDir,
    ws: Workspace,
    t: Rc<FakeTransport>,
    s: Rc<Session>,
    fs: Rc<FakeRemoteFs>,
    steps: RefCell<Vec<String>>,
}

impl Env {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let t = FakeTransport::new();
        let s = Session::new("s1".into(), "web-01".into(), t.clone(), Charset::Utf8, Rc::new(FakeSink::default()), false);
        let fs = FakeRemoteFs::new(&[("/etc/app.conf", CONF)]);
        fs.st.borrow_mut().modes.insert("/etc/app.conf".into(), 0o100640);
        Env { ws: Workspace::new(TempStore::open(dir.path()).unwrap(), "u@web"), dir, t, s, fs, steps: RefCell::default() }
    }
    fn write(&self, rel: &str, data: &[u8]) {
        self.ws.add(rel, data);
    }
    fn read(&self, rel: &str) -> Vec<u8> {
        fs::read(self.ws.existing(rel).unwrap().path).unwrap()
    }
    /// /etc/app.conf를 내려받은 적이 있는 상태로 만든 뒤 로컬 내용을 바꾼다.
    fn downloaded(&self, now: &[u8]) {
        let p = self.ws.add("app.conf", CONF);
        self.ws.downloaded("app.conf", &p, "/etc/app.conf", &sha256_hex(CONF));
        self.ws.keep_original(&p, &sha256_hex(CONF));
        self.write("app.conf", now);
    }
    async fn grant(&self, kind: Kind) -> Rc<TransferGrant> {
        let tid = self.s.ctl(|c| c.begin_task()).unwrap();
        let p = self.s.ctl(|c| c.propose_transfer(tid, kind, "요약", "이유", json!({}), vec![])).unwrap();
        sleep(1.0).await;
        self.s.ctl(|c| c.approve_transfer(p.id)).unwrap()
    }
    async fn up(&self, plan: &UploadPlan, g: &Rc<TransferGrant>) -> TransferResult {
        let step = |t: &str| self.steps.borrow_mut().push(t.into());
        let cx = Ctx { fs: &*self.fs, session: &self.s, grant: g, ws: &self.ws, progress: &|_, _| {}, step: &step };
        upload(&cx, plan, LIMIT).await
    }
    async fn upload(&self) -> TransferResult {
        let plan = plan_upload(&self.ws, "app.conf", "/etc/app.conf", "web-01").unwrap();
        let g = self.grant(Kind::Upload).await;
        self.up(&plan, &g).await
    }
    async fn down(&self, plan: &DownloadPlan, progress: Progress<'_>) -> TransferResult {
        let g = self.grant(Kind::Download).await;
        let step = |t: &str| self.steps.borrow_mut().push(t.into());
        let cx = Ctx { fs: &*self.fs, session: &self.s, grant: &g, ws: &self.ws, progress, step: &step };
        let r = download(&cx, plan).await;
        self.s.ctl(|c| c.interrupt("다음 시험"));
        r
    }
    fn server(&self, p: &str) -> Option<Vec<u8>> {
        self.fs.st.borrow().files.get(p).cloned()
    }
    fn has_file(&self, part: &str) -> bool {
        self.fs.st.borrow().files.keys().any(|k| k.contains(part))
    }
    fn called(&self, name: &str) -> Vec<String> {
        self.fs.st.borrow().called(name)
    }
}

// ---------------------------------------------------------------- 승인

#[test]
fn plans_use_only_local_information() {
    let e = Env::new();
    e.downloaded(b"listen 8080;\nworker 4;\n");
    let p = plan_upload(&e.ws, "app.conf", "/etc/app.conf", "web-01").unwrap();
    let d = &p.detail;
    assert_eq!(d["source"], e.ws.store.root.join("app.conf").to_str().unwrap());
    assert_eq!((&d["target"], &d["conn"], &d["size"]), (&json!("/etc/app.conf"), &json!("web-01"), &json!(23)));
    let diff = d["diff"].as_str().unwrap();
    assert!(diff.contains("-listen 80;") && diff.contains("+listen 8080;"));
    plan_download(&e.ws, "/var/log/app.log", None, 10, "web-01").unwrap();
    e.write("new.conf", b"x");
    let p = plan_upload(&e.ws, "new.conf", "/etc/new.conf", "web-01").unwrap();
    assert!(p.warnings.iter().any(|w| w.contains("내려받은 적이 없습니다")));
    let abs = e.ws.store.root.join("new.conf");
    assert!(plan_user_upload(&e.ws, abs.to_str().unwrap(), "/etc/new.conf", "web-01").unwrap().warnings.is_empty());
    assert!(e.fs.st.borrow().calls.is_empty(), "승인 화면을 만드는 동안 서버에 아무 요청도 없다");
}

#[test]
fn bad_remote_paths_rejected() {
    for bad in ["etc/app.conf", "~/app.conf", "/etc/../shadow", "/etc/", "/etc/a\nb", "/etc/a\u{202e}b", "", "/"] {
        assert!(check_remote_path(bad).is_err(), "{bad:?}");
    }
    for (given, want) in [("/", "/"), ("/etc/", "/etc"), ("/etc/./conf.d/..", "/etc"), ("/../..", "/"), ("//var//log", "/var/log")] {
        assert_eq!(check_remote_dir(given).unwrap(), want);
    }
    let long = format!("/{}", "a".repeat(2000));
    for bad in ["", "etc", "~/x", "/etc\nrm", "/etc\u{202e}", &long] {
        assert!(check_remote_dir(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn no_transfer_without_valid_grant() {
    run(async {
        let e = Env::new();
        e.downloaded(b"new\n");
        let plan = plan_upload(&e.ws, "app.conf", "/etc/app.conf", "web-01").unwrap();
        // 승인한 뒤 [전송 멈추기]로 무효가 된 증표
        let g = e.grant(Kind::Upload).await;
        e.s.ctl(|c| c.stop_transfers());
        assert_eq!(e.up(&plan, &g).await.status, TStatus::Cancelled);
        // 다른 종류의 증표
        e.s.ctl(|c| c.interrupt("다음 시험"));
        let g = e.grant(Kind::Download).await;
        assert_eq!(e.up(&plan, &g).await.status, TStatus::Cancelled);
        assert!(e.fs.st.borrow().calls.is_empty());
    });
}

// ---------------------------------------------------------------- 업로드

#[test]
fn upload_backs_up_and_replaces_atomically() {
    run(async {
        let e = Env::new();
        let new = b"listen 8080;\nworker 4;\n";
        e.downloaded(new);
        let r = e.upload().await;
        assert!(r.ok(), "{}", r.message);
        assert_eq!(e.server("/etc/app.conf").unwrap(), new);
        assert_eq!(e.fs.st.borrow().modes["/etc/app.conf"] & 0o7777, 0o640, "기존 권한 유지");
        assert!(r.backup.starts_with("/etc/app.conf.nineterm-bak-"));
        assert_eq!(e.server(&r.backup).unwrap(), CONF, "백업에 이전 내용");
        assert!(!e.has_file(".nineterm-tmp-"));
        let ren = e.called("rename");
        assert!(ren.len() == 1 && ren[0].starts_with("/etc/.app.conf.nineterm-tmp-") && ren[0].ends_with(" -> /etc/app.conf"));
        assert_eq!(e.ws.known_sha("/etc/app.conf", Path::new("C:/other")), Some(sha256_hex(new)));
        let steps = e.steps.borrow().join("\n");
        for n in 1..=6 {
            assert!(steps.contains(&format!("{n}/6")), "{steps}");
        }
    });
}

#[test]
fn upload_refuses_changed_server_or_local_file() {
    run(async {
        let e = Env::new();
        e.downloaded(b"mine\n");
        e.fs.st.borrow_mut().files.insert("/etc/app.conf".into(), b"changed by someone else\n".to_vec());
        let r = e.upload().await;
        assert!(r.status == TStatus::Aborted && r.message.contains("바뀌었습니다"));
        assert_eq!(e.server("/etc/app.conf").unwrap(), b"changed by someone else\n");
        assert!(e.called("write_new").is_empty() && e.called("rename").is_empty());

        let e = Env::new();
        e.downloaded(b"mine\n");
        let plan = plan_upload(&e.ws, "app.conf", "/etc/app.conf", "web-01").unwrap();
        let g = e.grant(Kind::Upload).await;
        e.write("app.conf", b"edited after approval\n");
        let r = e.up(&plan, &g).await;
        assert!(r.status == TStatus::Aborted && r.message.contains("로컬 파일이 바뀌어"));
        assert!(e.fs.st.borrow().calls.is_empty());
    });
}

#[test]
fn upload_stops_when_backup_fails_or_target_is_link() {
    run(async {
        let e = Env::new();
        e.downloaded(b"new\n");
        e.fs.st.borrow_mut().deny_copy = true;
        let r = e.upload().await;
        assert!(r.status == TStatus::Aborted && r.message.contains("백업") && r.backup.is_empty());
        assert_eq!(e.server("/etc/app.conf").unwrap(), CONF);
        assert!(!e.has_file(".nineterm-"));

        let e = Env::new();
        e.downloaded(b"new\n");
        e.fs.st.borrow_mut().links.insert("/etc/app.conf".into(), false);
        let r = e.upload().await;
        assert!(r.status == TStatus::Aborted && r.message.contains("심볼릭 링크"));
        assert!(e.called("write_new").is_empty() && e.called("rename").is_empty());
    });
}

#[test]
fn upload_without_permission_goes_to_tmp_and_asks_for_sudo() {
    run(async {
        let e = Env::new();
        e.downloaded(b"new\n");
        e.fs.st.borrow_mut().deny_write_dirs.insert("/etc".into());
        let r = e.upload().await;
        assert_eq!(r.status, TStatus::NeedsSudo);
        assert!(r.temp_remote.starts_with("/tmp/nineterm-upload-"));
        assert_eq!(e.server(&r.temp_remote).unwrap(), b"new\n");
        assert!(r.message.contains("sudo cp") && r.message.contains("propose_command"));
        assert_eq!(e.server("/etc/app.conf").unwrap(), CONF, "대상은 그대로");
    });
}

#[test]
fn disconnect_during_upload_keeps_original() {
    run(async {
        let e = Env::new();
        e.downloaded(&b"0123456789abcdef".repeat(4));
        e.fs.st.borrow_mut().fail_after_chunks = Some(CONF.len().div_ceil(4) + 2);
        let r = e.upload().await;
        assert_eq!(r.status, TStatus::Failed);
        assert_eq!(e.server("/etc/app.conf").unwrap(), CONF);
        assert!(r.leftover.contains("/etc/.app.conf.nineterm-tmp-"), "끊겨서 지우지 못한 위치를 알린다");
        assert!(r.message.contains("임시 파일을 지우지 못했습니다"));
    });
}

#[test]
fn stop_during_upload_cancels_and_cleans() {
    // 백업 중(2번째 조각)과 업로드 중(9번째 조각)에 각각 [전송 멈추기]를 누른다
    for at in [2, CONF.len().div_ceil(4) + 3] {
        run(async {
            let e = Env::new();
            e.downloaded(&b"0123456789abcdef".repeat(4));
            let s = e.s.clone();
            e.fs.st.borrow_mut().on_chunk = Some(Rc::new(move |n| {
                if n == at {
                    s.ctl(|c| c.stop_transfers());
                }
            }));
            let r = e.upload().await;
            assert_eq!(r.status, TStatus::Cancelled);
            assert_eq!(e.server("/etc/app.conf").unwrap(), CONF);
            assert!(!e.has_file(".nineterm-tmp-") && r.leftover.is_empty());
            assert_eq!(e.has_file(".nineterm-bak-"), !r.backup.is_empty(), "덜 만든 백업은 남기지 않는다");
            assert!(e.t.written().is_empty());
        });
    }
}

#[test]
fn typing_during_upload_does_not_stop_it() {
    run(async {
        let e = Env::new();
        e.downloaded(b"new content\n");
        let s = e.s.clone();
        e.fs.st.borrow_mut().on_chunk = Some(Rc::new(move |n| {
            if n == 2 {
                s.user_input("q", false);
            }
        }));
        let r = e.upload().await;
        assert!(r.ok(), "{}", r.message);
        assert_eq!((e.s.state(), e.t.written()), (S::User, b"q".to_vec()), "제어권은 돌아오고 키는 서버로 간다");
        assert_eq!(e.server("/etc/app.conf").unwrap(), b"new content\n");
    });
}

/// 전송하는 동안 대상이 바뀌면(크기가 같아도 수정 시각으로) 덮어쓰지 않는다.
#[test]
fn target_changed_during_transfer_is_not_overwritten() {
    for same_size in [false, true] {
        run(async {
            let e = Env::new();
            e.downloaded(b"mine\n");
            let edited = if same_size { b"X".repeat(CONF.len()) } else { b"edited in vim\n".to_vec() };
            e.fs.st.borrow_mut().mtimes.insert("/etc/app.conf".into(), 100);
            let (st, data) = (e.fs.st.clone(), edited.clone());
            e.fs.st.borrow_mut().on_chunk = Some(Rc::new(move |n| {
                if n == CONF.len().div_ceil(4) + 1 {
                    st.borrow_mut().files.insert("/etc/app.conf".into(), data.clone());
                    st.borrow_mut().mtimes.insert("/etc/app.conf".into(), 200);
                }
            }));
            let r = e.upload().await;
            assert!(r.status == TStatus::Aborted && r.message.contains("올리는 동안"), "{}", r.message);
            assert_eq!(e.server("/etc/app.conf").unwrap(), edited);
            assert!(!e.has_file(".nineterm-tmp-"));
        });
    }
    run(async {
        // 없던 파일이 올리는 동안 생겼다
        let e = Env::new();
        e.write("new.conf", b"fresh\n");
        let plan = plan_upload(&e.ws, "new.conf", "/srv/new.conf", "web-01").unwrap();
        let st = e.fs.st.clone();
        e.fs.st.borrow_mut().on_chunk = Some(Rc::new(move |_| {
            st.borrow_mut().files.insert("/srv/new.conf".into(), b"theirs".to_vec());
        }));
        let g = e.grant(Kind::Upload).await;
        assert_eq!(e.up(&plan, &g).await.status, TStatus::Aborted);
        assert_eq!(e.server("/srv/new.conf").unwrap(), b"theirs");
        e.s.ctl(|c| c.interrupt(""));
        // 받는 동안 내 PC에 같은 이름의 파일이 생겼다
        let pc = e.dir.path().join("pc");
        fs::create_dir(&pc).unwrap();
        let plan = plan_user_download("/etc/app.conf", pc.to_str().unwrap(), LIMIT, "web-01").unwrap();
        let mine = pc.join("app.conf");
        let r = e.down(&plan, &|_, _| fs::write(&mine, "mine").unwrap()).await;
        assert!(r.status == TStatus::Aborted && r.message.contains("받는 동안"), "{}", r.message);
        assert_eq!((fs::read(&mine).unwrap(), fs::read_dir(&pc).unwrap().count()), (b"mine".to_vec(), 1), "임시 파일도 지운다");
    });
}

#[test]
fn upload_to_new_file() {
    run(async {
        let e = Env::new();
        e.write("new.conf", b"fresh\n");
        let plan = plan_upload(&e.ws, "new.conf", "/srv/new.conf", "web-01").unwrap();
        let g = e.grant(Kind::Upload).await;
        let r = e.up(&plan, &g).await;
        assert!(r.ok() && r.backup.is_empty());
        assert_eq!(e.server("/srv/new.conf").unwrap(), b"fresh\n");
        e.s.ctl(|c| c.interrupt(""));
        let plan = plan_upload(&e.ws, "new.conf", "/nope/new.conf", "web-01").unwrap();
        let g = e.grant(Kind::Upload).await;
        let r = e.up(&plan, &g).await;
        assert!(r.status == TStatus::Aborted && r.message.contains("폴더가 없습니다") && r.leftover.is_empty());
    });
}

// ---------------------------------------------------------------- 다운로드

fn parts(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[test]
fn download_saves_file_manifest_and_original() {
    run(async {
        let e = Env::new();
        let plan = plan_download(&e.ws, "/etc/app.conf", None, LIMIT, "web-01").unwrap();
        let r = e.down(&plan, &|_, _| {}).await;
        assert!(r.ok(), "{}", r.message);
        assert_eq!(e.read("app.conf"), CONF);
        assert_eq!(e.ws.known_sha("/etc/app.conf", &plan.local_abs), Some(sha256_hex(CONF)));
        assert_eq!(fs::read(e.ws.orig_path(&sha256_hex(CONF))).unwrap(), CONF);
        assert_eq!(parts(&e.ws.store.root), [".orig", "app.conf"]);
        let zone = fs::read_to_string(format!("{}:Zone.Identifier", e.ws.store.root.join("app.conf").display())).unwrap();
        assert!(zone.contains("ZoneId=3"));

        e.fs.st.borrow_mut().files.insert("/srv/a:b.log".into(), b"data".to_vec());
        let plan = plan_download(&e.ws, "/srv/a:b.log", None, LIMIT, "web-01").unwrap();
        assert!(plan.local_rel == "a_b.log" && plan.renamed);
        assert!(e.down(&plan, &|_, _| {}).await.ok());
        assert_eq!(e.read("a_b.log"), b"data");
    });
}

#[test]
fn download_over_limit_is_refused_with_advice() {
    run(async {
        let e = Env::new();
        e.fs.st.borrow_mut().files.insert("/srv/big.log".into(), vec![b'x'; 100]);
        let plan = plan_download(&e.ws, "/srv/big.log", None, 10, "web-01").unwrap();
        let r = e.down(&plan, &|_, _| {}).await;
        assert!(r.status == TStatus::Aborted && r.message.contains("df -h") && r.message.contains("tail"));
        assert!(parts(&e.ws.store.root).is_empty() && e.called("read").is_empty());
    });
}

#[test]
fn download_cancel_keeps_existing_local_file() {
    run(async {
        let e = Env::new();
        e.write("app.conf", b"my local copy\n");
        let plan = plan_download(&e.ws, "/etc/app.conf", Some("app.conf"), LIMIT, "web-01").unwrap();
        assert!(plan.overwrite);
        let r = e.down(&plan, &|n, _| if n >= 8 { e.s.ctl(|c| c.stop_transfers()); }).await;
        assert_eq!(r.status, TStatus::Cancelled);
        assert_eq!(e.read("app.conf"), b"my local copy\n");
        assert_eq!(parts(&e.ws.store.root), ["app.conf"]);
    });
}

#[test]
fn user_download_to_pc_folder() {
    run(async {
        let e = Env::new();
        let d = e.dir.path().join("pc");
        fs::create_dir_all(d.join("sub")).unwrap();
        let dir = d.to_str().unwrap();
        let plan = |r: &str| plan_user_download(r, dir, LIMIT, "web-01");
        assert!(!plan("/etc/app.conf").unwrap().overwrite);
        fs::write(d.join("app.conf"), b"mine").unwrap();
        let p = plan("/etc/app.conf").unwrap();
        assert!(p.overwrite && p.to_pc && p.warnings.iter().any(|w| w.contains("바꿉니다")));
        assert!(plan("/etc/sub").is_err(), "같은 이름의 폴더");
        let con = plan("/etc/CON").unwrap();
        assert!(con.renamed && con.local_abs.file_name().unwrap() != "CON");
        for bad in ["", "rel", d.join("missing").to_str().unwrap(), d.join("app.conf").to_str().unwrap()] {
            assert!(plan_user_download("/etc/app.conf", bad, LIMIT, "web-01").is_err(), "{bad}");
        }
        let r = e.down(&p, &|n, _| if n >= 8 { e.s.ctl(|c| c.stop_transfers()); }).await;
        assert!(r.status == TStatus::Cancelled && r.message.contains("내 PC"));
        assert_eq!(fs::read(d.join("app.conf")).unwrap(), b"mine");
        assert_eq!(parts(&d), ["app.conf", "sub"]);
        let r = e.down(&p, &|_, _| {}).await;
        assert!(r.ok() && r.message.contains(p.local_abs.to_str().unwrap()));
        assert_eq!(fs::read(d.join("app.conf")).unwrap(), CONF);
        assert!(e.ws.known_sha("/etc/app.conf", &p.local_abs) == Some(sha256_hex(CONF)) && e.ws.list().is_empty());
    });
}

// ---------------------------------------------------------------- 파일 탭: 목록, 삭제

#[test]
fn list_remote_resolves_links_and_sorts() {
    run(async {
        let fs = FakeRemoteFs::new(&[("/srv/z.log", b"12345")]);
        fs.st.borrow_mut().dirs.insert("/srv/data".into());
        fs.st.borrow_mut().links.insert("/srv/link-to-dir".into(), true);
        let r = list_remote(&*fs, "/srv").await.unwrap();
        let got: Vec<_> = r["entries"].as_array().unwrap().iter()
            .map(|e| (e["name"].as_str().unwrap(), e["dir"] == true, e["link"] == true)).collect();
        assert_eq!(got, [("data", true, false), ("link-to-dir", true, true), ("z.log", false, false)]);
        assert_eq!(r["entries"][2]["size"], 5);
        assert_eq!(list_remote(&*fs, "").await.unwrap()["path"], "/root");
        assert!(fs.st.borrow().calls.iter().all(|c| ["listdir", "stat", "realpath"].contains(&c.0)));
    });
}

fn del_env() -> Env {
    let e = Env::new();
    {
        let mut s = e.fs.st.borrow_mut();
        for (p, d) in [("/srv/a.log", "aaaa"), ("/srv/b.log", "bb"), ("/srv/c.log", "c")] {
            s.files.insert(p.into(), d.into());
        }
        s.dirs.insert("/srv/sub".into());
        s.links.insert("/srv/link".into(), true);
    }
    e
}

async fn del(e: &Env, paths: &[&str], g: &Rc<TransferGrant>) -> Vec<&'static str> {
    let paths: Vec<String> = paths.iter().map(|s| s.to_string()).collect();
    delete_remote(&*e.fs, &paths, &[], &e.s, g, &|_| {}).await.iter().map(|r| r.status).collect()
}

#[test]
fn delete_skips_dirs_and_missing_and_unlinks_only_link() {
    run(async {
        let e = del_env();
        let g = e.s.ctl(|c| c.start_user_delete(json!({}))).unwrap();
        e.fs.st.borrow_mut().deny_remove.insert("/srv/c.log".into());
        let st = del(&e, &["/srv/a.log", "/srv/sub", "/srv/none", "/srv/link", "/srv/c.log", "/srv/b.log"], &g).await;
        assert_eq!(st, ["done", "skipped", "skipped", "done", "failed", "done"]);
        assert!(e.server("/srv/a.log").is_none() && e.server("/srv/b.log").is_none() && e.server("/srv/c.log").is_some());
        assert_eq!(e.called("remove"), ["/srv/a.log", "/srv/link", "/srv/c.log", "/srv/b.log"]);
        assert!(e.t.written().is_empty());
    });
}

#[test]
fn delete_requires_valid_delete_grant() {
    run(async {
        let e = del_env();
        let g = e.s.ctl(|c| c.start_user_transfer(Kind::Download, json!({}))).unwrap();
        assert_eq!(del(&e, &["/srv/a.log"], &g).await, ["cancelled"], "전송 증표로는 지울 수 없다");
        e.s.ctl(|c| c.transfer_finished(&g));
        let g = e.s.ctl(|c| c.start_user_delete(json!({}))).unwrap();
        e.s.ctl(|c| c.transfer_finished(&g));
        assert_eq!(del(&e, &["/srv/a.log"], &g).await, ["cancelled"]);
        assert!(e.fs.st.borrow().calls.is_empty());
    });
}

#[test]
fn key_press_during_delete_stops_remaining_files() {
    run(async {
        let e = del_env();
        let g = e.s.ctl(|c| c.start_user_delete(json!({}))).unwrap();
        let s = e.s.clone();
        e.fs.st.borrow_mut().on_removed = Some(Rc::new(move |_| s.user_input("x", false)));
        assert_eq!(del(&e, &["/srv/a.log", "/srv/b.log", "/srv/c.log"], &g).await, ["done", "cancelled", "cancelled"]);
        assert!(e.server("/srv/b.log").is_some() && e.server("/srv/c.log").is_some());
    });
}

#[test]
fn delete_lists_are_checked() {
    for bad in [json!([]), json!("x"), json!(["relative/a"]), json!(["/srv/../etc/passwd"]), json!(["/srv/a\x1b"]), json!(["/srv/"]), json!([1])] {
        assert!(check_delete_list(&bad).is_err(), "{bad}");
    }
    assert_eq!(check_delete_list(&json!(["/a", "/a", "/b"])).unwrap(), ["/a", "/b"]);
    assert!(check_delete_list(&json!((0..=MAX_DELETE).map(|i| format!("/f{i}")).collect::<Vec<_>>())).is_err());
    for bad in [json!([]), json!("C:\\a"), json!(["a.txt"]), json!(["C:\\dir\\*"]), json!(["C:\\dir\\a?.txt"]), json!(["C:\\a\0b"])] {
        assert!(browse::check_local_delete_list(&bad).is_err(), "{bad}");
    }
}

#[test]
fn delete_local_uses_recycle_bin() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir(d.path().join("sub")).unwrap();
    let p = |n: &str| d.path().join(n).to_str().unwrap().to_string();
    fs::write(p("a.txt"), "a").unwrap();
    let paths = [p("a.txt"), p("sub"), p("none.txt")];
    let seen = Cell::new(0);
    let fail = |_: &str| -> Result<(), String> {
        seen.set(seen.get() + 1);
        Err("휴지통으로 보내지 못했습니다.".into())
    };
    let st = |r: Vec<DeleteResult>| r.iter().map(|x| x.status).collect::<Vec<_>>();
    assert_eq!(st(browse::delete_local(&paths, &[], &|_| {}, &fail)), ["failed", "skipped", "skipped"]);
    assert!(Path::new(&p("a.txt")).exists() && seen.get() == 1, "휴지통에 못 보내면 영구 삭제하지 않는다");
    // 실제 Windows 휴지통
    fs::write(p("휴지통 시험.txt"), "x").unwrap();
    let list = browse::check_local_delete_list(&json!([p("휴지통 시험.txt")])).unwrap();
    assert_eq!(st(browse::delete_local(&list, &[], &|_| {}, &browse::recycle)), ["done"]);
    assert!(!Path::new(&p("휴지통 시험.txt")).exists());
}

#[test]
fn list_local_sorts_and_checks() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir(d.path().join("Zdir")).unwrap();
    fs::write(d.path().join("a.txt"), "abc").unwrap();
    let r = browse::list_local(&json!(d.path())).unwrap();
    assert_eq!((&r["entries"][0]["name"], &r["entries"][1]["size"]), (&json!("Zdir"), &json!(3)));
    assert!(browse::list_local(&json!("rel")).is_err() && browse::list_local(&json!(d.path().join("no"))).is_err());
    let root = browse::list_local(&json!("")).unwrap();
    assert!(root["entries"].as_array().unwrap().iter().any(|e| e["name"] == "C:\\") && root["parent"].is_null());
    assert_eq!(browse::list_local(&json!("C:\\")).unwrap()["parent"], "");
}
