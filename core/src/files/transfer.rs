//! SFTP 업로드, 다운로드.
//!
//! - 같은 SSH 연결의 SFTP 채널만 쓴다. SFTP를 쓰는 곳은 이 모듈과 manage.rs(새 폴더, 이름 바꾸기 등),
//!   compare.rs와 edit.rs(비교하거나 편집하려고 읽기만)뿐이다.
//! - control.rs가 발급한 전송 증표(TransferGrant)가 유효할 때만 전송하고, 기다릴 때마다 다시 확인한다.
//!   제어권이 사용자에게 돌아가면 증표가 무효가 되어 멈춘다.
//! - 승인 화면 정보(plan_*)는 로컬 정보만으로 만든다. 승인 전에는 서버에 아무 요청도 보내지 않는다.
//! - 업로드: 로컬 해시 재확인 → 서버 파일이 내려받았을 때와 같은지 확인 → 백업 → 같은 폴더의 임시 이름으로
//!   올림 → 크기 확인 → 기존 권한 유지 → 이름 바꾸기. 대상이 심볼릭 링크이면 멈춘다.
//!   권한이 부족하면 우회하지 않고 /tmp에 올린 뒤 sudo 명령을 따로 승인받게 한다.
//! - 다운로드: 크기 상한, 로컬 디스크 여유 확인, 임시 파일에 받은 뒤 이름 바꾸기. 받은 파일을 열거나 실행하거나
//!   압축을 풀지 않는다. Windows가 인터넷에서 받은 파일로 다루도록 Zone.Identifier를 붙인다.
//! - 취소되거나 연결이 끊기면 임시 파일을 지우고, 지우지 못하면 위치를 알린다. 기존 파일은 건드리지 않는다.

use std::fs;
use std::future::Future;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use serde_json::{json, Value};
use sha2::Digest;

use crate::lang::tr;
use super::browse::DeleteResult;
use super::diff;
use super::sftp::{RResult, RStat, RemoteError, Sftp};
use super::workspace::{
    disk_free, is_invisible, is_secret_name, looks_secret_file, perr, real_path, safe_local_name, PathError,
    Workspace,
};
use crate::session::base::Transport;
use crate::session::control::{Kind, TransferGrant};
use crate::session::manager::Session;
use crate::store::db::TransferRecord;
use crate::util::{clen, monotonic, random_hex};

const CHUNK: usize = 64 * 1024;
const DISK_MARGIN: u64 = 50 * 1024 * 1024;
const MAX_DIFF_BYTES: usize = 1024 * 1024;
const MAX_DIFF_LINES: usize = 2000;
const MAX_REMOTE_PATH: usize = 1024;
/// 서버 폴더 목록에서 보여 줄 최대 항목 수
const MAX_LIST: usize = 5000;
/// 목록의 심볼릭 링크 중 대상(폴더인지)을 확인할 최대 개수
const MAX_LINK_STAT: usize = 300;

/// 전송의 각 단계를 사용자 화면에 알린다(모든 실행 과정을 사용자가 볼 수 있어야 한다)
pub type Step<'a> = &'a dyn Fn(&str);
pub type Progress<'a> = &'a dyn Fn(u64, Option<u64>);

/// 세션 Transport의 SSH 연결에서 SFTP 채널을 연다(텔넷은 지원하지 않음).
pub async fn open_remote(transport: &dyn Transport) -> RResult<Rc<dyn Sftp>> {
    if !transport.supports_sftp() {
        return Err(RemoteError::msg(tr("이 접속은 파일 전송을 지원하지 않습니다(텔넷 등).", "This connection does not support file transfer (telnet etc.).")));
    }
    transport.open_sftp().await.map_err(|_| {
        RemoteError::msg(tr("SFTP 채널을 열지 못했습니다(서버에서 SFTP를 끈 경우일 수 있음).", "Could not open an SFTP channel (SFTP may be turned off on the server)."))
    })
}

// ---------------------------------------------------------------- 경로, 해시

fn remote_chars_ok(p: &str) -> Result<(), PathError> {
    if clen(p) > MAX_REMOTE_PATH {
        return perr(tr("서버 경로가 너무 깁니다.", "The server path is too long."));
    }
    if p.chars().any(is_invisible) {
        return perr(tr("서버 경로에 제어 문자나 보이지 않는 문자가 있습니다.", "The server path contains control or invisible characters."));
    }
    Ok(())
}

/// 서버 경로 검사. 절대 경로만 받는다(승인 화면에 전체 경로를 보여야 하므로 서버에 묻지 않는다).
pub fn check_remote_path(p: &str) -> Result<String, PathError> {
    if p.trim().is_empty() {
        return perr(tr("서버 경로를 입력하세요.", "Enter a server path."));
    }
    remote_chars_ok(p)?;
    if !p.starts_with('/') {
        return perr(tr("서버 경로는 /로 시작하는 절대 경로여야 합니다(~ 나 상대 경로는 쓸 수 없음).", "The server path must be absolute, starting with / (~ and relative paths are not allowed)."));
    }
    let parts: Vec<&str> = p.split('/').filter(|x| !x.is_empty()).collect();
    if parts.is_empty() {
        return perr(tr("서버 경로가 파일을 가리키지 않습니다.", "The server path does not point to a file."));
    }
    if parts.iter().any(|x| matches!(*x, "." | "..")) {
        return perr(tr("서버 경로에 '.'이나 '..'을 쓸 수 없습니다.", "The server path cannot contain '.' or '..'."));
    }
    if p.ends_with('/') {
        return perr(tr("서버 경로가 폴더로 끝납니다. 파일 이름까지 쓰세요.", "The server path ends with a folder. Include the file name."));
    }
    Ok(format!("/{}", parts.join("/")))
}

/// 프롬프트에 넣을 `less '경로'`나 `vi '경로'`. 작은따옴표로 감싸 셸이 경로의 특수 문자를 해석하지 않게 한다. Enter는 없다.
pub fn open_command(program: &str, p: &str) -> Result<String, PathError> {
    Ok(format!("{program} '{}'", check_remote_path(p)?.replace('\'', r"'\''")))
}

/// 파일 탭에서 여는 서버 폴더 경로. 절대 경로만 받고 '/'도 허용한다.
pub fn check_remote_dir(p: &str) -> Result<String, PathError> {
    if p.trim().is_empty() {
        return perr(tr("서버 폴더 경로를 입력하세요.", "Enter a server folder path."));
    }
    remote_chars_ok(p)?;
    if !p.starts_with('/') {
        return perr(tr("서버 경로는 /로 시작하는 절대 경로여야 합니다.", "The server path must be absolute, starting with /."));
    }
    let mut parts: Vec<&str> = Vec::new();
    for x in p.split('/') {
        match x {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(x),
        }
    }
    Ok(format!("/{}", parts.join("/")))
}

pub(super) fn split_posix(p: &str) -> (&str, &str) {
    match p.rfind('/') {
        Some(0) => ("/", &p[1..]),
        Some(i) => (&p[..i], &p[i + 1..]),
        None => ("", p),
    }
}

pub(super) fn join_posix(dir: &str, name: &str) -> String {
    if dir.ends_with('/') { format!("{dir}{name}") } else { format!("{dir}/{name}") }
}

/// 서버 폴더 목록(사용자의 파일 탭). 읽기만 하고 아무것도 바꾸지 않는다. AI에는 보내지 않는다.
///
/// path가 비어 있으면 로그인한 사용자의 홈 폴더를 연다.
pub async fn list_remote(fs: &dyn Sftp, path: &str) -> Result<Value, String> {
    let e = |e: RemoteError| e.to_string();
    let path = if path.is_empty() { fs.realpath(".").await.map_err(e)? } else { path.to_string() };
    let path = check_remote_dir(&path).map_err(|e| e.0)?;
    let mut entries = fs.listdir(&path, MAX_LIST).await.map_err(e)?;
    let truncated = entries.len() > MAX_LIST;
    entries.truncate(MAX_LIST);
    let mut links = 0;
    let mut items: Vec<(bool, String, Value)> = Vec::new();
    for e in entries {
        let mut is_dir = e.st.is_dir;
        if e.st.is_link && !e.bad && links < MAX_LINK_STAT {
            links += 1;
            is_dir = matches!(fs.stat(&join_posix(&path, &e.name)).await, Ok(Some(t)) if t.is_dir);
        }
        let size = if is_dir { Value::Null } else { json!(e.st.size) };
        let v = json!({"name": e.name, "dir": is_dir, "link": e.st.is_link, "size": size, "mtime": e.mtime,
                       "mode": e.st.mode, "owner": e.owner, "group": e.group, "bad": e.bad});
        items.push((!is_dir, e.name.to_lowercase(), v));
    }
    items.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let items: Vec<Value> = items.into_iter().map(|x| x.2).collect();
    Ok(json!({"path": path, "entries": items, "truncated": truncated}))
}

pub fn hash_file(path: &Path) -> io::Result<(String, u64)> {
    let mut h = sha2::Sha256::new();
    let mut f = fs::File::open(path)?;
    let mut buf = vec![0u8; 1024 * 1024];
    let mut n = 0u64;
    loop {
        let k = f.read(&mut buf)?;
        if k == 0 {
            return Ok((hex::encode(h.finalize()), n));
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
}

pub(super) fn decode_text(data: &[u8]) -> Option<String> {
    if data[..data.len().min(8192)].contains(&0) {
        return None;
    }
    if let Ok(s) = std::str::from_utf8(data) {
        return Some(s.to_string());
    }
    encoding_rs::EUC_KR.decode_without_bom_handling_and_without_replacement(data).map(|s| s.into_owned())
}

/// (diff 문자열, 표시 가능 여부)
pub fn text_diff(old: &[u8], new: &[u8], old_name: &str, new_name: &str) -> (String, bool) {
    if old.len() > MAX_DIFF_BYTES || new.len() > MAX_DIFF_BYTES {
        return (tr("파일이 커서 변경 내용을 표시하지 않습니다.", "The file is too large to show the changes.").into(), false);
    }
    let (Some(a), Some(b)) = (decode_text(old), decode_text(new)) else {
        return (tr("텍스트 파일이 아니어서 변경 내용을 표시하지 않습니다.", "The changes are not shown because it is not a text file.").into(), false);
    };
    let mut lines = diff::unified(&diff::split_lines(&a), &diff::split_lines(&b), old_name, new_name, 3);
    if lines.is_empty() {
        return (tr("내용이 같습니다(변경 없음).", "The content is the same (no changes).").into(), true);
    }
    if lines.len() > MAX_DIFF_LINES {
        let more = lines.len() - MAX_DIFF_LINES;
        lines.truncate(MAX_DIFF_LINES);
        lines.push(trf!("… 나머지 {more}줄 생략", "… {more} more line(s) omitted"));
    }
    (lines.join("\n"), true)
}

/// Windows의 '인터넷에서 받은 파일' 표시. NTFS가 아니면 조용히 넘어간다.
fn mark_downloaded(path: &Path) {
    let mut ads = path.as_os_str().to_os_string();
    ads.push(":Zone.Identifier");
    let _ = fs::write(ads, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

pub fn human(n: u64) -> String {
    let mut v = n as f64;
    if n < 1024 {
        return format!("{n} B");
    }
    for unit in ["KB", "MB"] {
        v /= 1024.0;
        if v < 1024.0 {
            return format!("{v:.1} {unit}");
        }
    }
    format!("{:.1} GB", v / 1024.0)
}

// ---------------------------------------------------------------- 승인 화면용 계획(로컬 정보만)

#[derive(Debug, Clone)]
pub struct UploadPlan {
    pub local_abs: PathBuf,
    pub local_rel: String,
    pub local_sha256: String,
    pub local_size: u64,
    pub remote: String,
    /// 이 서버 파일을 내려받았을(또는 올렸을) 때의 해시
    pub known_sha256: Option<String>,
    pub detail: Value,
    pub warnings: Vec<String>,
    /// 덮어쓰기 전에 기존 서버 파일을 백업한다. AI의 업로드만 한다(사용자가 파일 탭에서 직접 올린 것은
    /// 백업 파일을 만들지 않는다. 사용자 요청으로 바꿈).
    pub backup: bool,
    /// 서버에 파일이 없으면 새로 만들지 않고 멈춘다(비교 창이나 편집 창에서 저장할 때).
    pub must_exist: bool,
    /// 편집 창의 저장. 소유자를 유지하고, 권한이 부족하면 /tmp에 올리지 않고 실패로 끝낸다.
    pub edit: bool,
}

#[derive(Debug, Clone)]
pub struct DownloadPlan {
    pub remote: String,
    pub local_rel: String,
    pub local_abs: PathBuf,
    pub overwrite: bool,
    pub renamed: bool,
    pub limit: u64,
    pub detail: Value,
    pub warnings: Vec<String>,
    /// 사용자가 파일 탭에서 내 PC의 폴더로 받는다(아니면 임시 폴더로 받아 이 채팅의 파일 목록에 넣는다)
    pub to_pc: bool,
}

impl DownloadPlan {
    fn place(&self) -> &'static str {
        if self.to_pc { tr("내 PC", "My PC") } else { tr("임시 폴더", "the temporary folder") }
    }
}

/// AI의 upload_file: 이 채팅의 파일 목록에 있는 파일만.
pub fn plan_upload(ws: &Workspace, local_rel: &str, remote: &str, conn: &str) -> Result<UploadPlan, PathError> {
    let remote = check_remote_path(remote)?;
    let item = ws.existing(local_rel)?;
    make_upload_plan(item.path, item.name, ws, remote, conn, vec![], true)
}

/// 사용자가 파일 탭에서 고른 파일. 화면에 보일 정보만 만든다.
pub fn plan_user_upload(ws: &Workspace, local: &str, remote: &str, conn: &str) -> Result<UploadPlan, PathError> {
    let remote = check_remote_path(remote)?;
    if local.trim().is_empty() {
        return perr(tr("올릴 파일을 고르세요.", "Choose a file to upload."));
    }
    if !Path::new(local).is_absolute() {
        return perr(tr("올릴 파일의 전체 경로가 필요합니다.", "The full path of the file to upload is required."));
    }
    let Ok(local) = real_path(Path::new(local)) else { return perr(tr("올릴 파일을 찾을 수 없습니다.", "The file to upload was not found.")) };
    if !local.is_file() {
        return perr(tr("파일만 올릴 수 있습니다(폴더 단위 전송은 지원하지 않음).", "Only files can be uploaded (folder transfer is not supported)."));
    }
    let mut warnings = vec![];
    if secret_file(&local) {
        warnings.push(tr("비밀 정보(키, .env 등)가 든 파일로 보입니다. 정말 서버에 올려야 하는지 확인하세요.", "This looks like a file with secrets (keys, .env, etc.). Check that you really need to upload it.").to_string());
    }
    let rel = local.to_string_lossy().into_owned();
    // 승인 화면용 "내려받은 적 없음" 경고는 넣지 않는다. 사용자 전송은 같은 이름이 있을 때만 묻고,
    // 비교하지 못한 사실은 업로드 3/6 단계가 실행 과정에 알린다.
    make_upload_plan(local, rel, ws, remote, conn, warnings, false)
}

fn secret_file(p: &Path) -> bool {
    p.file_name().is_some_and(|n| is_secret_name(&n.to_string_lossy())) || looks_secret_file(p)
}

/// `ai`: AI의 upload_file이면 true. 내려받은 적 없음 경고와 덮어쓰기 전 백업을 한다.
fn make_upload_plan(
    local: PathBuf, rel: String, ws: &Workspace, remote: String, conn: &str, mut warnings: Vec<String>,
    ai: bool,
) -> Result<UploadPlan, PathError> {
    let Ok((sha, size)) = hash_file(&local) else { return perr(tr("올릴 파일을 읽을 수 없습니다.", "The file to upload cannot be read.")) };
    let known = ws.known_sha(&remote, &local);
    let (mut diff_text, mut diff_ok) = (String::new(), false);
    let overwrite = match &known {
        None => {
            if ai {
                warnings.push(
                    tr("이 서버 파일을 내려받은 적이 없습니다. 서버에 같은 이름의 파일이 있으면 내용을 비교하지 \
                     못한 채 백업한 뒤 덮어씁니다.", "This server file has never been downloaded. If a file with the same name exists on the server, it will be backed up and overwritten without comparing contents.")
                        .into(),
                );
            }
            if ai {
                tr("서버에 같은 파일이 있으면 백업한 뒤 덮어씁니다(있는지는 승인 후 확인).", "If the same file exists on the server, it is backed up and then overwritten (checked after approval).")
            } else {
                tr("서버에 같은 파일이 있으면 덮어씁니다(백업하지 않음).", "If the same file exists on the server, it is overwritten (no backup).")
            }
        }
        Some(known) => {
            match Some(ws.orig_path(known)).filter(|p| p.is_file()) {
                Some(orig) => match (fs::read(orig), fs::read(&local)) {
                    (Ok(a), Ok(b)) => {
                        (diff_text, diff_ok) = text_diff(&a, &b, &trf!("서버: {remote}", "Server: {remote}"), &trf!("로컬: {rel}", "Local: {rel}"));
                    }
                    _ => diff_text = tr("변경 내용을 만들지 못했습니다.", "Could not produce the changes.").into(),
                },
                None => diff_text = tr("내려받았을 때의 사본이 없어 변경 내용을 표시하지 않습니다.", "The changes are not shown because there is no copy from the last download.").into(),
            }
            if ai {
                tr("덮어씁니다. 먼저 서버 파일이 내려받았을 때와 같은지 확인하고, 다르면 멈춥니다. 같으면 백업한 뒤 바꿉니다.", "Overwrites. First checks that the server file is the same as when it was downloaded and stops if it differs. If it is the same, it is backed up and then replaced.")
            } else {
                tr("덮어씁니다. 먼저 서버 파일이 내려받았을 때와 같은지 확인하고, 다르면 멈춥니다(백업하지 않음).", "Overwrites. First checks that the server file is the same as when it was downloaded and stops if it differs (no backup).")
            }
        }
    };
    let detail = json!({
        "direction": "upload", "directionText": tr("업로드 (내 PC → 서버)", "Upload (My PC → server)"), "conn": conn,
        "source": local.to_string_lossy(), "target": remote, "size": size, "sizeText": human(size),
        "overwrite": overwrite, "diff": diff_text, "diffOk": diff_ok, "sha256": sha,
    });
    Ok(UploadPlan {
        local_abs: local, local_rel: rel, local_sha256: sha, local_size: size, remote,
        known_sha256: known, detail, warnings, backup: ai, must_exist: false, edit: false,
    })
}

/// 사용자가 비교 창에서 고른 줄을 반영한 내용을 저장한다. local은 그 내용을 담은 임시 파일이고 seen은 비교 창이
/// 읽은 서버 파일의 해시다. 그 뒤 서버 파일이 바뀌었거나 없어졌으면 저장하지 않는다.
pub fn plan_compare_save(local: PathBuf, remote: &str, seen: &str, conn: &str) -> Result<UploadPlan, PathError> {
    let remote = check_remote_path(remote)?;
    let Ok((sha, size)) = hash_file(&local) else { return perr(tr("저장할 내용을 준비하지 못했습니다.", "Could not prepare the content to save.")) };
    let source = tr("비교 창에서 고친 내용", "Content edited in the compare window");
    let detail = json!({
        "direction": "upload", "directionText": tr("비교 창에서 저장 (→ 서버)", "Save from the compare window (→ server)"),
        "conn": conn, "source": source, "target": remote, "size": size, "sizeText": human(size),
        "overwrite": tr("비교 창이 읽은 뒤 서버 파일이 바뀌지 않았을 때만 바꿉니다(백업하지 않음).", "Replaces the server file only if it has not changed since the compare window read it (no backup)."),
        "diff": "", "diffOk": false, "sha256": sha,
    });
    Ok(UploadPlan {
        local_abs: local, local_rel: source.into(), local_sha256: sha, local_size: size, remote,
        known_sha256: Some(seen.into()), detail, warnings: vec![], backup: false, must_exist: true, edit: false,
    })
}

/// 사용자가 편집 창에서 고친 내용을 저장한다. 인자는 plan_compare_save와 같다(seen은 편집 창이 읽은 서버 파일의 해시).
pub fn plan_edit_save(local: PathBuf, remote: &str, seen: &str, conn: &str) -> Result<UploadPlan, PathError> {
    let mut p = plan_compare_save(local, remote, seen, conn)?;
    p.edit = true;
    p.local_rel = tr("편집 창에서 고친 내용", "Content edited in the edit window").into();
    p.detail["source"] = p.local_rel.as_str().into();
    p.detail["directionText"] = tr("편집 창에서 저장 (→ 서버)", "Save from the edit window (→ server)").into();
    p.detail["overwrite"] = tr("편집 창이 읽은 뒤 서버 파일이 바뀌지 않았을 때만 바꿉니다(백업하지 않음).", "Replaces the server file only if it has not changed since the edit window read it (no backup).").into();
    Ok(p)
}

fn download_plan(
    remote: String, local: PathBuf, rel: String, (renamed, overwrite): (bool, bool), limit: u64, conn: &str, to_pc: bool,
) -> DownloadPlan {
    let mut warnings = vec![];
    if renamed {
        let shown = if to_pc { local.file_name().unwrap().to_string_lossy().into_owned() } else { rel.clone() };
        warnings.push(trf!("서버 파일 이름을 Windows에서 쓸 수 있게 바꿔 저장합니다: {shown}", "The server file name will be changed so that it can be used on Windows: {shown}"));
    }
    if to_pc && overwrite {
        warnings.push(trf!("내 PC에 같은 이름의 파일이 있어 바꿉니다: {}", "A file with the same name exists on My PC and will be replaced: {}", local.display()));
    }
    let detail = json!({
        "direction": "download",
        "directionText": if to_pc { tr("다운로드 (서버 → 내 PC)", "Download (server → My PC)") } else { tr("다운로드 (서버 → 임시 폴더)", "Download (server → temporary folder)") },
        "conn": conn, "source": remote, "target": local.to_string_lossy(), "size": null,
        "sizeText": trf!("승인 후 확인 (상한 {}, 넘으면 받지 않음)", "checked after approval (limit {}, not downloaded if larger)", human(limit)),
        "overwrite": match (overwrite, to_pc) {
            (false, _) => tr("새 파일로 저장합니다.", "Saved as a new file."),
            (true, true) => tr("내 PC의 같은 이름 파일을 바꿉니다.", "Replaces the file with the same name on My PC."),
            (true, false) => tr("임시 폴더의 같은 파일을 바꿉니다.", "Replaces the same file in the temporary folder."),
        },
        "diff": "", "diffOk": false,
    });
    DownloadPlan { remote, local_rel: rel, local_abs: local, overwrite, renamed, limit, detail, warnings, to_pc }
}

/// 임시 폴더로 받는다(AI의 download_file, 사용자가 [분석]으로 붙인 서버 파일).
pub fn plan_download(
    ws: &Workspace, remote: &str, local_rel: Option<&str>, limit: u64, conn: &str,
) -> Result<DownloadPlan, PathError> {
    let remote = check_remote_path(remote)?;
    let given = local_rel.filter(|r| !r.is_empty());
    let (want, renamed) = match given {
        Some(r) => (r.to_string(), false),
        None => safe_local_name(split_posix(&remote).1),
    };
    let (rel, local, overwrite) = ws.download_target(&want, &remote, given.is_some())?;
    Ok(download_plan(remote, local, rel, (renamed, overwrite), limit, conn, false))
}

/// 사용자가 [분석]으로 붙인 서버 폴더 안의 파일을 임시 폴더로 받는다. rel은 폴더 이름부터의 상대 경로다.
/// AI가 정한 이름이 아니므로 AI가 고친 파일은 덮어쓰지 않는다.
pub fn plan_folder_download(
    ws: &Workspace, remote: &str, rel: &str, limit: u64, conn: &str,
) -> Result<DownloadPlan, PathError> {
    let remote = check_remote_path(remote)?;
    let renamed = safe_local_name(split_posix(&remote).1).1;
    let (rel, local, overwrite) = ws.download_target(rel, &remote, false)?;
    Ok(download_plan(remote, local, rel, (renamed, overwrite), limit, conn, false))
}

/// 사용자가 파일 탭에서 서버 파일을 내 PC의 폴더로 받는다. 화면용 정보만 만든다(서버에 묻지 않음).
pub fn plan_user_download(remote: &str, dir: &str, limit: u64, conn: &str) -> Result<DownloadPlan, PathError> {
    let remote = check_remote_path(remote)?;
    if dir.trim().is_empty() {
        return perr(tr("받을 폴더를 고르세요.", "Choose a folder to download to."));
    }
    if !Path::new(dir).is_absolute() {
        return perr(tr("받을 폴더의 전체 경로가 필요합니다.", "The full path of the folder to download to is required."));
    }
    let Ok(d) = real_path(Path::new(dir)) else { return perr(tr("받을 폴더를 찾을 수 없습니다.", "The folder to download to was not found.")) };
    if !d.is_dir() {
        return perr(tr("받을 곳이 폴더가 아닙니다.", "The download destination is not a folder."));
    }
    let (name, renamed) = safe_local_name(split_posix(&remote).1);
    let local = d.join(name);
    if fs::symlink_metadata(&local).is_ok_and(|m| !m.is_file()) {
        return perr(trf!("받을 곳에 같은 이름의 폴더나 링크가 있습니다: {}", "A folder or link with the same name exists at the destination: {}", local.display()));
    }
    let rel = local.to_string_lossy().into_owned();
    let overwrite = local.exists();
    Ok(download_plan(remote, local, rel, (renamed, overwrite), limit, conn, true))
}

// ---------------------------------------------------------------- 실행 결과

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TStatus {
    Done,
    Aborted,
    Failed,
    Cancelled,
    NeedsSudo,
}

impl TStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TStatus::Done => "done",
            TStatus::Aborted => "aborted",
            TStatus::Failed => "failed",
            TStatus::Cancelled => "cancelled",
            TStatus::NeedsSudo => "needs_sudo",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TransferResult {
    pub status: TStatus,
    /// AI와 사용자에게 보일 설명
    pub message: String,
    pub size: u64,
    pub sha256: String,
    pub backup: String,
    /// 지우지 못한 임시 파일 위치
    pub leftover: String,
    /// 권한 부족 시 올려 둔 위치
    pub temp_remote: String,
    /// 마쳤지만 사용자가 알아야 할 일(편집한 파일의 소유자가 바뀜)
    pub note: String,
}

impl TransferResult {
    fn new(status: TStatus, message: impl Into<String>) -> Self {
        TransferResult {
            status, message: message.into(), size: 0, sha256: String::new(), backup: String::new(),
            leftover: String::new(), temp_remote: String::new(), note: String::new(),
        }
    }
    pub fn ok(&self) -> bool {
        self.status == TStatus::Done
    }
    /// 감사 기록에 남길 설명(지우지 못한 임시 파일 위치 포함).
    pub fn detail(&self) -> String {
        if self.leftover.is_empty() {
            return self.message.clone();
        }
        trf!("{} 남은 임시 파일: {}", "{} Leftover temporary file: {}", self.message, self.leftover)
    }
    pub fn record<'a>(&'a self, decision: &'a str, detail: &'a str) -> TransferRecord<'a> {
        TransferRecord {
            decision,
            result: self.status.as_str(),
            size: (self.size > 0).then_some(self.size),
            sha256: &self.sha256,
            backup: &self.backup,
            detail,
        }
    }
}

/// 업로드나 다운로드 계획 하나.
#[derive(Debug, Clone)]
pub enum Plan {
    Upload(UploadPlan),
    Download(DownloadPlan),
}

impl Plan {
    pub fn kind(&self) -> Kind {
        if matches!(self, Plan::Upload(_)) { Kind::Upload } else { Kind::Download }
    }
    pub fn detail(&self) -> &Value {
        match self {
            Plan::Upload(p) => &p.detail,
            Plan::Download(p) => &p.detail,
        }
    }
    pub fn warnings(&self) -> &[String] {
        match self {
            Plan::Upload(p) => &p.warnings,
            Plan::Download(p) => &p.warnings,
        }
    }
    pub fn local(&self) -> String {
        match self {
            Plan::Upload(p) => p.local_abs.to_string_lossy().into_owned(),
            Plan::Download(p) => p.local_abs.to_string_lossy().into_owned(),
        }
    }
    pub fn remote(&self) -> &str {
        match self {
            Plan::Upload(p) => &p.remote,
            Plan::Download(p) => &p.remote,
        }
    }
    /// "업로드(...): 원본 → 대상"
    pub fn summary(&self) -> String {
        let d = self.detail();
        let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
        format!("{}: {} → {}", s("directionText"), s("source"), s("target"))
    }
}

thread_local! {
    static ACTIVE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// 진행 중인 전송·삭제를 센다. 앱을 끌 때 결과가 감사 기록에 남을 때까지 기다리는 데 쓴다.
pub(super) struct Active;

impl Active {
    pub(super) fn new() -> Self {
        ACTIVE.set(ACTIVE.get() + 1);
        Active
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.set(ACTIVE.get() - 1);
    }
}

/// 멈춘 전송·삭제가 정리를 끝내고 결과를 기록할 때까지 기다린다(최대 limit).
pub async fn wait_idle(limit: Duration) -> bool {
    let idle = async {
        while ACTIVE.get() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(limit, idle).await.is_ok()
}

/// SFTP 채널을 열고 계획대로 전송하면서 단계와 진행률을 화면에 알린다. base(id, ref)는 모든 이벤트에 붙는다.
pub async fn run_plan(
    session: &Session, plan: &Plan, grant: &Rc<TransferGrant>, ws: &Workspace, compare_limit: u64, base: &Value,
    emit: &dyn Fn(&str, Value),
) -> TransferResult {
    let _active = Active::new();
    let send = |kind: &str, extra: Value| {
        let mut v = base.clone();
        for (k, x) in extra.as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        emit(kind, v);
    };
    let step = |text: &str| send("transferStep", json!({"text": text}));
    let last = std::cell::Cell::new(f64::NEG_INFINITY);
    let progress = |done: u64, total: Option<u64>| {
        let now = monotonic();
        if now - last.get() >= 0.2 || total.is_some_and(|t| done >= t) {
            last.set(now);
            send("transfer", json!({"done": done, "total": total}));
        }
    };
    step(tr("같은 SSH 연결에서 SFTP 채널을 엽니다", "Open an SFTP channel on the same SSH connection"));
    let fs = tokio::select! {
        biased;
        _ = grant.token().cancelled() => return TransferResult::new(TStatus::Cancelled, not_allowed_msg()),
        r = open_remote(&*session.transport) => match r {
            Ok(fs) => fs,
            Err(e) => return TransferResult::new(TStatus::Failed, e.to_string()),
        },
    };
    let cx = Ctx { fs: &*fs, session, grant, ws, progress: &progress, step: &step };
    let res = match plan {
        Plan::Upload(p) => upload(&cx, p, compare_limit).await,
        Plan::Download(p) => download(&cx, p).await,
    };
    fs.close();
    if res.status == TStatus::Cancelled && !res.leftover.is_empty() {
        emit("notice", json!({"text": trf!("전송을 멈췄지만 임시 파일을 지우지 못했습니다: {}", "The transfer was stopped, but the temporary file could not be deleted: {}", res.leftover)}));
    }
    res
}

/// 전송을 중간에 멈추는 이유.
pub(super) enum Halt {
    /// 증표가 무효가 됐다([전송 멈추기], 연결 끊김. 삭제·관리·[분석]용 받기는 제어권 회수도)
    Cancelled,
    Remote(RemoteError),
    Local,
    End(TransferResult),
}

impl From<RemoteError> for Halt {
    fn from(e: RemoteError) -> Self {
        Halt::Remote(e)
    }
}
impl From<io::Error> for Halt {
    fn from(_: io::Error) -> Self {
        Halt::Local
    }
}

fn end<T>(status: TStatus, msg: impl Into<String>) -> Result<T, Halt> {
    Err(Halt::End(TransferResult::new(status, msg)))
}

pub(super) struct Guard<'a> {
    pub session: &'a Session,
    pub grant: &'a Rc<TransferGrant>,
}

impl Guard<'_> {
    pub fn check(&self) -> Result<(), Halt> {
        if self.session.grant_valid(self.grant) { Ok(()) } else { Err(Halt::Cancelled) }
    }

    /// 증표가 유효한 동안만 기다린다.
    pub async fn on<T, E: Into<Halt>>(&self, f: impl Future<Output = Result<T, E>>) -> Result<T, Halt> {
        self.check()?;
        let r = tokio::select! {
            biased;
            _ = self.grant.token().cancelled() => return Err(Halt::Cancelled),
            r = f => r.map_err(Into::into)?,
        };
        self.check()?;
        Ok(r)
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> io::Result<T> + Send + 'static) -> io::Result<T> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| Err(io::Error::other(tr("작업 실패", "operation failed"))))
}

#[derive(Default)]
struct Temps {
    remote: Option<String>,
    local: Option<PathBuf>,
    backup: String,
}

impl Temps {
    /// 남은 임시 파일을 지운다. 지우지 못한 위치를 돌려준다(없으면 빈 문자열).
    async fn cleanup(&mut self, fs: &dyn Sftp) -> String {
        let mut left = vec![];
        if let Some(r) = self.remote.take() {
            let removed = tokio::time::timeout(Duration::from_secs(10), fs.remove(&r)).await;
            if !matches!(removed, Ok(Ok(()) | Err(RemoteError::NotFound))) {
                left.push(trf!("서버 {r}", "server {r}"));
            }
        }
        if let Some(l) = self.local.take() {
            if fs::remove_file(&l).is_err_and(|e| e.kind() != io::ErrorKind::NotFound) {
                left.push(trf!("내 PC {}", "My PC {}", l.display()));
            }
        }
        left.join(", ")
    }
}

async fn finish(fs: &dyn Sftp, mut t: Temps, mut res: TransferResult, step: Step<'_>) -> TransferResult {
    if t.remote.is_some() || t.local.is_some() {
        step(if res.status == TStatus::Cancelled { tr("취소됨: 임시 파일을 지웁니다", "Canceled: deleting the temporary file") } else { tr("남은 임시 파일을 지웁니다", "Deleting the leftover temporary file") });
    }
    let left = t.cleanup(fs).await;
    if !left.is_empty() {
        res.message += &trf!(" 임시 파일을 지우지 못했습니다: {left}", " Could not delete the temporary file: {left}");
        res.leftover = left;
    }
    if res.backup.is_empty() {
        res.backup = t.backup;
    }
    res
}

pub struct Ctx<'a> {
    pub fs: &'a dyn Sftp,
    pub session: &'a Session,
    pub grant: &'a Rc<TransferGrant>,
    pub ws: &'a Workspace,
    pub progress: Progress<'a>,
    pub step: Step<'a>,
}

impl Ctx<'_> {
    fn guard(&self) -> Guard<'_> {
        Guard { session: self.session, grant: self.grant }
    }
}

fn local_changed_msg() -> &'static str {
    tr("받는 동안 내 PC의 대상 파일이 바뀌거나 새로 생겨 덮어쓰지 않았습니다. 확인한 뒤 다시 받으세요.",
       "Not overwritten because the destination file on My PC changed or was created during the download. Check it, then download again.")
}

fn not_allowed_msg() -> &'static str {
    tr("전송 승인이 유효하지 않거나 전송이 중지되어 전송하지 않았습니다. 기존 파일은 바꾸지 않았습니다.", "Nothing was transferred because the approval is not valid or the transfer was stopped. The existing file was not changed.")
}

pub async fn upload(cx: &Ctx<'_>, plan: &UploadPlan, compare_limit: u64) -> TransferResult {
    if cx.guard().check().is_err() || cx.grant.kind != Kind::Upload {
        return TransferResult::new(TStatus::Cancelled, not_allowed_msg());
    }
    let mut t = Temps::default();
    let res = match do_upload(cx, plan, compare_limit, &mut t).await {
        Ok(r) | Err(Halt::End(r)) => r,
        Err(Halt::Cancelled) => TransferResult::new(
            TStatus::Cancelled, tr("전송을 멈췄습니다. 기존 파일은 바꾸지 않았습니다.", "The transfer was stopped. The existing file was not changed."),
        ),
        Err(Halt::Remote(e)) => {
            TransferResult::new(TStatus::Failed, trf!("전송에 실패했습니다: {e} 기존 파일은 바꾸지 않았습니다.", "The transfer failed: {e} The existing file was not changed."))
        }
        Err(Halt::Local) => TransferResult::new(
            TStatus::Failed, tr("전송에 실패했습니다: 로컬 파일을 읽지 못했습니다. 기존 파일은 바꾸지 않았습니다.", "The transfer failed: could not read the local file. The existing file was not changed."),
        ),
    };
    finish(cx.fs, t, res, cx.step).await
}

/// 로컬 파일을 새 서버 파일로 올린다. 쓴 크기를 돌려준다.
async fn send_file(cx: &Ctx<'_>, local: &Path, dst: &str, total: u64) -> Result<u64, Halt> {
    let g = cx.guard();
    let mut w = g.on(cx.fs.create_new(dst)).await?;
    let path = local.to_path_buf();
    let mut f = g.on(blocking(move || fs::File::open(path))).await?;
    let mut done = 0;
    loop {
        let (file, data) = g
            .on(blocking(move || {
                let mut buf = Vec::with_capacity(CHUNK);
                (&mut f).take(CHUNK as u64).read_to_end(&mut buf)?;
                Ok((f, buf))
            }))
            .await?;
        f = file;
        if data.is_empty() {
            return g.on(w.finish()).await;
        }
        done += data.len() as u64;
        (cx.progress)(done, Some(total));
        g.on(w.write(&data)).await?;
    }
}

async fn copy_remote(cx: &Ctx<'_>, src: &str, dst: &str) -> Result<(), Halt> {
    let g = cx.guard();
    let mut r = g.on(cx.fs.open_read(src)).await?;
    let mut w = g.on(cx.fs.create_new(dst)).await?;
    while let Some(data) = g.on(r.read()).await? {
        g.on(w.write(&data)).await?;
    }
    g.on(w.finish()).await.map(|_| ())
}

async fn remote_sha(cx: &Ctx<'_>, path: &str, limit: u64) -> Result<String, Halt> {
    let g = cx.guard();
    let mut h = sha2::Sha256::new();
    let mut n = 0;
    let mut r = g.on(cx.fs.open_read(path)).await?;
    while let Some(data) = g.on(r.read()).await? {
        n += data.len() as u64;
        if n > limit {
            return Err(RemoteError::msg(tr("서버 파일이 커서 내려받았을 때와 비교할 수 없습니다.", "The server file is too large to compare with the downloaded version.")).into());
        }
        h.update(&data);
    }
    Ok(hex::encode(h.finalize()))
}

/// 업로드 4단계: 기존 서버 파일을 같은 폴더에 백업한다. 실패하면 멈춘다
/// (권한 부족이면 /tmp에 올리고 sudo로 처리하게 한다).
async fn backup_remote(cx: &Ctx<'_>, remote: &str, mode: Option<u32>, t: &mut Temps) -> Result<(), Halt> {
    let backup = format!("{remote}.nineterm-bak-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    (cx.step)(&trf!("4/6 기존 파일 백업: {backup}", "4/6 Back up the existing file: {backup}"));
    t.remote = Some(backup.clone()); // 백업이 끝나기 전에 멈추면 덜 만든 백업을 지운다
    match copy_remote(cx, remote, &backup).await {
        Err(Halt::Remote(RemoteError::Permission)) => {
            t.remote = None;
            return Err(Halt::Remote(RemoteError::Permission));
        }
        Err(Halt::Remote(e)) => {
            return end(TStatus::Aborted, trf!("기존 파일을 백업하지 못해 올리지 않았습니다: {e}", "Not uploaded because the existing file could not be backed up: {e}"));
        }
        r => r?,
    }
    t.remote = None;
    t.backup = backup;
    if let Some(m) = mode {
        match cx.guard().on(cx.fs.chmod(&t.backup, m)).await {
            Err(Halt::Remote(_)) => {}
            r => r?,
        }
    }
    Ok(())
}

async fn do_upload(
    cx: &Ctx<'_>, plan: &UploadPlan, compare_limit: u64, t: &mut Temps,
) -> Result<TransferResult, Halt> {
    let (g, step, remote) = (cx.guard(), cx.step, plan.remote.as_str());
    let (folder, name) = split_posix(remote);
    // 1. 승인한 뒤 로컬 파일이 바뀌지 않았는지
    step(&trf!("1/6 내 PC 파일이 승인한 뒤 바뀌지 않았는지 해시(SHA-256)로 확인: {}", "1/6 Check by hash (SHA-256) that the My PC file has not changed since approval: {}", plan.local_abs.display()));
    let path = plan.local_abs.clone();
    let (sha, size) = match g.on(blocking(move || hash_file(&path))).await {
        Err(Halt::Local) => return end(TStatus::Aborted, tr("로컬 파일을 읽을 수 없어 올리지 않았습니다.", "Not uploaded because the local file cannot be read.")),
        r => r?,
    };
    if sha != plan.local_sha256 {
        return end(
            TStatus::Aborted,
            tr("승인한 뒤 로컬 파일이 바뀌어 올리지 않았습니다. 바뀐 내용으로 다시 제안해야 합니다.", "Not uploaded because the local file changed after approval. It must be proposed again with the new content."),
        );
    }
    step(tr("   같음", "   Same"));
    // 2. 서버 대상
    step(&trf!("2/6 서버 대상 확인(있는지, 링크·폴더인지): {remote}", "2/6 Check the server destination (exists, link or folder): {remote}"));
    let lst = match g.on(cx.fs.lstat(remote)).await {
        Err(Halt::Remote(e)) => return end(TStatus::Failed, trf!("서버 파일을 확인하지 못했습니다: {e}", "Could not check the server file: {e}")),
        r => r?,
    };
    let mut mode = None;
    match lst {
        None if plan.edit => {
            return end(TStatus::Aborted, tr("연 뒤에 서버에서 파일이 없어져 저장하지 않았습니다.", "Not saved because the file no longer exists on the server since it was opened."));
        }
        None if plan.must_exist => {
            return end(TStatus::Aborted, tr("비교한 뒤 서버에서 파일이 없어져 저장하지 않았습니다.", "Not saved because the file no longer exists on the server since it was compared."));
        }
        None => step(tr("   서버에 같은 이름의 파일이 없습니다: 새로 만듭니다(백업 없음)", "   No file with the same name on the server: a new file will be created (no backup)")),
        Some(st) if st.is_link => {
            return end(
                TStatus::Aborted,
                trf!(
                    "서버 대상 {remote} 이(가) 심볼릭 링크라 덮어쓰지 않고 멈췄습니다. \
                     링크를 따라갈지, 실제 파일 경로로 올릴지 사용자에게 물어보세요.", "Stopped without overwriting because the server destination {remote} is a symbolic link. Ask the user whether to follow the link or upload to the real file path."
                ),
            );
        }
        Some(st) if st.is_dir => {
            return end(TStatus::Aborted, trf!("서버 대상 {remote} 은(는) 폴더입니다. 파일 이름까지 지정하세요.", "The server destination {remote} is a folder. Include the file name."));
        }
        Some(st) => {
            mode = st.mode.map(|m| m & 0o7777);
            let perm = mode.map_or("?".into(), |m| format!("{m:o}"));
            step(&trf!("   기존 파일 있음 (크기 {}, 권한 {perm})", "   Existing file found (size {}, permissions {perm})", human(st.size)));
            // 3. 내려받았을 때와 달라졌는지
            if let Some(known) = &plan.known_sha256 {
                step(tr("3/6 서버 파일이 내려받았을 때와 같은지 해시로 비교", "3/6 Compare by hash whether the server file is the same as when it was downloaded"));
                match remote_sha(cx, remote, compare_limit).await {
                    Err(Halt::Remote(RemoteError::Permission)) => {
                        return upload_tmp(cx, plan, size, t, tr("서버 파일을 읽을 권한이 없습니다.", "No permission to read the server file.")).await;
                    }
                    Err(Halt::Remote(e)) => {
                        return end(TStatus::Aborted, trf!("서버 파일과 비교하지 못해 올리지 않았습니다: {e}", "Not uploaded because the server file could not be compared: {e}"));
                    }
                    Err(e) => return Err(e),
                    Ok(rsha) if &rsha != known => {
                        if plan.edit {
                            return end(
                                TStatus::Aborted,
                                tr("연 뒤에 서버 파일이 바뀌어 저장하지 않았습니다. 고친 내용을 복사해 두고 [다시 읽기]를 누르세요.",
                                   "Not saved because the server file changed after it was opened. Copy your changes, then press [Reload]."),
                            );
                        }
                        if plan.must_exist {
                            return end(
                                TStatus::Aborted,
                                tr("비교한 뒤 서버 파일이 바뀌어 저장하지 않았습니다. [다시 읽기]로 다시 비교하세요.",
                                   "Not saved because the server file changed after it was compared. Press [Read again] to compare again."),
                            );
                        }
                        return end(
                            TStatus::Aborted,
                            tr("서버 파일이 내려받은 뒤 바뀌었습니다. 덮어쓰지 않았습니다. \
                             다시 내려받아 변경 내용을 확인한 뒤 진행하세요.", "The server file has changed since it was downloaded. It was not overwritten. Download it again and check the changes before continuing."),
                        );
                    }
                    Ok(_) => step(tr("   같음", "   Same")),
                }
            } else if plan.backup {
                step(tr("3/6 내려받은 기록이 없어 서버 파일과 비교하지 못합니다(백업한 뒤 바꿉니다)", "3/6 No download record, so the server file cannot be compared (it is backed up and then replaced)"));
            } else {
                step(tr("3/6 내려받은 기록이 없어 서버 파일과 비교하지 못합니다", "3/6 No download record, so the server file cannot be compared"));
            }
            if plan.backup {
                match backup_remote(cx, remote, mode, t).await {
                    Err(Halt::Remote(RemoteError::Permission)) => {
                        return upload_tmp(cx, plan, size, t, tr("대상 폴더에 백업을 만들 권한이 없습니다.", "No permission to create a backup in the destination folder.")).await;
                    }
                    r => r?,
                }
            } else {
                step(tr("4/6 사용자가 직접 올린 파일이라 기존 파일을 백업하지 않습니다", "4/6 Uploaded directly by the user, so the existing file is not backed up"));
            }
        }
    }
    // 5. 같은 폴더의 임시 이름으로 올리고 크기를 확인한다
    let tmp = join_posix(folder, &format!(".{name}.nineterm-tmp-{}", random_hex(4)));
    t.remote = Some(tmp.clone());
    step(&trf!("5/6 같은 폴더의 임시 이름으로 올리는 중 ({}): {tmp}", "5/6 Uploading under a temporary name in the same folder ({}): {tmp}", human(size)));
    let written = match send_file(cx, &plan.local_abs, &tmp, size).await {
        Err(Halt::Remote(RemoteError::Permission)) => {
            t.cleanup(cx.fs).await;
            return upload_tmp(cx, plan, size, t, tr("대상 폴더에 쓸 권한이 없습니다.", "No permission to write to the destination folder.")).await;
        }
        Err(Halt::Remote(RemoteError::NotFound)) => {
            t.remote = None;
            return end(TStatus::Aborted, trf!("서버에 대상 폴더가 없습니다: {folder}", "The destination folder does not exist on the server: {folder}"));
        }
        r => r?,
    };
    let st = g.on(cx.fs.stat(&tmp)).await?;
    if written != size || st.is_none_or(|s| s.size != size) {
        return end(TStatus::Failed, tr("올린 파일의 크기가 맞지 않아 바꾸지 않았습니다. 기존 파일은 그대로입니다.", "The size of the uploaded file does not match, so it was not swapped in. The existing file is unchanged."));
    }
    step(&trf!("   크기 확인: {size}바이트 일치", "   Size check: {size} bytes match"));
    let mut note = String::new();
    if plan.edit
        && let (Some(old), Some(new)) = (lst.and_then(|s| s.ids), st.and_then(|s| s.ids))
        && old != new
    {
        // 소유자를 바꾸면 setuid 비트가 지워질 수 있으므로 권한보다 먼저 맞춘다
        let (was, now) = (format!("{}:{}", old.0, old.1), format!("{}:{}", new.0, new.1));
        match g.on(cx.fs.chown(&tmp, old)).await {
            Err(Halt::Remote(_)) => {
                note = trf!("소유자를 유지할 권한이 없어 바뀌었습니다: {was} → {now}", "The owner changed because there is no permission to keep it: {was} → {now}");
                step(&format!("   {note}"));
            }
            r => {
                r?;
                step(&trf!("   소유자를 기존과 같게 맞춤: {was}", "   Set the same owner as before: {was}"));
            }
        }
    }
    if let Some(m) = mode {
        step(&trf!("   권한을 기존과 같게 맞춤: {m:o}", "   Set the same permissions as before: {m:o}"));
        g.on(cx.fs.chmod(&tmp, m)).await?;
    }
    // 전송하는 동안에도 사용자가 터미널에서 같은 파일을 고칠 수 있다. 시작할 때와 달라졌으면 덮어쓰지 않는다.
    // (이 확인과 이름 바꾸기 사이의 아주 짧은 틈까지 막지는 못한다)
    let sig = |s: Option<RStat>| s.map(|s| (s.size, s.mtime, s.is_dir, s.is_link));
    if sig(g.on(cx.fs.lstat(remote)).await?) != sig(lst) {
        return end(
            TStatus::Aborted,
            tr("올리는 동안 서버의 대상 파일이 바뀌어 덮어쓰지 않았습니다. 바뀐 내용을 확인한 뒤 다시 올리세요.",
               "Not overwritten because the destination file on the server changed during the upload. Check the changes, then upload again."),
        );
    }
    // 6. 이름 바꾸기. 여기서부터는 중간에 끊지 않고 결과를 확인한다(바뀌었는지 모르는 상태를 만들지 않는다).
    g.check()?;
    step(&trf!("6/6 임시 파일을 대상 이름으로 바꾸기: {remote}", "6/6 Rename the temporary file to the destination name: {remote}"));
    cx.fs.rename_over(&tmp, remote).await?;
    t.remote = None;
    // 서버 파일이 이제 로컬 파일과 같다: 다음 업로드는 이 해시와 비교한다.
    // 편집한 내용은 기억하지 않는다. 기억하면 AI가 전에 받아 둔 예전 사본을 올릴 때 바뀐 것을 알아채지 못한다.
    if !plan.edit {
        cx.ws.remember(remote, &sha);
        cx.ws.uploaded(&plan.local_abs, remote, &sha);
        if !secret_file(&plan.local_abs) {
            cx.ws.keep_original(&plan.local_abs, &sha); // 비밀 파일은 비교용 사본도 남기지 않는다
        }
    }
    let mut msg = trf!("업로드를 마쳤습니다: {} → {remote} ({})", "Upload finished: {} → {remote} ({})", plan.local_rel, human(size));
    if !t.backup.is_empty() {
        msg += &trf!(". 기존 파일 백업: {}", ". Backup of the existing file: {}", t.backup);
    }
    if !note.is_empty() {
        msg += &format!(". {note}");
    }
    Ok(TransferResult { size, sha256: sha, note, ..TransferResult::new(TStatus::Done, msg) })
}

/// 셸에 그대로 넣을 수 있게 따옴표로 감싼다.
fn sh_quote(s: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !s.is_empty() && s.chars().all(safe) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

/// 권한 부족: 우회하지 않고 /tmp에 올린 뒤, sudo 명령을 따로 승인받으라고 알린다.
async fn upload_tmp(
    cx: &Ctx<'_>, plan: &UploadPlan, size: u64, t: &mut Temps, why: &str,
) -> Result<TransferResult, Halt> {
    if plan.edit {
        return end(TStatus::Failed, trf!("{why} 저장하지 않았습니다. 기존 파일은 그대로입니다.", "{why} Not saved. The existing file is unchanged."));
    }
    let name = split_posix(&plan.remote).1;
    let tmp = format!("/tmp/nineterm-upload-{}-{name}", random_hex(4));
    t.remote = Some(tmp.clone());
    (cx.step)(&trf!("{why} 우회하지 않고 임시 위치에 올립니다: {tmp}", "{why} Uploading to a temporary location instead of working around it: {tmp}"));
    match send_file(cx, &plan.local_abs, &tmp, size).await {
        Err(Halt::Remote(e)) => {
            return end(TStatus::Failed, trf!("{why} 임시 위치(/tmp)에도 올리지 못했습니다: {e}", "{why} Could not upload to the temporary location (/tmp) either: {e}"));
        }
        r => r?,
    };
    t.remote = None; // 남겨 둔다: sudo 명령이 쓸 파일
    let (q_tmp, q_dst) = (sh_quote(&tmp), sh_quote(&plan.remote));
    let suggestion = if !plan.backup {
        format!("sudo cp {q_tmp} {q_dst} && rm -f {q_tmp}")
    } else if plan.known_sha256.is_some() {
        let bak = format!("{q_dst}.nineterm-bak-$(date +%Y%m%d-%H%M%S)");
        format!("sudo cp -p {q_dst} {bak} && sudo cp {q_tmp} {q_dst} && rm -f {q_tmp}")
    } else {
        trf!("sudo cp {q_tmp} {q_dst} && rm -f {q_tmp}  (대상이 이미 있으면 먼저 백업 명령을 넣으세요)", "sudo cp {q_tmp} {q_dst} && rm -f {q_tmp}  (if the destination already exists, add a backup command first)")
    };
    let msg = trf!(
        "{why} 자동으로 우회하지 않고 임시 위치 {tmp} 에 올렸습니다. 대상 파일을 바꾸려면 sudo 명령을 \
         propose_command로 따로 승인받아야 합니다{}. 예: {suggestion}", "{why} It was not worked around automatically; the file was uploaded to the temporary location {tmp}. To replace the destination file, a sudo command must be approved separately with propose_command{}. e.g. {suggestion}",
        if plan.backup { tr("(백업 포함)", " (including a backup)") } else { "" }
    );
    Ok(TransferResult {
        size, sha256: plan.local_sha256.clone(), temp_remote: tmp, ..TransferResult::new(TStatus::NeedsSudo, msg)
    })
}

pub async fn download(cx: &Ctx<'_>, plan: &DownloadPlan) -> TransferResult {
    if cx.guard().check().is_err() || cx.grant.kind != Kind::Download {
        return TransferResult::new(TStatus::Cancelled, not_allowed_msg());
    }
    let mut t = Temps::default();
    let place = plan.place();
    let res = match do_download(cx, plan, &mut t).await {
        Ok(r) | Err(Halt::End(r)) => r,
        Err(Halt::Cancelled) => TransferResult::new(
            TStatus::Cancelled,
            trf!("다운로드를 멈췄습니다. {place}의 기존 파일은 그대로입니다.", "The download was stopped. The existing file in {place} is unchanged."),
        ),
        Err(Halt::Remote(e)) => {
            TransferResult::new(TStatus::Failed, trf!("다운로드에 실패했습니다: {e} {place}의 기존 파일은 그대로입니다.", "The download failed: {e} The existing file in {place} is unchanged."))
        }
        Err(Halt::Local) => TransferResult::new(TStatus::Failed, trf!("{place}에 파일을 쓰지 못했습니다.", "Could not write the file to {place}.")),
    };
    finish(cx.fs, t, res, cx.step).await
}

async fn do_download(cx: &Ctx<'_>, plan: &DownloadPlan, t: &mut Temps) -> Result<TransferResult, Halt> {
    let (g, step) = (cx.guard(), cx.step);
    step(&trf!("1/4 서버 파일 확인(크기, 종류): {}", "1/4 Check the server file (size, type): {}", plan.remote));
    let st = match g.on(cx.fs.stat(&plan.remote)).await {
        Err(Halt::Remote(e)) => return end(TStatus::Failed, trf!("서버 파일을 확인하지 못했습니다: {e}", "Could not check the server file: {e}")),
        r => r?,
    };
    let Some(st) = st else { return end(TStatus::Failed, trf!("서버에 파일이 없습니다: {}", "The file does not exist on the server: {}", plan.remote)) };
    if st.is_dir {
        return end(TStatus::Aborted, tr("폴더는 받을 수 없습니다(폴더 단위 전송은 지원하지 않음).", "Folders cannot be downloaded (folder transfer is not supported)."));
    }
    if st.size > plan.limit {
        let msg = trf!(
            "파일이 {}로 다운로드 상한 {}보다 커서 받지 않았습니다. \
             필요한 기간만 잘라 받으세요. 서버에 임시 파일을 만들기 전에 df -h로 디스크 여유를 먼저 확인하고, \
             예: grep '2026-12-22' 로그 > /tmp/part.log 처럼 필요한 부분만 뽑은 뒤 그 파일을 받으세요. \
             최근 몇 줄만 필요하면 내려받지 말고 tail이나 grep 명령을 제안하세요.", "The file is {}, larger than the download limit of {}, so it was not downloaded. Download only the period you need. Before creating a temporary file on the server, check free disk space with df -h, then extract only what you need, e.g. grep '2026-12-22' log > /tmp/part.log, and download that file. If you only need the last few lines, propose a tail or grep command instead of downloading.",
            human(st.size), human(plan.limit)
        );
        return Ok(TransferResult { size: st.size, ..TransferResult::new(TStatus::Aborted, msg) });
    }
    step(&trf!("   크기 {} (상한 {} 이내)", "   Size {} (within the limit of {})", human(st.size), human(plan.limit)));
    let root = &cx.ws.store.root;
    let dir = plan.local_abs.parent().unwrap_or(root);
    let free = disk_free(dir).or_else(|_| disk_free(root))?;
    step(&trf!("2/4 내 PC 디스크 여유 확인: {}", "2/4 Check free disk space on My PC: {}", human(free)));
    if free < st.size + DISK_MARGIN {
        return end(TStatus::Aborted, trf!("내 PC 디스크 여유({})가 부족해 받지 않았습니다.", "Not downloaded because My PC does not have enough free disk space ({}).", human(free)));
    }
    fs::create_dir_all(dir)?;
    let name = plan.local_abs.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.part-{}", random_hex(4)));
    let sig = || fs::symlink_metadata(&plan.local_abs).ok().map(|m| (m.len(), m.modified().ok(), m.is_file()));
    let before = sig();
    if before.is_some() && !plan.overwrite {
        return end(TStatus::Aborted, local_changed_msg()); // 계획을 세운 뒤 같은 이름의 파일이 생겼다
    }
    step(&trf!("3/4 {}의 임시 이름으로 받는 중: {}", "3/4 Downloading under a temporary name in {}: {}", plan.place(), tmp.display()));
    let mut f = fs::File::options().write(true).create_new(true).open(&tmp)?;
    t.local = Some(tmp.clone());
    let mut h = sha2::Sha256::new();
    let mut n = 0u64;
    let mut r = g.on(cx.fs.open_read(&plan.remote)).await?;
    while let Some(data) = g.on(r.read()).await? {
        n += data.len() as u64;
        if n > plan.limit {
            return Err(RemoteError::msg(tr("받는 동안 파일이 상한보다 커졌습니다.", "The file grew beyond the limit while downloading.")).into());
        }
        h.update(&data);
        f = g.on(blocking(move || f.write_all(&data).map(|_| f))).await?;
        (cx.progress)(n, Some(st.size));
    }
    drop(f);
    g.check()?;
    if sig() != before {
        return end(TStatus::Aborted, local_changed_msg());
    }
    step(&trf!(
        "4/4 받은 파일을 대상 이름으로 바꾸기: {} (인터넷에서 받은 파일로 표시, 실행·열기 안 함)", "4/4 Rename the downloaded file to the destination name: {} (marked as downloaded from the internet, not run or opened)", plan.local_abs.display()
    ));
    fs::rename(&tmp, &plan.local_abs)?;
    t.local = None;
    mark_downloaded(&plan.local_abs);
    let sha = hex::encode(h.finalize());
    cx.ws.remember(&plan.remote, &sha);
    if !plan.to_pc {
        cx.ws.downloaded(&plan.local_rel, &plan.local_abs, &plan.remote, &sha);
    }
    if !secret_file(&plan.local_abs) {
        cx.ws.keep_original(&plan.local_abs, &sha);
    }
    let dst = if plan.to_pc { plan.local_abs.display().to_string() } else { plan.local_rel.clone() };
    let mut msg = trf!("다운로드를 마쳤습니다: {} → {dst} ({})", "Download finished: {} → {dst} ({})", plan.remote, human(n));
    if n != st.size {
        msg += tr(". 받는 동안 서버 파일 크기가 바뀌었습니다(기록 중인 로그일 수 있음)", ". The server file size changed while downloading (it may be a log being written)");
    }
    if plan.renamed {
        msg += tr(". 파일 이름을 안전한 이름으로 바꿔 저장했습니다", ". The file was saved under a safe name");
    }
    Ok(TransferResult { size: n, sha256: sha, ..TransferResult::new(TStatus::Done, msg) })
}

// ---------------------------------------------------------------- 서버 파일 삭제 (사용자의 파일 탭 전용)

/// 한 번에 지울 수 있는 최대 항목 수
const MAX_DELETE: usize = super::manage::MAX_TREE;

/// 지울 서버 경로 목록 검사. 절대 경로의 파일만, 중복 없이.
pub fn check_delete_list(paths: &Value) -> Result<Vec<String>, PathError> {
    let Some(list) = paths.as_array().filter(|a| !a.is_empty()) else { return perr(tr("지울 파일을 고르세요.", "Choose files to delete.")) };
    if list.len() > MAX_DELETE {
        return perr(trf!("한 번에 {MAX_DELETE}개까지만 지울 수 있습니다.", "You can delete up to {MAX_DELETE} items at once."));
    }
    let mut out: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for p in list {
        let c = check_remote_path(p.as_str().unwrap_or(""))?;
        if seen.insert(c.clone()) {
            out.push(c);
        }
    }
    Ok(out)
}

/// 사용자가 파일 탭에서 고르고 확인한 서버 파일을 지운다(되돌릴 수 없음).
///
/// - 삭제 증표가 있어야 하고, 파일마다 다시 확인한다. 증표가 무효가 되면(키 입력, [전송 멈추기],
///   연결 끊김) 남은 파일은 지우지 않는다.
/// - paths를 모두 지운 뒤 dirs를 깊은 것부터 rmdir로 지운다. 둘 다 사용자가 확인 창에서 본 목록 그대로이고
///   여기서 폴더 안을 다시 훑지 않는다. 그래서 확인한 뒤 새로 생긴 파일이 있으면 그 폴더는 지워지지 않는다.
/// - paths에 든 폴더는 건너뛴다. 심볼릭 링크는 링크만 지우고 대상은 건드리지 않는다.
/// - 지우기 직전에 lstat으로 종류를 다시 확인한다(목록을 읽은 뒤 폴더로 바뀌었을 수 있음).
pub async fn delete_remote(
    fs: &dyn Sftp, paths: &[String], dirs: &[String], session: &Session, grant: &Rc<TransferGrant>, step: Step<'_>,
) -> Vec<DeleteResult> {
    let _active = Active::new();
    let g = Guard { session, grant };
    let mut results = Vec::new();
    let mut deep: Vec<&String> = dirs.iter().collect();
    deep.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    let all: Vec<(&String, bool)> = paths.iter().map(|p| (p, false)).chain(deep.into_iter().map(|d| (d, true))).collect();
    for (i, &(path, as_dir)) in all.iter().enumerate() {
        let one = async {
            if grant.kind != Kind::Delete {
                return Err(Halt::Cancelled);
            }
            let st = match g.on(fs.lstat(path)).await? {
                None => {
                    step(&trf!("건너뜀(서버에 없음): {path}", "Skipped (not on the server): {path}"));
                    return Ok(DeleteResult::new(path, "skipped", tr("서버에 없음", "not on the server"), None));
                }
                Some(st) if as_dir => {
                    if !st.is_dir || st.is_link {
                        step(&trf!("건너뜀(폴더가 아님): {path}", "Skipped (not a folder): {path}"));
                        return Ok(DeleteResult::new(path, "skipped", tr("폴더가 아님", "not a folder"), None));
                    }
                    g.check()?;
                    match fs.rmdir(path).await {
                        Err(RemoteError::Other(e)) => {
                            let why = trf!("폴더를 지우지 못함(안에 남은 것이 있을 수 있음): {e}", "Could not delete the folder (something may be left inside): {e}");
                            return Err(RemoteError::msg(why).into());
                        }
                        r => r?,
                    }
                    step(&trf!("서버 폴더 삭제(SFTP): {path}", "Delete server folder (SFTP): {path}"));
                    return Ok(DeleteResult::new(path, "done", tr("폴더를 지움", "folder deleted"), None));
                }
                Some(st) if st.is_dir => {
                    step(&trf!("건너뜀(폴더): {path}", "Skipped (folder): {path}"));
                    return Ok(DeleteResult::new(path, "skipped", tr("폴더는 지우지 않음", "folders are not deleted"), None));
                }
                Some(st) => st,
            };
            // 지우기 요청을 보낸 뒤에는 결과를 끝까지 확인한다(지워졌는지 모르는 상태로 남기지 않는다)
            g.check()?;
            fs.remove(path).await?;
            if st.is_link {
                step(&trf!("서버 파일 삭제(SFTP): {path} (심볼릭 링크만, 대상은 그대로)", "Delete server file (SFTP): {path} (symbolic link only, target is untouched)"));
                return Ok(DeleteResult::new(path, "done", tr("심볼릭 링크만 지움", "only the symbolic link was deleted"), None));
            }
            step(&trf!("서버 파일 삭제(SFTP): {path} · {}", "Delete server file (SFTP): {path} · {}", human(st.size)));
            Ok(DeleteResult::new(path, "done", tr("지움", "deleted"), Some(st.size)))
        };
        match one.await {
            Ok(r) => results.push(r),
            Err(Halt::Remote(e)) => {
                step(&trf!("삭제 실패: {path} — {e}", "Delete failed: {path} — {e}"));
                results.push(DeleteResult::new(path, "failed", e.to_string(), None));
            }
            Err(_) => {
                results.extend(all[i..].iter().map(|(p, _)| DeleteResult::new(p, "cancelled", tr("멈춤 · 지우지 않음", "stopped · not deleted"), None)));
                step(&trf!("삭제를 멈췄습니다. 남은 {}개는 지우지 않았습니다", "Deleting was stopped. The remaining {} item(s) were not deleted", all.len() - i));
                break;
            }
        }
    }
    results
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
