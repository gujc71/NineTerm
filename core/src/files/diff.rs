//! 변경 내용(diff) 만들기: 승인 화면, 파일 비교, AI의 로컬 파일 수정 표시에 쓴다.

use similar::{capture_diff_slices, group_diff_ops, Algorithm, DiffOp, DiffTag};

/// 줄 단위로 나눈다(\r\n, \r과 그 밖의 줄 구분 문자 포함. 구분 문자는 뺀다).
pub fn split_lines(s: &str) -> Vec<&str> {
    const SEPS: [char; 9] =
        ['\n', '\r', '\u{b}', '\u{c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}'];
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        match rest.find(|c| SEPS.contains(&c) || c == '\u{2029}') {
            None => {
                out.push(rest);
                break;
            }
            Some(i) => {
                out.push(&rest[..i]);
                let sep = rest[i..].chars().next().unwrap();
                let n = if rest[i..].starts_with("\r\n") { 2 } else { sep.len_utf8() };
                rest = &rest[i + n..];
            }
        }
    }
    out
}

fn range(start: usize, len: usize) -> String {
    match len {
        1 => format!("{}", start + 1),
        0 => format!("{start},0"),
        _ => format!("{},{len}", start + 1),
    }
}

/// 통합(unified) 형식의 diff 줄들. 같으면 빈 목록.
pub fn unified(a: &[&str], b: &[&str], from: &str, to: &str, context: usize) -> Vec<String> {
    let ops: Vec<DiffOp> = capture_diff_slices(Algorithm::Myers, a, b);
    if ops.iter().all(|o| o.tag() == DiffTag::Equal) {
        return Vec::new();
    }
    let mut out = vec![format!("--- {from}"), format!("+++ {to}")];
    for group in group_diff_ops(ops, context) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else { continue };
        let (o, n) = (first.old_range().start, first.new_range().start);
        out.push(format!(
            "@@ -{} +{} @@",
            range(o, last.old_range().end - o),
            range(n, last.new_range().end - n)
        ));
        for op in &group {
            if op.tag() == DiffTag::Equal {
                out.extend(a[op.old_range()].iter().map(|l| format!(" {l}")));
                continue;
            }
            out.extend(a[op.old_range()].iter().map(|l| format!("-{l}")));
            out.extend(b[op.new_range()].iter().map(|l| format!("+{l}")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_format() {
        let a = split_lines("a\nb\r\nc\nd\ne\nf\ng\nh\n");
        let b = split_lines("a\nb\nC\nd\ne\nf\ng\nh");
        assert_eq!(a.len(), 8);
        assert_eq!(
            unified(&a, &b, "x", "y", 3),
            ["--- x", "+++ y", "@@ -1,6 +1,6 @@", " a", " b", "-c", "+C", " d", " e", " f"]
        );
        assert!(unified(&a, &a, "x", "y", 3).is_empty());
        assert_eq!(unified(&[], &["n"], "x", "y", 3)[2], "@@ -0,0 +1 @@");
    }
}
