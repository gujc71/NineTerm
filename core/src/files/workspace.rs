//! AI가 쓰는 파일: 임시 폴더 하나와 채팅별 파일 목록.
//!
//! - 서버에서 받은 파일과 AI가 만들거나 고친 파일은 앱 데이터 폴더 아래 `temp` 하나에 두고, 앱을 시작하고 끝낼 때
//!   비운다. 다른 NineTerm이 실행 중이면 그 앱의 파일일 수 있어 비우지 않는다(TempStore).
//! - AI의 파일 도구는 경로가 아니라 **채팅의 파일 목록에 있는 이름**만 쓴다(Workspace). 목록에는 사용자가 붙인
//!   파일, 이 채팅에서 받은 파일, AI가 만든 파일만 들어간다. 다른 채팅이나 다른 서버의 파일은 보이지 않는다.
//! - 사용자가 붙인 내 PC 파일은 복사하지 않고 원본을 읽기만 한다. AI가 고치면 임시 폴더에 사본을 만든다.
//! - 이름도 검사한다: `..`, 절대 경로, `:`(대체 데이터 스트림), Windows 예약 이름을 거부한다.
//! - `.env`, 개인 키 같은 비밀 파일은 AI의 읽기, 분석, 전송을 모두 막는다(이름과 내용 앞부분으로 판단).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::bytes::Regex;
use unicode_general_category::{get_general_category, GeneralCategory as G};

use crate::lang::tr;
use crate::util::{clen, head};

/// 임시 폴더의 이름(앱 데이터 폴더 아래)
pub const TEMP_DIR: &str = "temp";
const LOCK_FILE: &str = "temp.lock";
/// 업로드하기 전 변경 내용(diff)을 보여 주려고 내려받은 원본을 두는 폴더(임시 폴더 안)
const ORIG_DIR: &str = ".orig";
const ORIG_MAX: u64 = 5 * 1024 * 1024;
const MAX_REL_CHARS: usize = 400;
const MAX_COMPONENT_CHARS: usize = 200;
const BAD_CHARS: &str = "<>:\"|?*";

/// 비밀 파일 이름(소문자로 비교). 보조 수단이며 내용 검사도 함께 한다.
const SECRET_NAME_PATTERNS: &[&str] = &[
    ".env", ".env.*", "*.env", "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "id_ecdsa_sk", "id_ed25519_sk",
    "*.pem", "*.key", "*.p12", "*.pfx", "*.ppk", "*.jks", "*.keystore", "*.kdbx", "*.gpg", "*.asc",
    ".netrc", "_netrc", ".pgpass", ".git-credentials", "credentials", "credentials.json",
    "*.secret", "secrets.*", ".htpasswd", "shadow", "gshadow",
];
const SECRET_DIRS: &[&str] = &[".ssh", ".gnupg", ".aws", ".azure", ".kube", ".docker"];

static SECRET_CONTENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----|PuTTY-User-Key-File-|-----BEGIN PGP PRIVATE KEY BLOCK-----",
    )
    .expect("정규식")
});

/// 경로로 쓸 수 없다. 메시지는 AI와 사용자에게 그대로 보여 준다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathError(pub String);

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PathError {}

pub fn perr<T>(s: impl Into<String>) -> Result<T, PathError> {
    Err(PathError(s.into()))
}

pub fn is_secret_name(name: &str) -> bool {
    let low = name.to_lowercase();
    SECRET_NAME_PATTERNS.iter().any(|p| match p.split_once('*') {
        None => low == *p,
        Some((a, b)) => low.len() >= a.len() + b.len() && low.starts_with(a) && low.ends_with(b),
    })
}

pub fn looks_secret_content(head: &[u8]) -> bool {
    SECRET_CONTENT.is_match(head)
}

pub fn read_head(p: &Path, n: u64) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    fs::File::open(p)?.take(n).read_to_end(&mut buf)?;
    Ok(buf)
}

pub fn looks_secret_file(p: &Path) -> bool {
    read_head(p, 64 * 1024).is_ok_and(|h| looks_secret_content(&h))
}

/// 제어 문자나 눈에 보이지 않는 문자.
pub fn is_invisible(c: char) -> bool {
    matches!(
        get_general_category(c),
        G::Control | G::Format | G::LineSeparator | G::ParagraphSeparator
    )
}

fn reserved(component: &str) -> bool {
    let base = component.split('.').next().unwrap_or("").trim_end_matches(' ').to_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$") {
        return true;
    }
    let rest = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT")).unwrap_or("");
    let mut it = rest.chars();
    matches!((it.next(), it.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
}

fn is_secret_dir(name: &str) -> bool {
    SECRET_DIRS.contains(&name.to_lowercase().as_str())
}

pub fn check_component(c: &str) -> Result<(), PathError> {
    if matches!(c, "" | "." | "..") {
        return perr(tr("경로에 빈 이름이나 '.', '..'을 쓸 수 없습니다.", "Paths cannot contain empty names, '.' or '..'."));
    }
    if clen(c) > MAX_COMPONENT_CHARS {
        return perr(tr("파일 이름이 너무 깁니다.", "The file name is too long."));
    }
    for ch in c.chars() {
        if is_invisible(ch) {
            return perr(tr("경로에 제어 문자나 보이지 않는 문자가 있습니다.", "The path contains control or invisible characters."));
        }
        if BAD_CHARS.contains(ch) {
            return perr(trf!("경로에 '{ch}' 문자를 쓸 수 없습니다(':'은 대체 데이터 스트림이 될 수 있습니다).", "Paths cannot contain the character '{ch}' (':' could mean an alternate data stream)."));
        }
    }
    if c.ends_with([' ', '.']) || c.starts_with(' ') {
        return perr(tr("이름 앞뒤에 공백이나 끝에 '.'을 둘 수 없습니다.", "Names cannot start or end with a space, or end with '.'."));
    }
    if reserved(c) {
        return perr(trf!("Windows 예약 이름은 쓸 수 없습니다: {c}", "Windows reserved names cannot be used: {c}"));
    }
    Ok(())
}

/// AI가 준 파일 이름(하위 폴더 모양도 됨)을 검사해 이름 목록으로 나눈다.
pub fn split_rel(rel: &str) -> Result<Vec<&str>, PathError> {
    if rel.trim().is_empty() {
        return perr(tr("경로를 입력하세요.", "Enter a path."));
    }
    if clen(rel) > MAX_REL_CHARS {
        return perr(tr("경로가 너무 깁니다.", "The path is too long."));
    }
    if rel.contains('\0') {
        return perr(tr("경로에 NUL 문자가 있습니다.", "The path contains a NUL character."));
    }
    let b = rel.as_bytes();
    if rel.starts_with(['/', '\\']) || (b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':') {
        return perr(tr("절대 경로는 쓸 수 없습니다. 이 채팅의 파일 이름을 쓰세요.", "Absolute paths cannot be used. Use a file name from this chat."));
    }
    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    for p in &parts {
        check_component(p)?;
    }
    Ok(parts)
}

/// 서버 파일 이름을 Windows에서 안전한 이름으로 바꾼다. (새 이름, 바뀌었는지)
pub fn safe_local_name(name: &str) -> (String, bool) {
    let mapped: String = name
        .chars()
        .map(|c| if is_invisible(c) || BAD_CHARS.contains(c) || c == '/' || c == '\\' { '_' } else { c })
        .collect();
    let mut s = mapped.trim().trim_end_matches([' ', '.']).to_string();
    if s.is_empty() {
        s = "download".into();
    }
    if reserved(&s) {
        s.insert(0, '_');
    }
    if clen(&s) > MAX_COMPONENT_CHARS {
        s = match s.rsplit_once('.') {
            Some((stem, ext)) if clen(ext) < 20 => {
                format!("{}.{ext}", head(stem, MAX_COMPONENT_CHARS - clen(ext) - 1))
            }
            _ => head(&s, MAX_COMPONENT_CHARS).to_string(),
        };
    }
    // 비밀 파일 이름이면 그대로 둔다(resolve에서 막힌다). 이름만 바꿔 우회하지 않는다.
    let changed = s != name;
    (s, changed)
}

/// 링크와 정션을 따라간 실제 경로(\\?\ 접두사 없이). 없는 경로이면 오류.
pub fn real_path(p: &Path) -> io::Result<PathBuf> {
    let r = fs::canonicalize(p)?;
    let mut it = r.components();
    let Some(Component::Prefix(pre)) = it.next() else { return Ok(r) };
    let base = match pre.kind() {
        Prefix::VerbatimDisk(d) => format!("{}:", d as char),
        Prefix::VerbatimUNC(h, s) => format!(r"\\{}\{}", h.to_string_lossy(), s.to_string_lossy()),
        _ => return Ok(r),
    };
    let mut out = std::ffi::OsString::from(base);
    out.push(it.as_path());
    Ok(PathBuf::from(out))
}

pub fn norm_case(p: &str) -> String {
    p.replace('/', "\\").to_lowercase()
}

pub fn unix_time(t: io::Result<SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

pub fn now_secs() -> i64 {
    unix_time(Ok(SystemTime::now()))
}

pub fn norm_path(p: &Path) -> String {
    norm_case(&p.to_string_lossy())
}

// ---------------------------------------------------------------- 임시 폴더

#[derive(Debug, Default)]
struct StoreState {
    /// 이미 쓰기로 한 파일 이름(소문자). 아직 만들지 않은 것도 있다
    taken: HashSet<String>,
    /// (서버, 서버 경로) → 내려받았을(또는 올렸을) 때의 해시
    known: HashMap<(String, String), String>,
    /// AI가 만들거나 고쳤지만 아직 서버에 올리지 않은 파일
    unsent: BTreeSet<PathBuf>,
}

/// 앱 전체가 함께 쓰는 임시 폴더. 접속이나 채팅마다 하위 폴더를 만들지 않는다.
#[derive(Debug)]
pub struct TempStore {
    pub root: PathBuf,
    /// 다른 NineTerm이 먼저 실행 중이면 이름이 겹치지 않게 앞에 붙인다
    prefix: String,
    lock: Mutex<Option<fs::File>>,
    state: Mutex<StoreState>,
}

/// 폴더 안을 비운다. 링크와 정션은 따라가지 않고 링크만 지운다. 못 지운 것이 있으면 다음에 다시 지운다.
fn clean(root: &Path) {
    let Ok(rd) = fs::read_dir(root) else { return };
    let mut left = 0;
    for e in rd.flatten() {
        let p = e.path();
        let r = match e.file_type() {
            Ok(t) if t.is_dir() => fs::remove_dir_all(&p),
            Ok(t) if t.is_symlink() => fs::remove_file(&p).or_else(|_| fs::remove_dir(&p)),
            _ => fs::remove_file(&p),
        };
        left += usize::from(r.is_err());
    }
    if left > 0 {
        log::warn!("temp folder: {left} item(s) could not be removed; will retry at next start");
    }
}

impl TempStore {
    /// 임시 폴더를 준비한다. 실행 중인 NineTerm이 이것뿐이면 남아 있던 파일을 지운다.
    pub fn open(data_dir: &Path) -> io::Result<Arc<Self>> {
        fs::create_dir_all(data_dir)?;
        let lock = fs::File::options().read(true).write(true).create(true).truncate(false).open(data_dir.join(LOCK_FILE))?;
        let alone = lock.try_lock().is_ok();
        let root = data_dir.join(TEMP_DIR);
        if fs::symlink_metadata(&root).is_ok_and(|m| m.is_symlink()) {
            return Err(io::Error::other(tr("임시 폴더 자리에 링크가 있습니다", "there is a link in place of the temporary folder"))); // 따라가서 다른 폴더를 비우지 않는다
        }
        fs::create_dir_all(&root)?;
        if alone {
            clean(&root);
            lock.unlock()?;
        }
        lock.lock_shared()?;
        let prefix = if alone { String::new() } else { format!("p{}-", std::process::id()) };
        let state = StoreState { taken: HashSet::from([ORIG_DIR.to_string()]), ..Default::default() };
        Ok(Arc::new(TempStore { root: real_path(&root)?, prefix, lock: Some(lock).into(), state: state.into() }))
    }

    /// 앱을 끝낸다. 실행 중인 다른 NineTerm이 없으면 임시 폴더를 비운다.
    pub fn close(&self) {
        let Some(lock) = self.lock.lock().unwrap().take() else { return };
        if lock.unlock().is_ok() && lock.try_lock().is_ok() {
            clean(&self.root);
        }
    }

    /// 겹치지 않는 새 파일 자리. 파일은 만들지 않는다.
    fn allocate(&self, name: &str) -> PathBuf {
        let mut st = self.state.lock().unwrap();
        let free = numbered(name).map(|n| format!("{}{n}", self.prefix)).find(|n| {
            !st.taken.contains(&n.to_lowercase()) && fs::symlink_metadata(self.root.join(n)).is_err()
        });
        let free = free.unwrap();
        st.taken.insert(free.to_lowercase());
        self.root.join(free)
    }

    /// AI가 만들거나 고쳤지만 서버에 올리지 않은 파일. 앱을 끝내면 지워지므로 먼저 알린다.
    pub fn unsent(&self) -> Vec<PathBuf> {
        self.state.lock().unwrap().unsent.iter().filter(|p| p.is_file()).cloned().collect()
    }

    fn set_unsent(&self, path: &Path, on: bool) {
        let mut st = self.state.lock().unwrap();
        if on {
            st.unsent.insert(path.to_path_buf());
        } else {
            st.unsent.remove(path);
        }
    }

    fn is_unsent(&self, path: &Path) -> bool {
        self.state.lock().unwrap().unsent.contains(path)
    }
}

/// 이름, 이름-2, 이름-3, … (확장자는 그대로)
fn numbered(name: &str) -> impl Iterator<Item = String> + '_ {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.contains('/') => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1u32..).map(move |i| if i == 1 { name.to_string() } else { format!("{stem}-{i}{ext}") })
}

// ---------------------------------------------------------------- 채팅의 파일 목록

/// 채팅의 파일 하나. AI에게는 name만 알린다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub path: PathBuf,
    /// 사용자가 붙인 내 PC 원본(읽기만 한다). 아니면 임시 폴더의 파일
    pub original: bool,
    /// 내려받은 파일이면 서버 경로와 그때의 해시
    remote: Option<(String, String)>,
}

/// AI가 파일을 쓸 자리. 쓴 뒤 `Workspace::wrote`로 목록에 넣는다.
#[derive(Debug, Clone)]
pub struct WriteTarget {
    pub name: String,
    pub path: PathBuf,
    /// 지금 내용이 있는 파일(새 파일이면 없음)
    pub source: Option<PathBuf>,
    /// 내 PC 원본 대신 사본에 쓴다
    pub copied: bool,
}

/// 채팅 하나가 쓸 수 있는 파일 목록. 복제해도 같은 목록을 가리킨다.
#[derive(Debug, Clone)]
pub struct Workspace {
    pub store: Arc<TempStore>,
    /// 접속한 서버. 다른 서버의 같은 경로와 섞이지 않게 한다
    server: String,
    items: Arc<Mutex<Vec<Item>>>,
}

fn secret_msg() -> &'static str {
    tr("비밀 정보가 들어 있을 수 있는 파일(.env, 개인 키 등)은 AI가 다룰 수 없습니다.", "The AI cannot handle files that may contain secrets (.env, private keys, etc.).")
}

/// 이름을 검사하고 `/`로 맞춘다.
pub(super) fn check_name(name: &str) -> Result<String, PathError> {
    let parts = split_rel(name)?;
    let (last, dirs) = parts.split_last().unwrap();
    if is_secret_name(last) || dirs.iter().any(|p| is_secret_dir(p)) {
        return perr(secret_msg());
    }
    Ok(parts.join("/"))
}

/// 사용자가 AI 요청에 붙이려는 내 PC 파일을 검사하고 실제 경로를 돌려준다. 비밀 파일은 거부한다.
pub fn check_original(src: &str) -> Result<PathBuf, PathError> {
    if !Path::new(src).is_absolute() {
        return perr(tr("파일의 전체 경로가 필요합니다.", "The full path of the file is required."));
    }
    let Ok(real) = real_path(Path::new(src)) else { return perr(tr("파일을 찾을 수 없습니다.", "File not found.")) };
    if !real.is_file() {
        return perr(tr("파일만 쓸 수 있습니다(폴더는 안 됨).", "Only files can be used (not folders)."));
    }
    // 고른 이름과 링크를 따라간 실제 이름을 모두 검사한다
    for p in [Path::new(src), &real] {
        let secret_dir = p.parent().is_some_and(|d| d.components().any(|c| is_secret_dir(&c.as_os_str().to_string_lossy())));
        if secret_dir || p.file_name().is_some_and(|n| is_secret_name(&n.to_string_lossy())) {
            return perr(secret_msg());
        }
    }
    check_content(&real)?;
    Ok(real)
}

/// 사용자가 요청이나 답에 적은 내 PC 파일 경로(`D:\...`)를 찾는다. (적은 경로, 쓸 수 있는 실제 경로)
/// 네트워크 경로(`\\서버`)는 확인만 해도 그 서버에 로그인 정보를 보낼 수 있어 찾지 않는다.
pub fn typed_files(text: &str, max: usize) -> Vec<(String, Result<PathBuf, PathError>)> {
    let mut out: Vec<(String, Result<PathBuf, PathError>)> = Vec::new();
    let (mut at, mut prev) = (0, None);
    while let Some(c) = text[at..].chars().next().filter(|_| out.len() < max) {
        let b = &text.as_bytes()[at..];
        let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
        if !drive || prev.is_some_and(|p: char| p.is_ascii_alphanumeric()) {
            at += c.len_utf8();
            prev = Some(c);
            continue;
        }
        let path = typed_path(&text[at..], prev);
        if !out.iter().any(|(p, _)| p == path) {
            out.push((path.to_string(), check_original(path)));
        }
        at += path.len();
        prev = path.chars().next_back();
    }
    out
}

/// 드라이브 문자로 시작하는 글에서 경로만 잘라 낸다. 따옴표로 감쌌으면 그 안 전체, 아니면 실제로 있는 가장 긴 파일.
/// `app.war를`처럼 붙여 쓴 조사는 떼지만, `app.log.1`이 없다고 `app.log`를 고르지는 않는다.
fn typed_path(s: &str, before: Option<char>) -> &str {
    let line = &s[..s.find(char::is_control).unwrap_or(s.len())];
    if let Some(end) = before.filter(|q| matches!(q, '"' | '\'' | '`')).and_then(|q| line.find(q)) {
        return &line[..end];
    }
    let end = line
        .char_indices()
        .enumerate()
        .skip(2)
        .find(|(n, (_, c))| *n >= 400 || "<>\"|?*:`".contains(*c))
        .map_or(line.len(), |(_, (i, _))| i);
    let body = &line[..end];
    let cut = |i: usize| {
        let last = body[..i].chars().next_back().unwrap_or(' ');
        let mut rest = body[i..].chars();
        let edge = match rest.next() {
            None => true,
            Some('.') => rest.next().is_none_or(char::is_whitespace),
            Some(c) => c.is_whitespace() || ",;)]}'".contains(c) || (!c.is_ascii() && last.is_ascii()),
        };
        // Windows는 이름 끝의 공백과 점을 무시하므로 그 앞에서 자른 것만 본다
        edge && !last.is_whitespace() && last != '.'
    };
    let ends: Vec<usize> = body.char_indices().map(|(i, _)| i).skip(3).chain([body.len()]).collect();
    ends.into_iter()
        .rev()
        .filter(|i| cut(*i))
        .map(|i| &body[..i])
        .find(|p| Path::new(p).is_file())
        .unwrap_or_else(|| &line[..line.find(char::is_whitespace).unwrap_or(line.len())])
}

pub fn check_content(p: &Path) -> Result<(), PathError> {
    let Ok(head) = read_head(p, 64 * 1024) else { return perr(tr("파일을 읽을 수 없습니다.", "The file cannot be read.")) };
    if looks_secret_content(&head) {
        return perr(tr("개인 키로 보이는 내용이 있어 AI가 다룰 수 없습니다.", "The AI cannot handle this file because it seems to contain a private key."));
    }
    Ok(())
}

impl Workspace {
    pub fn new(store: Arc<TempStore>, server: &str) -> Self {
        Workspace { store, server: server.into(), items: Arc::default() }
    }

    /// 테스트용: AI가 만든 파일처럼 임시 폴더에 쓰고 목록에 넣는다.
    #[cfg(test)]
    pub fn add(&self, name: &str, data: &[u8]) -> PathBuf {
        let t = self.write_target(name).unwrap();
        fs::write(&t.path, data).unwrap();
        self.wrote(&t);
        t.path
    }

    pub fn list(&self) -> Vec<Item> {
        self.items.lock().unwrap().iter().filter(|i| i.path.is_file()).cloned().collect()
    }

    fn find(&self, name: &str) -> Option<Item> {
        let low = name.to_lowercase();
        self.items.lock().unwrap().iter().find(|i| i.name.to_lowercase() == low).cloned()
    }

    fn free_name(&self, name: &str) -> String {
        numbered(name).find(|n| self.find(n).is_none()).unwrap()
    }

    fn put(&self, item: Item) {
        let mut items = self.items.lock().unwrap();
        let low = item.name.to_lowercase();
        match items.iter_mut().find(|i| i.name.to_lowercase() == low) {
            Some(i) => *i = item,
            None => items.push(item),
        }
    }

    /// 목록에 있는 파일만 돌려준다. 목록에 넣은 뒤 링크로 바뀌었거나 비밀 내용이 들어왔으면 거부한다.
    pub fn existing(&self, name: &str) -> Result<Item, PathError> {
        let name = check_name(name)?;
        let gone = || {
            perr(trf!(
                "이 채팅에서 쓸 수 있는 파일이 아닙니다: {name} (앱을 끝내면 임시 파일은 지워집니다. 서버 파일이면 다시 \
                 받고, 내 PC 파일이면 사용자에게 전체 경로를 물으세요)", "This file is not available in this chat: {name} (temporary files are deleted when the app closes; download a server file again, or ask the user for the full path of a My PC file)"
            ))
        };
        let Some(item) = self.find(&name) else { return gone() };
        let Ok(real) = real_path(&item.path) else { return gone() };
        if norm_path(&real) != norm_path(&item.path) || !real.is_file() {
            return perr(trf!("파일이 다른 곳을 가리키는 링크로 바뀌었습니다: {name}", "The file has turned into a link pointing elsewhere: {name}"));
        }
        check_content(&real)?;
        Ok(item)
    }

    /// 사용자가 붙인 내 PC 원본을 목록에 넣는다(check_original을 거친 경로). 복사하지 않는다. AI가 쓸 이름을 돌려준다.
    pub fn attach(&self, real: &Path) -> String {
        self.attach_as(real, &safe_local_name(&real.file_name().unwrap_or_default().to_string_lossy()).0)
    }

    /// attach와 같고, 폴더째 붙인 파일이면 폴더 이름부터의 상대 경로(`logs/app.log`)를 이름으로 쓴다.
    pub fn attach_as(&self, real: &Path, name: &str) -> String {
        let same = self.items.lock().unwrap().iter().find(|i| norm_path(&i.path) == norm_path(real)).map(|i| i.name.clone());
        if let Some(n) = same {
            return n;
        }
        let name = self.free_name(name);
        self.put(Item { name: name.clone(), path: real.to_path_buf(), original: true, remote: None });
        name
    }

    /// AI가 쓸 자리를 정한다. 내 PC 원본과 다른 채팅의 파일은 건드리지 않는다.
    pub fn write_target(&self, name: &str) -> Result<WriteTarget, PathError> {
        let name = check_name(name)?;
        let source = match self.find(&name) {
            Some(i) if i.path.is_file() => Some(self.existing(&name)?),
            _ => None,
        };
        let copied = source.as_ref().is_some_and(|i| i.original);
        let path = match &source {
            Some(i) if !i.original => i.path.clone(),
            _ => self.store.allocate(name.rsplit('/').next().unwrap()),
        };
        Ok(WriteTarget { name, path, source: source.map(|i| i.path), copied })
    }

    /// AI가 파일을 썼다.
    pub fn wrote(&self, t: &WriteTarget) {
        let remote = self.find(&t.name).and_then(|i| i.remote);
        self.put(Item { name: t.name.clone(), path: t.path.clone(), original: false, remote });
        self.store.set_unsent(&t.path, true);
    }

    /// 내려받을 자리: (이름, 경로, 덮어쓰는지). AI가 이름을 정했거나(named) 같은 서버 파일을 다시 받을 때만 덮어쓴다.
    /// 내 PC 원본은 덮어쓰지 않고, 이름을 정하지 않았으면 AI가 고친 파일도 덮어쓰지 않는다.
    pub fn download_target(&self, name: &str, remote: &str, named: bool) -> Result<(String, PathBuf, bool), PathError> {
        let name = check_name(name)?;
        if let Some(i) = self.find(&name) {
            let again = i.remote.as_ref().is_some_and(|r| r.0 == remote) && !self.store.is_unsent(&i.path);
            if !i.original && (named || again) {
                let exists = i.path.is_file();
                return Ok((i.name, i.path, exists));
            }
        }
        let name = self.free_name(&name);
        let path = self.store.allocate(name.rsplit('/').next().unwrap());
        Ok((name, path, false))
    }

    pub fn downloaded(&self, name: &str, path: &Path, remote: &str, sha256: &str) {
        self.put(Item {
            name: name.into(), path: path.into(), original: false, remote: Some((remote.into(), sha256.into())),
        });
        self.store.set_unsent(path, false);
    }

    /// 받은 파일을 목록에서 빼고 지운다(비밀 내용이 든 파일을 받았을 때).
    pub fn discard(&self, name: &str) {
        let Some(i) = self.find(name).filter(|i| !i.original) else { return };
        self.items.lock().unwrap().retain(|x| x.name != i.name);
        let _ = fs::remove_file(i.path);
    }

    /// 업로드를 마쳤다. 서버 파일이 이제 이 파일과 같다.
    pub fn uploaded(&self, path: &Path, remote: &str, sha256: &str) {
        // 같은 서버 파일의 다른 사본은 그대로 둔다(예전 내용을 바탕으로 한 사본이 비교 없이 덮어쓰지 않게)
        if let Some(i) = self.items.lock().unwrap().iter_mut().find(|i| i.path == path) {
            i.remote = Some((remote.into(), sha256.into()));
        }
        self.store.set_unsent(path, false);
    }

    // ------------------------------------------------------------ 서버 파일이 바뀌었는지 비교할 해시와 원본

    /// 이 서버 파일을 내려받았을(또는 올렸을) 때의 해시. 올릴 파일의 바탕이 된 해시가 있으면 그것을 쓴다.
    pub fn known_sha(&self, remote: &str, local: &Path) -> Option<String> {
        let own = self.items.lock().unwrap().iter().find(|i| i.path == local).and_then(|i| i.remote.clone());
        if let Some((_, sha)) = own.filter(|(r, _)| r == remote) {
            return Some(sha);
        }
        self.store.state.lock().unwrap().known.get(&(self.server.clone(), remote.to_string())).cloned()
    }

    /// 비교 창에서 저장할 내용을 잠깐 담는 임시 파일. 채팅의 파일 목록에 넣지 않으며 부른 쪽이 지운다.
    pub fn scratch(&self, name: &str, data: &[u8]) -> io::Result<PathBuf> {
        let path = self.store.allocate(&safe_local_name(name).0);
        fs::write(&path, data).map(|_| path)
    }

    pub fn remember(&self, remote: &str, sha256: &str) {
        self.store.state.lock().unwrap().known.insert((self.server.clone(), remote.into()), sha256.into());
    }

    pub fn orig_path(&self, sha256: &str) -> PathBuf {
        self.store.root.join(ORIG_DIR).join(sha256)
    }

    pub fn keep_original(&self, src: &Path, sha256: &str) {
        let dst = self.orig_path(sha256);
        if dst.exists() || fs::metadata(src).map_or(true, |m| m.len() > ORIG_MAX) {
            return;
        }
        let _ = fs::create_dir_all(dst.parent().unwrap()).and_then(|_| fs::copy(src, dst).map(|_| ()));
    }
}

/// 이 경로가 있는 디스크의 여유 공간.
pub fn disk_free(dir: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut(),
        )
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(free) }
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
