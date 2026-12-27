//! 파일 탭의 왼쪽(내 PC) 폴더 목록.
//!
//! 사용자가 화면에서 직접 보는 용도로만 쓴다. AI 도구가 아니며 결과를 AI에 보내지 않는다
//! (AI의 로컬 파일 접근은 채팅의 파일 목록으로 제한된 workspace.rs를 거친다).
//! 목록은 읽기만 한다. 여기서 바꾸는 것은 사용자가 고르고 확인한 파일과 폴더를 휴지통으로 보내는 delete_local
//! 하나뿐이며(사용자 합의로 추가), 영구 삭제는 하지 않고 아무것도 실행하지 않는다.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};

use crate::lang::tr;
use super::workspace::{perr, real_path, unix_time, PathError};
use crate::util::clen;

const MAX_LIST: usize = 5000;

pub fn home_dir() -> String {
    std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into())
}

fn drives() -> Vec<Value> {
    (b'A'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .filter(|r| Path::new(r).exists())
        .map(|r| json!({"name": r, "dir": true, "size": null, "mtime": null}))
        .collect()
}

/// path가 비어 있으면 드라이브 목록. 폴더 안 항목을 폴더 먼저, 이름순으로 돌려준다.
pub fn list_local(path: &Value) -> Result<Value, PathError> {
    let path = match path {
        Value::Null => "",
        Value::String(s) => s,
        _ => return perr(tr("폴더 경로가 올바르지 않습니다.", "The folder path is not valid.")),
    };
    if path.is_empty() {
        return Ok(json!({"path": "", "parent": null, "entries": drives(), "truncated": false}));
    }
    if clen(path) > 4096 || path.contains('\0') {
        return perr(tr("폴더 경로가 올바르지 않습니다.", "The folder path is not valid."));
    }
    let p = Path::new(path);
    if !p.is_absolute() {
        return perr(tr("폴더의 전체 경로가 필요합니다.", "A full folder path is required."));
    }
    let Ok(p) = real_path(p) else { return perr(tr("폴더를 찾을 수 없습니다.", "Folder not found.")) };
    if !p.is_dir() {
        return perr(tr("폴더가 아닙니다.", "This is not a folder."));
    }
    let rd = match fs::read_dir(&p) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return perr(tr("이 폴더를 읽을 권한이 없습니다.", "You do not have permission to read this folder.")),
        Err(_) => return perr(tr("폴더를 읽지 못했습니다.", "Could not read the folder.")),
    };
    let mut items: Vec<(bool, String, Value)> = Vec::new();
    let mut truncated = false;
    for e in rd.flatten() {
        if items.len() >= MAX_LIST {
            truncated = true;
            break;
        }
        let Ok(md) = fs::metadata(e.path()) else { continue };
        let (dir, name) = (md.is_dir(), e.file_name().to_string_lossy().into_owned());
        use std::os::windows::fs::MetadataExt; // 0x2: FILE_ATTRIBUTE_HIDDEN
        let v = json!({
            "name": name, "dir": dir, "link": e.file_type().is_ok_and(|t| t.is_symlink()), "hidden": md.file_attributes() & 0x2 != 0,
            "size": if dir { Value::Null } else { json!(md.len()) },
            "mtime": unix_time(md.modified()),
        });
        items.push((!dir, name.to_lowercase(), v));
    }
    items.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let entries: Vec<Value> = items.into_iter().map(|x| x.2).collect();
    let parent = p.parent().map_or(String::new(), |x| x.to_string_lossy().into_owned());
    Ok(json!({"path": p.to_string_lossy(), "parent": parent, "entries": entries, "truncated": truncated}))
}

// ---------------------------------------------------------------- 휴지통으로 보내기 (사용자의 파일 탭 전용)

const MAX_DELETE: usize = super::manage::MAX_TREE;

/// Windows 셸의 SHFileOperationW로 휴지통에 보낸다(FOF_ALLOWUNDO). 휴지통에 넣을 수 없는 위치
/// (네트워크 드라이브 등)이면 FOF_WANTNUKEWARNING 때문에 Windows가 영구 삭제 여부를 따로 묻는다.
pub fn recycle(path: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
        FO_DELETE, SHFILEOPSTRUCTW,
    };
    // 두 번의 NUL로 끝나야 한다
    let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_SILENT | FOF_NOCONFIRMATION | FOF_ALLOWUNDO | FOF_NOERRORUI | FOF_WANTNUKEWARNING) as u16;
    let rc = unsafe { SHFileOperationW(&mut op) };
    let aborted = op.fAnyOperationsAborted;
    if aborted != 0 {
        return Err(tr("취소함", "Canceled").into());
    }
    if rc != 0 {
        return Err(trf!("휴지통으로 보내지 못했습니다(오류 {rc:#x}).", "Could not move to the Recycle Bin (error {rc:#x})."));
    }
    Ok(())
}

/// '.', '..'과 겹친 구분자를 정리한다(파일 시스템에 묻지 않는다).
fn norm_path(p: &str) -> String {
    let mut out = PathBuf::new();
    for c in Path::new(p).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.to_string_lossy().into_owned()
}

pub fn check_local_delete_list(paths: &Value) -> Result<Vec<String>, PathError> {
    let list = paths.as_array().filter(|a| !a.is_empty());
    let Some(list) = list else { return perr(tr("지울 항목을 고르세요.", "Choose items to delete.")) };
    if list.len() > MAX_DELETE {
        return perr(trf!("한 번에 {MAX_DELETE}개까지만 지울 수 있습니다.", "You can delete up to {MAX_DELETE} items at once."));
    }
    let mut out: Vec<String> = Vec::new();
    for p in list {
        let Some(p) = p.as_str().filter(|p| !p.is_empty() && clen(p) <= 4096 && !p.contains('\0')) else {
            return perr(tr("파일 경로가 올바르지 않습니다.", "The file path is not valid."));
        };
        if p.contains(['*', '?']) {
            // SHFileOperation은 *, ?를 와일드카드로 해석한다. Windows 파일 이름에는 쓸 수 없는 글자다.
            return perr(tr("파일 경로에 * 나 ? 를 쓸 수 없습니다.", "File paths cannot contain * or ?."));
        }
        if !Path::new(p).is_absolute() {
            return perr(tr("파일의 전체 경로가 필요합니다.", "A full file path is required."));
        }
        let p = norm_path(p);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    Ok(out)
}

/// 삭제 한 건의 결과(내 PC, 서버 공통).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteResult {
    pub path: String,
    /// done / skipped / failed / cancelled
    pub status: &'static str,
    pub message: String,
    pub size: Option<u64>,
}

impl DeleteResult {
    pub fn new(path: &str, status: &'static str, message: impl Into<String>, size: Option<u64>) -> Self {
        DeleteResult { path: path.to_string(), status, message: message.into(), size }
    }
}

/// 사용자가 파일 탭에서 고르고 확인한 내 PC 파일을 휴지통으로 보낸다.
///
/// dirs는 안에 든 것까지 통째로 보낸다. 정션·폴더 링크와 드라이브 전체는 지우지 않고, paths에 든 폴더도
/// 건너뛴다. 파일 링크는 링크만 휴지통으로 간다.
pub fn delete_local(
    paths: &[String], dirs: &[String], step: &dyn Fn(&str), recycle: &dyn Fn(&str) -> Result<(), String>,
) -> Vec<DeleteResult> {
    let mut results = Vec::new();
    for (p, as_dir) in paths.iter().map(|p| (p, false)).chain(dirs.iter().map(|p| (p, true))) {
        let md = match fs::symlink_metadata(p) {
            Ok(md) => md,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                results.push(DeleteResult::new(p, "skipped", tr("파일이 없음", "file not found"), None));
                step(&trf!("건너뜀(없음): {p}", "Skipped (not found): {p}"));
                continue;
            }
            Err(_) => {
                results.push(DeleteResult::new(p, "failed", tr("파일 정보를 읽지 못함", "could not read file information"), None));
                step(&trf!("삭제 실패(정보를 읽지 못함): {p}", "Delete failed (could not read information): {p}"));
                continue;
            }
        };
        use std::os::windows::fs::MetadataExt;
        let is_link = md.file_attributes() & 0x400 != 0; // FILE_ATTRIBUTE_REPARSE_POINT
        if as_dir {
            if !md.is_dir() || is_link || Path::new(p).parent().is_none() {
                results.push(DeleteResult::new(p, "skipped", tr("폴더 링크나 드라이브는 지우지 않음", "folder links and drives are not deleted"), None));
                step(&trf!("건너뜀(폴더 링크이거나 지울 수 없는 위치): {p}", "Skipped (folder link or a location that cannot be deleted): {p}"));
            } else if let Err(msg) = recycle(p) {
                step(&trf!("삭제 실패: {p} — {msg}", "Delete failed: {p} — {msg}"));
                results.push(DeleteResult::new(p, "failed", msg, None));
            } else {
                step(&trf!("내 PC 폴더를 휴지통으로 보냄: {p}", "Moved My PC folder to the Recycle Bin: {p}"));
                results.push(DeleteResult::new(p, "done", tr("폴더째 휴지통으로 보냄", "whole folder moved to the Recycle Bin"), None));
            }
            continue;
        }
        if md.is_dir() || md.file_attributes() & 0x10 != 0 || (is_link && Path::new(p).is_dir()) {
            results.push(DeleteResult::new(p, "skipped", tr("폴더는 지우지 않음", "folders are not deleted"), None));
            step(&trf!("건너뜀(폴더): {p}", "Skipped (folder): {p}"));
            continue;
        }
        if let Err(msg) = recycle(p) {
            step(&trf!("삭제 실패: {p} — {msg}", "Delete failed: {p} — {msg}"));
            results.push(DeleteResult::new(p, "failed", msg, None));
            continue;
        }
        results.push(DeleteResult::new(p, "done", tr("휴지통으로 보냄", "moved to the Recycle Bin"), (!is_link).then_some(md.len())));
        step(&trf!("내 PC 파일을 휴지통으로 보냄: {p}", "Moved My PC file to the Recycle Bin: {p}"));
    }
    results
}
