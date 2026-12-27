//! 여러 모듈이 함께 쓰는 작은 도구들.

use std::sync::OnceLock;

use base64::Engine;
use serde_json::Value;

/// 문자 수(바이트 수가 아님).
pub fn clen(s: &str) -> usize {
    s.chars().count()
}

/// 앞에서 n글자.
pub fn head(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// 뒤에서 n글자.
pub fn tail(s: &str, n: usize) -> &str {
    if n == 0 {
        return "";
    }
    match s.char_indices().rev().nth(n - 1) {
        Some((i, _)) => &s[i..],
        None => s,
    }
}

/// 단조 시계(초). tokio의 시간 멈춤 테스트에서도 함께 움직인다.
pub fn monotonic() -> f64 {
    static BASE: OnceLock<std::time::Instant> = OnceLock::new();
    let base = *BASE.get_or_init(std::time::Instant::now);
    let now = tokio::time::Instant::now().into_std();
    match now.checked_duration_since(base) {
        Some(d) => d.as_secs_f64(),
        None => -base.duration_since(now).as_secs_f64(),
    }
}

pub fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::fill(&mut buf[..]);
    hex::encode(buf)
}

pub fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// JS에서 온 값을 정수로 본다(숫자, 숫자 문자열). 그 밖은 None.
pub fn as_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| {
            n.as_f64().filter(|f| f.is_finite() && f.abs() < 9e15).map(|f| f.trunc() as i64)
        }),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// 비어 있지 않은 값인가(null, false, 0, "", [], {}는 거짓).
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// 1234567 → "1,234,567"
pub fn commas(n: impl Into<i128>) -> String {
    let n: i128 = n.into();
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_by_chars() {
        assert_eq!(head("한글abc", 3), "한글a");
        assert_eq!(tail("한글abc", 4), "글abc");
        assert_eq!(tail("ab", 5), "ab");
        assert_eq!(tail("ab", 0), "");
        assert_eq!(commas(1234567), "1,234,567");
        assert_eq!(commas(100), "100");
        assert_eq!(commas(-1000), "-1,000");
    }
}
