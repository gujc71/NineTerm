//! 로그 파일 정보, 검색, 집계(worker.rs가 별도 프로세스에서 실행한다).
//!
//! - 계산은 앱이, 해석은 AI가 한다. 파일 전체를 돌려주지 않고 검색·집계 결과만 돌려준다.
//! - 큰 파일은 한 줄씩 읽는다. 전체를 메모리에 올리지 않는다.
//! - 모든 결과에 파일 이름과 줄 번호(1부터)를 붙인다.
//! - 날짜 형식과 시간대를 추측했으면 결과에 적고, 해석하지 못한 줄 수도 함께 알린다.
//! - aggregate_only(집계 결과만 AI에 보내기)이면 원문 일부가 섞인 항목(앞부분, 반복 메시지 예시)을 넣지 않는다.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::LazyLock;

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use regex::{Captures, Regex};
use serde_json::{json, Map, Value};

use crate::lang::tr;
use crate::util::{clen, head};

const MAX_LINE_CHARS: usize = 500;
const HEAD_LINES: usize = 10;
const MAX_TEMPLATES: usize = 50_000;
const MAX_BUCKETS: usize = 500;

/// 사용자와 AI에게 보여 줄 수 있는 분석 실패.
pub type AResult<T> = Result<T, String>;

pub fn io_err(_: std::io::Error) -> String {
    tr("파일을 읽을 수 없습니다.", "The file cannot be read.").into()
}

// ---------------------------------------------------------------- 인코딩, 줄 읽기

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enc {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Cp949,
    Latin1,
    Binary,
}

impl Enc {
    pub fn text(self) -> &'static str {
        match self {
            Enc::Utf8 => "UTF-8",
            Enc::Utf8Bom => "UTF-8 (BOM)",
            Enc::Utf16Le | Enc::Utf16Be => "UTF-16",
            Enc::Cp949 => "CP949 (EUC-KR)",
            Enc::Latin1 => tr("알 수 없음 (latin-1로 읽음)", "unknown (read as latin-1)"),
            Enc::Binary => tr("바이너리로 보임", "looks binary"),
        }
    }
}

pub fn detect_encoding(path: &Path) -> AResult<Enc> {
    let mut buf = Vec::new();
    File::open(path).map_err(io_err)?.take(64 * 1024).read_to_end(&mut buf).map_err(io_err)?;
    if buf.starts_with(b"\xef\xbb\xbf") {
        return Ok(Enc::Utf8Bom);
    }
    if buf.starts_with(b"\xff\xfe") {
        return Ok(Enc::Utf16Le);
    }
    if buf.starts_with(b"\xfe\xff") {
        return Ok(Enc::Utf16Be);
    }
    if buf[..buf.len().min(4096)].contains(&0) {
        return Ok(Enc::Binary);
    }
    match std::str::from_utf8(&buf) {
        Ok(_) => return Ok(Enc::Utf8),
        // 끝에서 글자가 잘린 경우
        Err(e) if e.valid_up_to() + 4 >= buf.len() && e.error_len().is_none() => return Ok(Enc::Utf8),
        Err(_) => {}
    }
    let cp949 = |b: &[u8]| encoding_rs::EUC_KR.decode_without_bom_handling_and_without_replacement(b).is_some();
    if cp949(&buf) || (buf.len() == 64 * 1024 && cp949(&buf[..buf.len() - 1])) {
        return Ok(Enc::Cp949);
    }
    Ok(Enc::Latin1)
}

/// 줄마다 (줄 번호, 줄바꿈을 뺀 내용)으로 부른다. Break를 돌려주면 멈춘다.
pub fn each_line(path: &Path, enc: Enc, mut f: impl FnMut(u64, &str) -> ControlFlow<()>) -> AResult<()> {
    let file = File::open(path).map_err(io_err)?;
    let mut rd = BufReader::with_capacity(256 * 1024, file);
    match enc {
        Enc::Binary => return Err(tr("바이너리 파일은 줄 단위로 읽을 수 없습니다.", "Binary files cannot be read line by line.").into()),
        Enc::Utf16Le | Enc::Utf16Be => return each_utf16(rd, enc, f),
        _ => {}
    }
    let mut raw = Vec::new();
    let mut n = 0u64;
    loop {
        raw.clear();
        if rd.read_until(b'\n', &mut raw).map_err(io_err)? == 0 {
            return Ok(());
        }
        n += 1;
        let mut b = &raw[..];
        if n == 1 && enc == Enc::Utf8Bom {
            b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b);
        }
        while let Some((b'\r' | b'\n', rest)) = b.split_last() {
            b = rest;
        }
        let s: Cow<str> = match enc {
            Enc::Cp949 => encoding_rs::EUC_KR.decode_without_bom_handling(b).0,
            Enc::Latin1 => Cow::Owned(b.iter().map(|&c| c as char).collect()),
            _ => String::from_utf8_lossy(b),
        };
        if f(n, &s).is_break() {
            return Ok(());
        }
    }
}

fn each_utf16(mut rd: impl Read, enc: Enc, mut f: impl FnMut(u64, &str) -> ControlFlow<()>) -> AResult<()> {
    let e = if enc == Enc::Utf16Le { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE };
    let mut dec = e.new_decoder(); // 앞의 BOM은 빼고 읽는다
    let mut buf = vec![0u8; 64 * 1024];
    let (mut text, mut n) = (String::new(), 0u64);
    loop {
        let k = rd.read(&mut buf).map_err(io_err)?;
        text.reserve(dec.max_utf8_buffer_length(k).unwrap_or(256 * 1024));
        let _ = dec.decode_to_string(&buf[..k], &mut text, k == 0);
        let mut start = 0;
        while let Some(i) = text[start..].find(['\n', '\r']).map(|i| i + start) {
            let b = text.as_bytes();
            // CR 다음에 LF가 올지 아직 모르면 더 읽는다
            if b[i] == b'\r' && i + 1 == b.len() && k > 0 {
                break;
            }
            n += 1;
            if f(n, &text[start..i]).is_break() {
                return Ok(());
            }
            start = i + if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
        }
        text.drain(..start);
        if k == 0 {
            if !text.is_empty() {
                let _ = f(n + 1, &text);
            }
            return Ok(());
        }
    }
}

fn clip(s: &str) -> String {
    let h = head(s, MAX_LINE_CHARS);
    if h.len() == s.len() { s.to_string() } else { format!("{h}…") }
}

fn guess_kind(name: &str, sample: &[String]) -> &'static str {
    let low = name.to_lowercase();
    let ends = |v: &[&str]| v.iter().any(|e| low.ends_with(e));
    if ends(&[".csv", ".tsv"]) {
        return "csv";
    }
    if ends(&[".jsonl", ".ndjson"]) {
        return "ndjson";
    }
    if ends(&[".json"]) {
        return "json";
    }
    if !sample.is_empty() && sample.iter().filter(|s| !s.trim().is_empty()).all(|s| s.trim_start().starts_with('{')) {
        return "ndjson";
    }
    let timed = sample.iter().filter(|s| find_time(s).is_some()).count();
    if !sample.is_empty() && timed >= (sample.len() / 2).max(1) { "log" } else { "text" }
}

// ---------------------------------------------------------------- file_info

pub fn file_info(path: &Path, name: &str, include_head: bool) -> AResult<Value> {
    let size = std::fs::metadata(path).map_err(io_err)?.len();
    let enc = detect_encoding(path)?;
    if enc == Enc::Binary {
        return Ok(json!({"file": name, "size": size, "encoding": enc.text(), "kind": "binary", "lines": null}));
    }
    let mut first: Vec<String> = Vec::new();
    let mut n = 0;
    each_line(path, enc, |i, line| {
        n = i;
        if first.len() < HEAD_LINES {
            first.push(line.to_string());
        }
        ControlFlow::Continue(())
    })?;
    let kind = guess_kind(name, &first);
    let mut out = json!({"file": name, "size": size, "encoding": enc.text(), "lines": n, "kind": kind});
    if include_head {
        out["head"] = first.iter().enumerate().map(|(i, t)| json!({"line": i + 1, "text": clip(t)})).collect();
    }
    Ok(out)
}

// ---------------------------------------------------------------- search_file

pub struct Search<'a> {
    pub pattern: &'a str,
    pub regex: bool,
    pub ignore_case: bool,
    pub context: usize,
    pub max_results: usize,
}

pub fn search(path: &Path, name: &str, q: &Search) -> AResult<Value> {
    let enc = detect_encoding(path)?;
    if enc == Enc::Binary {
        return Err(tr("바이너리 파일은 검색할 수 없습니다.", "Binary files cannot be searched.").into());
    }
    let rx = if q.regex {
        let mut b = fancy_regex::RegexBuilder::new(q.pattern);
        b.case_insensitive(q.ignore_case);
        Some(b.build().map_err(|e| trf!("정규식 오류: {}", "Regular expression error: {}", e.to_string().lines().next().unwrap_or("")))?)
    } else {
        None
    };
    let needle = if q.ignore_case { q.pattern.to_lowercase() } else { q.pattern.to_string() };
    let row = |i: u64, t: &str| json!({"line": i, "text": clip(t)});
    let mut results: Vec<(Value, Vec<Value>, Vec<Value>)> = Vec::new(); // (줄, 앞, 뒤)
    let mut before: VecDeque<(u64, String)> = VecDeque::new();
    let mut pending: Vec<(usize, usize)> = Vec::new(); // (결과 번호, 뒤에 더 붙일 줄 수)
    let (mut total, mut lines) = (0u64, 0u64);
    let mut fail = None;
    each_line(path, enc, |i, line| {
        lines = i;
        for (r, k) in &mut pending {
            results[*r].2.push(row(i, line));
            *k -= 1;
        }
        pending.retain(|(_, k)| *k > 0);
        let hit = match &rx {
            Some(rx) => match rx.is_match(line) {
                Ok(b) => b,
                Err(_) => {
                    fail = Some(trf!("정규식 오류: {i}번째 줄에서 계산이 너무 복잡합니다. 정규식을 단순하게 바꾸세요.", "Regular expression error: matching is too complex at line {i}. Use a simpler expression."));
                    return ControlFlow::Break(());
                }
            },
            None if q.ignore_case => line.to_lowercase().contains(&needle),
            None => line.contains(&needle),
        };
        if hit {
            total += 1;
            if results.len() < q.max_results {
                results.push((row(i, line), before.iter().map(|(j, t)| row(*j, t)).collect(), vec![]));
                if q.context > 0 {
                    pending.push((results.len() - 1, q.context));
                }
            }
        }
        if q.context > 0 {
            before.push_back((i, line.to_string()));
            if before.len() > q.context {
                before.pop_front();
            }
        }
        ControlFlow::Continue(())
    })?;
    if let Some(e) = fail {
        return Err(e);
    }
    let shown = results.len();
    let matches: Vec<Value> = results
        .into_iter()
        .map(|(mut r, b, a)| {
            r["before"] = b.into();
            r["after"] = a.into();
            r
        })
        .collect();
    Ok(json!({
        "file": name, "pattern": q.pattern, "regex": q.regex, "ignoreCase": q.ignore_case, "encoding": enc.text(),
        "lines": lines, "totalMatches": total, "shown": shown, "truncated": total > shown as u64, "matches": matches,
    }))
}

// ---------------------------------------------------------------- summarize_log

macro_rules! rx {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
rx!(RX_ISO, r"([0-9]{4})[-/]([0-9]{2})[-/]([0-9]{2})[T ]([0-9]{2}):([0-9]{2}):([0-9]{2})(?:[.,][0-9]+)?\s?(Z|[+-][0-9]{2}:?[0-9]{2})?");
rx!(RX_APACHE, r"\[([0-9]{2})/([A-Za-z]{3})/([0-9]{4}):([0-9]{2}):([0-9]{2}):([0-9]{2})\s*([+-][0-9]{4})?\]");
rx!(RX_SYSLOG, r"^([A-Z][a-z]{2})\s+([0-9]{1,2})\s([0-9]{2}):([0-9]{2}):([0-9]{2})\b");
rx!(RX_LEVEL, r"(?i)\b(FATAL|CRITICAL|CRIT|EMERG|ALERT|SEVERE|ERROR|ERR|WARNING|WARN|NOTICE|INFO|DEBUG|TRACE)\b");
rx!(RX_STATUS, r#""\s([0-9]{3})\s"#);
rx!(N_UUID, r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b");
rx!(N_IP, r"\b[0-9]{1,3}(?:\.[0-9]{1,3}){3}(?::[0-9]+)?\b");
rx!(N_0X, r"\b0x[0-9a-fA-F]+\b");
rx!(N_HEX, r"\b[0-9a-fA-F]{12,}\b");
rx!(N_DQ, r#""[^"]{0,200}""#);
rx!(N_SQ, r"'[^']{0,200}'");
rx!(N_NUM, r"[0-9]+");

fn month(s: &str) -> Option<u32> {
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    M.iter().position(|m| m.eq_ignore_ascii_case(s)).map(|i| i as u32 + 1)
}

fn level_of(s: &str) -> &'static str {
    match s.to_ascii_uppercase().as_str() {
        "FATAL" | "CRITICAL" | "CRIT" | "EMERG" | "ALERT" => "FATAL",
        "SEVERE" | "ERROR" | "ERR" => "ERROR",
        "WARNING" | "WARN" => "WARN",
        "NOTICE" | "INFO" => "INFO",
        _ => "DEBUG",
    }
}

fn is_error(l: &str) -> bool {
    l == "FATAL" || l == "ERROR"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fmt {
    Iso,
    IsoTz,
    Apache,
    ApacheTz,
    Syslog,
}

impl Fmt {
    fn text(self) -> &'static str {
        match self {
            Fmt::Iso => tr("YYYY-MM-DD HH:MM:SS (시간대 표기 없음: 로그에 적힌 시각 그대로 셈)", "YYYY-MM-DD HH:MM:SS (no time zone: counted by the time written in the log)"),
            Fmt::IsoTz => tr("YYYY-MM-DD HH:MM:SS±시간대 (시간대는 바꾸지 않고 적힌 시각 그대로 셈)", "YYYY-MM-DD HH:MM:SS±zone (counted by the time written in the log, without converting time zones)"),
            Fmt::Apache => tr("[DD/Mon/YYYY:HH:MM:SS] (시간대 표기 없음)", "[DD/Mon/YYYY:HH:MM:SS] (no time zone)"),
            Fmt::ApacheTz => tr("[DD/Mon/YYYY:HH:MM:SS ±시간대] (시간대는 바꾸지 않고 적힌 시각 그대로 셈)", "[DD/Mon/YYYY:HH:MM:SS ±zone] (counted by the time written in the log, without converting time zones)"),
            Fmt::Syslog => tr("Mon DD HH:MM:SS (연도가 없어 파일 수정 연도로 추측함)", "Mon DD HH:MM:SS (no year: assumed from the file's modification year)"),
        }
    }
}

fn num(m: &Captures, i: usize) -> u32 {
    m[i].parse().unwrap_or(u32::MAX)
}

fn dt(y: u32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> Option<NaiveDateTime> {
    NaiveDate::from_ymd_opt(y as i32, mo, d)?.and_hms_opt(h, mi, s)
}

/// 줄 앞쪽 120자에서 시각을 찾는다.
fn find_time(line: &str) -> Option<(NaiveDateTime, Fmt)> {
    let h = head(line, 120);
    if let Some(m) = RX_ISO.captures(h) {
        if let Some(t) = dt(num(&m, 1), num(&m, 2), num(&m, 3), num(&m, 4), num(&m, 5), num(&m, 6)) {
            return Some((t, if m.get(7).is_some() { Fmt::IsoTz } else { Fmt::Iso }));
        }
    }
    if let Some(m) = RX_APACHE.captures(h) {
        let t = month(&m[2]).and_then(|mo| dt(num(&m, 3), mo, num(&m, 1), num(&m, 4), num(&m, 5), num(&m, 6)));
        if let Some(t) = t {
            return Some((t, if m.get(7).is_some() { Fmt::ApacheTz } else { Fmt::Apache }));
        }
    }
    let m = RX_SYSLOG.captures(h)?;
    Some((dt(2000, month(&m[1])?, num(&m, 2), num(&m, 3), num(&m, 4), num(&m, 5))?, Fmt::Syslog))
}

/// 값 하나에서 시각을 찾아 `YYYY-MM-DD HH:MM:SS`로 바꾼다. 시간대는 바꾸지 않는다. 연도가 없는 형식은 추측하지 않는다.
pub fn parse_time(s: &str) -> Option<String> {
    find_time(s).filter(|(_, f)| *f != Fmt::Syslog).map(|(t, _)| t.format("%Y-%m-%d %H:%M:%S").to_string())
}

/// 시각으로 보이는 부분의 글자. 같은 글자의 해석 결과를 다시 쓰기 위한 열쇠다.
fn time_token(h: &str) -> Option<&str> {
    RX_ISO.find(h).or_else(|| RX_APACHE.find(h)).or_else(|| RX_SYSLOG.find(h)).map(|m| m.as_str())
}

/// 반복 메시지를 묶기 위해 숫자, IP, 16진수, 따옴표 안 문자열을 자리표시로 바꾼다.
fn template(msg: &str) -> String {
    let mut t = head(msg, 300).to_string();
    let mut apply = |on: bool, rx: &Regex, to: &str| {
        if on {
            if let Cow::Owned(s) = rx.replace_all(&t, regex::NoExpand(to)) {
                t = s;
            }
        }
        t.contains(['"']) as u8 | (t.contains('\'') as u8) << 1
    };
    apply(msg.contains('-'), &N_UUID, "<uuid>");
    apply(msg.contains('.'), &N_IP, "<ip>");
    apply(msg.contains("0x"), &N_0X, "<hex>");
    let quotes = apply(true, &N_HEX, "<hex>");
    apply(quotes & 1 != 0, &N_DQ, "\"<str>\"");
    apply(quotes & 2 != 0, &N_SQ, "'<str>'");
    apply(true, &N_NUM, "<n>");
    t.trim().to_string()
}

/// 많은 순서로 정렬한다(같으면 먼저 나온 것 먼저).
struct Counter<K>(Vec<(K, u64)>);

impl<K: PartialEq + Copy> Counter<K> {
    fn new() -> Self {
        Counter(Vec::new())
    }
    fn add(&mut self, k: K) {
        match self.0.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += 1,
            None => self.0.push((k, 1)),
        }
    }
    fn ranked(&self) -> Vec<(K, u64)> {
        let mut v = self.0.clone();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v
    }
}

#[derive(Clone, Copy, Default)]
struct Bucket {
    total: u64,
    errors: u64,
    warnings: u64,
}

struct Group {
    count: u64,
    first: u64,
    last: u64,
}

pub struct Summarize<'a> {
    pub bucket: &'a str,
    pub top: usize,
    pub include_messages: bool,
    pub since: &'a str,
    pub until: &'a str,
}

pub fn summarize(path: &Path, name: &str, q: &Summarize) -> AResult<Value> {
    let enc = detect_encoding(path)?;
    if enc == Enc::Binary {
        return Err(tr("바이너리 파일은 집계할 수 없습니다.", "Binary files cannot be summarized.").into());
    }
    let fmt_key = match q.bucket {
        "minute" => "%Y-%m-%d %H:%M",
        "hour" => "%Y-%m-%d %H:00",
        "day" => "%Y-%m-%d",
        _ => return Err(tr("bucket은 minute, hour, day 중 하나여야 합니다.", "bucket must be one of minute, hour, day.").into()),
    };
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).map_err(io_err)?;
    let syslog_year = chrono::DateTime::<chrono::Local>::from(modified).year();
    let mut buckets: BTreeMap<String, Bucket> = BTreeMap::new();
    let mut levels: Counter<&'static str> = Counter::new();
    let mut formats: Counter<Fmt> = Counter::new();
    let mut status = [0u64; 10];
    let mut groups: HashMap<(&'static str, String), Group> = HashMap::new();
    let (mut overflow, mut no_time, mut events, mut filtered, mut lines) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut range: Option<(NaiveDateTime, NaiveDateTime)> = None;
    // 같은 시각 글자는 한 번만 해석한다(큰 로그는 초 단위로 같은 시각이 많이 반복된다)
    let mut cache: HashMap<String, Option<(NaiveDateTime, Fmt, String)>> = HashMap::new();
    each_line(path, enc, |i, line| {
        lines = i;
        if line.trim().is_empty() {
            return ControlFlow::Continue(());
        }
        let Some(tok) = time_token(head(line, 120)) else {
            no_time += 1;
            return ControlFlow::Continue(());
        };
        if !cache.contains_key(tok) {
            let hit = find_time(line).and_then(|(t, f)| {
                let t = if f == Fmt::Syslog { t.with_year(syslog_year)? } else { t };
                Some((t, f, t.format(fmt_key).to_string()))
            });
            if cache.len() > 200_000 {
                cache.clear();
            }
            cache.insert(tok.to_string(), hit);
        }
        let Some((t, fmt, key)) = &cache[tok] else {
            no_time += 1;
            return ControlFlow::Continue(());
        };
        let cut = clen(key);
        if (!q.since.is_empty() && key.as_str() < head(q.since, cut))
            || (!q.until.is_empty() && key.as_str() > head(q.until, cut))
        {
            filtered += 1;
            return ControlFlow::Continue(());
        }
        formats.add(*fmt);
        events += 1;
        range = Some(range.map_or((*t, *t), |(a, b)| (a.min(*t), b.max(*t))));
        let lm = RX_LEVEL.find(head(line, 200));
        let mut level = lm.map_or("-", |m| level_of(m.as_str()));
        if matches!(fmt, Fmt::Apache | Fmt::ApacheTz) {
            if let Some(m) = RX_STATUS.captures(line) {
                let c = m[1].as_bytes()[0] - b'0';
                status[c as usize] += 1;
                match (level, c) {
                    ("-", 5) => level = "ERROR",
                    ("-", 4) => level = "WARN",
                    _ => {}
                }
            }
        }
        levels.add(level);
        if !buckets.contains_key(key) {
            buckets.insert(key.clone(), Bucket::default());
        }
        let b = buckets.get_mut(key).unwrap();
        b.total += 1;
        if is_error(level) {
            b.errors += 1;
        } else if level == "WARN" {
            b.warnings += 1;
        }
        if q.include_messages {
            let k = (level, template(lm.map_or(line, |m| &line[m.end()..])));
            if let Some(g) = groups.get_mut(&k) {
                g.count += 1;
                g.last = i;
            } else if groups.len() < MAX_TEMPLATES {
                groups.insert(k, Group { count: 1, first: i, last: i });
            } else {
                overflow += 1;
            }
        }
        ControlFlow::Continue(())
    })?;
    let mut series: Vec<(String, Bucket)> = buckets.into_iter().collect();
    let mut note = String::new();
    if series.len() > MAX_BUCKETS {
        note = trf!(
            "구간이 {}개라 오류가 많은 {MAX_BUCKETS}개만 보냅니다. 더 큰 단위(bucket)나 since/until로 범위를 줄이세요.", "There are {} buckets, so only the {MAX_BUCKETS} with the most errors are sent. Use a larger bucket or narrow the range with since/until.",
            series.len()
        );
        series.sort_by_key(|(_, b)| std::cmp::Reverse((b.errors, b.total)));
        series.truncate(MAX_BUCKETS);
        series.sort_by(|a, b| a.0.cmp(&b.0));
    }
    let show = |(k, b): &(String, Bucket)| json!({"bucket": k, "total": b.total, "errors": b.errors, "warnings": b.warnings});
    let peak = series.iter().rev().max_by_key(|(_, b)| (b.errors, b.total)).map(show);
    let sum: u64 = series.iter().map(|(_, b)| b.errors).sum();
    let avg = if series.is_empty() { 0.0 } else { sum as f64 / series.len() as f64 };
    let when = |t: NaiveDateTime| t.format("%Y-%m-%d %H:%M:%S").to_string();
    let mut out = json!({
        "file": name, "encoding": enc.text(), "lines": lines, "events": events, "bucket": q.bucket,
        "unparsedLines": no_time,
        "unparsedNote": tr("시각을 찾지 못한 줄(여러 줄 오류 메시지의 뒷줄일 수 있음)은 집계에서 뺐습니다.", "Lines without a time (possibly continuation lines of multi-line errors) were left out of the counts."),
        "timeFormats": formats.ranked().iter().map(|(f, c)| json!({"format": f.text(), "lines": c})).collect::<Vec<_>>(),
        "range": {"first": range.map(|r| when(r.0)), "last": range.map(|r| when(r.1))},
        "levels": levels.ranked().iter().map(|(l, c)| (l.to_string(), json!(c))).collect::<Map<_, _>>(),
        "series": series.iter().map(show).collect::<Vec<_>>(), "seriesNote": note,
        "peakErrors": peak, "avgErrorsPerBucket": (avg * 100.0).round() / 100.0,
    });
    if filtered > 0 {
        out["filteredOut"] = filtered.into();
    }
    if status.iter().any(|c| *c > 0) {
        let used = status.iter().enumerate().filter(|(_, c)| **c > 0);
        out["httpStatus"] = Value::Object(used.map(|(i, c)| (format!("{i}xx"), json!(c))).collect());
    }
    if q.include_messages {
        let mut ranked: Vec<_> = groups.into_iter().collect();
        ranked.sort_by_key(|(_, g)| (std::cmp::Reverse(g.count), g.first));
        let row = |((level, msg), g): &((&str, String), Group)| {
            json!({"message": clip(msg), "count": g.count, "level": level, "firstLine": g.first, "lastLine": g.last})
        };
        out["topMessages"] = ranked.iter().take(q.top).map(row).collect();
        out["topErrorMessages"] = ranked.iter().filter(|r| is_error(r.0.0)).take(q.top).map(row).collect();
        let mut n = tr("반복 메시지는 숫자, IP, 16진수, 따옴표 안 문자열을 <n> 등으로 바꿔 묶었습니다. \
                     firstLine/lastLine은 원문 줄 번호입니다.", "Repeated messages are grouped by replacing numbers, IPs, hex values and quoted strings with <n> etc. firstLine/lastLine are line numbers in the original.")
            .to_string();
        if overflow > 0 {
            n += &trf!(" 종류가 너무 많아 {overflow}건은 묶지 못했습니다.", " There are too many kinds, so {overflow} message(s) could not be grouped.");
        }
        out["messageNote"] = n.into();
    }
    Ok(out)
}

// ---------------------------------------------------------------- 원문 보기(사용자 화면용)

pub fn view_lines(path: &Path, line: u64, radius: u64) -> AResult<Value> {
    let enc = detect_encoding(path)?;
    if enc == Enc::Binary {
        return Err(tr("바이너리 파일입니다.", "This is a binary file.").into());
    }
    let (lo, hi) = (line.saturating_sub(radius).max(1), line.saturating_add(radius));
    let mut rows = Vec::new();
    each_line(path, enc, |i, t| {
        if i > hi {
            return ControlFlow::Break(());
        }
        if i >= lo {
            rows.push(json!({"line": i, "text": head(t, 2000)}));
        }
        ControlFlow::Continue(())
    })?;
    Ok(json!({"encoding": enc.text(), "rows": rows, "target": line}))
}

pub struct Range {
    pub encoding: &'static str,
    pub rows: Vec<(u64, String)>,
    pub more: bool,
    pub last_seen: u64,
}

pub fn read_range(path: &Path, start: u64, count: usize, max_chars: usize) -> AResult<Range> {
    let enc = detect_encoding(path)?;
    if enc == Enc::Binary {
        return Err(tr("바이너리 파일은 읽을 수 없습니다. file_info로 정보를 확인하세요.", "Binary files cannot be read. Check the information with file_info.").into());
    }
    let mut r = Range { encoding: enc.text(), rows: vec![], more: false, last_seen: 0 };
    let mut used = 0;
    each_line(path, enc, |i, t| {
        r.last_seen = i;
        if i < start {
            return ControlFlow::Continue(());
        }
        if r.rows.len() >= count || used >= max_chars {
            r.more = true;
            return ControlFlow::Break(());
        }
        let t = if clen(t) > 2000 { clip(t) } else { t.to_string() };
        used += clen(&t) + 8;
        r.rows.push((i, t));
        ControlFlow::Continue(())
    })?;
    Ok(r)
}
