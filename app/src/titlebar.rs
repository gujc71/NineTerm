//! 창 제목 표시줄의 밝기를 앱 테마에 맞춘다. 화면 속 색은 바꾸지 않는다.
//!
//! Tauri의 `set_theme`은 WebView의 `prefers-color-scheme`까지 바꿔, 앱 테마를 'Windows 설정'으로 되돌릴 때
//! Windows의 실제 테마를 알 수 없게 되므로 제목 표시줄만 직접 바꾼다.

use std::sync::atomic::{AtomicU8, Ordering};

use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};

/// 0: 아직 정하지 않음(Windows 테마를 따름), 1: 어둡게, 2: 밝게
static THEME: AtomicU8 = AtomicU8::new(0);

pub fn set(light: bool) {
    THEME.store(if light { 2 } else { 1 }, Ordering::Relaxed);
}

pub fn apply(win: &tauri::WebviewWindow) {
    let theme = THEME.load(Ordering::Relaxed);
    let Ok(h) = win.hwnd() else { return };
    if theme == 0 {
        return;
    }
    let dark = i32::from(theme == 1);
    // SAFETY: 살아 있는 창 핸들과 BOOL 크기의 값을 넘긴다. 지원하지 않는 Windows에서는 오류만 돌려준다
    unsafe { DwmSetWindowAttribute(h.0 as _, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), size_of::<i32>() as u32) };
}
