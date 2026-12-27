//! NineTerm의 핵심: 세션·입력 제어, 파일 전송, 분석, AI. 창(Tauri)과 무관하게 테스트할 수 있다.

#[macro_use]
pub mod lang;
pub mod ai;
pub mod analysis;
pub mod bridge;
pub mod files;
pub mod fonts;
pub mod session;
pub mod store;
pub mod util;

#[cfg(test)]
mod testing;
