//! 시작점.
//!
//! - 창(Tauri)은 메인 스레드에서, 접속과 AI는 코어 스레드 하나에서 돌린다.
//! - 화면은 실행 파일에 묶인 web/ 파일만 불러온다. 다른 주소로의 이동, 다운로드는 막고, 새 창은 비교 창(compare.html)만 연다.
//! - `--analysis-worker`로 띄우면 창 없이 분석만 한다(분석을 별도 프로세스로 돌리기 위해).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod attention;
mod os_drop;
mod titlebar;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use nineterm_core::analysis::worker;
use nineterm_core::bridge::{Bridge, Core, Deps, Dialogs, Pick};
use nineterm_core::lang::{self, tr};
use nineterm_core::session::manager::OutputSink;
use nineterm_core::store::secrets::{WinVault, SERVICE};
use nineterm_core::trf;
use nineterm_core::util::b64;
use serde_json::{json, Value};
use tauri::ipc::Channel;
use tauri::webview::{NewWindowFeatures, NewWindowResponse, WebviewWindowBuilder};
use tauri::{Manager, RunEvent, State, WebviewUrl, WindowEvent};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SetWindowPlacement, SW_HIDE, SW_MAXIMIZE, SW_SHOWMINIMIZED, WINDOWPLACEMENT,
    WPF_RESTORETOMAXIMIZED,
};

/// 비교 창의 이름. 권한 목록(capabilities)에 없으므로 이 창에서는 코어를 부를 수 없다.
const COMPARE: &str = "compare";

type Screen = Arc<Mutex<Option<Channel<Value>>>>;

/// 코어에서 화면으로 보내는 통로. 내용은 base64로만 넘긴다.
#[derive(Clone)]
struct ScreenSink(Screen);

impl ScreenSink {
    fn send(&self, v: Value) {
        if let Some(c) = &*self.0.lock().unwrap()
            && let Err(e) = c.send(v)
        {
            log::warn!("screen send failed: {e}");
        }
    }
}

impl OutputSink for ScreenSink {
    fn send_output(&self, sid: &str, data: &[u8]) {
        self.send(json!([sid, b64(data)]));
    }
    fn send_event(&self, event: Value) {
        self.send(json!([b64(event.to_string().as_bytes())]));
    }
}

/// 파일·폴더 고르기 창(앱 창에 딸린 창으로 띄운다).
struct FileDialogs(tauri::AppHandle);

#[async_trait::async_trait(?Send)]
impl Dialogs for FileDialogs {
    async fn pick(&self, what: Pick) -> Option<String> {
        let mut d = rfd::AsyncFileDialog::new();
        if let Some(w) = self.0.get_webview_window("main") {
            d = d.set_parent(&w);
        }
        let picked = match what {
            Pick::Folder => d.pick_folder().await,
            Pick::AnyFile => d.pick_file().await,
            Pick::Markdown => {
                let d = d.add_filter(tr("마크다운 (*.md;*.txt)", "Markdown (*.md;*.txt)"), &["md", "txt"]).add_filter(tr("모든 파일 (*.*)", "All files (*.*)"), &["*"]);
                d.pick_file().await
            }
        };
        picked.map(|f| f.path().to_string_lossy().into_owned())
    }

    async fn save(&self, name: &str) -> Option<String> {
        let mut d = rfd::AsyncFileDialog::new().set_file_name(name);
        if let Some(w) = self.0.get_webview_window("main") {
            d = d.set_parent(&w);
        }
        d.save_file().await.map(|f| f.path().to_string_lossy().into_owned())
    }

    fn set_zoom(&self, percent: u32) {
        for w in ["main", COMPARE].iter().filter_map(|l| self.0.get_webview_window(l)) {
            if let Err(e) = w.set_zoom(f64::from(percent) / 100.0) {
                log::warn!("set zoom failed: {e}");
            }
        }
    }

    fn set_theme(&self, light: bool) {
        titlebar::set(light);
        for w in ["main", COMPARE].iter().filter_map(|l| self.0.get_webview_window(l)) {
            titlebar::apply(&w);
        }
    }

    fn attention(&self, title: &str, body: &str, toast: bool) {
        attention::request(&self.0, title.into(), body.into(), toast);
    }

    fn exit(&self) {
        if let Some(w) = self.0.get_webview_window("main")
            && let Err(e) = w.destroy()
        {
            log::warn!("close window failed: {e}");
        }
    }
}

/// 최대화하지 않았을 때의 창 자리(실제 픽셀, 바깥 테두리 기준). 앱을 닫을 때 저장하고 다음에 그대로 연다.
///
/// Windows가 보관하는 '복원할 자리'(`WINDOWPLACEMENT::rcNormalPosition`)를 그대로 읽고 쓴다.
/// 이동·크기 이벤트로 따라가면 최대화하는 순간의 이동 이벤트가 최대화 표시보다 먼저 와서
/// 최대화한 크기를 보통 크기로 잘못 기억한다.
#[derive(Clone, Copy, Default)]
struct Place {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

fn placement(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<WINDOWPLACEMENT> {
    // SAFETY: 살아 있는 창 핸들과 length를 채운 구조체를 넘긴다
    let mut wp: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    (unsafe { GetWindowPlacement(hwnd, &mut wp) } != 0).then_some(wp)
}

impl Place {
    /// 지금 창의 복원할 자리와, 최대화 상태인지(최소화했어도 복원하면 최대화될 창 포함).
    fn of(hwnd: windows_sys::Win32::Foundation::HWND) -> Option<(Self, bool)> {
        let wp = placement(hwnd)?;
        let r = wp.rcNormalPosition;
        let (w, h) = (u32::try_from(r.right - r.left).ok()?, u32::try_from(r.bottom - r.top).ok()?);
        let maximized = wp.showCmd == SW_MAXIMIZE as u32
            || (wp.showCmd == SW_SHOWMINIMIZED as u32 && wp.flags & WPF_RESTORETOMAXIMIZED != 0);
        Some((Place { x: r.left, y: r.top, w, h }, maximized))
    }

    fn load(v: &Value) -> Option<Self> {
        let n = |k: &str| v[k].as_i64().and_then(|n| i32::try_from(n).ok());
        let size = |k: &str| n(k).filter(|n| (200..=20_000).contains(n)).map(|n| n as u32);
        Some(Place { x: n("x")?, y: n("y")?, w: size("w")?, h: size("h")? })
    }

    /// 제목 표시줄을 잡을 수 있을 만큼 지금 있는 모니터 안에 보이는가(모니터를 뗐을 수 있다).
    fn visible(&self, monitors: &[(i32, i32, u32, u32)]) -> bool {
        monitors.iter().any(|&(mx, my, mw, mh)| {
            let (mx, my) = (i64::from(mx), i64::from(my));
            let (x, y) = (i64::from(self.x), i64::from(self.y));
            let across = (x + i64::from(self.w)).min(mx + i64::from(mw)) - x.max(mx);
            across >= 120 && y >= my - 10 && y + 40 <= my + i64::from(mh)
        })
    }
}

/// 저장한 자리에 창을 놓는다. 쓸 수 없는 값이면 기본 자리에 둔다.
fn restore_place(win: &tauri::WebviewWindow, saved: &Value) {
    if let Some(p) = Place::load(saved) {
        let monitors: Vec<_> = win
            .available_monitors()
            .unwrap_or_default()
            .iter()
            .map(|m| (m.position().x, m.position().y, m.size().width, m.size().height))
            .collect();
        if p.visible(&monitors)
            && let Ok(h) = win.hwnd()
            && let Some(mut wp) = placement(h.0 as _)
        {
            // 아직 숨긴 창이므로 숨긴 채로 복원할 자리만 정한다. 최대화하면 이 자리가 복원 크기가 된다
            wp.flags = 0;
            wp.showCmd = SW_HIDE as u32;
            wp.rcNormalPosition = RECT { left: p.x, top: p.y, right: p.x + p.w as i32, bottom: p.y + p.h as i32 };
            // SAFETY: 살아 있는 창 핸들과 GetWindowPlacement로 채운 구조체
            unsafe { SetWindowPlacement(h.0 as _, &wp) };
        }
    }
    if saved["maximized"] == true {
        let _ = win.maximize();
    }
}

#[tauri::command]
async fn api(core: State<'_, Arc<Core>>, method: String, args: Vec<Value>) -> Result<Value, ()> {
    Ok(core.call(&method, args).await)
}

#[tauri::command]
fn attach(screen: State<'_, Screen>, channel: Channel<Value>) {
    *screen.lock().unwrap() = Some(channel);
}

/// 비교 창을 보이거나 닫는다. 메인 화면만 부를 수 있다.
#[tauri::command]
async fn compare_window(app: tauri::AppHandle, action: String) {
    let Some(w) = app.get_webview_window(COMPARE) else { return };
    let done = match action.as_str() {
        "show" => w.unminimize().and_then(|()| w.show()).and_then(|()| w.set_focus()),
        "close" => w.destroy(),
        _ => Ok(()),
    };
    if let Err(e) = done {
        log::warn!("compare window failed: {e}");
    }
}

/// 실행 파일에 묶인 화면의 주소인가.
fn own_page(url: &tauri::Url) -> bool {
    url.scheme() == "tauri" || (url.scheme() == "http" && url.host_str() == Some("tauri.localhost"))
}

/// 화면이 새 창을 열려고 할 때: 비교 창 하나만 허용한다. 메인 화면(app.js)이 그 문서를 직접 그린다.
fn open_compare(app: &tauri::AppHandle, url: &tauri::Url, features: NewWindowFeatures) -> NewWindowResponse<tauri::Wry> {
    if !own_page(url) || url.path() != "/compare.html" || app.get_webview_window(COMPARE).is_some() {
        log::warn!("blocked a new window");
        return NewWindowResponse::Deny;
    }
    let debug = std::env::var("NINETERM_DEBUG").is_ok_and(|v| v == "1");
    let blank = tauri::Url::parse("about:blank").expect("고정된 주소");
    let built = WebviewWindowBuilder::new(app, COMPARE, WebviewUrl::External(blank))
        .window_features(features)
        .visible(false)     // 내용을 그린 뒤 화면이 보이게 한다
        .title("NineTerm")
        .min_inner_size(640.0, 400.0)
        .incognito(true)
        .devtools(debug)
        .browser_accelerator_keys(debug)
        .general_autofill_enabled(false)
        .on_navigation(|url| url.as_str() == "about:blank" || (own_page(url) && url.path() == "/compare.html"))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_document_title_changed(|w, title| {
            let _ = w.set_title(&title);
        })
        .build();
    let win = match built {
        Ok(w) => w,
        Err(e) => {
            log::error!("compare window failed: {e}");
            return NewWindowResponse::Deny;
        }
    };
    if let Some(z) = tauri::async_runtime::block_on(app.state::<Arc<Core>>().host_call("get_ui_prefs", vec![]))["zoom"].as_u64() {
        let _ = win.set_zoom(z as f64 / 100.0);
    }
    titlebar::apply(&win);
    // 저장하지 않은 표시가 있을 수 있으므로 메인 화면이 확인한 뒤 닫는다
    let sink = ScreenSink(app.state::<Screen>().inner().clone());
    win.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            sink.send_event(json!({"type": "compareClose"}));
        }
    });
    NewWindowResponse::Create { window: win }
}

/// 표준 오류에 남기는 간단한 로그. 라이브러리의 자세한 로그(비밀이 섞일 수 있음)는 남기지 않는다.
struct Stderr;

impl log::Log for Stderr {
    fn enabled(&self, m: &log::Metadata) -> bool {
        let own = m.target().to_ascii_lowercase().starts_with("nineterm");
        m.level() <= if own { log::Level::Info } else { log::Level::Error }
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "{} {}: {}", r.level(), r.target(), r.args());
        }
    }
    fn flush(&self) {}
}

/// 사용자 데이터 폴더. NINETERM_HOME으로 바꿀 수 있다(테스트용).
fn data_dir() -> PathBuf {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    var("NINETERM_HOME")
        .unwrap_or_else(|| var("APPDATA").or_else(|| var("USERPROFILE")).unwrap_or_else(|| ".".into()).join("nineTerm"))
}

/// 자격 증명 관리자의 서비스 이름. 테스트에서는 실제 항목과 섞이지 않게 바꾼다.
fn keyring_service() -> String {
    std::env::var("NINETERM_KEYRING_SERVICE").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| SERVICE.into())
}

fn setup(app: &tauri::AppHandle, home: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let screen = Screen::default();
    let (sink, handle, home) = (screen.clone(), app.clone(), home.to_path_buf());
    let core = Core::start(move || {
        let vault = Rc::new(WinVault::new(&keyring_service()));
        Bridge::new(Deps::new(&home, vault, Rc::new(ScreenSink(sink)), Rc::new(FileDialogs(handle))))
            .inspect(|b| {
                b.init_language();
                b.prune_audit();
            })
    })?;
    let core = Arc::new(core);
    let drops = ScreenSink(screen.clone());
    app.manage(screen);
    app.manage(core.clone());
    // 창을 그리기 전에 필요한 설정: 테마(첫 화면이 깜빡이지 않게), 배율, 창 자리
    let ask = |method| tauri::async_runtime::block_on(core.host_call(method, vec![]));
    let prefs = ask("get_ui_prefs");
    let keep_place = prefs["saveWindow"] != 0;
    let place = if keep_place { ask("host_get_window") } else { Value::Null };
    let theme = prefs["theme"].as_str().unwrap_or("dark");

    let debug = std::env::var("NINETERM_DEBUG").is_ok_and(|v| v == "1");
    let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .initialization_script(format!("window.__ntTheme = {}; window.__ntLang = {};", json!(theme), json!(lang::code())))
        .visible(false)
        .title("NineTerm")
        .inner_size(1200.0, 780.0)
        .min_inner_size(640.0, 400.0)
        .incognito(true)
        .devtools(debug)
        .browser_accelerator_keys(debug)
        .general_autofill_enabled(false)
        // 끌어다 놓기는 화면(파일 탭)이 직접 처리한다. 켜 두면 HTML 끌어다 놓기가 동작하지 않는다
        .disable_drag_drop_handler()
        .enable_clipboard_access()
        .on_navigation(|url| {
            let ok = own_page(url);
            if !ok {
                log::warn!("blocked navigation to another origin");
            }
            ok
        })
        .on_new_window({
            let app = app.clone();
            move |url, features| open_compare(&app, &url, features)
        })
        .on_download(|_, _| false)
        .build()?;
    if let Some(z) = prefs["zoom"].as_u64() {
        win.set_zoom(z as f64 / 100.0)?;
    }
    restore_place(&win, &place);
    if theme != "system" {
        titlebar::set(theme == "light");
        titlebar::apply(&win);
    }
    os_drop::install(&win, move |v| drops.send_event(v));
    win.show()?;
    attention::install(&win);
    remember_place(&win, core);
    Ok(())
}

/// 닫을 때 창의 복원할 자리와 최대화 여부를 한 번 저장한다.
fn remember_place(win: &tauri::WebviewWindow, core: Arc<Core>) {
    let w = win.as_ref().window();
    win.on_window_event(move |event| {
        if matches!(event, WindowEvent::Focused(true) | WindowEvent::Destroyed) {
            attention::clear(&w);
        }
        // 메인 창이 없어지면 비교 창도 없앤다(남으면 앱이 끝나지 않는다)
        if let WindowEvent::Destroyed = event
            && let Some(c) = w.app_handle().get_webview_window(COMPARE)
        {
            let _ = c.destroy();
        }
        if let WindowEvent::CloseRequested { api, .. } = event {
            // 올리지 않은 AI 파일은 앱을 끝내면 지워지므로 화면의 확인 창에서 먼저 묻는다
            if tauri::async_runtime::block_on(core.host_call("host_ask_exit", vec![])) == true {
                api.prevent_close();
            } else if w.app_handle().get_webview_window(COMPARE).is_some() {
                // 비교 창에 저장하지 않은 표시가 있으면 먼저 묻고, 닫아도 되면 화면이 앱을 끝낸다
                api.prevent_close();
                ScreenSink(w.app_handle().state::<Screen>().inner().clone()).send_event(json!({"type": "compareClose", "exit": true}));
            }
            let Some((p, maximized)) = w.hwnd().ok().and_then(|h| Place::of(h.0 as _)) else { return };
            let v = json!({"x": p.x, "y": p.y, "w": p.w, "h": p.h, "maximized": maximized});
            tauri::async_runtime::block_on(core.host_call("host_save_window", vec![v]));
        }
    });
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(worker::WORKER_ARG) {
        return worker::child_main();
    }
    static LOG: Stderr = Stderr;
    let _ = log::set_logger(&LOG);
    log::set_max_level(log::LevelFilter::Info);

    // 설정을 읽기 전에 생긴 오류도 Windows 언어로 알린다
    lang::init("system");
    let home = data_dir();
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![api, attach, compare_window])
        .build(tauri::generate_context!())
        .map_err(|e| e.to_string())
        .and_then(|app| setup(app.handle(), &home).map(|_| app).map_err(|e| e.to_string()));
    match app {
        Ok(app) => app.run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<Arc<Core>>().stop();
            }
        }),
        Err(e) => {
            log::error!("start failed: {e}");
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("NineTerm")
                .set_description(trf!("앱을 시작하지 못했습니다.\n\n데이터 폴더: {}\n{e}", "Could not start the app.\n\nData folder: {}\n{e}", home.display()))
                .show();
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_place_must_be_on_a_monitor() {
        let one = [(0, 0, 1920, 1080)];
        let at = |x, y| Place { x, y, w: 1200, h: 780 };
        assert!(at(100, 100).visible(&one) && at(-8, -8).visible(&one) && at(1700, 900).visible(&one));
        // 떼어 낸 모니터, 화면 위쪽이나 아래쪽 밖
        assert!(!at(2500, 100).visible(&one) && !at(100, -400).visible(&one) && !at(100, 1070).visible(&one));
        assert!(at(-1500, 100).visible(&[(-1920, 0, 1920, 1080), (0, 0, 1920, 1080)]));
        assert!(!at(0, 0).visible(&[]));
    }

    #[test]
    fn damaged_place_is_ignored() {
        assert!(Place::load(&json!({"x": 1, "y": 2, "w": 800, "h": 600})).is_some());
        for bad in [Value::Null, json!({"x": 1, "y": 2, "w": 5, "h": 600}), json!({"x": "1", "y": 2, "w": 800, "h": 600}),
                    json!({"x": 1i64 << 40, "y": 2, "w": 800, "h": 600})] {
            assert!(Place::load(&bad).is_none());
        }
    }
}
