//! 대화 길이 관리.
//!
//! - 길어지면 오래된 도구 출력부터 줄인다.
//! - 작업 목표(사용자 요청), 사용자의 답변, 거부된 명령, 서버 지침(시스템 프롬프트에 있음),
//!   불러온 스킬 본문(load_skill 결과, /이름 요청에 붙은 스킬)은 줄이지 않는다.
//! - 줄였으면 그 사실을 AI(시스템 프롬프트 끝의 안내)와 사용자(이벤트)에게 알린다.
//! - 줄일 때는 제공사 응답 원본(native)을 모두 버리고 기록에서 다시 만든다. 원본을 둔 채 앞부분만
//!   고치면 Claude/Gemini의 thinking 서명이 맞지 않게 되기 때문이다.
//! - 채팅 기록 저장: 기록을 제공사와 무관한 JSON으로 바꾼다(native는 저장하지 않는다). 글자는 모두
//!   redact()를 다시 거친다. 불러온 기록은 native 없이 이어 가므로, 줄였을 때와 같은 방식으로 다시 만든다.

use serde_json::{json, Value};

use crate::lang::tr;
use super::images::{dropped_note, IMAGE_SIZE_CHARS};
use super::provider::{Entry, ToolCall, ToolResult};
use super::redact::{redact, redact_value};
use crate::util::{clen, head, truthy};

/// 최근 도구 결과 묶음 몇 개는 그대로 둔다
const KEEP_RECENT_RESULTS: usize = 4;
/// 줄인 결과에 남기는 앞부분 글자 수
const TRIMMED_HEAD: usize = 300;

fn entry_size(e: &Entry) -> usize {
    match e {
        Entry::User { text, images, .. } => clen(text) + images.len() * IMAGE_SIZE_CHARS,
        Entry::Assistant { text, calls, .. } => {
            clen(text) + calls.iter().map(|c| clen(&c.args.to_string()) + clen(&c.name)).sum::<usize>()
        }
        Entry::Results(rs) => rs.iter().map(|r| clen(&r.content)).sum(),
    }
}

pub fn total_size(log: &[Entry]) -> usize {
    log.iter().map(entry_size).sum()
}

pub fn drop_native(log: &mut [Entry]) {
    for e in log {
        if let Entry::Assistant { native, .. } = e {
            *native = None;
        }
    }
}

fn protected(r: &ToolResult) -> bool {
    // 스킬 본문은 작업 내내 따라야 하는 절차라 줄이지 않는다
    // 사용자의 답도 요청과 같이 남긴다
    (matches!(r.name.as_str(), "load_skill" | "ask_user") && !r.is_error)
        || ["사용자가 거부", "사용자가 제어권", "[줄임", "The user rejected", "The user took control", "[Trimmed"].iter().any(|p| r.content.starts_with(p))
}

/// 기록이 budget(글자 수)을 넘으면 오래된 도구 출력을 줄인다. 줄인 결과 수를 돌려준다(없으면 0).
pub fn trim(log: &mut [Entry], budget: usize) -> usize {
    let mut size = total_size(log);
    if size <= budget {
        return 0;
    }
    let groups = log.iter().filter(|e| matches!(e, Entry::Results(_))).count();
    let mut count = 0;
    for e in log.iter_mut().filter(|e| matches!(e, Entry::Results(_))).take(groups.saturating_sub(KEEP_RECENT_RESULTS)) {
        if size <= budget {
            break;
        }
        let Entry::Results(rs) = e else { continue };
        for r in rs.iter_mut() {
            let n = clen(&r.content);
            if protected(r) || n <= TRIMMED_HEAD + 50 {
                continue;
            }
            r.content = trf!("[줄임: 원래 {n}자 중 앞부분만 남김]\n{}", "[Trimmed: only the beginning of the original {n} characters is kept]\n{}", head(&r.content, TRIMMED_HEAD));
            size = size + clen(&r.content) - n;
            count += 1;
        }
    }
    if count > 0 {
        drop_native(log);
    }
    count
}

pub fn trim_notice(count: usize) -> String {
    trf!("\n\n[안내] 대화가 길어 이전 도구 출력 {count}개를 줄였습니다. 필요하면 read_screen으로 다시 확인하세요.", "\n\n[Note] The conversation is long, so {count} earlier tool output(s) were trimmed. Use read_screen again if you need them.")
}

// ---------------------------------------------------------------- 채팅 기록 저장·복원

pub fn dump_entries(log: &[Entry]) -> Value {
    log.iter()
        .map(|e| match e {
            Entry::User { text, answer, images } => {
                // 이미지 원본은 저장하지 않고 개수만 남긴다
                json!({"t": "user", "text": redact(text), "kind": if *answer { "answer" } else { "user" }, "images": images.len()})
            }
            Entry::Assistant { text, calls, .. } => json!({
                "t": "assistant", "text": redact(text),
                "calls": calls.iter().map(|c| json!({"id": c.id, "name": c.name, "args": redact_value(&c.args)})).collect::<Vec<_>>(),
            }),
            Entry::Results(rs) => json!({
                "t": "results",
                "results": rs.iter().map(|r| json!({"id": r.id, "name": r.name, "content": redact(&r.content), "error": r.is_error}))
                    .collect::<Vec<_>>(),
            }),
        })
        .collect()
}

/// 저장한 기록을 되살린다. 형식이 맞지 않는 항목은 건너뛰고, 도구 호출과 결과의 짝을 맞춘다.
pub fn load_entries(data: &Value) -> Vec<Entry> {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let objs = |v: &Value| v.as_array().cloned().unwrap_or_default().into_iter().filter(Value::is_object).collect::<Vec<_>>();
    let mut out: Vec<Entry> = Vec::new();
    // 결과가 빠진 도구 호출(저장 중 앱이 꺼진 경우 등)은 실행하지 않은 것으로 채운다
    let close = |out: &mut Vec<Entry>| {
        if let Some(Entry::Assistant { calls, .. }) = out.last() {
            if !calls.is_empty() {
                let filled = calls.iter().map(|c| ToolResult::error(c, tr("실행하지 않았습니다(이전 채팅 기록).", "Not run (from an earlier chat)."))).collect();
                out.push(Entry::Results(filled));
            }
        }
    };
    for d in objs(data) {
        match d["t"].as_str() {
            Some("user") => {
                close(&mut out);
                let mut text = s(&d["text"]);
                let n = d["images"].as_u64().unwrap_or(0) as usize;
                if n > 0 {
                    text.push_str(&dropped_note(n)); // 저장하지 않은 이미지는 다시 보낼 수 없다
                }
                out.push(Entry::User { text, answer: d["kind"] == "answer", images: vec![] });
            }
            Some("assistant") => {
                close(&mut out);
                let calls = objs(&d["calls"]).iter()
                    .map(|c| ToolCall { id: s(&c["id"]), name: s(&c["name"]), args: c["args"].clone() })
                    .collect();
                out.push(Entry::Assistant { text: s(&d["text"]), calls, native: None });
            }
            Some("results") => {
                let rs = objs(&d["results"]).iter()
                    .map(|r| ToolResult { id: s(&r["id"]), name: s(&r["name"]), content: s(&r["content"]), is_error: truthy(&r["error"]) })
                    .collect();
                out.push(Entry::Results(rs));
            }
            _ => {}
        }
    }
    close(&mut out);
    out
}

/// '집계 결과만 AI에 보내기'가 켜진 접속에서 이전 채팅을 이어 갈 때, 원문을 돌려준 도구 결과를 뺀다.
pub fn drop_raw_results(log: &mut [Entry], raw_tools: &[&str]) {
    for e in log {
        if let Entry::Results(rs) = e {
            for r in rs.iter_mut().filter(|r| raw_tools.contains(&r.name.as_str())) {
                r.content = tr("[집계 결과만 보내기 설정이라 이전 원문 결과를 뺐습니다]", "[An earlier result with original text was removed because only aggregated results are sent]").into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::skills::{refresh_log, skill, skill_block};

    fn call(id: &str, name: &str) -> Entry {
        let c = ToolCall { id: id.into(), name: name.into(), args: json!({"password": "password=hunter2"}) };
        Entry::Assistant { text: String::new(), calls: vec![c], native: Some(json!(["원본"])) }
    }
    fn result(id: &str, name: &str, content: &str) -> Entry {
        Entry::Results(vec![ToolResult { id: id.into(), name: name.into(), content: content.into(), is_error: false }])
    }
    fn text(e: &Entry) -> &str {
        let Entry::Results(r) = e else { panic!() };
        &r[0].content
    }

    #[test]
    fn trims_old_outputs_but_keeps_goal_rejections_and_skills() {
        let big = "가".repeat(5000);
        let mut log = vec![
            Entry::User { text: big.clone(), answer: false, images: vec![] },
            call("1", "load_skill"), result("1", "load_skill", &big),
            call("2", "propose_command"), result("2", "propose_command", &format!("사용자가 거부한 명령: x {big}")),
            call("3", "wait_result"), result("3", "wait_result", &big),
        ];
        for i in 4..8 {
            log.push(call(&i.to_string(), "read_screen"));
            log.push(result(&i.to_string(), "read_screen", &big));
        }
        assert_eq!(trim(&mut log, 1_000_000), 0);
        assert_eq!(trim(&mut log, 10_000), 1);
        assert_eq!((clen(text(&log[2])), text(&log[4]).starts_with("사용자가 거부")), (5000, true));
        assert!(text(&log[6]).starts_with("[줄임: 원래 5000자") && clen(text(&log[6])) < 400);
        assert!(log[7..].iter().all(|e| !matches!(e, Entry::Results(r) if clen(&r[0].content) != 5000)));
        assert!(log.iter().all(|e| !matches!(e, Entry::Assistant { native: Some(_), .. })), "원본을 버린다");
        assert_eq!(trim(&mut log, 10_000), 0, "이미 줄인 것은 다시 줄이지 않는다");
    }

    #[test]
    fn dump_and_load_masks_and_pairs() {
        let mut log = vec![
            Entry::User { text: "token=abcdef".into(), answer: true, images: vec![] },
            call("1", "read_file"), result("1", "read_file", "원문"),
            call("2", "propose_command"),
        ];
        let img = crate::ai::provider::Image { media_type: "image/png".into(), data: "SU1BR0VEQVRB".into() };
        log.insert(1, Entry::User { text: "화면".into(), answer: false, images: vec![img] });
        log.insert(2, Entry::Assistant { text: "봤습니다".into(), calls: vec![], native: None });
        let d = dump_entries(&log);
        assert!(!d.to_string().contains("abcdef") && !d.to_string().contains("hunter2") && !d.to_string().contains("원본"));
        assert!(!d.to_string().contains("SU1BR0VEQVRB"), "이미지 원본은 저장하지 않는다");
        let back = load_entries(&d);
        assert_eq!(back.len(), 7);
        assert!(matches!(&back[0], Entry::User { answer: true, .. }));
        assert!(matches!(&back[1], Entry::User { text, images, .. } if images.is_empty() && text.contains("이미지 1개")));
        log.drain(1..3);
        assert!(matches!(&back[6], Entry::Results(r) if r[0].is_error && r[0].id == "2"));
        assert!(load_entries(&json!([1, {"t": "x"}, null])).is_empty() && load_entries(&json!("x")).is_empty());
        drop_raw_results(&mut log, &["read_file"]);
        assert!(!text(&log[2]).contains("원문") || text(&log[2]).starts_with("[집계"));
    }

    #[test]
    fn edited_and_deleted_skills_become_void() {
        let old = skill("disk", "예전 절차");
        let mut log = vec![
            Entry::User { text: format!("{}\n\n요청", skill_block(&old)), answer: false, images: vec![] },
            call("1", "load_skill"), result("1", "load_skill", &skill_block(&skill("gone", "지운 절차"))),
        ];
        let (ch, fresh) = refresh_log(&mut log, &[old.clone(), skill("gone", "지운 절차")]);
        assert!(ch.is_empty() && fresh.is_empty() && matches!(&log[1], Entry::Assistant { native: Some(_), .. }));
        let new = skill("disk", "새 절차");
        let (ch, fresh) = refresh_log(&mut log, &[new.clone()]);
        assert_eq!((ch, fresh), (vec!["disk".to_string(), "gone".to_string()], vec![new]));
        let Entry::User { text: t, .. } = &log[0] else { panic!() };
        assert!(!t.contains("예전 절차") && t.contains("EDITED") && t.ends_with("요청"));
        assert!(text(&log[2]).contains("deleted or disabled") && !text(&log[2]).contains("지운 절차"));
        assert!(matches!(&log[1], Entry::Assistant { native: None, .. }));
    }
}
