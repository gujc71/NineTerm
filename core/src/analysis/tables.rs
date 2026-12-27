//! CSV, JSON 로그를 SQL로 집계(SQLite, worker.rs가 별도 프로세스에서 실행).
//!
//! 순서가 중요하다.
//! 1. 앱이 지정된 파일 하나만 읽어 임시 DB의 표 `t`로 넣는다. SQLite는 AI가 고른 파일을 열지 않는다.
//! 2. 권한 검사(authorizer)를 걸어 표 `t` 읽기와 함수 계산만 허용한다(쓰기, ATTACH, PRAGMA 등은 거부).
//! 3. AI의 SQL이 읽기만 하는 `SELECT` 한 문장인지 확인하고 실행한다.
//!
//! 표에는 원문 위치를 알 수 있도록 `_line`(파일 줄 번호) 열을 붙인다.
//! 임시 DB는 이름 없는 SQLite 임시 파일이라 메모리가 모자랄 때만 디스크를 쓰고, 프로세스가 끝나면 지워진다.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::Path;

use rusqlite::config::DbConfig;
use rusqlite::functions::{Aggregate, Context, FunctionFlags};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::{Value as Db, ValueRef};
use rusqlite::{params_from_iter, Connection, Error, ErrorCode};
use serde_json::{json, Map, Value};

use crate::lang::tr;
use super::logs::{detect_encoding, each_line, parse_time, AResult, Enc};
use crate::util::{clen, head};

const MAX_SQL_CHARS: usize = 4000;
const MAX_CELL_CHARS: usize = 300;
const MAX_COLUMNS: usize = 1000;
/// 따옴표를 닫지 않은 CSV가 파일 전체를 한 칸으로 삼키지 못하게 한다
const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;
/// 한 줄에 객체 하나가 아닌 JSON은 통째로 읽어야 하므로 크기를 제한한다
const MAX_JSON_DOC: u64 = 200 * 1024 * 1024;
const SNIFF_LINES: usize = 64;
fn only_select_msg() -> &'static str {
    tr("SELECT 한 문장만 쓸 수 있습니다(파일 쓰기, 설정 변경, 다른 DB 연결 금지).", "Only a single SELECT statement is allowed (no writing files, changing settings or attaching other databases).")
}

fn first_line(e: &Error) -> String {
    e.to_string().lines().next().unwrap_or("").to_string()
}

fn engine(e: Error) -> String {
    trf!("분석 엔진 오류: {}", "Analysis engine error: {}", first_line(&e))
}

fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

// ---------------------------------------------------------------- 열 이름

/// SQLite는 열 이름의 대소문자를 구분하지 않는다. 겹치면 `_2`처럼 번호를 붙인다.
struct Names(HashSet<String>);

impl Names {
    fn new() -> Self {
        Names(HashSet::from(["_line".to_string()]))
    }
    fn add(&mut self, raw: &str, i: usize) -> String {
        let clean = raw.trim().replace('\0', "");
        let base = if clean.is_empty() { format!("column{i}") } else { clean };
        let (mut name, mut n) = (base.clone(), 2);
        while !self.0.insert(name.to_lowercase()) {
            name = format!("{base}_{n}");
            n += 1;
        }
        name
    }
}

struct Loaded {
    /// (이름, 형식)
    columns: Vec<(String, &'static str)>,
    rows: u64,
    format: &'static str,
    note: String,
    /// 표로 읽지 못했거나 칸 수가 맞지 않은 줄
    bad: u64,
    first_bad: Option<u64>,
}

impl Loaded {
    fn new(format: &'static str, note: &str) -> Self {
        Loaded { columns: vec![], rows: 0, format, note: note.into(), bad: 0, first_bad: None }
    }
    fn bad_at(&mut self, line: u64) {
        self.bad += 1;
        self.first_bad.get_or_insert(line);
    }
}

// ---------------------------------------------------------------- CSV

/// 줄을 하나씩 받아 칸으로 나눈다. 따옴표 안의 줄바꿈이면 다음 줄까지 이어서 읽는다.
struct Splitter {
    delim: char,
    fields: Vec<String>,
    cur: String,
    quoted: bool,
    was_quoted: bool,
}

impl Splitter {
    fn new(delim: char) -> Self {
        Splitter { delim, fields: vec![], cur: String::new(), quoted: false, was_quoted: false }
    }

    /// 한 행이 끝났으면 true. 결과는 `fields`에 있다.
    fn feed(&mut self, line: &str) -> bool {
        let mut it = line.chars().peekable();
        while let Some(c) = it.next() {
            if self.quoted {
                if c != '"' {
                    self.cur.push(c);
                } else if it.next_if_eq(&'"').is_some() {
                    self.cur.push('"');
                } else {
                    self.quoted = false;
                }
            } else if c == '"' && self.cur.is_empty() && !self.was_quoted {
                (self.quoted, self.was_quoted) = (true, true);
            } else if c == self.delim {
                self.fields.push(std::mem::take(&mut self.cur));
                self.was_quoted = false;
            } else {
                self.cur.push(c);
            }
        }
        if self.quoted {
            self.cur.push('\n');
            return false;
        }
        self.fields.push(std::mem::take(&mut self.cur));
        self.was_quoted = false;
        true
    }
}

/// 행마다 (시작 줄 번호, 칸)으로 부른다. 빈 줄은 건너뛴다.
fn each_record(path: &Path, enc: Enc, delim: char, mut f: impl FnMut(u64, &[String]) -> AResult<()>) -> AResult<()> {
    let mut sp = Splitter::new(delim);
    let (mut start, mut res) = (0, Ok(()));
    each_line(path, enc, |n, line| {
        if !sp.quoted {
            if line.trim().is_empty() {
                return ControlFlow::Continue(());
            }
            start = n;
        }
        if sp.feed(line) {
            res = f(start, &sp.fields);
            sp.fields.clear();
        } else if sp.cur.len() > MAX_RECORD_BYTES {
            return ControlFlow::Break(());
        }
        if res.is_err() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    })?;
    if sp.quoted {
        return Err(trf!("파일을 표로 읽지 못했습니다: {start}번째 줄에서 연 따옴표가 닫히지 않았습니다.", "Could not read the file as a table: the quote opened at line {start} is not closed."));
    }
    res
}

fn first_lines(path: &Path, enc: Enc, max: usize) -> AResult<Vec<String>> {
    let mut out = Vec::new();
    each_line(path, enc, |_, l| {
        if !l.trim().is_empty() {
            out.push(l.to_string());
        }
        if out.len() >= max { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    })?;
    Ok(out)
}

/// 첫 줄과 칸 수가 같은 줄이 가장 많은 구분자를 고른다.
fn sniff_delim(sample: &[String]) -> char {
    let count = |d: char, l: &str| {
        let mut sp = Splitter::new(d);
        sp.feed(l);
        sp.fields.len()
    };
    let mut best = (',', (0, 0));
    for d in [',', '\t', ';', '|'] {
        let n = sample.first().map_or(0, |l| count(d, l));
        let score = (sample.iter().filter(|l| count(d, l) == n).count(), n);
        if n > 1 && score > best.1 {
            best = (d, score);
        }
    }
    best.0
}

/// 앞에 0이 붙은 값(`007`)과 너무 큰 수는 코드나 번호로 보고 글자로 둔다.
fn digits_ok(s: &str) -> bool {
    let d = s.strip_prefix('-').unwrap_or(s).as_bytes();
    d.first().is_some_and(u8::is_ascii_digit) && !(d[0] == b'0' && d.get(1).is_some_and(|c| *c != b'.'))
}

fn int(s: &str) -> Option<i64> {
    if digits_ok(s) { s.parse().ok() } else { None }
}

fn real(s: &str) -> Option<f64> {
    if !digits_ok(s) || !s.contains(['.', 'e', 'E']) {
        return int(s).map(|n| n as f64);
    }
    s.parse().ok().filter(|v: &f64| v.is_finite())
}

/// 어느 칸도 숫자나 시각이 아니면 머리글로 본다.
fn is_header(rec: &[String]) -> bool {
    rec.iter().any(|c| !c.trim().is_empty()) && !rec.iter().any(|c| real(c.trim()).is_some() || parse_time(c).is_some())
}

fn load_csv(con: &Connection, path: &Path, enc: Enc, low: &str) -> AResult<Loaded> {
    let delim = if low.ends_with(".tsv") { '\t' } else { sniff_delim(&first_lines(path, enc, SNIFF_LINES)?) };
    // 1회차: 머리글과 열 형식. 열의 모든 값이 숫자일 때만 숫자로 넣는다
    let (mut names, mut first, mut header) = (Vec::new(), true, false);
    let mut kinds: Vec<(bool, bool, bool)> = Vec::new(); // (정수, 실수, 값 있음)
    each_record(path, enc, delim, |_, rec| {
        if std::mem::take(&mut first) {
            if rec.len() > MAX_COLUMNS {
                return Err(trf!("열이 너무 많습니다(최대 {MAX_COLUMNS}개).", "Too many columns (up to {MAX_COLUMNS})."));
            }
            header = is_header(rec);
            let mut n = Names::new();
            names = rec.iter().enumerate().map(|(i, c)| n.add(if header { c } else { "" }, i)).collect();
            kinds = vec![(true, true, false); names.len()];
            if header {
                return Ok(());
            }
        }
        for (k, c) in kinds.iter_mut().zip(rec) {
            let c = c.trim();
            if !c.is_empty() {
                k.2 = true;
                k.0 = k.0 && int(c).is_some();
                k.1 = k.1 && (k.0 || real(c).is_some());
            }
        }
        Ok(())
    })?;
    if names.is_empty() {
        return Err(tr("파일을 표로 읽지 못했습니다: 내용이 없습니다.", "Could not read the file as a table: it has no content.").into());
    }
    let mut note = tr("_line은 파일 줄 번호입니다(머리글 포함, 여러 줄에 걸친 행은 시작 줄).", "_line is the line number in the file (counting the header; a row spanning several lines uses its first line).").to_string();
    if !header {
        note += tr(" 첫 줄에 숫자나 시각이 있어 머리글이 없는 파일로 보고 column0, column1…로 이름을 붙였습니다.", " The first line contains numbers or times, so the file was treated as having no header and columns were named column0, column1….");
    }
    let mut out = Loaded::new("CSV", &note);
    out.columns = names
        .into_iter()
        .zip(&kinds)
        .map(|(n, k)| (n, if !k.2 { "TEXT" } else if k.0 { "INTEGER" } else if k.1 { "REAL" } else { "TEXT" }))
        .collect();
    let cols: Vec<String> = out.columns.iter().map(|c| ident(&c.0)).collect();
    // 열에 형식을 적지 않아야 SQLite가 값을 멋대로 바꾸지 않는다
    con.execute_batch(&format!("CREATE TABLE t (_line, {})", cols.join(", "))).map_err(engine)?;
    let marks = vec!["?"; cols.len() + 1].join(", ");
    let mut st = con.prepare(&format!("INSERT INTO t VALUES ({marks})")).map_err(engine)?;
    // 2회차: 넣기
    let mut skip = header;
    each_record(path, enc, delim, |line, rec| {
        if std::mem::take(&mut skip) {
            return Ok(());
        }
        if rec.len() != out.columns.len() {
            out.bad_at(line);
        }
        let cells = out.columns.iter().enumerate().map(|(i, (_, kind))| {
            let raw = rec.get(i).map_or("", String::as_str);
            let c = raw.trim();
            match *kind {
                _ if raw.is_empty() => Db::Null,
                "INTEGER" => int(c).map_or(Db::Null, Db::Integer),
                "REAL" => real(c).map_or(Db::Null, Db::Real),
                _ => Db::Text(raw.to_string()),
            }
        });
        st.execute(params_from_iter(std::iter::once(Db::Integer(line as i64)).chain(cells))).map_err(engine)?;
        out.rows += 1;
        Ok(())
    })?;
    Ok(out)
}

// ---------------------------------------------------------------- JSON

struct JsonTable<'a> {
    con: &'a Connection,
    names: Names,
    /// JSON 항목 이름 → 열 번호
    index: HashMap<String, usize>,
    out: Loaded,
}

impl JsonTable<'_> {
    fn insert(&mut self, line: u64, obj: Map<String, Value>) -> AResult<()> {
        let (mut cols, mut vals) = (vec!["_line".to_string()], vec![Db::Integer(line as i64)]);
        for (k, v) in obj {
            let i = match self.index.get(&k) {
                Some(i) => *i,
                None => {
                    let i = self.out.columns.len();
                    if i >= MAX_COLUMNS {
                        return Err(trf!("항목 종류가 너무 많습니다(최대 {MAX_COLUMNS}개).", "Too many different fields (up to {MAX_COLUMNS})."));
                    }
                    let name = self.names.add(&k, i);
                    self.con.execute_batch(&format!("ALTER TABLE t ADD COLUMN {}", ident(&name))).map_err(engine)?;
                    self.out.columns.push((name, ""));
                    self.index.insert(k, i);
                    i
                }
            };
            let (kind, val) = match v {
                Value::Null => continue,
                Value::Bool(b) => ("BOOLEAN", Db::Integer(b as i64)),
                Value::Number(n) => match n.as_i64() {
                    Some(n) => ("INTEGER", Db::Integer(n)),
                    None if n.is_u64() => ("TEXT", Db::Text(n.to_string())),
                    None => ("REAL", n.as_f64().map_or(Db::Null, Db::Real)),
                },
                Value::String(s) => ("TEXT", Db::Text(s)),
                v => ("JSON", Db::Text(v.to_string())),
            };
            let col = &mut self.out.columns[i];
            col.1 = match (col.1, kind) {
                ("", k) => k,
                (a, b) if a == b => a,
                ("INTEGER" | "REAL", "INTEGER" | "REAL") => "REAL",
                _ => "MIXED",
            };
            cols.push(ident(&col.0));
            vals.push(val);
        }
        let marks = vec!["?"; cols.len()].join(", ");
        let sql = format!("INSERT INTO t ({}) VALUES ({marks})", cols.join(", "));
        self.con.prepare_cached(&sql).and_then(|mut s| s.execute(params_from_iter(vals))).map_err(engine)?;
        self.out.rows += 1;
        Ok(())
    }
}

fn object(s: &str) -> Option<Map<String, Value>> {
    serde_json::from_str(s).ok()
}

/// 배열이나 여러 줄에 걸친 객체. 이어 붙은 객체도 읽는다.
fn json_doc(path: &Path, enc: Enc) -> AResult<Option<Vec<Value>>> {
    if std::fs::metadata(path).map_err(super::logs::io_err)?.len() > MAX_JSON_DOC {
        return Err(tr("200MB가 넘는 JSON은 한 줄에 객체 하나인 형식(JSON Lines)만 읽을 수 있습니다.", "JSON over 200MB can only be read when each line is one object (JSON Lines).").into());
    }
    let mut text = String::new();
    each_line(path, enc, |_, l| {
        text.push_str(l);
        text.push('\n');
        ControlFlow::Continue(())
    })?;
    let mut out = Vec::new();
    for v in serde_json::Deserializer::from_str(&text).into_iter::<Value>() {
        match v {
            Ok(Value::Array(a)) => out.extend(a),
            Ok(v) => out.push(v),
            Err(_) => return Ok(None),
        }
    }
    Ok(Some(out))
}

fn load_json(con: &Connection, path: &Path, enc: Enc, by_line: bool) -> AResult<Loaded> {
    con.execute_batch("CREATE TABLE t (_line)").map_err(engine)?;
    let doc = if by_line { None } else { json_doc(path, enc)? };
    let note = if doc.is_some() { tr("_line은 파일 줄 번호가 아니라 JSON 안에서의 순번입니다.", "_line is the position within the JSON, not a line number in the file.") } else { tr("_line은 파일 줄 번호입니다.", "_line is the line number in the file.") };
    let mut t = JsonTable { con, names: Names::new(), index: HashMap::new(), out: Loaded::new("JSON", note) };
    if let Some(items) = doc {
        for (n, v) in (1..).zip(items) {
            match v {
                Value::Object(o) => t.insert(n, o)?,
                _ => t.out.bad_at(n),
            }
        }
    } else {
        let mut res = Ok(());
        each_line(path, enc, |n, l| {
            if !l.trim().is_empty() {
                match object(l) {
                    Some(o) => res = t.insert(n, o),
                    None => t.out.bad_at(n),
                }
            }
            if res.is_err() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        })?;
        res?;
    }
    if t.out.rows == 0 {
        return Err(tr("파일을 표로 읽지 못했습니다: JSON 객체를 찾지 못했습니다.", "Could not read the file as a table: no JSON objects were found.").into());
    }
    Ok(t.out)
}

fn load(con: &Connection, path: &Path, name: &str) -> AResult<Loaded> {
    let enc = detect_encoding(path)?;
    let low = name.to_lowercase();
    // Docker 로그(…-json.log)처럼 확장자가 달라도 첫 줄이 JSON 객체이면 JSON으로 읽는다
    let by_line = first_lines(path, enc, 1)?.first().is_some_and(|l| object(l).is_some());
    if by_line || [".json", ".jsonl", ".ndjson"].iter().any(|e| low.ends_with(e)) {
        load_json(con, path, enc, by_line)
    } else {
        load_csv(con, path, enc, &low)
    }
}

// ---------------------------------------------------------------- SQL에서 쓸 함수

/// SQLite에 없는 집계 함수. 숫자가 아닌 값은 뺀다.
#[derive(Clone, Copy)]
enum Stat {
    /// median(x)
    Median,
    /// percentile(x, 0~100)
    Percentile,
    /// stddev(x) (표본 표준편차)
    Stddev,
}

fn number(v: ValueRef<'_>) -> Option<f64> {
    match v {
        ValueRef::Integer(n) => Some(n as f64),
        ValueRef::Real(n) => Some(n),
        _ => None,
    }
}

impl Aggregate<(Vec<f64>, f64), Option<f64>> for Stat {
    fn init(&self, _: &mut Context<'_>) -> rusqlite::Result<(Vec<f64>, f64)> {
        Ok((vec![], 50.0))
    }
    fn step(&self, ctx: &mut Context<'_>, acc: &mut (Vec<f64>, f64)) -> rusqlite::Result<()> {
        if let Stat::Percentile = self {
            acc.1 = number(ctx.get_raw(1))
                .filter(|p| (0.0..=100.0).contains(p))
                .ok_or_else(|| Error::UserFunctionError(tr("percentile(x, p)의 p는 0~100이어야 합니다.", "p in percentile(x, p) must be between 0 and 100.").into()))?;
        }
        acc.0.extend(number(ctx.get_raw(0)));
        Ok(())
    }
    fn finalize(&self, _: &mut Context<'_>, acc: Option<(Vec<f64>, f64)>) -> rusqlite::Result<Option<f64>> {
        let (mut v, p) = acc.unwrap_or_default();
        let n = v.len() as f64;
        if let Stat::Stddev = self {
            let mean = v.iter().sum::<f64>() / n;
            let sum = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
            return Ok((v.len() > 1).then(|| (sum / (n - 1.0)).sqrt()));
        }
        if v.is_empty() {
            return Ok(None);
        }
        v.sort_unstable_by(f64::total_cmp);
        let at = p / 100.0 * (n - 1.0);
        let (lo, hi) = (v[at.floor() as usize], v[at.ceil() as usize]);
        Ok(Some(lo + (hi - lo) * at.fract()))
    }
}

fn add_functions(con: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    con.create_aggregate_function("median", 1, flags, Stat::Median)?;
    con.create_aggregate_function("percentile", 2, flags, Stat::Percentile)?;
    con.create_aggregate_function("stddev", 1, flags, Stat::Stddev)?;
    con.create_scalar_function("log_time", 1, flags, |ctx| {
        Ok(ctx.get_raw(0).as_str().ok().and_then(parse_time))
    })
}

// ---------------------------------------------------------------- 권한, 실행

/// 표 `t`(와 값을 펼치는 json_each) 읽기와 함수 계산만 허용한다. 모르는 동작은 거부한다.
fn authorize(ctx: AuthContext<'_>) -> Authorization {
    let ok = match ctx.action {
        AuthAction::Select | AuthAction::Recursive => true,
        // 열 이름이 비어 있으면 값을 읽지 않고 이름만 쓴 것이다(count(*), WITH 이름)
        AuthAction::Read { table_name, column_name } => {
            column_name.is_empty() || ["t", "json_each", "json_tree"].iter().any(|n| table_name.eq_ignore_ascii_case(n))
        }
        AuthAction::Function { function_name } => {
            let f = function_name.to_ascii_lowercase();
            f != "load_extension" && !f.starts_with("fts")
        }
        _ => false,
    };
    if ok { Authorization::Allow } else { Authorization::Deny }
}

fn sql_error(e: Error) -> String {
    match &e {
        Error::MultipleStatement => only_select_msg().into(),
        _ if e.sqlite_error_code() == Some(ErrorCode::AuthorizationForStatementDenied) => only_select_msg().into(),
        _ => trf!("SQL 실행 오류: {}", "SQL execution error: {}", first_line(&e)),
    }
}

fn cell(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) => json!(n),
        ValueRef::Real(n) if n.is_finite() => json!(n),
        ValueRef::Real(n) => json!(n.to_string()),
        ValueRef::Blob(b) => json!(trf!("<바이너리 {}바이트>", "<binary {} bytes>", b.len())),
        ValueRef::Text(b) => {
            let s = String::from_utf8_lossy(b);
            if clen(&s) > MAX_CELL_CHARS { json!(format!("{}…", head(&s, MAX_CELL_CHARS))) } else { json!(s) }
        }
    }
}

pub fn query(path: &Path, name: &str, sql: &str, max_rows: usize) -> AResult<Value> {
    if sql.trim().is_empty() {
        return Err(tr("SQL을 입력하세요.", "Enter SQL.").into());
    }
    if clen(sql) > MAX_SQL_CHARS {
        return Err(trf!("SQL은 {MAX_SQL_CHARS}자까지 쓸 수 있습니다.", "SQL can be up to {MAX_SQL_CHARS} characters."));
    }
    let mut con = Connection::open("").map_err(engine)?;
    // 256MB까지는 메모리에 두고, 넘으면 SQLite가 임시 파일로 내보낸다
    con.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; PRAGMA cache_size = -262144; BEGIN").map_err(engine)?;
    let t = load(&con, path, name)?;
    con.execute_batch("COMMIT").map_err(engine)?;
    add_functions(&con).map_err(engine)?;
    // 이제부터 표 t를 읽는 것만 허용한다. 하나라도 실패하면 AI의 SQL을 실행하지 않는다
    con.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true).map_err(engine)?;
    // 없는 열을 큰따옴표로 쓰면 글자 값으로 취급하지 말고 오류로 알린다
    con.set_db_config(DbConfig::SQLITE_DBCONFIG_DQS_DML, false).map_err(engine)?;
    con.authorizer(Some(authorize)).map_err(engine)?;

    let mut st = con.prepare(sql).map_err(sql_error)?;
    // VACUUM INTO처럼 권한 검사를 거치지 않는 문장도 여기서 거른다
    if !st.readonly() || st.is_explain() != 0 || st.column_count() == 0 {
        return Err(only_select_msg().into());
    }
    let names: Vec<String> = st.column_names().into_iter().map(String::from).collect();
    let mut rows = st.query([]).map_err(sql_error)?;
    let (mut out, mut truncated) = (Vec::new(), false);
    while let Some(r) = rows.next().map_err(sql_error)? {
        if out.len() >= max_rows {
            truncated = true;
            break;
        }
        let row: Result<Vec<Value>, Error> = (0..names.len()).map(|i| r.get_ref(i).map(cell)).collect();
        out.push(row.map_err(sql_error)?);
    }
    let columns: Vec<Value> = std::iter::once(("_line", "INTEGER"))
        .chain(t.columns.iter().map(|(n, k)| (n.as_str(), if k.is_empty() { "NULL" } else { k })))
        .map(|(n, k)| json!({"name": n, "type": k}))
        .collect();
    let mut note = t.note;
    if let Some(line) = t.first_bad {
        let what = if t.format == "CSV" { tr("칸 수가 첫 줄과 다른 행", "Rows whose column count differs from the first line") } else { tr("JSON 객체가 아니어서 뺀 줄", "Lines skipped because they are not JSON objects") };
        note += &trf!(" {what}: {}개(처음: {line}).", " {what}: {} (first: {line}).", t.bad);
    }
    Ok(json!({
        "file": name, "format": t.format, "table": "t", "tableRows": t.rows, "tableColumns": columns, "sql": sql,
        "columns": names, "shown": out.len(), "truncated": truncated, "lineNote": note, "badRows": t.bad, "rows": out,
    }))
}
