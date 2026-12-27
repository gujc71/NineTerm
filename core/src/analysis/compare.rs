//! 두 파일 비교(worker.rs가 별도 프로세스에서 실행).

use std::ops::ControlFlow;
use std::path::Path;

use serde_json::{json, Value};

use crate::lang::tr;
use super::logs::{detect_encoding, each_line, io_err, AResult, Enc};
use crate::files::diff;
use crate::util::head;

const MAX_COMPARE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_LINE_CHARS: usize = 500;
const MAX_LINES: usize = 400;

pub fn compare(a: (&Path, &str), b: (&Path, &str), context: usize) -> AResult<Value> {
    let mut texts: Vec<Vec<String>> = Vec::new();
    for (p, n) in [a, b] {
        if std::fs::metadata(p).map_err(io_err)?.len() > MAX_COMPARE_BYTES {
            return Err(trf!(
                "{n} 파일이 커서 비교하지 않습니다(상한 {}MB). search_file이나 summarize_log로 필요한 부분을 보세요.", "{n} is too large to compare (limit {}MB). Use search_file or summarize_log to look at the part you need.",
                MAX_COMPARE_BYTES / 1024 / 1024
            ));
        }
        let enc = detect_encoding(p)?;
        if enc == Enc::Binary {
            return Err(tr("바이너리 파일은 비교할 수 없습니다.", "Binary files cannot be compared.").into());
        }
        let mut v = Vec::new();
        each_line(p, enc, |_, t| {
            v.push(head(t, MAX_LINE_CHARS).to_string());
            ControlFlow::Continue(())
        })?;
        texts.push(v);
    }
    let refs = |i: usize| texts[i].iter().map(String::as_str).collect::<Vec<_>>();
    let d = diff::unified(&refs(0), &refs(1), a.1, b.1, context);
    let count = |c: char, h: &str| d.iter().filter(|l| l.starts_with(c) && !l.starts_with(h)).count();
    Ok(json!({
        "fileA": a.1, "fileB": b.1, "linesA": texts[0].len(), "linesB": texts[1].len(),
        "added": count('+', "+++"), "removed": count('-', "---"), "same": d.is_empty(),
        "diff": &d[..d.len().min(MAX_LINES)], "truncated": d.len() > MAX_LINES,
        "note": tr("@@ -a,b +c,d @@ 는 각 파일의 시작 줄 번호와 줄 수입니다.", "@@ -a,b +c,d @@ gives the starting line number and line count in each file."),
    }))
}
