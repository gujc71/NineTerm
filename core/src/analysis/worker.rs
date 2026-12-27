//! 분석을 별도 프로세스에서 실행한다(시간 제한, 결과 크기 제한).
//!
//! - 느린 정규식이나 큰 파일이 앱(코어 스레드, 화면)을 멈추지 못하게 한다. 시간이 넘으면 프로세스를 끝낸다.
//! - 사용자가 끼어들어 작업이 취소되면(future가 버려지면) 프로세스도 끝낸다.
//! - 자식 프로세스는 부모가 검사를 마친 절대 경로만 받는다(파일 검사는 부모가 한다).
//!
//! 자식은 앱 자신을 `--analysis-worker`로 다시 띄운 것이다. 요청과 결과는 표준 입출력의 JSON으로 주고받는다.

use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::lang::tr;
use super::{compare, logs, tables};
use crate::util::{clen, head};

pub const WORKER_ARG: &str = "--analysis-worker";
/// 분석 프로세스에 화면 언어를 넘기는 환경 변수
const LANG_ENV: &str = "NINETERM_LANG";
pub const DEFAULT_MAX_RESULT: usize = 2 * 1024 * 1024;
/// 결과의 시작과 끝 표시. 다른 출력이 섞여도 결과만 골라낸다
const START: u8 = 2;
const END: u8 = 3;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 사용자와 AI에게 보여 줄 수 있는 분석 실패.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalysisError {
    Timeout(String),
    Failed(String),
}

impl std::fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnalysisError::Timeout(s) | AnalysisError::Failed(s) => f.write_str(s),
        }
    }
}

fn run_job(kind: &str, a: &Value) -> Result<Value, String> {
    let s = |k: &str| a[k].as_str().unwrap_or("");
    let n = |k: &str, d: u64| a[k].as_u64().unwrap_or(d) as usize;
    let on = |k: &str, d: bool| a[k].as_bool().unwrap_or(d);
    let (path, name) = (Path::new(s("path")), s("name"));
    match kind {
        "file_info" => logs::file_info(path, name, on("include_head", true)),
        "search" => {
            let q = logs::Search {
                pattern: s("pattern"),
                regex: on("regex", false),
                ignore_case: on("ignore_case", false),
                context: n("context", 0),
                max_results: n("max_results", 50),
            };
            logs::search(path, name, &q)
        }
        "summarize" => {
            let q = logs::Summarize {
                bucket: a["bucket"].as_str().unwrap_or("hour"),
                top: n("top", 10),
                include_messages: on("include_messages", true),
                since: s("since"),
                until: s("until"),
            };
            logs::summarize(path, name, &q)
        }
        "query" => tables::query(path, name, s("sql"), n("max_rows", 100)),
        "compare" => {
            let (pa, pb) = (Path::new(s("path_a")), Path::new(s("path_b")));
            compare::compare((pa, s("name_a")), (pb, s("name_b")), n("context", 3))
        }
        _ => Err(tr("알 수 없는 분석입니다.", "Unknown analysis.").into()),
    }
}

/// 자식 프로세스의 본체. main이 `--analysis-worker` 인자를 보면 창을 띄우지 않고 이것만 부른다.
pub fn child_main() {
    crate::lang::init(&std::env::var(LANG_ENV).unwrap_or_default());
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let req: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let max = req["max_result"].as_u64().unwrap_or(DEFAULT_MAX_RESULT as u64) as usize;
    let res = std::panic::catch_unwind(|| run_job(req["kind"].as_str().unwrap_or(""), &req["args"]))
        .unwrap_or_else(|_| Err(tr("분석 중 오류가 났습니다.", "An error occurred during analysis.").into()));
    let fail = |e: &str| json!({"ok": false, "error": head(e, 500)}).to_string();
    let mut data = match res {
        Ok(r) => json!({"ok": true, "result": r}).to_string(),
        Err(e) => fail(&e),
    };
    if clen(&data) > max {
        data = fail(tr("결과가 너무 큽니다. 개수를 줄이거나 조건을 좁히세요.", "The result is too large. Lower the count or narrow the conditions."));
    }
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(&[&[START], data.as_bytes(), &[END]].concat());
    let _ = out.flush();
}

#[cfg(not(test))]
fn child_command() -> std::io::Result<tokio::process::Command> {
    let mut c = tokio::process::Command::new(std::env::current_exe()?);
    c.arg(WORKER_ARG).env(LANG_ENV, crate::lang::code());
    Ok(c)
}

/// 테스트에서는 테스트 실행 파일의 child_entry를 자식으로 쓴다.
#[cfg(test)]
fn child_command() -> std::io::Result<tokio::process::Command> {
    let mut c = tokio::process::Command::new(std::env::current_exe()?);
    c.args(["--exact", "analysis::worker::tests::child_entry", "--nocapture"]).env("NINETERM_TEST_WORKER", "1").env(LANG_ENV, "ko");
    Ok(c)
}

/// 분석 작업을 자식 프로세스에서 실행하고 결과를 돌려준다.
pub async fn run(kind: &str, args: Value, timeout: f64, max_result: usize) -> Result<Value, AnalysisError> {
    let failed = |s: &str| AnalysisError::Failed(s.to_string());
    let mut child = child_command()
        .and_then(|mut c| {
            c.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .kill_on_drop(true)
                .spawn()
        })
        .map_err(|_| failed(tr("분석 프로세스를 시작하지 못했습니다.", "Could not start the analysis process.")))?;
    let req = json!({"kind": kind, "args": args, "max_result": max_result}).to_string();
    let (mut stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    let work = async {
        let _ = stdin.write_all(req.as_bytes()).await;
        drop(stdin);
        let mut buf = Vec::new();
        // 글자 수 상한의 4배(UTF-8 한 글자 최대 바이트)에 여유를 둔 만큼만 받는다
        let _ = stdout.take(max_result as u64 * 4 + 64 * 1024).read_to_end(&mut buf).await;
        buf
    };
    let r = tokio::time::timeout(Duration::from_secs_f64(timeout), work).await;
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    let buf = r.map_err(|_| {
        AnalysisError::Timeout(trf!(
            "분석이 {}초 안에 끝나지 않아 멈췄습니다. 조건을 좁히거나(정규식 단순화, 기간 줄이기) 설정에서 시간 제한을 늘리세요.", "The analysis was stopped because it did not finish within {} seconds. Narrow the conditions (simpler expression, shorter period) or raise the time limit in settings.",
            timeout as i64
        ))
    })?;
    let msg: Value = buf
        .iter()
        .position(|b| *b == START)
        .and_then(|i| buf[i + 1..].iter().position(|b| *b == END).map(|j| &buf[i + 1..i + 1 + j]))
        .and_then(|b| serde_json::from_slice(b).ok())
        .ok_or_else(|| failed(tr("분석 프로세스가 결과 없이 끝났습니다.", "The analysis process ended without a result.")))?;
    if msg["ok"] != true {
        return Err(failed(msg["error"].as_str().unwrap_or(tr("분석에 실패했습니다.", "The analysis failed."))));
    }
    Ok(msg["result"].clone())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
