//! Windows 탐색기에서 서버 칸에 끌어다 놓은 파일의 경로를 알아낸다.
//!
//! 웹 화면은 놓은 파일의 경로를 볼 수 없다. 화면이 놓은 파일을 WebView2로 넘기면(`postMessageWithAdditionalObjects`)
//! 여기서 경로와 크기만 읽어 osDrop 이벤트로 돌려준다. 파일 내용은 읽지 않으며, 업로드는 평소처럼 대기열이 한다.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs, ICoreWebView2WebMessageReceivedEventArgs2,
};
use webview2_com::{take_pwstr, WebMessageReceivedEventHandler};
use windows_core::{Interface, PWSTR};

pub fn install(win: &tauri::WebviewWindow, send: impl Fn(Value) + Clone + Send + 'static) {
    let done = win.with_webview(move |w| {
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            if let Some((id, paths, failed)) = args.and_then(|a| dropped(&a)) {
                let send = send.clone();
                // 네트워크 드라이브는 느릴 수 있어 창 스레드에서 읽지 않는다
                std::thread::spawn(move || send(event(id, &paths, failed)));
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: 창 스레드에서 살아 있는 WebView에 처리기를 단다
        if let Err(e) = unsafe { w.controller().CoreWebView2().and_then(|c| c.add_WebMessageReceived(&handler, &mut token)) } {
            log::warn!("file drop unavailable: {e}");
        }
    });
    if let Err(e) = done {
        log::warn!("file drop unavailable: {e}");
    }
}

/// 끌어다 놓기 메시지이면 (번호, 경로, 경로를 모르는 것이 있었는지). Tauri의 다른 메시지는 None.
fn dropped(args: &ICoreWebView2WebMessageReceivedEventArgs) -> Option<(u64, Vec<PathBuf>, bool)> {
    // SAFETY: 처리기가 받은 살아 있는 COM 객체를 창 스레드에서 읽는다. 받은 문자열은 take_pwstr이 해제한다
    unsafe {
        let mut raw = PWSTR::null();
        args.TryGetWebMessageAsString(&mut raw).ok()?;
        let id = message_id(&take_pwstr(raw))?;
        let list = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>().ok()?.AdditionalObjects().ok()?;
        let mut n = 0;
        list.Count(&mut n).ok()?;
        let (mut paths, mut failed) = (Vec::new(), false);
        for i in 0..n {
            let mut p = PWSTR::null();
            match list.GetValueAtIndex(i).and_then(|o| o.cast::<ICoreWebView2File>()).and_then(|f| f.Path(&mut p)) {
                Ok(()) => paths.push(PathBuf::from(take_pwstr(p))),
                Err(_) => failed = true,
            }
        }
        Some((id, paths, failed))
    }
}

/// 메시지는 글자 'osDrop:번호'다. 객체로 보내면 먼저 달린 wry의 처리기가 오류를 돌려주고, 그 뒤의 처리기는 불리지 않는다.
fn message_id(raw: &str) -> Option<u64> {
    raw.strip_prefix("osDrop:")?.parse().ok()
}

fn event(id: u64, paths: &[PathBuf], failed: bool) -> Value {
    let items: Vec<Value> = paths.iter().filter_map(|p| describe(p)).collect();
    json!({"type": "osDrop", "id": id, "failed": failed || items.len() < paths.len(), "items": items})
}

fn describe(p: &Path) -> Option<Value> {
    // 드라이브 전체(C:\\)는 이름이 없어 빠진다
    let (name, path) = (p.file_name()?.to_str()?, p.to_str()?);
    let own = std::fs::symlink_metadata(p).ok()?;
    let md = std::fs::metadata(p).ok()?;
    Some(json!({"path": path, "name": name, "dir": md.is_dir(), "link": own.is_symlink(), "size": if md.is_dir() { Value::Null } else { md.len().into() }}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drop_messages_are_taken() {
        assert_eq!(message_id("osDrop:3"), Some(3));
        for other in [r#"{"cmd":"api"}"#, "osDrop:", "osDrop:-1", "osDrop:3 ", "3", ""] {
            assert_eq!(message_id(other), None);
        }
    }

    #[test]
    fn describes_files_and_reports_what_is_missing() {
        let dir = std::env::temp_dir().join(format!("nineterm-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("설정 1.conf");
        std::fs::write(&file, b"abc").unwrap();
        let v = event(7, &[file, dir.clone(), dir.join("없음"), PathBuf::from("C:\\")], false);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((&v["id"], &v["failed"], v["items"].as_array().unwrap().len()), (&json!(7), &json!(true), 2));
        assert_eq!((&v["items"][0]["name"], &v["items"][0]["size"], &v["items"][0]["dir"]), (&json!("설정 1.conf"), &json!(3), &json!(false)));
        assert_eq!((&v["items"][1]["dir"], &v["items"][1]["size"]), (&json!(true), &Value::Null));
    }
}
