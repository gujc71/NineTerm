//! 화면 언어와 AI 답변 언어.
//!
//! - 코어의 문구는 `tr("한국어", "English")`, 값이 끼는 문구는 `trf!("{n}개", "{n} item(s)")`로 두 언어를 나란히 적는다.
//!   자리 표시자가 맞는지는 컴파일할 때 확인된다. 화면(web/)의 문구는 `web/i18n/en.js`에 있다.
//! - 화면 언어는 앱을 시작할 때 한 번 정한다(이미 그린 화면과 문구가 섞이지 않게). AI 답변 언어는 다음 요청부터 바뀐다.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ko,
    En,
}

/// AI 답변 언어로 고를 수 있는 값과, 프롬프트에 적는 이름.
const AI_LANGS: [(&str, &str); 4] = [("ko", "Korean"), ("en", "English"), ("ja", "Japanese"), ("zh", "Simplified Chinese")];

static ENGLISH: AtomicU8 = AtomicU8::new(0);
/// 0이면 화면 언어와 같게, 아니면 AI_LANGS의 차례 + 1
static AI: AtomicU8 = AtomicU8::new(0);

#[cfg(test)]
thread_local! {
    /// 테스트는 동시에 돌기 때문에 그 스레드에서만 언어를 바꾼다
    static TEST_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

pub fn current() -> Lang {
    #[cfg(test)]
    if let Some(l) = TEST_LANG.get() {
        return l;
    }
    if ENGLISH.load(Relaxed) == 1 { Lang::En } else { Lang::Ko }
}

/// 화면에 넘기는 값("ko", "en").
pub fn code() -> &'static str {
    tr("ko", "en")
}

/// 저장된 설정("system", "ko", "en")으로 화면 언어를 정한다. 앱을 시작할 때만 부른다.
pub fn init(pref: &str) {
    let en = match pref {
        "ko" => false,
        "en" => true,
        _ => !windows_is_korean(),
    };
    ENGLISH.store(en as u8, Relaxed);
}

/// Windows의 표시 언어가 한국어인가(기본 언어 번호 0x12).
fn windows_is_korean() -> bool {
    // SAFETY: 인자가 없고 값만 돌려주는 호출
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    id & 0x3ff == 0x12
}

/// 저장된 설정("app" 또는 언어)으로 AI 답변 언어를 정한다.
pub fn set_ai(pref: &str) {
    let i = AI_LANGS.iter().position(|(c, _)| *c == pref).map_or(0, |i| i + 1);
    AI.store(i as u8, Relaxed);
}

/// 프롬프트에 적는 AI 답변 언어 이름.
pub fn ai_name() -> &'static str {
    match AI.load(Relaxed) {
        0 => tr("Korean", "English"),
        i => AI_LANGS[i as usize - 1].1,
    }
}

pub fn tr(ko: &'static str, en: &'static str) -> &'static str {
    match current() {
        Lang::Ko => ko,
        Lang::En => en,
    }
}

/// `format!`과 같지만 한국어와 영어 형식을 차례로 받는다.
#[macro_export]
macro_rules! trf {
    ($ko:literal, $en:literal $($args:tt)*) => {
        match $crate::lang::current() {
            $crate::lang::Lang::Ko => format!($ko $($args)*),
            $crate::lang::Lang::En => format!($en $($args)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_language() {
        let (n, name) = (3, "a.log");
        assert_eq!((tr("저장", "Save"), code(), ai_name()), ("저장", "ko", "Korean"));
        assert_eq!(trf!("{name} {}개", "{} of {name}", n), "a.log 3개");
        TEST_LANG.set(Some(Lang::En));
        assert_eq!((tr("저장", "Save"), code(), ai_name()), ("Save", "en", "English"));
        assert_eq!(trf!("{name} {}개", "{} of {name}", n), "3 of a.log");
    }

    #[test]
    fn prompts_name_the_answer_language() {
        use crate::ai::tools::{tools_for, Allow};
        let all = tools_for(Allow { files: true, transfer: true, aggregate_only: false, skills: true });
        let text = all.iter().map(|t| format!("{} {}", t.description, t.schema)).collect::<String>();
        assert!(text.contains("in Korean") && !text.contains("{ai_lang}"));
        assert!(include_str!("ai/prompts/system.txt").contains("{ai_lang}"));
    }

    /// 승인 거부를 알아보는 코드는 이유 문구의 앞부분을 본다. 두 언어에서 모두 맞아야 한다.
    #[test]
    fn rejection_reasons_share_a_prefix() {
        for l in [Lang::Ko, Lang::En] {
            TEST_LANG.set(Some(l));
            assert!(crate::ai::agent::is_rejection(&trf!("사용자가 거부: {}", "Rejected by the user: {}", "x")));
            assert!(crate::ai::agent::is_rejection(tr("사용자가 Esc로 거부", "Rejected by the user with Esc")));
            assert!(!crate::ai::agent::is_rejection(tr("사용자 입력", "user input")));
        }
    }
}
