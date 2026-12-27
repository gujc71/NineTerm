//! AI 요청에 붙이는 이미지(사용자가 AI 창에 붙여넣은 것. 사용자 요청으로 추가).
//!
//! - 요청당 MAX_IMAGES개까지. PNG, JPEG, GIF, WebP만 받고, 선언한 형식과 파일 첫 바이트가 맞아야 한다.
//! - 원본은 메모리의 대화 맥락에만 두고 AI에 보낸다. 채팅 기록(DB)에는 원본을 저장하지 않고,
//!   화면이 만든 작은 미리보기만 요청 말풍선 이벤트에 남긴다.
//! - 이미지 속 글자는 가릴 수 없다(redact는 글자에만 적용). 화면에서 이 점을 알린다.

use base64::Engine;
use serde_json::Value;

use crate::lang::tr;
use super::provider::{Entry, Image};

pub const MAX_IMAGES: usize = 5;
/// 이미지 하나의 크기 상한(base64로 바꾸면 약 5MB. Claude API의 이미지 하나 상한)
pub const MAX_IMAGE_BYTES: usize = 3_750_000;
/// 미리보기 하나의 크기 상한
pub const MAX_THUMB_BYTES: usize = 64 * 1024;
/// 대화 전체에 남겨 두는 이미지 수. 넘으면 오래된 요청의 이미지부터 뺀다(요청이 너무 커지지 않게)
pub const MAX_KEPT_IMAGES: usize = 15;
/// 대화 길이 계산에서 이미지 하나를 몇 글자로 칠지
pub const IMAGE_SIZE_CHARS: usize = 3000;

const TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
const THUMB_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

fn magic_ok(media_type: &str, b: &[u8]) -> bool {
    match media_type {
        "image/png" => b.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => b.starts_with(&[0xFF, 0xD8, 0xFF]),
        "image/gif" => b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a"),
        "image/webp" => b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP",
        _ => false,
    }
}

/// base64를 풀어 형식과 크기를 확인한다. 통과하면 공백을 뺀 base64를 돌려준다.
fn check(media_type: &str, data: &str, types: &[&str], max: usize) -> Option<String> {
    if !types.contains(&media_type) || data.len() > max / 3 * 4 + 16 {
        return None;
    }
    let data: String = data.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(&data).ok()?;
    (bytes.len() <= max && magic_ok(media_type, &bytes)).then_some(data)
}

/// 화면이 보낸 이미지 `[{type, data, thumb: {type, data}}]`(없으면 Null)를 검사한다.
/// 이미지와, 요청 말풍선에 보일 미리보기(data: 주소)를 돌려준다.
pub fn parse(v: &Value) -> Result<(Vec<Image>, Vec<String>), String> {
    let items = match v {
        Value::Null => return Ok((vec![], vec![])),
        Value::Array(a) => a,
        _ => return Err(tr("붙인 이미지 형식이 올바르지 않습니다.", "The attached image format is not valid.").into()),
    };
    if items.len() > MAX_IMAGES {
        return Err(trf!("이미지는 요청당 {MAX_IMAGES}개까지 붙일 수 있습니다.", "You can attach up to {MAX_IMAGES} images per request."));
    }
    let (mut images, mut thumbs) = (Vec::new(), Vec::new());
    for (i, it) in items.iter().enumerate() {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let t = s(&it["type"]);
        let Some(data) = check(&t, it["data"].as_str().unwrap_or(""), &TYPES, MAX_IMAGE_BYTES) else {
            return Err(trf!(
                "{}번째 이미지를 쓸 수 없습니다. PNG, JPEG, GIF, WebP 형식이며 {}MB 이하여야 합니다.", "Image {} cannot be used. It must be PNG, JPEG, GIF or WebP and at most {}MB.",
                i + 1,
                MAX_IMAGE_BYTES / 1_000_000
            ));
        };
        let th = &it["thumb"];
        let tt = s(&th["type"]);
        let Some(td) = check(&tt, th["data"].as_str().unwrap_or(""), &THUMB_TYPES, MAX_THUMB_BYTES) else {
            return Err(trf!("{}번째 이미지의 미리보기를 만들지 못했습니다.", "Could not create a preview of image {}.", i + 1));
        };
        images.push(Image { media_type: t, data });
        thumbs.push(format!("data:{tt};base64,{td}"));
    }
    Ok((images, thumbs))
}

/// 새 요청을 넣기 전에, 대화에 남는 이미지가 MAX_KEPT_IMAGES를 넘지 않게 오래된 요청의 이미지를 뺀다.
/// 뺀 요청에는 그 사실을 글로 남긴다. 뺀 이미지 수를 돌려준다.
pub fn make_room(log: &mut [Entry], adding: usize) -> usize {
    let mut kept: usize = log.iter().map(|e| if let Entry::User { images, .. } = e { images.len() } else { 0 }).sum();
    let mut dropped = 0;
    for e in log.iter_mut() {
        if kept + adding <= MAX_KEPT_IMAGES {
            break;
        }
        if let Entry::User { text, images, .. } = e {
            if images.is_empty() {
                continue;
            }
            let n = images.len();
            images.clear();
            text.push_str(&dropped_note(n));
            kept -= n;
            dropped += n;
        }
    }
    dropped
}

pub fn dropped_note(n: usize) -> String {
    trf!("\n\n[이 요청에 붙였던 이미지 {n}개는 더 이상 AI에 보내지 않습니다]", "\n\n[{n} image(s) attached to this request are no longer sent to the AI]")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn b64(b: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(b)
    }
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000";
    const JPG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2];

    fn item(t: &str, data: &[u8]) -> Value {
        json!({"type": t, "data": b64(data), "thumb": {"type": "image/jpeg", "data": b64(JPG)}})
    }

    #[test]
    fn accepts_valid_images() {
        let (imgs, thumbs) = parse(&json!([item("image/png", PNG), item("image/gif", b"GIF89a..")])).unwrap();
        assert_eq!(imgs.len(), 2);
        assert_eq!(imgs[0].media_type, "image/png");
        assert_eq!(imgs[0].data, b64(PNG));
        assert!(thumbs[0].starts_with("data:image/jpeg;base64,"));
        assert_eq!(parse(&Value::Null).unwrap().0.len(), 0);
    }

    #[test]
    fn rejects_bad_images() {
        // 개수 초과
        let six: Vec<Value> = (0..6).map(|_| item("image/png", PNG)).collect();
        assert!(parse(&Value::Array(six)).unwrap_err().contains("5개"));
        // 선언한 형식과 내용이 다름, 허용하지 않는 형식, 깨진 base64
        assert!(parse(&json!([item("image/jpeg", PNG)])).is_err());
        assert!(parse(&json!([item("image/svg+xml", b"<svg/>")])).is_err());
        assert!(parse(&json!([{"type": "image/png", "data": "!!!", "thumb": {"type": "image/jpeg", "data": b64(JPG)}}])).is_err());
        // 미리보기가 없거나 너무 큼
        assert!(parse(&json!([{"type": "image/png", "data": b64(PNG)}])).is_err());
        let mut big = JPG.to_vec();
        big.resize(MAX_THUMB_BYTES + 1, 0);
        assert!(parse(&json!([{"type": "image/png", "data": b64(PNG), "thumb": {"type": "image/jpeg", "data": b64(&big)}}])).is_err());
        // 이미지 크기 상한
        let mut huge = PNG.to_vec();
        huge.resize(MAX_IMAGE_BYTES + 1, 0);
        assert!(parse(&json!([item("image/png", &huge)])).is_err());
        assert!(parse(&json!({"type": "image/png"})).is_err());
    }

    #[test]
    fn make_room_drops_oldest() {
        let img = || Image { media_type: "image/png".into(), data: "x".into() };
        let user = |n: usize| Entry::User { text: "요청".into(), answer: false, images: (0..n).map(|_| img()).collect() };
        let mut log = vec![user(5), user(0), user(5), user(5)];
        assert_eq!(make_room(&mut log, 5), 5);
        let Entry::User { text, images, .. } = &log[0] else { panic!() };
        assert!(images.is_empty() && text.contains("이미지 5개"));
        let Entry::User { images, .. } = &log[2] else { panic!() };
        assert_eq!(images.len(), 5);
        assert_eq!(make_room(&mut log, 0), 0);
    }
}
