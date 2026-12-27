//! 앱 창이 뒤에 있을 때 사용자를 부른다: 작업 표시줄 깜빡임과 Windows 알림.
//!
//! 알림은 알림 영역(트레이)의 아이콘에 딸려 나온다. 아이콘은 알림을 띄울 때만 두고, 창으로 돌아오면 지운다.
//! 아이콘이나 알림을 누르면 앱 창을 앞으로 가져온다.

use tauri::{Manager, UserAttentionType, WebviewWindow};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, SetWindowSubclass, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NONE, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, LoadIconW, SetForegroundWindow, ShowWindow, IDI_APPLICATION, SW_RESTORE, WM_APP, WM_LBUTTONUP,
};

const ICON_ID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 0x39;
/// tauri-build가 실행 파일에 넣는 앱 아이콘의 번호
const APP_ICON: usize = 32512;

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: ICON_ID, ..Default::default() }
}

/// 끝에 0을 두고, 넘치면 글자 중간을 자르지 않게 줄인다.
fn put(dst: &mut [u16], text: &str) {
    let mut n = 0;
    for c in text.chars() {
        if n + c.len_utf16() >= dst.len() {
            break;
        }
        n += c.encode_utf16(&mut dst[n..]).len();
    }
    dst[n] = 0;
}

fn hide_icon(hwnd: HWND) {
    // SAFETY: 크기를 채운 구조체를 넘긴다. 아이콘이 없으면 실패할 뿐이다
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data(hwnd)) };
}

unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_TRAY {
        if matches!(l as u32, WM_LBUTTONUP | NIN_BALLOONUSERCLICK) {
            // SAFETY: 메시지를 받은 살아 있는 창
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
            hide_icon(hwnd);
        }
        return 0;
    }
    // SAFETY: 받은 인자를 그대로 넘긴다
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

/// 창을 만든 스레드에서 한 번 부른다.
pub fn install(win: &WebviewWindow) {
    if let Ok(h) = win.hwnd() {
        // SAFETY: 이 스레드가 만든 창이고, 창이 없어질 때까지 유효한 함수다
        unsafe { SetWindowSubclass(h.0 as _, Some(on_message), 1, 0) };
    }
}

/// 창이 앞으로 왔거나 앱을 닫을 때 알림 아이콘을 지운다.
pub fn clear(win: &tauri::Window) {
    if let Ok(h) = win.hwnd() {
        hide_icon(h.0 as _);
    }
}

fn toast(hwnd: HWND, title: &str, body: &str) {
    let mut d = data(hwnd);
    d.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_INFO;
    d.uCallbackMessage = WM_TRAY;
    // SAFETY: 실행 파일의 아이콘 번호로 읽고, 없으면 Windows 기본 아이콘을 쓴다
    d.hIcon = unsafe { LoadIconW(GetModuleHandleW(std::ptr::null()), APP_ICON as _) };
    if d.hIcon.is_null() {
        d.hIcon = unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) };
    }
    put(&mut d.szTip, "NineTerm");
    put(&mut d.szInfoTitle, title);
    put(&mut d.szInfo, body);
    d.dwInfoFlags = NIIF_NONE;
    // SAFETY: 모두 채운 구조체. 아이콘이 이미 있으면 내용만 바꾼다
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) != 0 || Shell_NotifyIconW(NIM_ADD, &d) != 0 };
    if !ok {
        log::warn!("notification failed");
    }
}

/// 창이 뒤에 있으면 작업 표시줄을 깜빡이고, 고른 경우 알림도 띄운다.
pub fn request(app: &tauri::AppHandle, title: String, body: String, with_toast: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(win) = handle.get_webview_window("main") else { return };
        if win.is_focused().unwrap_or(false) {
            return;
        }
        let _ = win.request_user_attention(Some(UserAttentionType::Critical));
        if with_toast && let Ok(h) = win.hwnd() {
            toast(h.0 as _, &title, &body);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_on_character_boundaries() {
        let mut b = [9u16; 5];
        put(&mut b, "가나다라마바");
        assert_eq!((String::from_utf16_lossy(&b[..4]), b[4]), ("가나다라".into(), 0));
        let mut b = [9u16; 4];
        put(&mut b, "ab😀");
        assert_eq!(&b[..3], &[97, 98, 0]);
    }
}
