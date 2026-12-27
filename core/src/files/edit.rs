//! 파일 탭의 [편집]: 텍스트 파일 하나를 통째로 읽고, 내 PC 파일은 여기서 저장한다.
//!
//! - 사용자가 화면에서 직접 하는 일이라 승인을 받지 않는다. AI 도구가 아니며 내용을 AI에 보내지 않는다.
//! - 서버 파일의 저장은 transfer.rs의 업로드(증표, 서버 파일 변경 확인, 임시 이름)를 그대로 거친다.
//! - 앞부분만 읽으면 저장할 때 뒷부분이 사라지므로, 통째로 읽을 수 없는 파일은 열지 않는다.
//! - 원래 인코딩과 BOM을 지킨다. 줄바꿈은 화면(editor.js)이 지킨다.

use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::compare::{Text, MAX_TEXT};
use super::sftp::{RemoteError, Sftp};
use super::transfer::check_remote_path;
use crate::lang::tr;
use crate::util::{random_hex, sha256_hex};

fn only_regular() -> String {
    tr("일반 파일만 편집할 수 있습니다.", "Only regular files can be edited.").into()
}
fn is_link() -> String {
    tr("링크는 편집할 수 없습니다. 실제 파일을 여세요.", "Links cannot be edited. Open the actual file.").into()
}
fn too_large() -> String {
    tr("파일이 커서(1MB 초과) 편집할 수 없습니다.", "The file is too large to edit (over 1 MB).").into()
}
fn no_read() -> String {
    tr("파일을 읽지 못했습니다.", "Could not read the file.").into()
}

/// 화면에 넘길 내용. 다시 바이트로 바꿨을 때 원본과 다르면 고치지 않은 곳까지 바뀌므로 열지 않는다.
fn to_json(path: &str, data: &[u8]) -> Result<Value, String> {
    let Some(t) = Text::parse(data) else {
        return Err(tr("텍스트 파일이 아니어서 편집할 수 없습니다.", "This cannot be edited because it is not a text file.").into());
    };
    if t.enc.encode(&t.text).ok().as_deref() != Some(data) {
        return Err(tr("파일의 인코딩을 그대로 되살릴 수 없어 편집할 수 없습니다.", "This cannot be edited because the file's encoding cannot be reproduced exactly.").into());
    }
    Ok(json!({"ok": true, "path": path, "text": t.text, "enc": t.enc.as_str(), "size": data.len(), "sha": sha256_hex(data)}))
}

/// on_read는 서버 파일의 내용을 받기 직전에 부른다(감사 기록용).
pub async fn open_remote(fs: &dyn Sftp, path: &str, on_read: &dyn Fn()) -> Result<Value, String> {
    let path = check_remote_path(path).map_err(|e| e.0)?;
    let e = |e: RemoteError| e.to_string();
    let st = fs.lstat(&path).await.map_err(e)?.ok_or_else(|| RemoteError::NotFound.to_string())?;
    if st.is_link {
        return Err(is_link());
    }
    // 장치나 파이프는 읽기가 끝나지 않을 수 있다
    if st.is_dir || st.mode.is_some_and(|m| !matches!(m & 0o170000, 0 | 0o100000)) {
        return Err(only_regular());
    }
    if st.size > MAX_TEXT {
        return Err(too_large());
    }
    on_read();
    let mut data = Vec::new();
    let mut r = fs.open_read(&path).await.map_err(e)?;
    while let Some(part) = r.read().await.map_err(e)? {
        data.extend(part);
        if data.len() as u64 > MAX_TEXT {
            return Err(too_large());
        }
    }
    to_json(&path, &data)
}

fn local_file(path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    if !p.is_absolute() || path.contains('\0') {
        return Err(tr("파일의 전체 경로가 필요합니다.", "A full file path is required.").into());
    }
    let ft = fs::symlink_metadata(p).map_err(|_| no_read())?.file_type();
    if ft.is_symlink() {
        return Err(is_link());
    }
    if !ft.is_file() {
        return Err(only_regular());
    }
    Ok(p.to_path_buf())
}

pub fn open_local(path: &str) -> Result<Value, String> {
    let mut data = Vec::new();
    fs::File::open(local_file(path)?).and_then(|f| f.take(MAX_TEXT + 1).read_to_end(&mut data)).map_err(|_| no_read())?;
    if data.len() as u64 > MAX_TEXT {
        return Err(too_large());
    }
    to_json(path, &data)
}

/// 내 PC 파일을 data로 바꾼다. 연 뒤(seen: 그때의 해시) 파일이 바뀌었으면 덮어쓰지 않는다.
/// 같은 폴더의 임시 파일에 다 쓴 뒤 바꾸므로, 도중에 실패해도 기존 파일은 그대로다. 권한(ACL)과 속성은 유지한다.
pub fn save_local(path: &str, seen: &str, data: &[u8]) -> Result<(), String> {
    let p = local_file(path).map_err(|e| if Path::new(path).exists() { e } else { gone() })?;
    let failed = |e: io::Error| -> String {
        match e.kind() {
            io::ErrorKind::PermissionDenied => tr("권한이 없거나 읽기 전용이거나 다른 프로그램이 쓰고 있어 저장하지 못했습니다. 기존 파일은 그대로입니다.", "Not saved: no permission, the file is read-only, or another program is using it. The existing file is unchanged."),
            io::ErrorKind::StorageFull => tr("디스크 공간이 부족해 저장하지 못했습니다. 기존 파일은 그대로입니다.", "Not saved: the disk is full. The existing file is unchanged."),
            _ => tr("저장하지 못했습니다(다른 프로그램이 쓰고 있을 수 있음). 기존 파일은 그대로입니다.", "Not saved (another program may be using the file). The existing file is unchanged."),
        }
        .into()
    };
    let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else { return Err(only_regular()) };
    let dir = fs::canonicalize(dir).map_err(failed)?; // \\?\ 경로라 긴 경로도 된다
    let target = dir.join(name);
    if fs::metadata(&target).map_err(failed)?.permissions().readonly() {
        return Err(failed(io::ErrorKind::PermissionDenied.into()));
    }
    let tmp = dir.join(format!(".nineterm-tmp-{}", random_hex(8)));
    let write = || {
        let mut f = fs::File::options().write(true).create_new(true).open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()
    };
    let r = write().map_err(failed).and_then(|()| {
        // 바꾸기 직전에 확인한다(이 확인과 바꾸기 사이의 아주 짧은 틈까지 막지는 못한다)
        if sha256_hex(&fs::read(&target).map_err(failed)?) != seen {
            return Err(tr("연 뒤에 다른 곳에서 파일이 바뀌어 저장하지 않았습니다. 고친 내용을 복사해 두고 [다시 읽기]를 누르세요.", "Not saved because the file was changed elsewhere after it was opened. Copy your changes, then press [Reload].").into());
        }
        replace(&target, &tmp).map_err(failed)
    });
    if r.is_err() {
        if !target.exists() && tmp.exists() {
            // Windows가 기존 파일을 치운 뒤 이름을 바꾸지 못했다. 새 내용이 든 임시 파일을 지우면 안 된다.
            return fs::rename(&tmp, &target).map_err(|_| {
                trf!("이름을 바꾸지 못했습니다. 저장한 내용은 이 파일에 있습니다: {}", "Could not rename the file. The saved content is in this file: {}", tmp.display())
            });
        }
        let _ = fs::remove_file(&tmp);
    }
    r
}

fn gone() -> String {
    tr("연 뒤에 파일이 없어져 저장하지 않았습니다.", "Not saved because the file no longer exists.").into()
}

fn replace(target: &Path, tmp: &Path) -> io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (a, b) = (wide(target), wide(tmp));
    // SAFETY: 두 경로는 0으로 끝나고 호출하는 동안 살아 있다. 나머지는 쓰지 않는 인자다.
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::ReplaceFileW(a.as_ptr(), b.as_ptr(), std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
