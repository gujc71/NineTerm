//! [비교]: 같음 판정, 인코딩 보존, 큰 파일은 받지 않음.

use std::cell::Cell;

use super::*;
use crate::testing::{run, FakeRemoteFs};

const GA: &[u8] = b"\xb0\xa1"; // EUC-KR '가'

#[test]
fn sameness_ignores_only_format() {
    use Sameness::*;
    let euc = [b"a=", GA, b"\n"].concat();
    for (a, b, want) in [
        (&b"a\nb\n"[..], &b"a\nb\n"[..], Same),
        (b"a\nb\n", b"a\r\nb", Format),
        (b"\xef\xbb\xbfa\n", b"a\n", Format),
        ("a=가\n".as_bytes(), &euc, Format),
        (b"a\n\n", b"a\n", Diff),
        (b"a \n", b"a\n", Diff),
        (b"\0a\n", b"\0a\r\n", Diff),
        (b"", b"", Same),
    ] {
        assert_eq!(sameness(a, b, &Rules::default()), want, "{a:?} {b:?}");
    }
}

#[test]
fn encoding_is_kept_or_refused() {
    let euc = [b"a=", GA, b"\r\nb"].concat();
    let t = Text::parse(&euc).unwrap();
    assert_eq!((t.enc, t.lines()), (Enc::EucKr, vec![("a=가", 2), ("b", 0)]));
    assert_eq!(t.enc.encode(&t.text).unwrap(), euc);
    assert!(Enc::EucKr.encode("😀").is_err());
    assert_eq!(Enc::Utf8Bom.encode("a").unwrap(), b"\xef\xbb\xbfa");
    assert_eq!(Enc::parse("latin1"), None);
}

#[test]
fn view_reports_ranges_and_locks_links() {
    let v = view(b"a\nb\nc\n", b"a\nX\nc\nd\n", false, &Rules::default()).unwrap();
    assert_eq!((&v["status"], &v["locked"], &v["remote"]["eols"]), (&json!("diff"), &json!(""), &json!("1111")));
    let ops = v["ops"].as_array().unwrap();
    assert_eq!(ops[0], json!([0, 1, 0, 1, 1]));
    assert_eq!(ops.last().unwrap(), &json!([3, 3, 3, 4, 0]));
    assert_ne!(view(b"a", b"b", true, &Rules::default()).unwrap()["locked"], "");
    assert!(view(b"\0", b"b", false, &Rules::default()).is_err());
}

#[test]
fn large_files_are_read_only_when_sizes_match() {
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("big");
        let big = vec![b'a'; MAX_TEXT as usize + 8];
        fs::write(&p, &big).unwrap();
        let mut other = big.clone();
        other[9] = b'b';
        let fs = FakeRemoteFs::new(&[("/srv/same", &big), ("/srv/diff", &other), ("/srv/short", b"a")]);
        fs.st.borrow_mut().links.insert("/srv/dir".into(), true);
        let reads = Cell::new(0);
        let on = || reads.set(reads.get() + 1);
        let (l, no) = (p.to_str().unwrap(), Rules::default());
        assert_eq!(check(&*fs, l, "/srv/short", u64::MAX, &no, &on).await.unwrap().0, Sameness::Diff);
        assert!(check(&*fs, l, "/srv/same", MAX_TEXT, &no, &on).await.is_err(), "상한을 넘으면 받지 않는다");
        assert_eq!(reads.get(), 0);
        assert_eq!(check(&*fs, l, "/srv/same", u64::MAX, &no, &on).await.unwrap().0, Sameness::Same);
        assert_eq!(check(&*fs, l, "/srv/diff", u64::MAX, &no, &on).await.unwrap().0, Sameness::Diff);
        assert_eq!(reads.get(), 2);
        assert!(open(&*fs, l, "/srv/same", &no, &on).await.is_err());
        for bad in ["/srv/none", "/srv/dir", "srv/same", "/srv/../etc/x"] {
            assert!(check(&*fs, l, bad, u64::MAX, &no, &on).await.is_err(), "{bad}");
        }
        assert!(check(&*fs, "big", "/srv/same", u64::MAX, &no, &on).await.is_err());
        assert_eq!(reads.get(), 2);
    });
}

fn rules(v: Value) -> Rules {
    Rules::parse(&v).unwrap()
}

#[test]
fn ignored_differences_are_reported_separately() {
    use Sameness::*;
    for (r, a, b, want) in [
        (json!({"ws": 1}), "a  b \n", "a b\n", Ignored),
        (json!({"ws": 1}), " a\n", "a\n", Diff),
        (json!({"ws": 2}), " a b\n", "ab\n", Ignored),
        (json!({"case": true}), "Port\n", "port\n", Ignored),
        (json!({"blank": true}), "a\n\n\nb\n", "\na\nb\n", Ignored),
        (json!({"skip": "#.*$"}), "a#1\n", "a#2\n", Ignored),
        (json!({"skip": "#.*$"}), "a\n#x\n", "a\n", Ignored),
        (json!({"skip": "#.*$"}), "a\n\n", "a\n", Diff),
        (json!({"skip": "#.*$", "blank": true}), "a\n #x\n", "a\n", Ignored),
        (json!({"ws": 2, "case": true, "blank": true}), "a\n", "b\n", Diff),
        (json!({"ws": 2}), "a\n", "a\r\n", Format),
    ] {
        assert_eq!(sameness(a.as_bytes(), b.as_bytes(), &rules(r.clone())), want, "{r} {a:?} {b:?}");
    }
    for bad in [json!({"skip": "("}), json!({"skip": "a".repeat(501)}), json!({"sync": [[1, "x"]]}), json!({"sync": [[2, 2], [1, 3]]}), json!({"sync": [[1, 2], [2, 2]]})] {
        assert!(Rules::parse(&bad).is_err(), "{bad}");
    }
}

/// 어떤 규칙이든 두 파일의 모든 줄이 차례대로 한 번씩 나와야 한다(빠지면 저장할 때 줄이 사라진다).
#[test]
fn ops_cover_every_line_once() {
    let texts = ["", "\n\nx\n", "x\n\n\n", "a\n\nB\n\nc\n", "\na\nb \n\n\nc\nd", "d\nc\n\nb\na\n", "\n\n\n"];
    let all = [json!({}), json!({"blank": true}), json!({"blank": true, "ws": 2, "case": true}), json!({"blank": true, "sync": [[0, 1], [1, 2]]}), json!({"sync": [[2, 0], [90, 91]]}), json!({"skip": "[bB].*"})];
    for (r, i) in all.iter().flat_map(|r| (0..texts.len().pow(2)).map(move |i| (r, i))) {
        let (a, b) = (texts[i / texts.len()], texts[i % texts.len()]);
        let v = view(a.as_bytes(), b.as_bytes(), false, &rules(r.clone())).unwrap();
        let (mut x, mut y) = (0, 0);
        for o in v["ops"].as_array().unwrap() {
            let n: Vec<u64> = o.as_array().unwrap().iter().map(|n| n.as_u64().unwrap()).collect();
            assert_eq!((n[0], n[2]), (x, y), "{r} {a:?} {b:?} {o}");
            assert!(n[4] != EQUAL as u64 || n[1] - n[0] == n[3] - n[2]);
            (x, y) = (n[1], n[3]);
            // 사용자가 억지로 맞춘 줄이 있으면 무시할 차이만 있어도 바뀐 구간이 생길 수 있다
            if v["status"] == "ignored" && r.get("sync").is_none() {
                assert!([EQUAL as u64, SKIPPED as u64].contains(&n[4]), "무시한 차이만 있으면 바꿀 줄이 없다: {r} {a:?} {b:?} {o}");
            }
        }
        assert_eq!((x as usize, y as usize), (v["local"]["lines"].as_array().unwrap().len(), v["remote"]["lines"].as_array().unwrap().len()));
    }
}

#[test]
fn user_aligned_lines_are_kept_together() {
    let v = view(b"a\nb\nc\n", b"x\ny\nb2\nc\n", false, &rules(json!({"sync": [[1, 2]]}))).unwrap();
    assert_eq!(v["ops"], json!([[0, 1, 0, 2, CHANGED], [1, 2, 2, 3, PAIRED], [2, 3, 3, 4, EQUAL]]));
}
