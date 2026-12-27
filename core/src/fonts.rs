//! 설치된 글꼴 이름 목록(설정 화면의 고르기 목록). 이름만 읽고 글꼴 파일은 열지 않는다.
//!
//! 레지스트리의 글꼴 이름은 "Consolas Bold (TrueType)"처럼 되어 있어 그대로 쓸 수 없으므로 GDI에 묻는다.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Graphics::Gdi::{
    EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, FIXED_PITCH, HANGUL_CHARSET, LOGFONTW, TEXTMETRICW,
};

/// 이름 -> (고정폭, 한글 지원)
type Found = BTreeMap<String, (bool, bool)>;

unsafe extern "system" fn each(lf: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, out: LPARAM) -> i32 {
    // SAFETY: EnumFontFamiliesExW가 부르는 동안 lf와, list_fonts가 넘긴 out은 유효하다.
    let (lf, out) = unsafe { (&*lf, &mut *(out as *mut Found)) };
    let len = lf.lfFaceName.iter().position(|c| *c == 0).unwrap_or(lf.lfFaceName.len());
    let name = String::from_utf16_lossy(&lf.lfFaceName[..len]);
    // '@'로 시작하는 이름은 세로쓰기용이다
    if !name.is_empty() && !name.starts_with('@') {
        let e = out.entry(name).or_default();
        e.0 |= lf.lfPitchAndFamily & 3 == FIXED_PITCH;
        e.1 |= lf.lfCharSet == HANGUL_CHARSET;
    }
    1
}

pub fn list_fonts() -> Vec<Value> {
    let mut found = Found::new();
    // SAFETY: 화면 DC를 빌려 글꼴 이름만 세고 돌려준다. found는 호출이 끝날 때까지 살아 있다.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        if dc.is_null() {
            return vec![];
        }
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(dc, &lf, Some(each), &raw mut found as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    found.into_iter().map(|(name, (mono, ko))| json!({"name": name, "mono": mono, "ko": ko})).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn installed_fonts_are_listed_once() {
        let l = super::list_fonts();
        let consolas: Vec<_> = l.iter().filter(|f| f["name"] == "Consolas").collect();
        assert_eq!(consolas.len(), 1);
        assert_eq!(consolas[0]["mono"], true);
        assert!(l.iter().all(|f| !f["name"].as_str().unwrap().starts_with('@')));
    }
}
