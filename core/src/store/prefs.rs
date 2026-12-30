//! 화면 설정의 이름, 저장 키, 허용 값. 비밀 정보는 없다.
//!
//! 화면에서 온 값은 여기의 목록과 범위를 벗어나면 저장하지 않는다. 저장된 값이 손상됐으면 null을 돌려주어
//! 화면이 기본값을 쓰게 한다. 기본값은 화면(app.js의 PREF_DEFAULTS)에 둔다.

use serde_json::{json, Map, Value};

use crate::util::clen;

pub enum Kind {
    Int(i64, i64),
    /// 정해진 숫자 중 하나
    IntOf(&'static [i64]),
    OneOf(&'static [&'static str]),
    /// 짧은 글(글자 수 상한). 비울 수 있다
    Text(usize),
    /// 글꼴 이름. 비우면 기본 글꼴
    Font,
    /// 색 구성표 번호(내장 또는 사용자 정의)
    SchemeId,
    /// 사용자 정의 색 구성표 목록
    Schemes,
    /// 자주 쓰는 명령 목록
    Snippets,
    /// 단축키 {동작: "Ctrl+Shift+F"}. 빈 글자는 쓰지 않음
    Keys,
    /// 이름 목록(접어 둔 폴더)
    Names,
}
use Kind::*;

const ON_OFF: Kind = Int(0, 1);
const COL_WIDTH: Kind = Int(36, 1200);
const NAME_WIDTH: Kind = Int(0, 1200);
pub const ZOOMS: [i64; 5] = [90, 100, 110, 125, 150];
const SORTS: &[&str] =
    &["name:asc", "name:desc", "size:asc", "size:desc", "time:asc", "time:desc", "mode:asc", "mode:desc",
      "owner:asc", "owner:desc"];

/// (화면에서 쓰는 이름, 저장 키, 허용 값). autoNoticeOff=1이면 자동 승인을 켤 때 위험 안내 창을 띄우지 않는다
/// (안내 창만 생략한다. 자동 승인 자체는 저장하지 않으며 접속할 때마다 꺼진 상태로 시작한다).
pub const PREFS: &[(&str, &str, Kind)] = &[
    ("aiWidth", "ui.ai_width", Int(200, 4000)),
    ("fontSize", "ui.font_size", Int(8, 32)),
    // 일반. 화면 언어는 앱을 다시 시작할 때, AI 답변 언어는 다음 요청부터 적용한다(lang.rs)
    ("lang", "ui.lang", OneOf(&["system", "ko", "en"])),
    ("aiLang", "ui.ai_lang", OneOf(&["app", "ko", "en", "ja", "zh"])),
    ("dateFormat", "ui.date_format", OneOf(&["iso", "us", "eu"])),
    // 알림: 앱 창이 뒤에 있을 때 off(없음), flash(작업 표시줄), toast(작업 표시줄과 Windows 알림)
    ("notify", "ui.notify", OneOf(&["off", "flash", "toast"])),
    ("notifyDone", "ui.notify_done", ON_OFF),
    // 기록 보관. 감사 기록의 0은 계속 보관(일)
    ("chatKeep", "ui.chat_keep", IntOf(&[20, 50, 100, 200, 500, 1000])),
    ("auditKeep", "ui.audit_keep", IntOf(&[0, 30, 90, 180, 365])),
    // 새 접속 기본값
    ("newPort", "ui.new_port", Int(1, 65_535)),
    ("newUser", "ui.new_user", Text(255)),
    ("newEncoding", "ui.new_encoding", OneOf(&crate::session::encoding::Charset::NAMES)),
    ("autoNoticeOff", "ui.auto_notice_off", ON_OFF),
    // 접속
    ("keepAlive", "ui.keep_alive", IntOf(&[0, 15, 30, 60, 120, 300])), // 초. 0은 보내지 않음
    ("groupsClosed", "ui.groups_closed", Names),
    ("snippets", "ui.snippets", Snippets),
    ("keys", "ui.keys", Keys),
    ("logTime", "ui.log_time", ON_OFF),
    // 터미널
    ("hlOn", "ui.hl_on", ON_OFF),
    ("hlWords", "ui.hl_words", Text(500)),
    ("termFont", "ui.term_font", Font),
    ("termFontKo", "ui.term_font_ko", Font),
    ("lineHeight", "ui.line_height", Int(100, 200)), // %
    ("letterSpacing", "ui.letter_spacing", Int(0, 4)),
    ("fontWeight", "ui.font_weight", Int(100, 900)),
    ("fontWeightBold", "ui.font_weight_bold", Int(100, 900)),
    ("boldBright", "ui.bold_bright", ON_OFF),
    ("cursorStyle", "ui.cursor_style", OneOf(&["block", "underline", "bar"])),
    ("cursorInactive", "ui.cursor_inactive", OneOf(&["outline", "block", "bar", "underline", "none"])),
    ("cursorBlink", "ui.cursor_blink", ON_OFF),
    ("scrollback", "ui.scrollback", Int(1000, 100_000)),
    ("scrollSpeed", "ui.scroll_speed", Int(1, 10)),
    ("padding", "ui.padding", Int(0, 20)),
    ("copyOnSelect", "ui.copy_on_select", ON_OFF),
    ("rightClick", "ui.right_click", OneOf(&["menu", "paste"])),
    ("pasteConfirm", "ui.paste_confirm", ON_OFF),
    ("bell", "ui.bell", OneOf(&["none", "flash", "tab"])),
    // 색
    ("theme", "ui.theme", OneOf(&["dark", "light", "system"])),
    ("scheme", "ui.scheme", SchemeId),
    ("schemes", "ui.schemes", Schemes),
    ("minContrast", "ui.min_contrast", Int(10, 70)), // 10배 값
    // 화면
    ("zoom", "ui.zoom", IntOf(&ZOOMS)),
    ("uiFont", "ui.ui_font", Font),
    ("codeFollow", "ui.code_follow", ON_OFF),
    ("aiScale", "ui.ai_scale", Int(80, 200)), // %
    ("propFontSize", "ui.prop_font_size", Int(11, 28)),
    ("progressOpen", "ui.progress_open", ON_OFF),
    ("sidebarWidth", "ui.sidebar_width", Int(180, 800)),
    ("sidebarAutoHide", "ui.sidebar_auto_hide", ON_OFF),
    ("aiStart", "ui.ai_start", ON_OFF),
    ("saveWindow", "ui.save_window", ON_OFF),
    ("confirmClose", "ui.confirm_close", ON_OFF),
    // 파일 탭
    ("fvHidden", "ui.fv_hidden", ON_OFF),
    ("fvFollow", "ui.fv_follow", ON_OFF),
    ("fvTime", "ui.fv_time", ON_OFF),
    ("fvMode", "ui.fv_mode", ON_OFF),
    ("fvOwner", "ui.fv_owner", ON_OFF),
    ("viewWrap", "ui.view_wrap", ON_OFF),
    ("viewColor", "ui.view_color", ON_OFF),
    ("fvDense", "ui.fv_dense", ON_OFF),
    ("fvBytes", "ui.fv_bytes", ON_OFF),
    ("sortLocal", "ui.fv_sort_local", OneOf(SORTS)),
    ("sortRemote", "ui.fv_sort_remote", OneOf(SORTS)),
    // 비교 창. cmpWs: 공백 0 구분, 1 개수 무시, 2 모두 무시. cmpSkip은 무시할 글자(정규식)
    ("cmpWs", "ui.cmp_ws", Int(0, 2)),
    ("cmpCase", "ui.cmp_case", ON_OFF),
    ("cmpBlank", "ui.cmp_blank", ON_OFF),
    ("cmpSkip", "ui.cmp_skip", Text(500)),
    ("cmpExclude", "ui.cmp_exclude", Text(500)),
    ("cmpQuick", "ui.cmp_quick", ON_OFF),
    ("cmpAllFiles", "ui.cmp_all_files", ON_OFF),
    ("cmpSort", "ui.cmp_sort", OneOf(&["name", "status", "size", "time"])),
    ("cmpTree", "ui.cmp_tree", ON_OFF),
    ("cmpAllLines", "ui.cmp_all_lines", ON_OFF),
    ("cmpContext", "ui.cmp_context", IntOf(&[0, 1, 3, 5, 10, 25])),
    ("cmpWrap", "ui.cmp_wrap", ON_OFF),
    ("cmpColor", "ui.cmp_color", ON_OFF),
    ("cmpSpace", "ui.cmp_space", ON_OFF),
    ("cmpDetail", "ui.cmp_detail", ON_OFF),
    ("cmpFiles", "ui.cmp_files", Int(180, 1200)),
    ("cmpLeft", "ui.cmp_left", Int(15, 85)), // %
    // 열 너비(px). 이름 열의 0은 남는 폭을 채운다는 뜻
    ("colLocalName", "ui.fv_col_local_name", NAME_WIDTH),
    ("colLocalSize", "ui.fv_col_local_size", COL_WIDTH),
    ("colLocalTime", "ui.fv_col_local_time", COL_WIDTH),
    ("colRemoteName", "ui.fv_col_remote_name", NAME_WIDTH),
    ("colRemoteSize", "ui.fv_col_remote_size", COL_WIDTH),
    ("colRemoteTime", "ui.fv_col_remote_time", COL_WIDTH),
    ("colRemoteMode", "ui.fv_col_remote_mode", COL_WIDTH),
    ("colRemoteOwner", "ui.fv_col_remote_owner", COL_WIDTH),
    ("queueHeight", "ui.fv_queue_height", Int(15, 70)), // %
    ("fvLeft", "ui.fv_left", Int(15, 85)), // %, 파일 탭의 내 PC 칸 너비
];

/// 접속 하나에만 적용하는 화면 설정. 없는 항목은 전체 설정을 따른다.
const CONN: &[(&str, Kind)] = &[
    ("fontSize", Int(8, 32)),
    ("termFont", Font),
    ("termFontKo", Font),
    ("scheme", SchemeId),
    ("envColor", OneOf(&["red", "orange", "green", "blue", "purple"])),
];

pub fn conn_key(id: i64) -> String {
    format!("ui.conn.{id}")
}

/// AI 승인 방식. 자동 승인(Auto)을 켜 둔 접속에만 "1"이 있고, 접속을 지우거나 가리키는 서버를 바꾸면 지운다.
pub fn auto_key(id: i64) -> String {
    format!("ui.auto.{id}")
}

/// 파일 탭 서버 칸에서 최근에 연 폴더. 접속마다 따로 두고 접속을 지울 때 함께 지운다.
pub fn remote_history_key(id: i64) -> String {
    format!("ui.remote_history.{id}")
}

/// Windows Terminal의 색 구성표와 같은 이름을 쓴다.
const COLORS: [&str; 20] = [
    "background", "foreground", "cursorColor", "selectionBackground", "black", "red", "green", "yellow", "blue",
    "purple", "cyan", "white", "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue",
    "brightPurple", "brightCyan", "brightWhite",
];
const MAX_SCHEMES: usize = 30;

/// 화면에 그대로 보이는 짧은 이름: 제어 문자와 보이지 않는 문자를 막는다.
fn plain(s: &str, max: usize) -> bool {
    use unicode_general_category::{get_general_category, GeneralCategory as G};
    !s.trim().is_empty()
        && clen(s) <= max
        && !s.chars().any(|c| {
            matches!(
                get_general_category(c),
                G::Control | G::Format | G::LineSeparator | G::ParagraphSeparator | G::Surrogate | G::PrivateUse
            )
        })
}

/// CSS 글꼴 목록에 따옴표로 묶어 넣으므로 목록이나 따옴표를 벗어나는 글자를 막는다.
fn font(s: &str) -> bool {
    s.is_empty() || (plain(s, 64) && !s.contains(['"', '\'', '\\', ',', ';', '{', '}', '<', '>', '(', ')']))
}

fn scheme_id(s: &str) -> bool {
    (1..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn schemes(v: &Value) -> Option<Value> {
    let list = v.as_array().filter(|l| l.len() <= MAX_SCHEMES)?;
    let mut out: Vec<Value> = Vec::new();
    for s in list {
        let id = s["id"].as_str().filter(|x| scheme_id(x) && x.starts_with("my-"))?;
        let name = s["name"].as_str().filter(|x| plain(x, 40))?;
        if out.iter().any(|o| o["id"] == id) {
            return None;
        }
        let mut colors = Map::new();
        for k in COLORS {
            colors.insert(k.into(), s["colors"][k].as_str().filter(|c| color(c))?.to_lowercase().into());
        }
        out.push(json!({"id": id, "name": name.trim(), "colors": colors}));
    }
    Some(Value::Array(out))
}

/// 자주 쓰는 명령. 여러 줄은 되지만 그 밖의 제어 문자와 보이지 않는 문자는 막는다.
fn snippets(v: &Value) -> Option<Value> {
    let list = v.as_array().filter(|l| l.len() <= 100)?;
    let mut out = Vec::new();
    for s in list {
        let name = s["name"].as_str().filter(|x| plain(x, 40))?.trim();
        let text = s["text"].as_str().filter(|t| plain(&t.replace(['\n', '\t'], " "), 2000))?;
        out.push(json!({"name": name, "text": text, "enter": s["enter"] == true}));
    }
    Some(Value::Array(out))
}

pub const SHORTCUTS: [&str; 9] = ["find", "newConn", "closeTab", "dupTab", "reconnect", "quick", "snippets", "split", "nextPane"];

/// 터미널에서 쓰는 키를 가리지 않게, Ctrl+Shift나 Alt가 든 조합과 기능 키만 받는다.
fn combo(s: &str) -> bool {
    let mut parts: Vec<&str> = s.split('+').collect();
    let key = parts.pop().unwrap_or("");
    let f = key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n));
    let one = key.len() == 1 && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    let order: Vec<&str> = ["Ctrl", "Alt", "Shift"].into_iter().filter(|m| parts.contains(m)).collect();
    order == parts && (f && !parts.is_empty() || one && parts.contains(&"Ctrl") && parts.len() >= 2)
}

fn shortcuts(v: &Value) -> Option<Value> {
    let map = v.as_object()?;
    map.iter()
        .all(|(k, v)| SHORTCUTS.contains(&k.as_str()) && v.as_str().is_some_and(|s| s.is_empty() || combo(s)))
        .then(|| v.clone())
}

fn names(v: &Value) -> Option<Value> {
    let l = v.as_array().filter(|l| l.len() <= 500)?;
    l.iter().all(|s| s.as_str().is_some_and(|s| s.is_empty() || plain(s, 40))).then(|| v.clone())
}

impl Kind {
    /// 허용하는 값이면 정리해서 돌려준다.
    pub fn check(&self, v: &Value) -> Option<Value> {
        let text = |ok: &dyn Fn(&str) -> bool| v.as_str().filter(|s| ok(s)).map(|s| json!(s));
        match self {
            Int(lo, hi) => v.as_i64().filter(|n| (lo..=hi).contains(&n)).map(|n| json!(n)),
            IntOf(all) => v.as_i64().filter(|n| all.contains(n)).map(|n| json!(n)),
            OneOf(all) => text(&|s| all.contains(&s)),
            Text(max) => text(&|s| s.is_empty() || plain(s, *max)),
            Font => text(&font),
            SchemeId => text(&scheme_id),
            Schemes => schemes(v),
            Snippets => snippets(v),
            Keys => shortcuts(v),
            Names => names(v),
        }
    }

    /// DB에 저장하는 글자. 숫자와 글자는 그대로, 목록은 JSON.
    fn stored(v: Value) -> String {
        match v {
            Value::String(s) => s,
            v => v.to_string(),
        }
    }

    pub fn parse(&self, raw: &str) -> Value {
        let v = match self {
            Int(..) | IntOf(_) => raw.parse::<i64>().ok().map(Value::from),
            Schemes | Snippets | Keys | Names => serde_json::from_str(raw).ok(),
            _ => Some(json!(raw)),
        };
        v.and_then(|v| self.check(&v)).unwrap_or(Value::Null)
    }
}

/// 저장된 설정 하나를 정수로 읽는다. 없거나 손상됐으면 None.
pub fn read_int(settings: &std::collections::HashMap<String, String>, name: &str) -> Option<i64> {
    let (_, key, kind) = PREFS.iter().find(|p| p.0 == name)?;
    kind.parse(settings.get(*key)?).as_i64()
}

/// 저장할 (키, 값) 목록. 모르는 이름이나 허용하지 않는 값이 하나라도 있으면 None.
pub fn to_store(data: &Value) -> Option<Vec<(&'static str, String)>> {
    let data = data.as_object().filter(|o| !o.is_empty())?;
    data.iter()
        .map(|(name, v)| {
            let (_, key, kind) = PREFS.iter().find(|p| p.0 == name)?;
            Some((*key, Kind::stored(kind.check(v)?)))
        })
        .collect()
}

/// 접속별 화면 설정을 검사한다. 비운 항목은 뺀다. 구분 색은 이름표 글자가 있을 때만 둔다(색만으로 구분하지 않게).
pub fn check_conn(data: &Value) -> Option<Map<String, Value>> {
    let mut out = Map::new();
    for (name, v) in data.as_object()? {
        if v.is_null() || v == "" {
            continue;
        }
        let v = match CONN.iter().find(|c| c.0 == name) {
            Some((_, kind)) => kind.check(v)?,
            None if name == "envLabel" => json!(v.as_str().filter(|s| plain(s, 10))?.trim()),
            None => return None,
        };
        out.insert(name.clone(), v);
    }
    if !out.contains_key("envLabel") {
        out.remove("envColor");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scheme(id: &str) -> Value {
        let colors: Map<String, Value> = COLORS.iter().map(|k| (k.to_string(), json!("#A0b1C2"))).collect();
        json!({"id": id, "name": "내 색", "colors": colors})
    }

    #[test]
    fn names_and_keys_are_unique() {
        for (i, a) in PREFS.iter().enumerate() {
            assert!(PREFS[i + 1..].iter().all(|b| a.0 != b.0 && a.1 != b.1), "{}", a.0);
            assert!(!a.1.starts_with("ui.conn."));
        }
    }

    #[test]
    fn values_out_of_range_or_unknown_are_refused() {
        for bad in [
            json!({"scrollback": 999}), json!({"scrollback": 100_001}), json!({"zoom": 120}), json!({"auditKeep": 1}), json!({"chatKeep": 0}), json!({"newPort": 0}), json!({"newUser": "a\nb"}), json!({"zoom": "125"}),
            json!({"theme": "neon"}), json!({"cursorStyle": 1}), json!({"bell": true}), json!({"nope": 1}),
            json!({"termFont": "A\"; } body { x"}), json!({"termFont": "A, B"}), json!({"termFont": "A\nB"}),
            json!({"uiFont": "가".repeat(65)}), json!({"uiFont": "A\u{202e}B"}), json!({"scheme": "../x"}),
            json!({"scheme": ""}), json!({"colLocalSize": 0}), json!({"colRemoteName": 1201}), json!({"sortLocal": "name"}), json!({"zoom": 125, "theme": "x"}), json!({}), json!([]),
        ] {
            assert!(to_store(&bad).is_none(), "{bad}");
        }
        let ok = to_store(&json!({"zoom": 125, "termFont": "맑은 고딕", "uiFont": "", "theme": "light"})).unwrap();
        assert!(ok.contains(&("ui.zoom", "125".into())) && ok.contains(&("ui.term_font", "맑은 고딕".into())));
    }

    #[test]
    fn lists_are_checked() {
        let ok = json!([{"name": " 디스크 ", "text": "df -h\nfree -m", "enter": true, "x": 1}]);
        assert_eq!(Snippets.check(&ok).unwrap(), json!([{"name": "디스크", "text": "df -h\nfree -m", "enter": true}]));
        for bad in [json!([{"name": "a", "text": "x\u{1b}[A"}]), json!([{"name": "a", "text": "a\u{202e}b"}]), json!([{"name": "", "text": "x"}]), json!([{"name": "a", "text": ""}])] {
            assert!(Snippets.check(&bad).is_none(), "{bad}");
        }
        assert!(Keys.check(&json!({"find": "Ctrl+Shift+F", "newConn": "", "split": "Alt+F2"})).is_some());
        for bad in ["Ctrl+C", "F", "Shift+A", "Alt+A", "Ctrl+Shift+Enter", "Shift+Ctrl+A", "F5", "Ctrl+Shift+f"] {
            assert!(Keys.check(&json!({"find": bad})).is_none(), "{bad}");
        }
        assert!(Keys.check(&json!({"approve": "Ctrl+Shift+A"})).is_none(), "승인에는 단축키를 둘 수 없다");
        assert!(Names.check(&json!(["운영", ""])).is_some() && Names.check(&json!(["a\nb"])).is_none());
    }

    #[test]
    fn damaged_stored_values_become_null() {
        assert_eq!(Int(8, 32).parse("abc"), Value::Null);
        assert_eq!(Int(8, 32).parse("99"), Value::Null);
        assert_eq!(OneOf(&["a"]).parse("b"), Value::Null);
        assert_eq!(Schemes.parse("{broken"), Value::Null);
        assert_eq!(Font.parse("x\";y"), Value::Null);
        assert_eq!(Int(8, 32).parse("16"), 16);
    }

    #[test]
    fn schemes_are_checked_and_normalized() {
        let s = Schemes.check(&json!([scheme("my-1")])).unwrap();
        assert_eq!(s[0]["colors"]["red"], "#a0b1c2");
        assert_eq!(Schemes.parse(&s.to_string()), s);
        let (mut no_color, mut bad_color, mut no_name) = (scheme("my-1"), scheme("my-1"), scheme("my-1"));
        no_color["colors"].as_object_mut().unwrap().remove("cyan");
        bad_color["colors"]["red"] = json!("red;}");
        no_name["name"] = json!(" ");
        for bad in [json!([no_color]), json!([bad_color]), json!([no_name]), json!([scheme("classic")]),
                    json!([scheme("my-1"), scheme("my-1")]), json!(vec![scheme("my-1"); 31]), json!("x")] {
            assert!(Schemes.check(&bad).is_none());
        }
    }

    #[test]
    fn connection_settings_need_a_label_for_color() {
        let r = check_conn(&json!({"fontSize": 18, "termFont": "", "scheme": null, "envColor": "red"})).unwrap();
        assert_eq!(Value::Object(r), json!({"fontSize": 18}));
        let r = check_conn(&json!({"envLabel": " 운영 ", "envColor": "red"})).unwrap();
        assert_eq!(Value::Object(r), json!({"envLabel": "운영", "envColor": "red"}));
        for bad in [json!({"fontSize": 99}), json!({"x": 1}), json!({"envLabel": "가".repeat(11)}),
                    json!({"envLabel": "a\u{200b}b"}), json!({"envColor": "pink", "envLabel": "a"}), json!(null)] {
            assert!(check_conn(&bad).is_none(), "{bad}");
        }
    }
}
