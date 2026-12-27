//! [편집]: 인코딩 보존, 열 수 없는 파일, 내 PC 파일의 안전한 저장.

use super::*;
use crate::files::compare::Enc;
use crate::testing::{run, FakeRemoteFs};

fn left(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("nineterm-tmp")).count()
}

#[test]
fn local_save_keeps_encoding_and_refuses_changed_files() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("한글 a.conf");
    let path = p.to_str().unwrap();
    fs::write(&p, b"a=\xb0\xa1\r\n").unwrap();
    let v = open_local(path).unwrap();
    assert_eq!((&v["text"], &v["enc"]), (&json!("a=가\r\n"), &json!("euc-kr")));
    let sha = v["sha"].as_str().unwrap();
    let new = Enc::EucKr.encode("a=나\r\n").unwrap();
    save_local(path, sha, &new).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"a=\xb3\xaa\r\n");
    // 연 때와 다르면 덮어쓰지 않는다
    assert!(save_local(path, sha, b"x").unwrap_err().contains("바뀌어"));
    assert_eq!(fs::read(&p).unwrap(), new);
    save_local(path, &sha256_hex(&new), b"").unwrap();
    assert_eq!(open_local(path).unwrap()["size"], 0);
    // 읽기 전용이면 바꾸지 않는다
    let mut perm = fs::metadata(&p).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&p, perm.clone()).unwrap();
    assert!(save_local(path, &sha256_hex(b""), b"x").is_err());
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    fs::set_permissions(&p, perm).unwrap();
    // 다른 프로그램이 열어 두었으면 기존 파일을 그대로 둔다
    use std::os::windows::fs::OpenOptionsExt;
    let held = fs::File::options().read(true).share_mode(1).open(&p).unwrap();
    assert!(save_local(path, &sha256_hex(b""), b"x").is_err());
    drop(held);
    assert_eq!(fs::read(&p).unwrap(), b"");
    fs::remove_file(&p).unwrap();
    assert!(save_local(path, &sha256_hex(b""), b"x").unwrap_err().contains("없어져"));
    assert_eq!((left(dir.path()), p.exists()), (0, false));
}

#[test]
fn files_that_cannot_be_saved_back_are_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("f");
    let path = p.to_str().unwrap();
    for (data, why) in [(vec![b'a'; MAX_TEXT as usize + 1], "1MB"), (b"a\0b".to_vec(), "텍스트"), (b"\xff\xfe\xff".to_vec(), "텍스트")] {
        fs::write(&p, data).unwrap();
        assert!(open_local(path).unwrap_err().contains(why), "{why}");
    }
    assert!(open_local(dir.path().to_str().unwrap()).is_err());
    assert!(open_local("f").is_err());
    fs::write(&p, vec![b'a'; MAX_TEXT as usize]).unwrap();
    assert!(open_local(path).is_ok());

    run(async {
        let fs = FakeRemoteFs::new(&[("/a", b"\xef\xbb\xbfx"), ("/big", &vec![b'a'; MAX_TEXT as usize + 1]), ("/link", b"x")]);
        fs.st.borrow_mut().links.insert("/link".into(), false);
        assert_eq!(open_remote(&*fs, "/a", &|| {}).await.unwrap()["enc"], "utf-8-bom");
        for p in ["/big", "/link", "/none"] {
            assert!(open_remote(&*fs, p, &|| panic!("내용을 받지 않는다")).await.is_err(), "{p}");
        }
    });
}
