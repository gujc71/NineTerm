//! 분석: 줄 번호가 원문과 일치, query_table 차단(다른 파일, 외부 접속, 설정 변경, 쓰기), 느린 정규식 시간 제한,
//! 집계 결과만 보내기에서 원문 제외.

use std::fs;
use std::path::PathBuf;

use super::*;
use crate::testing::run_real;

/// 다른 테스트가 띄우는 자식 프로세스의 입구. 환경 변수가 없으면 아무 일도 하지 않는다.
#[test]
fn child_entry() {
    if std::env::var_os("NINETERM_TEST_WORKER").is_some() {
        child_main();
    }
}

fn applog() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let mut t = String::new();
    for i in 1..=300 {
        let hour = 9 + i / 100; // 1~99: 09시, 100~199: 10시, 200~299: 11시, 300: 12시
        let err = hour == 10 && i % 2 == 0;
        let lvl = if err { "ERROR" } else if i % 25 == 0 { "WARN" } else { "INFO" };
        let msg = if err { format!("db timeout after {i}ms on 10.0.0.{}", i % 5) } else { format!("request {i} ok") };
        t += &format!("2026-12-22 {hour:02}:{:02}:00 {lvl} {msg}\n", i % 60);
        if i == 150 {
            t += "  at com.example.Db.query(Db.java:42)\n"; // 시각 없는 줄
        }
    }
    let p = d.path().join("app.log");
    fs::write(&p, t).unwrap();
    (d, p)
}

fn line_of(p: &Path, text: &str) -> (usize, String) {
    let t = fs::read_to_string(p).unwrap();
    let r = t.lines().enumerate().find(|(_, l)| l.contains(text)).map(|(i, l)| (i + 1, l.to_string()));
    r.unwrap()
}

fn job(kind: &str, p: &Path, extra: Value) -> Result<Value, String> {
    let mut a = json!({"path": p, "name": p.file_name().unwrap().to_str().unwrap()});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    run_job(kind, &a)
}

#[test]
fn search_line_numbers_match_source() {
    let (_d, p) = applog();
    let r = job("search", &p, json!({"pattern": "request 151 ok", "context": 1})).unwrap();
    let (n, src) = line_of(&p, "request 151 ok");
    let m = &r["matches"][0];
    assert_eq!((&r["totalMatches"], &m["line"], &m["text"]), (&json!(1), &json!(n), &json!(src)));
    assert_eq!((&m["before"][0]["line"], &m["after"][0]["line"]), (&json!(n - 1), &json!(n + 1)));
    let r = job("search", &p, json!({"pattern": r"timeout after \d+ms", "regex": true, "max_results": 3})).unwrap();
    assert_eq!((&r["totalMatches"], &r["shown"], &r["truncated"]), (&json!(50), &json!(3), &json!(true)));
    let r = job("search", &p, json!({"pattern": "DB TIMEOUT", "ignore_case": true})).unwrap();
    assert_eq!(r["totalMatches"], 50);
}

#[test]
fn summarize_finds_spike_and_reports_assumptions() {
    let (_d, p) = applog();
    let r = job("summarize", &p, json!({"top": 3})).unwrap();
    assert_eq!((&r["peakErrors"]["bucket"], &r["peakErrors"]["errors"]), (&json!("2026-12-22 10:00"), &json!(50)));
    assert!(r["unparsedLines"] == 1 && r["unparsedNote"].as_str().unwrap().contains("시각을 찾지 못한"));
    assert!(r["timeFormats"][0]["format"].as_str().unwrap().contains("시간대 표기 없음"));
    let top = &r["topErrorMessages"][0];
    assert_eq!((&top["count"], &top["message"]), (&json!(50), &json!("db timeout after <n>ms on <ip>")));
    assert_eq!(top["firstLine"], line_of(&p, "db timeout after 100ms").0);
    let r = job("summarize", &p, json!({"since": "2026-12-22 11", "bucket": "hour"})).unwrap();
    assert_eq!((r["series"].as_array().unwrap().len(), &r["filteredOut"]), (2, &json!(199)));
    let r = job("summarize", &p, json!({"include_messages": false})).unwrap();
    assert!(r.get("topMessages").is_none() && !r.to_string().contains("db timeout"));
}

#[test]
fn syslog_and_apache_formats() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("messages");
    fs::write(&p, "Dec 22 10:00:01 host sshd[1]: error: auth failed\nDec 22 10:05:01 host cron[2]: ok\n").unwrap();
    let r = job("summarize", &p, json!({})).unwrap();
    assert!(r["timeFormats"][0]["format"].as_str().unwrap().contains("연도") && r["levels"]["ERROR"] == 1);
    fs::write(&p, "1.2.3.4 - - [22/Dec/2026:10:00:01 +0900] \"GET /a HTTP/1.1\" 503 12\n").unwrap();
    let r = job("summarize", &p, json!({"bucket": "day"})).unwrap();
    assert_eq!((&r["httpStatus"]["5xx"], &r["levels"]["ERROR"], &r["series"][0]["bucket"]), (&json!(1), &json!(1), &json!("2026-12-22")));
}

#[test]
fn file_info_and_encodings() {
    let (d, p) = applog();
    let r = job("file_info", &p, json!({})).unwrap();
    assert_eq!((&r["lines"], &r["kind"], &r["head"][0]["line"]), (&json!(301), &json!("log"), &json!(1)));
    let r = job("file_info", &p, json!({"include_head": false})).unwrap();
    assert!(r.get("head").is_none() && !r.to_string().contains("request"));
    let k = d.path().join("kr.log");
    let text = "2026-12-22 10:00:00 ERROR 디스크 부족\n둘째 줄\n";
    let utf16: Vec<u8> = [0xfeffu16].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    for (data, enc) in [
        (encoding_rs::EUC_KR.encode(text).0.to_vec(), "CP949"), (utf16, "UTF-16"), (text.as_bytes().to_vec(), "UTF-8"),
        ([b"\xef\xbb\xbf", text.as_bytes()].concat(), "BOM"),
    ] {
        fs::write(&k, data).unwrap();
        let r = job("search", &k, json!({"pattern": "^(2026.*디스크|둘째)", "regex": true})).unwrap();
        assert!(r["totalMatches"] == 2 && r["lines"] == 2 && r["encoding"].as_str().unwrap().contains(enc), "{r}");
    }
    fs::write(&k, b"\x00\x01\x02").unwrap();
    assert!(job("search", &k, json!({"pattern": "x"})).is_err());
    assert_eq!(job("file_info", &k, json!({})).unwrap()["kind"], "binary");
}

#[test]
fn compare_shows_line_numbers() {
    let d = tempfile::tempdir().unwrap();
    let (a, b) = (d.path().join("a.conf"), d.path().join("b.conf"));
    fs::write(&a, "x=1\ny=2\nz=3\n").unwrap();
    fs::write(&b, "x=1\ny=20\nz=3\n").unwrap();
    let r = compare::compare((&a, "a.conf"), (&b, "b.conf"), 0).unwrap();
    assert_eq!((&r["added"], &r["removed"]), (&json!(1), &json!(1)));
    assert!(r["diff"].as_array().unwrap().contains(&json!("@@ -2 +2 @@")));
}

#[test]
fn view_and_read_ranges() {
    let (_d, p) = applog();
    let r = logs::view_lines(&p, 5, 2).unwrap();
    let got: Vec<u64> = r["rows"].as_array().unwrap().iter().map(|x| x["line"].as_u64().unwrap()).collect();
    assert_eq!(got, [3, 4, 5, 6, 7]);
    let r = logs::read_range(&p, 300, 1, 9999).unwrap();
    assert!(r.rows[0].0 == 300 && r.more);
}

// ---------------------------------------------------------------- query_table

fn csv() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("req.csv");
    let rows: Vec<String> =
        (0..40).map(|i| format!("2026-12-22 10:{i:02}:00,{},/api/{i}", if i % 4 == 0 { 500 } else { 200 })).collect();
    fs::write(&p, format!("ts,status,path\n{}\n", rows.join("\n"))).unwrap();
    fs::write(d.path().join("other.csv"), "secret\ntop-secret-value\n").unwrap();
    (d, p)
}

fn q(p: &Path, sql: &str, extra: Value) -> Result<Value, String> {
    let mut a = extra;
    a["sql"] = json!(sql);
    job("query", p, a)
}

#[test]
fn query_aggregates_with_line_numbers() {
    let (_d, p) = csv();
    let sql = "SELECT status, count(*) AS n, min(_line) AS first FROM t GROUP BY status ORDER BY status;";
    let r = q(&p, sql, json!({})).unwrap();
    assert_eq!((&r["rows"], &r["columns"]), (&json!([[200, 30, 3], [500, 10, 2]]), &json!(["status", "n", "first"])));
    assert_eq!(r["tableColumns"][2], json!({"name": "status", "type": "INTEGER"}));
    let r = q(&p, "SELECT min(ts), sum(status), avg(status), date(min(ts)), NULL, 1.5 FROM t", json!({})).unwrap();
    assert_eq!(r["rows"], json!([["2026-12-22 10:00:00", 11000, 275.0, "2026-12-22", null, 1.5]]));
    let r = q(&p, "WITH x AS (SELECT * FROM T) SELECT count(*) FROM x -- 끝", json!({})).unwrap();
    assert_eq!(r["rows"], json!([[40]]));
    let r = q(&p, "SELECT * FROM t", json!({"max_rows": 5})).unwrap();
    assert!(r["shown"] == 5 && r["truncated"] == true && r["tableRows"] == 40);
}

#[test]
fn query_extra_functions() {
    let (_d, p) = csv();
    let sql = "SELECT median(_line), percentile(_line, 0), percentile(_line, 100), percentile(_line, 95), round(stddev(_line), 3), \
               median(path), log_time('[22/Dec/2026:10:00:00 +0900]'), log_time('2026/12/22 10:00:00'), log_time('x') FROM t";
    let r = q(&p, sql, json!({})).unwrap();
    assert_eq!(r["rows"], json!([[21.5, 2.0, 41.0, 39.05, 11.69, null, "2026-12-22 10:00:00", "2026-12-22 10:00:00", null]]));
    assert!(q(&p, "SELECT percentile(_line, 101) FROM t", json!({})).is_err());
    assert_eq!(q(&p, "SELECT median(_line) FROM t WHERE 0", json!({})).unwrap()["rows"], json!([[null]]));
}

#[test]
fn query_blocks_other_files_network_settings_writes() {
    let (d, p) = csv();
    let path = |n: &str| d.path().join(n).to_str().unwrap().replace('\\', "/");
    for sql in [
        "SELECT * FROM read_csv('{other}')", "SELECT readfile('{other}')", "SELECT * FROM '{other}'", "SELECT writefile('{out}', 'x')",
        "COPY t TO '{out}'", "ATTACH '{out}' AS x", "DETACH main", "INSERT INTO t VALUES (1, 'x', 1, 'y')",
        "INSERT INTO t VALUES (1, 'x', 1, 'y') RETURNING *", "UPDATE t SET status = 1 RETURNING status", "DELETE FROM t",
        "WITH x AS (SELECT 1) DELETE FROM t RETURNING *", "CREATE TABLE z AS SELECT 1", "CREATE TEMP TABLE z AS SELECT 1",
        "CREATE VIRTUAL TABLE z USING fts5(a)", "PRAGMA journal_mode = DELETE", "PRAGMA database_list", "PRAGMA temp_store_directory = '{out}'",
        "SELECT * FROM pragma_database_list", "SELECT count(*) FROM pragma_database_list", "SELECT sql FROM sqlite_master",
        "SELECT * FROM dbstat", "SELECT load_extension('{other}')", "SELECT fts3_tokenizer('simple')",
        "VACUUM", "VACUUM INTO '{out}'", "BEGIN", "COMMIT", "SAVEPOINT a", "ANALYZE", "REINDEX",
        "SELECT 1; SELECT 2", "SELECT 1; VACUUM INTO '{out}'", "SELECT 1; ATTACH '{out}' AS x", "", ";", "-- x", "SELEC 1", "DROP TABLE t",
        "EXPLAIN SELECT 1", "EXPLAIN QUERY PLAN SELECT * FROM t", "SELECT getenv('PATH')", "SELECT \"없는열\" FROM t",
    ] {
        let sql = sql.replace("{other}", &path("other.csv")).replace("{out}", &path("out.csv"));
        let r = q(&p, &sql, json!({}));
        assert!(r.is_err(), "{sql}: {r:?}");
    }
    let mut files: Vec<_> = fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    files.sort();
    assert_eq!(files, ["other.csv", "req.csv"]);
    let e = q(&p, "ATTACH 'x' AS x", json!({})).unwrap_err();
    assert!(e.contains("SELECT 한 문장만"), "{e}");
}

/// 파일 내용을 주고 SQL 하나를 실행한다.
fn table(name: &str, data: &[u8], sql: &str) -> Result<Value, String> {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join(name), data).unwrap();
    q(&d.path().join(name), sql, json!({}))
}

#[test]
fn query_csv_shapes() {
    // 따옴표 안의 구분자·줄바꿈·따옴표, 빈 줄, CRLF. 줄 번호는 행이 시작한 줄이다
    let r = table("a.csv", b"name,memo\r\n\r\na,\"x, \"\"y\"\"\r\nz\"\r\nb,\r\n", "SELECT * FROM t").unwrap();
    assert_eq!(r["rows"], json!([[3, "a", "x, \"y\"\nz"], [5, "b", null]]));
    // 앞에 0이 붙은 코드와 아주 큰 번호는 글자로 둔다. 섞인 열도 글자다
    let r = table("a.csv", b"code,big,mix,f\n007,12345678901234567890,1,1.5\n010,1,x,-2\n", "SELECT code, big, mix, f FROM t").unwrap();
    assert_eq!(r["rows"], json!([["007", "12345678901234567890", "1", 1.5], ["010", "1", "x", -2.0]]));
    // 구분자 알아내기, 겹치는 이름, 빈 이름
    let r = table("a.csv", b"Id;id;;_line\n1;2;3;4\n", "SELECT * FROM t").unwrap();
    assert_eq!((&r["columns"], &r["rows"]), (&json!(["_line", "Id", "id_2", "column2", "_line_2"]), &json!([[2, 1, 2, 3, 4]])));
    let r = table("a.tsv", b"a,b\tc\n1\t2\n", "SELECT * FROM t").unwrap();
    assert_eq!(r["columns"], json!(["_line", "a,b", "c"]));
    // 머리글이 없는 파일(PostgreSQL CSV 로그 등)
    let r = table("pg.csv", b"2026-12-22 10:00:00.123 KST,app,1\n2026-12-22 10:00:01 KST,app,2\n", "SELECT _line, column1, column2 FROM t").unwrap();
    assert_eq!(r["rows"], json!([[1, "app", 1], [2, "app", 2]]));
    assert!(r["lineNote"].as_str().unwrap().contains("머리글이 없는"));
    // 칸 수가 다른 행을 알린다
    let r = table("a.csv", b"a,b\n1,2\n3\n4,5,6\n", "SELECT * FROM t").unwrap();
    assert_eq!((&r["rows"], &r["badRows"]), (&json!([[2, 1, 2], [3, 3, null], [4, 4, 5]]), &json!(2)));
    assert!(r["lineNote"].as_str().unwrap().contains("2개(처음: 3)"));
    // CP949
    let (euc, ..) = encoding_rs::EUC_KR.encode("이름,수\n가나다,3\n");
    assert_eq!(table("k.csv", &euc, "SELECT 이름, 수 FROM t").unwrap()["rows"], json!([["가나다", 3]]));
    let e = table("a.csv", b"a,b\n1,\"2\n3,4\n", "SELECT 1").unwrap_err();
    assert!(e.contains("2번째 줄"), "{e}");
    assert!(table("a.csv", b"", "SELECT 1").is_err() && table("a.csv", b"\0\0\0\0", "SELECT 1").is_err());
}

#[test]
fn query_json_lines() {
    let lines = b"{\"level\":\"error\",\"ms\":5}\n{\"level\":\"info\",\"ms\":1}\n\n{\"level\":\"error\",\"ms\":9,\"new\":{\"a\":[1,2]},\"ok\":true}\n";
    let sql = "SELECT level, max(ms), max(_line), max(new ->> '$.a[1]'), max(ok) FROM t GROUP BY level ORDER BY 1";
    let want = json!([["error", 9, 4, 2, 1], ["info", 1, 2, null, null]]);
    // 확장자가 아니라 내용으로 알아낸다(Docker의 …-json.log)
    for name in ["ev.jsonl", "abc-json.log", "ev.json"] {
        assert_eq!(table(name, lines, sql).unwrap()["rows"], want, "{name}");
    }
    let r = table("a.jsonl", b"{\"a\":1}\n{\"a\":\nx\n{\"A\":2.5}\n", "SELECT * FROM t").unwrap();
    assert_eq!((&r["columns"], &r["badRows"]), (&json!(["_line", "a", "A_2"]), &json!(2)));
    // 배열, 여러 줄에 걸친 JSON은 순번을 붙인다
    let r = table("a.json", b"[\n {\"a\": 1},\n {\"a\": 2}\n]\n", "SELECT * FROM t").unwrap();
    assert_eq!(r["rows"], json!([[1, 1], [2, 2]]));
    assert!(r["lineNote"].as_str().unwrap().contains("순번"));
    let r = table("a.json", b"{\"a\":[1,2,3]}", "SELECT sum(j.value) FROM t, json_each(t.a) j").unwrap();
    assert_eq!(r["rows"], json!([[6]]));
    assert!(table("a.json", b"[1, 2]", "SELECT 1").is_err() && table("a.json", b"{broken", "SELECT 1").is_err());
}

// ---------------------------------------------------------------- 별도 프로세스, 시간 제한

#[test]
fn worker_process_returns_limits_and_times_out() {
    run_real(async {
        let (d, p) = applog();
        let args = |pat: &str, rx: bool| json!({"path": p, "name": "app.log", "pattern": pat, "regex": rx, "context": 5});
        let r = run("search", args("request 5 ok", false), 60.0, DEFAULT_MAX_RESULT).await.unwrap();
        assert_eq!(r["totalMatches"], 1);
        let e = run("search", args("(", true), 60.0, DEFAULT_MAX_RESULT).await.unwrap_err().to_string();
        assert!(e.contains("정규식"), "{e}");
        let e = run("search", args("", false), 60.0, 1000).await.unwrap_err().to_string();
        assert!(e.contains("너무 큽니다"), "{e}");
        // 줄마다 되짚기 상한 가까이 계산하는 느린 정규식
        let evil = d.path().join("evil.log");
        fs::write(&evil, format!("{}!\n", "a".repeat(14)).repeat(200_000)).unwrap();
        let t = std::time::Instant::now();
        let a = json!({"path": evil, "name": "evil.log", "pattern": r"^(?=(a+))(a|a)+\1$", "regex": true});
        let e = run("search", a, 2.0, DEFAULT_MAX_RESULT).await.unwrap_err();
        assert!(matches!(e, AnalysisError::Timeout(_)), "{e}");
        assert!(t.elapsed().as_secs() < 10);
    });
}
