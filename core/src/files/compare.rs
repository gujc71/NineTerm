//! 파일 탭의 [비교]: 내 PC 파일과 서버 파일의 내용을 비교하고, 비교 창에서 고친 내용을 저장할 바이트로 만든다.
//!
//! - 사용자가 화면에서 직접 하는 일이라 승인을 받지 않는다. AI 도구가 아니며 결과를 AI에 보내지 않는다.
//! - 여기서는 읽기만 한다. 저장은 transfer.rs의 업로드(증표, 서버 파일 변경 확인, 임시 이름)를 그대로 거친다.
//! - 저절로 합치지 않는다. 바꿀 줄은 모두 사용자가 고른다.
//! - 줄바꿈, 파일 끝 줄바꿈, BOM, 문자 인코딩(UTF-8, EUC-KR)만 다르면 내용이 같은 것으로 보되 따로 알린다.
//! - 사용자가 고른 무시 규칙(공백, 대소문자, 빈 줄, 정규식)은 같은지 판단할 때만 쓴다. 줄의 내용은 원문 그대로 넘긴다.

use std::borrow::Cow;
use std::fs;
use std::ops::Range;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use regex::{Regex, RegexBuilder};
use serde_json::{json, Value};
use sha2::Digest;
use similar::{capture_diff_slices_deadline, Algorithm};

use super::sftp::{RemoteError, Sftp};
use super::transfer::{check_remote_path, hash_file};
use crate::lang::tr;
use crate::util::sha256_hex;

/// 비교 창에서 줄 단위로 볼 수 있는 파일 크기. 이보다 크면 같은지만 확인한다.
pub const MAX_TEXT: u64 = 1024 * 1024;
/// 호출 한 번에 비교하는 파일 수(화면이 나눠 부르므로 언제든 멈출 수 있다)
pub const MAX_PAIRS: usize = 50;
/// 줄 비교가 이보다 오래 걸리면 덜 정밀한 결과로 마친다
const DIFF_TIME: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sameness {
    Same,
    /// 줄바꿈, BOM, 인코딩만 다름
    Format,
    /// 사용자가 무시하기로 한 차이만 있음
    Ignored,
    Diff,
}

impl Sameness {
    pub fn as_str(self) -> &'static str {
        match self {
            Sameness::Same => "same",
            Sameness::Format => "format",
            Sameness::Ignored => "ignored",
            Sameness::Diff => "diff",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enc {
    Utf8,
    Utf8Bom,
    EucKr,
}

impl Enc {
    pub fn as_str(self) -> &'static str {
        match self {
            Enc::Utf8 => "utf-8",
            Enc::Utf8Bom => "utf-8-bom",
            Enc::EucKr => "euc-kr",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        [Enc::Utf8, Enc::Utf8Bom, Enc::EucKr].into_iter().find(|e| e.as_str() == s)
    }
    /// 글자를 이 인코딩의 바이트로 바꾼다. 쓸 수 없는 글자가 있으면 다른 글자로 바꾸지 않고 실패한다.
    pub fn encode(self, text: &str) -> Result<Vec<u8>, String> {
        match self {
            Enc::Utf8 => Ok(text.as_bytes().to_vec()),
            Enc::Utf8Bom => Ok([b"\xef\xbb\xbf", text.as_bytes()].concat()),
            Enc::EucKr => match encoding_rs::EUC_KR.encode(text) {
                (_, _, true) => Err(tr("파일의 원래 인코딩(EUC-KR)으로 쓸 수 없는 글자가 있어 저장하지 않았습니다.", "Not saved because some characters cannot be written in the file's original encoding (EUC-KR).").into()),
                (b, _, _) => Ok(b.into_owned()),
            },
        }
    }
}

/// 텍스트로 읽은 파일. BOM은 빼고 enc로 기억한다.
pub(super) struct Text {
    pub text: String,
    pub enc: Enc,
}

impl Text {
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.contains(&0) {
            return None;
        }
        if let Ok(s) = std::str::from_utf8(data) {
            return Some(match s.strip_prefix('\u{feff}') {
                Some(t) => Text { text: t.into(), enc: Enc::Utf8Bom },
                None => Text { text: s.into(), enc: Enc::Utf8 },
            });
        }
        let s = encoding_rs::EUC_KR.decode_without_bom_handling_and_without_replacement(data)?;
        Some(Text { text: s.into_owned(), enc: Enc::EucKr })
    }

    /// (줄, 줄바꿈). 줄바꿈은 0 없음, 1 LF, 2 CRLF.
    fn lines(&self) -> Vec<(&str, u8)> {
        self.text
            .split_inclusive('\n')
            .map(|l| match l.strip_suffix('\n') {
                None => (l, 0),
                Some(l) => l.strip_suffix('\r').map_or((l, 1), |l| (l, 2)),
            })
            .collect()
    }

    fn to_json(&self, size: usize) -> Value {
        let l = self.lines();
        json!({
            "lines": l.iter().map(|x| x.0).collect::<Vec<_>>(),
            "eols": l.iter().map(|x| (b'0' + x.1) as char).collect::<String>(),
            "enc": self.enc.as_str(), "size": size,
        })
    }
}

/// 같은지 판단할 때 무시할 차이. 사용자가 비교 창에서 고른다.
#[derive(Default)]
pub struct Rules {
    /// 공백: 0 구분, 1 개수와 줄 끝 공백 무시, 2 모두 무시
    ws: u8,
    case: bool,
    blank: bool,
    /// 이 정규식에 맞는 글자는 없는 것으로 본다(주석, 시각 등). regex 크레이트라 느린 패턴이 없다
    skip: Option<Regex>,
    /// 사용자가 맞춘 줄 [내 PC, 서버](0부터). 앞에서부터 커지는 차례다
    sync: Vec<(usize, usize)>,
}

/// 무시할 글자뿐인 줄(주석만 있는 줄 등)의 비교 글자. '빈 줄'을 켜지 않아도 무시한다. 텍스트 파일에는 NUL이 없어 겹치지 않는다
const ONLY_SKIPPED: &str = "\0";

impl Rules {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let bad = || String::from(tr("비교 옵션이 올바르지 않습니다.", "The compare options are not valid."));
        let skip = v["skip"].as_str().unwrap_or("");
        if skip.chars().count() > 500 {
            return Err(bad());
        }
        let skip = match skip {
            "" => None,
            s => Some(RegexBuilder::new(s).size_limit(1 << 20).build().map_err(|_| {
                String::from(tr("'무시할 글자'의 정규식이 올바르지 않습니다.", "The regular expression in 'Text to ignore' is not valid."))
            })?),
        };
        let mut sync: Vec<(usize, usize)> = Vec::new();
        for p in v["sync"].as_array().into_iter().flatten() {
            let (Some(a), Some(b)) = (p[0].as_u64(), p[1].as_u64()) else { return Err(bad()) };
            let p = (a as usize, b as usize);
            if sync.last().is_some_and(|q| p.0 <= q.0 || p.1 <= q.1) {
                return Err(tr("맞춘 줄끼리 순서가 엇갈려 맞출 수 없습니다.", "These lines cannot be aligned because they would cross other aligned lines.").into());
            }
            sync.push(p);
        }
        Ok(Rules { ws: v["ws"].as_u64().unwrap_or(0).min(2) as u8, case: v["case"] == true, blank: v["blank"] == true, skip, sync })
    }

    /// 비교에 쓸 글자
    fn key<'a>(&self, line: &'a str) -> Cow<'a, str> {
        let mut s = Cow::Borrowed(line);
        if let Some(re) = &self.skip {
            s = Cow::Owned(re.replace_all(&s, "").into_owned());
            if s.trim().is_empty() && !line.trim().is_empty() {
                return Cow::Borrowed(ONLY_SKIPPED);
            }
        }
        if self.case {
            s = Cow::Owned(s.to_lowercase());
        }
        match self.ws {
            0 => s,
            1 => {
                let lead = if s.starts_with(char::is_whitespace) { " " } else { "" };
                Cow::Owned(format!("{lead}{}", s.split_whitespace().collect::<Vec<_>>().join(" ")))
            }
            _ => Cow::Owned(s.split_whitespace().collect()),
        }
    }
    fn dull(&self, key: &str) -> bool {
        key == ONLY_SKIPPED || self.blank && key.trim().is_empty()
    }
    fn keys<'a>(&self, t: &'a Text) -> Vec<Cow<'a, str>> {
        t.lines().into_iter().map(|x| self.key(x.0)).collect()
    }
}

fn sameness(a: &[u8], b: &[u8], rules: &Rules) -> Sameness {
    if a == b {
        return Sameness::Same;
    }
    let (Some(a), Some(b)) = (Text::parse(a), Text::parse(b)) else { return Sameness::Diff };
    if a.lines().iter().map(|x| x.0).eq(b.lines().iter().map(|x| x.0)) {
        return Sameness::Format;
    }
    let (x, y) = (rules.keys(&a), rules.keys(&b));
    let same = x.iter().filter(|k| !rules.dull(k)).eq(y.iter().filter(|k| !rules.dull(k)));
    if same { Sameness::Ignored } else { Sameness::Diff }
}

// 구간의 종류: 화면(compare.js의 rowsFromOps)과 같은 값
const CHANGED: u8 = 0;
const EQUAL: u8 = 1;
/// 무시하기로 한 줄(빈 줄, 무시할 글자뿐인 줄)
const SKIPPED: u8 = 2;
/// 내용은 다르지만 사용자가 서로 맞춘 줄
const PAIRED: u8 = 3;

#[derive(Default)]
struct Ops(Vec<(Range<usize>, Range<usize>, u8)>);

impl Ops {
    fn push(&mut self, a: Range<usize>, b: Range<usize>, tag: u8) {
        if a.is_empty() && b.is_empty() {
            return;
        }
        match self.0.last_mut() {
            Some(l) if l.2 == tag && tag != PAIRED && l.0.end == a.start && l.1.end == b.start => {
                l.0.end = a.end;
                l.1.end = b.end;
            }
            _ => self.0.push((a, b, tag)),
        }
    }
    /// 두 구간이 모두 무시할 빈 줄이다. 짝이 맞는 만큼은 나란히 두고 남는 줄은 한쪽에만 둔다.
    fn gap(&mut self, a: Range<usize>, b: Range<usize>) {
        let n = a.len().min(b.len());
        self.push(a.start..a.start + n, b.start..b.start + n, EQUAL);
        self.push(a.start + n..a.end, b.start + n..b.end, SKIPPED);
    }
}

fn diff_ops(rules: &Rules, a: &[Cow<str>], b: &[Cow<str>]) -> Vec<(Range<usize>, Range<usize>, u8)> {
    let deadline = Instant::now() + DIFF_TIME;
    let mut out = Ops::default();
    let (mut ca, mut cb) = (0, 0);
    let points = rules.sync.iter().filter(|p| p.0 < a.len() && p.1 < b.len());
    for (sa, sb) in points.copied().chain([(a.len(), b.len())]) {
        // 무시할 빈 줄을 뺀 줄끼리 비교한 뒤, 뺀 줄을 제자리에 다시 넣는다
        let pick = |k: &[Cow<str>], r: Range<usize>| r.filter(|i| !rules.dull(&k[*i])).collect::<Vec<_>>();
        let (ia, ib) = (pick(a, ca..sa), pick(b, cb..sb));
        let (ka, kb): (Vec<&str>, Vec<&str>) = (ia.iter().map(|i| &*a[*i]).collect(), ib.iter().map(|i| &*b[*i]).collect());
        for o in capture_diff_slices_deadline(Algorithm::Myers, &ka, &kb, Some(deadline)) {
            let (x, y) = (o.old_range(), o.new_range());
            if o.tag() == similar::DiffTag::Equal {
                for (i, j) in x.zip(y) {
                    out.gap(ca..ia[i], cb..ib[j]);
                    out.push(ia[i]..ia[i] + 1, ib[j]..ib[j] + 1, EQUAL);
                    (ca, cb) = (ia[i] + 1, ib[j] + 1);
                }
                continue;
            }
            let span = |ix: &[usize], r: Range<usize>, cur: usize| if r.is_empty() { cur..cur } else { ix[r.start]..ix[r.end - 1] + 1 };
            let (x, y) = (span(&ia, x, ca), span(&ib, y, cb));
            out.gap(ca..x.start, cb..y.start);
            (ca, cb) = (x.end, y.end);
            out.push(x, y, CHANGED);
        }
        out.gap(ca..sa, cb..sb);
        (ca, cb) = (sa, sb);
        if sa < a.len() && sb < b.len() {
            out.push(sa..sa + 1, sb..sb + 1, if a[sa] == b[sb] { EQUAL } else { PAIRED });
            (ca, cb) = (sa + 1, sb + 1);
        }
    }
    out.0
}

// ---------------------------------------------------------------- 읽기

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| Err(no_local().into()))
}

fn no_local() -> &'static str {
    tr("내 PC 파일을 읽지 못했습니다.", "Could not read the file on My PC.")
}
fn only_regular() -> &'static str {
    tr("일반 파일만 비교할 수 있습니다.", "Only regular files can be compared.")
}

fn local_file(path: &str) -> Result<(PathBuf, u64), String> {
    let p = Path::new(path);
    if !p.is_absolute() || path.contains('\0') {
        return Err(tr("파일의 전체 경로가 필요합니다.", "A full file path is required.").into());
    }
    let md = fs::metadata(p).map_err(|_| no_local())?;
    if !md.is_file() {
        return Err(only_regular().into());
    }
    Ok((p.to_path_buf(), md.len()))
}

fn read_local(p: &Path) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    fs::File::open(p).and_then(|f| f.take(MAX_TEXT + 1).read_to_end(&mut data)).map_err(|_| no_local())?;
    Ok(data)
}

async fn remote_size(fs: &dyn Sftp, path: &str) -> Result<u64, String> {
    let st = fs.stat(path).await.map_err(|e| e.to_string())?.ok_or_else(|| RemoteError::NotFound.to_string())?;
    // 장치나 파이프는 읽기가 끝나지 않을 수 있다
    if st.is_dir || st.mode.is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000)) {
        return Err(only_regular().into());
    }
    Ok(st.size)
}

/// 서버 파일을 끝까지 읽으며 조각을 넘긴다. limit를 넘으면 실패한다.
async fn read_remote(fs: &dyn Sftp, path: &str, limit: u64, mut f: impl FnMut(&[u8])) -> Result<u64, String> {
    let mut r = fs.open_read(path).await.map_err(|e| e.to_string())?;
    let mut n = 0;
    while let Some(part) = r.read().await.map_err(|e| e.to_string())? {
        n += part.len() as u64;
        if n > limit {
            return Err(too_large());
        }
        f(&part);
    }
    Ok(n)
}

fn too_large() -> String {
    tr("파일이 커서 비교하지 못했습니다.", "The file is too large to compare.").into()
}

/// 두 파일이 같은지 확인한다. on_read는 서버 파일의 내용을 받기 직전에 부른다(감사 기록용).
/// 큰 파일은 크기가 다르면 내용을 받지 않고, 같으면 해시로 비교한다(무시 규칙은 쓰지 않는다).
/// 돌려주는 값은 (결과, 내 PC 파일 크기, 서버 파일 크기)다.
pub async fn check(
    fs: &dyn Sftp, local: &str, remote: &str, limit: u64, rules: &Rules, on_read: &dyn Fn(),
) -> Result<(Sameness, u64, u64), String> {
    let remote = check_remote_path(remote).map_err(|e| e.0)?;
    let l = local.to_string();
    let (path, lsize) = blocking(move || local_file(&l)).await?;
    let rsize = remote_size(fs, &remote).await?;
    if lsize.max(rsize) <= MAX_TEXT {
        on_read();
        let mut data = Vec::new();
        read_remote(fs, &remote, MAX_TEXT, |p| data.extend(p)).await?;
        let mine = blocking(move || read_local(&path)).await?;
        return Ok((sameness(&mine, &data, rules), lsize, rsize));
    }
    if lsize != rsize {
        return Ok((Sameness::Diff, lsize, rsize));
    }
    if rsize > limit {
        return Err(too_large());
    }
    on_read();
    let mut h = sha2::Sha256::new();
    read_remote(fs, &remote, limit, |p| h.update(p)).await?;
    let sha = blocking(move || hash_file(&path).map(|x| x.0).map_err(|_| no_local().into())).await?;
    Ok((if sha == hex::encode(h.finalize()) { Sameness::Same } else { Sameness::Diff }, lsize, rsize))
}

/// 비교 창에 보일 두 파일의 줄과 다른 곳. ops는 [내 PC 시작, 끝, 서버 시작, 끝, 종류] 목록이다.
pub async fn open(fs: &dyn Sftp, local: &str, remote: &str, rules: &Rules, on_read: &dyn Fn()) -> Result<Value, String> {
    let remote = check_remote_path(remote).map_err(|e| e.0)?;
    let l = local.to_string();
    let (path, lsize) = blocking(move || local_file(&l)).await?;
    let link = fs.lstat(&remote).await.map_err(|e| e.to_string())?.is_some_and(|s| s.is_link);
    if lsize.max(remote_size(fs, &remote).await?) > MAX_TEXT {
        return Err(tr("파일이 커서(1MB 초과) 다른 부분을 보여 줄 수 없습니다.", "The differences cannot be shown because the file is too large (over 1 MB).").into());
    }
    on_read();
    let mut data = Vec::new();
    read_remote(fs, &remote, MAX_TEXT, |p| data.extend(p)).await?;
    let mine = blocking(move || read_local(&path)).await?;
    view(&mine, &data, link, rules)
}

fn view(local: &[u8], remote: &[u8], link: bool, rules: &Rules) -> Result<Value, String> {
    let (Some(a), Some(b)) = (Text::parse(local), Text::parse(remote)) else {
        return Err(tr("텍스트 파일이 아니어서 다른 부분을 보여 줄 수 없습니다.", "The differences cannot be shown because it is not a text file.").into());
    };
    let ops: Vec<Value> = diff_ops(rules, &rules.keys(&a), &rules.keys(&b))
        .into_iter()
        .map(|(x, y, tag)| json!([x.start, x.end, y.start, y.end, tag]))
        .collect();
    // 다시 바이트로 바꿨을 때 원본과 다르면, 고르지 않은 줄까지 바뀌므로 저장하지 못하게 한다
    let exact = b.enc.encode(&b.text).is_ok_and(|x| x == remote);
    let locked = if link {
        tr("서버 파일이 심볼릭 링크라 보기만 할 수 있습니다.", "The server file is a symbolic link, so it can only be viewed.")
    } else if !exact {
        tr("서버 파일의 인코딩을 그대로 되살릴 수 없어 보기만 할 수 있습니다.", "The server file's encoding cannot be reproduced exactly, so it can only be viewed.")
    } else {
        ""
    };
    Ok(json!({
        "ok": true, "status": sameness(local, remote, rules).as_str(), "ops": ops, "locked": locked,
        "local": a.to_json(local.len()), "remote": b.to_json(remote.len()), "sha": sha256_hex(remote),
    }))
}

#[cfg(test)]
#[path = "compare_tests.rs"]
mod tests;
