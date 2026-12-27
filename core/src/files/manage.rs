//! 파일 탭의 오른쪽 클릭 메뉴: 새 폴더, 새 파일, 이름 바꾸기, 권한, 폴더 안 훑기, 텍스트 보기.
//!
//! - 사용자가 화면에서 직접 하는 일이라 승인을 받지 않는다. AI 도구가 아니며 결과를 AI에 보내지 않는다.
//! - 서버를 바꾸는 일은 control.rs가 발급한 Manage 증표가 유효할 때만 한다.
//! - 훑기와 보기는 읽기만 한다. 본 내용을 파일로 저장하거나 다른 프로그램으로 열지 않는다.
//! - 이미 있는 파일이나 폴더를 덮어쓰지 않는다. 심볼릭 링크는 따라 들어가지 않는다.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{json, Value};

use crate::lang::tr;
use super::browse::DeleteResult;
use super::sftp::{RemoteError, Sftp};
use super::transfer::{check_remote_path, decode_text, join_posix, split_posix, Active, Guard, Halt, Step};
use super::workspace::{check_component, check_name, is_invisible, perr, safe_local_name, PathError};
use crate::session::control::{Kind, TransferGrant};
use crate::session::manager::Session;
use crate::util::{as_int, clen};

/// 한 번에 다룰 수 있는 항목 수(폴더 안의 것 포함)
pub const MAX_TREE: usize = 10_000;
const MAX_DEPTH: usize = 64;
const MAX_VIEW_BYTES: usize = 512 * 1024;
const MAX_VIEW_LINES: usize = 5000;

// ---------------------------------------------------------------- 폴더 안 훑기

/// 고른 폴더 안의 항목. rel은 받는 쪽에서 쓸 상대 경로(고른 폴더 이름부터)다.
#[derive(Default)]
pub struct Tree {
    dirs: Vec<Value>,
    files: Vec<Value>,
    /// 이름을 다룰 수 없는 항목 수
    bad: usize,
    /// 읽지 못한 폴더
    unread: Vec<String>,
    /// 제외 규칙에 맞아 건너뛴 항목 수
    excluded: usize,
}

/// 폴더를 훑을 때 뺄 이름(비교 창에서만 쓴다. 전송과 삭제는 빼지 않는다). `*`와 `?`를 쓸 수 있고 대소문자는
/// 구분하지 않는다. `/`가 있으면 고른 폴더부터의 상대 경로와, 없으면 이름과 비교한다.
#[derive(Debug, Clone, Default)]
pub struct Exclude(Vec<String>);

impl Exclude {
    pub fn parse(s: &str) -> Self {
        Exclude(s.chars().take(500).collect::<String>().split(',')
            .map(|p| p.trim().trim_matches('/').to_lowercase()).filter(|p| !p.is_empty()).collect())
    }
    /// rel: 고른 폴더부터의 상대 경로('/' 또는 '\\'로 나눔, 고른 폴더 이름은 뺀 것)
    fn hit(&self, rel: &str) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let rel = rel.replace('\\', "/").to_lowercase();
        let name = rel.rsplit('/').next().unwrap_or("");
        self.0.iter().any(|p| wild(p, if p.contains('/') { &rel } else { name }))
    }
}

/// `*`는 여러 글자, `?`는 한 글자
fn wild(p: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (p.chars().collect(), s.chars().collect());
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < s.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            (i, j) = (i + 1, j + 1);
        } else if let Some((si, sj)) = star {
            star = Some((si, sj + 1));
            (i, j) = (si + 1, sj + 1);
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// 고른 폴더 이름을 뺀 상대 경로
fn inner(rel: &str) -> &str {
    rel.find(['/', '\\']).map_or("", |i| &rel[i + 1..])
}

impl Tree {
    fn dir(&mut self, path: &str, rel: &str) -> Result<(), String> {
        self.dirs.push(json!({"path": path, "rel": rel}));
        self.check()
    }
    /// kind: file / link / other(소켓, 장치 등)
    fn file(&mut self, path: &str, rel: &str, size: u64, mtime: Option<i64>, kind: &str) -> Result<(), String> {
        self.files.push(json!({"path": path, "rel": rel, "size": size, "mtime": mtime, "kind": kind}));
        self.check()
    }
    fn check(&self) -> Result<(), String> {
        if self.dirs.len() + self.files.len() + self.bad > MAX_TREE {
            return Err(trf!("폴더 안의 항목이 {MAX_TREE}개를 넘어 한 번에 다룰 수 없습니다. 하위 폴더로 나눠서 하세요.", "The folders contain more than {MAX_TREE} items, too many to handle at once. Do it one subfolder at a time."));
        }
        Ok(())
    }
    pub fn count(&self) -> (usize, usize) {
        (self.files.len(), self.dirs.len())
    }
    pub fn to_json(&self) -> Value {
        json!({"dirs": self.dirs, "files": self.files, "bad": self.bad, "unread": self.unread, "excluded": self.excluded})
    }
}

/// AI 요청에 붙일 폴더 안의 파일.
#[derive(Default)]
pub struct FolderFiles {
    /// (전체 경로, AI가 쓸 이름, 크기). 이름은 폴더 이름부터의 상대 경로다
    pub files: Vec<(String, String, u64)>,
    /// 붙이지 않은 항목과 이유(사용자에게만 보인다)
    pub skipped: Vec<String>,
}

impl Tree {
    /// AI에 붙일 수 있는 파일만 고른다. 링크, 특수 파일, 비밀 파일 이름, 읽지 못한 폴더는 건너뛰고 이유를 남긴다.
    pub fn for_ai(self) -> FolderFiles {
        let mut out = FolderFiles::default();
        out.skipped.extend(self.unread.iter().map(|p| trf!("{p} (읽지 못한 폴더)", "{p} (folder could not be read)")));
        if self.bad > 0 {
            out.skipped.push(trf!("이름을 다룰 수 없는 항목 {}개", "{} item(s) with unusable names", self.bad));
        }
        for f in &self.files {
            let path = f["path"].as_str().unwrap_or("").to_string();
            let rel: Vec<String> =
                f["rel"].as_str().unwrap_or("").split(['/', '\\']).map(|c| safe_local_name(c).0).collect();
            match (f["kind"].as_str(), check_name(&rel.join("/"))) {
                (Some("file"), Ok(name)) => out.files.push((path, name, f["size"].as_u64().unwrap_or(0))),
                (Some("file"), Err(e)) => out.skipped.push(format!("{path} ({e})")),
                (Some("link"), _) => out.skipped.push(trf!("{path} (링크)", "{path} (link)")),
                _ => out.skipped.push(trf!("{path} (특수 파일)", "{path} (special file)")),
            }
        }
        out.files.sort_by(|a, b| a.1.cmp(&b.1));
        out
    }
}

fn too_deep(path: &str) -> String {
    trf!("폴더가 너무 깊어 다룰 수 없습니다: {path}", "The folder is nested too deeply: {path}")
}

/// 폴더 경로 목록(중복 없이).
pub fn check_dirs(v: &Value) -> Result<Vec<String>, PathError> {
    let list = v.as_array().filter(|a| !a.is_empty() && a.len() <= MAX_TREE);
    let Some(list) = list else { return perr(tr("폴더를 고르세요.", "Choose a folder.")) };
    let mut out: Vec<String> = Vec::new();
    for p in list {
        let p = p.as_str().unwrap_or("").to_string();
        if !out.contains(&p) {
            out.push(p);
        }
    }
    Ok(out)
}

/// 서버 폴더들의 안을 끝까지 훑는다(읽기만). 링크는 따라가지 않는다. rel은 Windows에서 쓸 수 있는 이름이다.
pub async fn tree_remote(fs: &dyn Sftp, roots: &[String], skip: &Exclude) -> Result<Tree, String> {
    let mut t = Tree::default();
    for root in roots {
        let root = check_remote_path(root).map_err(|e| e.0)?;
        match fs.lstat(&root).await.map_err(|e| e.to_string())? {
            Some(st) if st.is_dir && !st.is_link => {}
            _ => return Err(trf!("폴더가 아니거나 없습니다: {root}", "Not a folder, or it does not exist: {root}")),
        }
        let rel = safe_local_name(split_posix(&root).1).0;
        let mut stack = vec![(root, rel, 0)];
        while let Some((dir, rel, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                return Err(too_deep(&dir));
            }
            t.dir(&dir, &rel)?;
            let entries = match fs.listdir(&dir, MAX_TREE).await {
                Ok(e) => e,
                Err(RemoteError::Permission | RemoteError::NotFound) => {
                    t.unread.push(dir);
                    continue;
                }
                Err(e) => return Err(format!("{dir}: {e}")),
            };
            for e in entries {
                let path = join_posix(&dir, &e.name);
                if e.bad || check_remote_path(&path).is_err() {
                    t.bad += 1;
                    t.check()?;
                    continue;
                }
                let rel = format!("{rel}\\{}", safe_local_name(&e.name).0);
                if skip.hit(inner(&rel)) {
                    t.excluded += 1;
                    continue;
                }
                let regular = e.st.mode.is_none_or(|m| matches!(m & 0o170000, 0 | 0o100000));
                if e.st.is_link {
                    t.file(&path, &rel, 0, None, "link")?;
                } else if e.st.is_dir {
                    stack.push((path, rel, depth + 1));
                } else {
                    t.file(&path, &rel, e.st.size, e.mtime, if regular { "file" } else { "other" })?;
                }
            }
        }
    }
    Ok(t)
}

/// 내 PC 폴더들의 안을 끝까지 훑는다(읽기만). 링크와 정션은 따라가지 않는다. rel은 '/'로 나눈다.
pub fn tree_local(roots: &[String], skip: &Exclude) -> Result<Tree, String> {
    let mut t = Tree::default();
    for root in roots {
        let p = Path::new(root);
        let Some(name) = p.file_name().filter(|_| p.is_absolute()) else {
            return Err(tr("폴더의 전체 경로가 필요합니다(드라이브 전체는 안 됨).", "A full folder path is required (whole drives are not allowed).").into());
        };
        if !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.is_symlink()) {
            return Err(trf!("폴더가 아니거나 없습니다: {root}", "Not a folder, or it does not exist: {root}"));
        }
        let mut stack = vec![(p.to_path_buf(), name.to_string_lossy().into_owned(), 0)];
        while let Some((dir, rel, depth)) = stack.pop() {
            let shown = dir.to_string_lossy().into_owned();
            if depth > MAX_DEPTH {
                return Err(too_deep(&shown));
            }
            t.dir(&shown, &rel)?;
            let Ok(rd) = fs::read_dir(&dir) else {
                t.unread.push(shown);
                continue;
            };
            for e in rd {
                let Ok((e, md)) = e.and_then(|e| e.metadata().map(|m| (e, m))) else {
                    t.unread.push(shown.clone());
                    continue;
                };
                let (path, name) = (e.path(), e.file_name());
                let (Some(full), Some(name)) = (path.to_str(), name.to_str()) else {
                    t.bad += 1;
                    t.check()?;
                    continue;
                };
                let rel = format!("{rel}/{name}");
                if skip.hit(inner(&rel)) {
                    t.excluded += 1;
                    continue;
                }
                if md.is_symlink() {
                    t.file(full, &rel, 0, None, "link")?;
                } else if md.is_dir() {
                    stack.push((path, rel, depth + 1));
                } else {
                    t.file(full, &rel, md.len(), Some(super::workspace::unix_time(md.modified())), "file")?;
                }
            }
        }
    }
    Ok(t)
}

// ---------------------------------------------------------------- 만들기, 이름 바꾸기, 권한

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOp {
    /// exist_ok: 이미 폴더가 있으면 그대로 쓴다(폴더 단위 전송이 대상 폴더를 준비할 때)
    Mkdir { path: String, exist_ok: bool },
    Mkfile { path: String },
    Rename { path: String, name: String },
    Chmod { paths: Vec<String>, mode: u32 },
}

/// 새 이름 하나. 경로를 벗어나는 이름을 막는다.
fn check_remote_name(n: &str) -> Result<(), PathError> {
    if n.trim().is_empty() || matches!(n, "." | "..") {
        return perr(tr("이름을 입력하세요('.'이나 '..'은 쓸 수 없음).", "Enter a name ('.' and '..' are not allowed)."));
    }
    if n.contains('/') || n.chars().any(is_invisible) {
        return perr(tr("이름에 '/'나 제어 문자, 보이지 않는 문자를 쓸 수 없습니다.", "Names cannot contain '/', control characters or invisible characters."));
    }
    if n.len() > 255 {
        return perr(tr("이름이 너무 깁니다.", "The name is too long."));
    }
    Ok(())
}

fn check_local_name(n: &str) -> Result<(), PathError> {
    if n.contains(['\\', '/']) {
        return perr(tr("이름에 '\\'나 '/'를 쓸 수 없습니다.", "Names cannot contain '\\' or '/'."));
    }
    check_component(n)
}

fn check_local_path(p: &str) -> Result<String, PathError> {
    let path = Path::new(p);
    if clen(p) > 4096 || p.contains('\0') || !path.is_absolute() {
        return perr(tr("전체 경로가 필요합니다.", "A full path is required."));
    }
    // file_name()은 끝의 구분자를 무시하므로 마지막 이름을 직접 나눠 검사한다
    check_component(p.rsplit(['\\', '/']).next().unwrap_or(""))?;
    Ok(p.to_string())
}

impl FileOp {
    pub fn parse(remote: bool, v: &Value) -> Result<Self, PathError> {
        let one = |p: &Value| {
            let p = p.as_str().unwrap_or("");
            if remote { check_remote_path(p) } else { check_local_path(p) }
        };
        let named = |p: &Value| {
            let p = one(p)?;
            if remote {
                check_remote_name(split_posix(&p).1)?;
            }
            Ok(p)
        };
        match v["op"].as_str() {
            Some("mkdir") => Ok(FileOp::Mkdir { path: named(&v["path"])?, exist_ok: v["existOk"] == true }),
            Some("mkfile") => Ok(FileOp::Mkfile { path: named(&v["path"])? }),
            Some("rename") => {
                let name = v["name"].as_str().unwrap_or("").to_string();
                if remote { check_remote_name(&name)? } else { check_local_name(&name)? }
                Ok(FileOp::Rename { path: one(&v["path"])?, name })
            }
            Some("chmod") if remote => {
                let Some(mode) = as_int(&v["mode"]).filter(|m| (0..=0o7777).contains(m)) else {
                    return perr(tr("권한은 000부터 7777까지의 8진수여야 합니다.", "Permissions must be octal, from 000 to 7777."));
                };
                let list = v["paths"].as_array().filter(|a| !a.is_empty() && a.len() <= MAX_TREE);
                let Some(list) = list else { return perr(tr("권한을 바꿀 항목을 고르세요.", "Choose items to change permissions for.")) };
                Ok(FileOp::Chmod { paths: list.iter().map(one).collect::<Result<_, _>>()?, mode: mode as u32 })
            }
            _ => perr(tr("알 수 없는 파일 작업입니다.", "Unknown file operation.")),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            FileOp::Mkdir { .. } => "mkdir",
            FileOp::Mkfile { .. } => "mkfile",
            FileOp::Rename { .. } => "rename",
            FileOp::Chmod { .. } => "chmod",
        }
    }

    pub fn paths(&self) -> Vec<String> {
        match self {
            FileOp::Mkdir { path, .. } | FileOp::Mkfile { path } | FileOp::Rename { path, .. } => vec![path.clone()],
            FileOp::Chmod { paths, .. } => paths.clone(),
        }
    }

    /// 실행 과정에 보일 설명
    pub fn describe(&self) -> String {
        match self {
            FileOp::Mkdir { path, .. } => trf!("새 폴더: {path}", "New folder: {path}"),
            FileOp::Mkfile { path } => trf!("새 파일: {path}", "New file: {path}"),
            FileOp::Rename { path, name } => trf!("이름 바꾸기: {path} → {name}", "Rename: {path} → {name}"),
            FileOp::Chmod { paths, mode } => trf!("권한을 {mode:03o}(으)로: {}개", "Set permissions to {mode:03o}: {} item(s)", paths.len()),
        }
    }
}

fn exists_msg() -> &'static str {
    tr("같은 이름의 파일이나 폴더가 이미 있습니다.", "A file or folder with the same name already exists.")
}

/// 서버에서 실행한다. 항목마다 증표를 다시 확인하고, 요청을 보낸 뒤에는 결과를 끝까지 기다린다.
pub async fn run_remote(
    fs: &dyn Sftp, op: &FileOp, session: &Session, grant: &Rc<TransferGrant>, step: Step<'_>,
) -> Vec<DeleteResult> {
    let _active = Active::new();
    let g = Guard { session, grant };
    let paths = op.paths();
    let mut out = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let r = if grant.kind == Kind::Manage { one_remote(fs, op, path, &g).await } else { Err(Halt::Cancelled) };
        let (status, msg) = match r {
            Ok(x) => x,
            Err(Halt::Remote(e)) => ("failed", e.to_string()),
            Err(_) => {
                out.extend(paths[i..].iter().map(|p| DeleteResult::new(p, "cancelled", tr("멈춤 · 바꾸지 않음", "stopped · not changed"), None)));
                step(tr("멈췄습니다. 남은 항목은 바꾸지 않았습니다", "Stopped. The remaining items were not changed"));
                break;
            }
        };
        step(&format!("{path}: {msg}"));
        out.push(DeleteResult::new(path, status, msg, None));
    }
    out
}

async fn one_remote(fs: &dyn Sftp, op: &FileOp, path: &str, g: &Guard<'_>) -> Result<(&'static str, String), Halt> {
    let done = |s: &str| Ok(("done", s.to_string()));
    let failed = |s: &str| Ok(("failed", s.to_string()));
    let st = g.on(fs.lstat(path)).await?;
    match op {
        FileOp::Mkdir { exist_ok, .. } => {
            if st.is_some() {
                // 폴더를 가리키는 링크도 폴더로 쓸 수 있다
                if *exist_ok && g.on(fs.stat(path)).await?.is_some_and(|s| s.is_dir) {
                    return done(tr("폴더가 이미 있어 그대로 씀", "folder already exists, used as is"));
                }
                return failed(exists_msg());
            }
            g.check()?;
            fs.mkdir(path).await?;
            done(tr("폴더를 만듦", "folder created"))
        }
        FileOp::Mkfile { .. } => {
            if st.is_some() {
                return failed(exists_msg());
            }
            g.check()?;
            fs.create_empty(path).await?;
            done(tr("빈 파일을 만듦", "empty file created"))
        }
        FileOp::Rename { name, .. } => {
            if st.is_none() {
                return failed(tr("서버에 없습니다.", "Not found on the server."));
            }
            let dst = join_posix(split_posix(path).0, name);
            if g.on(fs.lstat(&dst)).await?.is_some() {
                return failed(exists_msg());
            }
            g.check()?;
            fs.rename_new(path, &dst).await?;
            done(&trf!("이름을 바꿈 → {dst}", "renamed → {dst}"))
        }
        FileOp::Chmod { mode, .. } => match st {
            None => failed(tr("서버에 없습니다.", "Not found on the server.")),
            Some(st) if st.is_link => Ok(("skipped", tr("심볼릭 링크의 권한은 바꾸지 않음", "permissions of symbolic links are not changed").into())),
            Some(st) => {
                g.check()?;
                fs.chmod(path, *mode).await?;
                let old = st.mode.map_or("?".into(), |m| format!("{:03o}", m & 0o7777));
                done(&trf!("권한을 바꿈 {old} → {mode:03o}", "permissions changed {old} → {mode:03o}"))
            }
        },
    }
}

/// 내 PC에서 실행한다(서버와 무관).
pub fn run_local(op: &FileOp) -> DeleteResult {
    let path = op.paths().remove(0);
    let r = match op {
        FileOp::Mkdir { exist_ok, .. } => match fs::create_dir(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && *exist_ok && Path::new(&path).is_dir() => {
                Ok(tr("폴더가 이미 있어 그대로 씀", "folder already exists, used as is").to_string())
            }
            r => r.map(|_| tr("폴더를 만듦", "folder created").into()),
        },
        FileOp::Mkfile { .. } => {
            fs::File::options().write(true).create_new(true).open(&path).map(|_| tr("빈 파일을 만듦", "empty file created").into())
        }
        FileOp::Rename { name, .. } => rename_local(Path::new(&path), name).map(|d| trf!("이름을 바꿈 → {}", "renamed → {}", d.display())),
        FileOp::Chmod { .. } => Err(io::ErrorKind::Unsupported.into()),
    };
    match r {
        Ok(msg) => DeleteResult::new(&path, "done", msg, None),
        Err(e) => {
            let msg = match e.kind() {
                io::ErrorKind::AlreadyExists => exists_msg(),
                io::ErrorKind::NotFound => tr("파일이나 폴더를 찾을 수 없습니다.", "File or folder not found."),
                io::ErrorKind::PermissionDenied => tr("권한이 없거나 다른 프로그램이 쓰고 있습니다.", "No permission, or another program is using it."),
                _ => tr("작업하지 못했습니다(다른 프로그램이 쓰고 있을 수 있음).", "The operation failed (another program may be using it)."),
            };
            DeleteResult::new(&path, "failed", msg, None)
        }
    }
}

/// 이미 있는 이름이면 실패한다(std의 rename은 덮어쓴다). 대소문자만 바꾸는 것은 된다.
fn rename_local(src: &Path, name: &str) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    let (Some(dir), Some(old)) = (src.parent(), src.file_name()) else { return Err(io::ErrorKind::NotFound.into()) };
    let real = fs::canonicalize(dir)?; // \\?\ 경로라 긴 경로도 된다
    let wide = |p: PathBuf| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (a, b) = (wide(real.join(old)), wide(real.join(name)));
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(a.as_ptr(), b.as_ptr(), 0) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(dir.join(name)) }
}

// ---------------------------------------------------------------- 텍스트 보기(읽기 전용)

/// 앞부분만 읽었으면 글자 중간에서 잘렸을 수 있으므로 마지막 줄바꿈까지만 쓴다.
fn view_json(path: &str, mut data: Vec<u8>, size: u64) -> Result<Value, String> {
    let mut cut = data.len() > MAX_VIEW_BYTES;
    if cut {
        data.truncate(MAX_VIEW_BYTES);
        if let Some(i) = data.iter().rposition(|b| *b == b'\n') {
            data.truncate(i + 1);
        }
    }
    // 줄바꿈이 없어 글자 중간에서 잘렸으면 끝의 몇 바이트를 버리고 다시 해석한다
    let spare = if cut { 3.min(data.len()) } else { 0 };
    let text = (0..=spare).find_map(|k| decode_text(&data[..data.len() - k]));
    let Some(text) = text else { return Err(tr("텍스트 파일이 아니어서 볼 수 없습니다.", "This cannot be viewed because it is not a text file.").into()) };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut rows: Vec<&str> = text.lines().take(MAX_VIEW_LINES + 1).collect();
    if rows.len() > MAX_VIEW_LINES {
        rows.pop();
        cut = true;
    }
    Ok(json!({"ok": true, "path": path, "size": size, "rows": rows, "truncated": cut}))
}

pub async fn view_remote(fs: &dyn Sftp, path: &str) -> Result<Value, String> {
    let path = check_remote_path(path).map_err(|e| e.0)?;
    let e = |e: RemoteError| e.to_string();
    let Some(st) = fs.stat(&path).await.map_err(e)? else { return Err(tr("서버에 파일이 없습니다.", "The file does not exist on the server.").into()) };
    // 장치나 파이프는 읽기가 끝나지 않을 수 있다
    if st.is_dir || st.mode.is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000)) {
        return Err(tr("일반 파일만 볼 수 있습니다.", "Only regular files can be viewed.").into());
    }
    let mut data = Vec::new();
    let mut r = fs.open_read(&path).await.map_err(e)?;
    while data.len() <= MAX_VIEW_BYTES {
        let Some(part) = r.read().await.map_err(e)? else { break };
        data.extend(part);
    }
    view_json(&path, data, st.size)
}

pub fn view_local(path: &str) -> Result<Value, String> {
    let p = Path::new(path);
    if !p.is_absolute() || path.contains('\0') {
        return Err(tr("파일의 전체 경로가 필요합니다.", "A full file path is required.").into());
    }
    let md = fs::metadata(p).map_err(|_| tr("파일을 읽지 못했습니다.", "Could not read the file."))?;
    if !md.is_file() {
        return Err(tr("일반 파일만 볼 수 있습니다.", "Only regular files can be viewed.").into());
    }
    let mut data = Vec::new();
    fs::File::open(p)
        .and_then(|f| f.take(MAX_VIEW_BYTES as u64 + 1).read_to_end(&mut data))
        .map_err(|_| tr("파일을 읽지 못했습니다.", "Could not read the file."))?;
    view_json(path, data, md.len())
}

#[cfg(test)]
#[path = "manage_tests.rs"]
mod tests;
