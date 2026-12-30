//! 실제 API를 부르지 않는다. Claude는 SDK의 가짜 HTTP로, 나머지는 로컬 가짜 서버로 요청과 응답을 확인한다.

use anthropic::transport::mock::{InstantSleep, MockHttpClient};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::ai::tools::{tools_for, Allow};
use crate::testing::run_real;

fn call(id: &str) -> ToolCall {
    ToolCall { id: id.into(), name: "read_screen".into(), args: json!({"lines": 5}) }
}

fn log() -> Vec<Entry> {
    vec![
        Entry::User { text: "안녕".into(), answer: false, images: vec![] },
        Entry::Assistant { text: "봅니다".into(), calls: vec![call("t1")], native: None },
        Entry::Results(vec![ToolResult { id: "t1".into(), name: "read_screen".into(), content: "$".into(), is_error: true }]),
        Entry::Assistant { text: String::new(), calls: vec![], native: None },
        Entry::User { text: "계속".into(), answer: false, images: vec![] },
    ]
}

fn claude(model: &str) -> (MockHttpClient, Claude) {
    let mock = MockHttpClient::new();
    let b = anthropic::Client::builder().api_key("test-key").http_client(mock.clone()).async_sleep(InstantSleep::new());
    (mock, Claude::build(AiConfig::new("anthropic", model), b).unwrap())
}

fn message(content: Value, stop: &str) -> Value {
    json!({"id": "msg_1", "type": "message", "role": "assistant", "model": "claude-x", "content": content,
           "stop_reason": stop, "stop_sequence": null, "usage": {"input_tokens": 1, "output_tokens": 1}})
}

fn body(mock: &MockHttpClient, i: usize) -> Value {
    serde_json::from_slice(&mock.requests()[i].body).unwrap()
}

#[test]
fn claude_request_parse_and_native_replay() {
    run_real(async {
        let (mock, p) = claude("claude-haiku-5-5");
        let content = json!([
            {"type": "thinking", "thinking": "", "signature": "서명=="},
            {"type": "text", "text": "확인합니다"},
            {"type": "tool_use", "id": "toolu_1", "name": "read_screen", "input": {"lines": 10}},
        ]);
        mock.push_json(200, message(content.clone(), "tool_use")).push_json(200, message(json!([{"type": "text", "text": "끝"}]), "end_turn"));
        let t = p.complete("시스템", &log(), &tools_for(Allow::default())).await.unwrap();
        assert_eq!((t.text.as_str(), t.stop_reason.as_str(), t.refused), ("확인합니다", "tool_use", false));
        assert_eq!(t.calls, [ToolCall { id: "toolu_1".into(), name: "read_screen".into(), args: json!({"lines": 10}) }]);
        let b = body(&mock, 0);
        assert_eq!((&b["model"], &b["max_tokens"], &b["system"]), (&json!("claude-haiku-5-5"), &json!(16000), &json!("시스템")));
        assert!(b.get("fallbacks").is_none());
        assert_eq!(b["messages"][1]["content"][1], json!({"type": "tool_use", "id": "t1", "name": "read_screen", "input": {"lines": 5}}));
        assert_eq!(b["messages"][2]["content"][0], json!({"type": "tool_result", "tool_use_id": "t1", "content": "$", "is_error": true}));
        assert_eq!(b["messages"][3]["content"][0]["text"], "(빈 응답)");
        assert_eq!(b["tools"][0]["name"], "read_screen");
        assert_eq!(b["tools"][0]["input_schema"]["required"], json!(["lines"]));
        // 원본을 그대로 돌려보낸다(thinking 서명 포함)
        let mut l = log();
        l.push(Entry::Assistant { text: t.text, calls: t.calls, native: t.native });
        l.push(Entry::Results(vec![ToolResult { id: "toolu_1".into(), name: "read_screen".into(), content: "x".into(), is_error: false }]));
        p.complete("시스템", &l, &tools_for(Allow::default())).await.unwrap();
        assert_eq!(body(&mock, 1)["messages"][5]["content"], content);
    });
}

#[test]
fn claude_fallback_models_and_refusal() {
    run_real(async {
        let (mock, p) = claude("claude-opus-5-5");
        let sw = json!({"type": "fallback", "from": {"model": "claude-opus-5-5"}, "to": {"model": "claude-opus-4-8"},
                         "trigger": {"type": "refusal", "category": null, "explanation": null}});
        let content = json!([
            {"type": "thinking", "thinking": "", "signature": "a"}, {"type": "text", "text": "앞"},
            {"type": "tool_use", "id": "old", "name": "read_screen", "input": {}}, sw,
            {"type": "tool_use", "id": "new", "name": "read_screen", "input": {"lines": 1}},
        ]);
        mock.push_json(200, message(content, "tool_use")).push_json(200, message(json!([]), "refusal"));
        let t = p.complete("s", &log(), &[]).await.unwrap();
        let r = &mock.requests()[0];
        assert_eq!(body(&mock, 0)["fallbacks"], "default");
        assert!(r.headers.get("anthropic-beta").unwrap().to_str().unwrap().contains(FALLBACK_BETA));
        assert_eq!(t.calls.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["new"], "거절한 모델의 도구 호출은 실행하지 않는다");
        let kinds: Vec<_> = t.native.as_ref().unwrap().as_array().unwrap().iter().map(|b| b["type"].clone()).collect();
        assert_eq!(kinds, ["text", "fallback", "tool_use"]);
        let t = p.complete("s", &log(), &[]).await.unwrap();
        assert!(t.refused && t.native.is_none());
    });
}

#[test]
fn claude_errors_are_user_messages_without_key() {
    run_real(async {
        for (code, want) in [(401, "키가 올바르지"), (403, "권한"), (404, "claude-haiku-5-5"), (400, "거부했습니다: bad thing"), (413, "HTTP 413")] {
            let (mock, p) = claude("claude-haiku-5-5");
            mock.push_json(code, json!({"type": "error", "error": {"type": "x_error", "message": "bad thing"}}));
            let e = p.complete("s", &log(), &[]).await.unwrap_err().0;
            assert!(e.contains(want) && !e.contains("test-key"), "{e}");
        }
        let (mock, p) = claude("claude-haiku-5-5");
        for _ in 0..3 {
            mock.push_json(429, json!({"type": "error", "error": {"type": "rate_limit_error", "message": "slow"}}));
        }
        assert!(p.complete("s", &log(), &[]).await.unwrap_err().0.contains("한도"));
        assert_eq!(mock.requests().len(), 3, "두 번 다시 시도한다");
    });
}

/// 정해 둔 응답을 차례로 돌려주는 HTTP 서버. (주소, 받은 요청들)
async fn server(replies: Vec<(u16, Value)>) -> (String, Rc<std::cell::RefCell<Vec<(String, Value)>>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let got = Rc::new(std::cell::RefCell::new(Vec::new()));
    let g = got.clone();
    tokio::task::spawn_local(async move {
        for (code, reply) in replies {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = Vec::new();
            let (head, len) = loop {
                let mut b = [0; 4096];
                let n = s.read(&mut b).await.unwrap();
                buf.extend(&b[..n]);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let h = String::from_utf8(buf[..i].to_vec()).unwrap().to_lowercase();
                    let len: usize = h.split("content-length: ").nth(1).unwrap().lines().next().unwrap().parse().unwrap();
                    break (h, i + 4 + len);
                }
            };
            while buf.len() < len {
                s.read_buf(&mut buf).await.unwrap();
            }
            let at = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
            g.borrow_mut().push((head, serde_json::from_slice(&buf[at..]).unwrap()));
            let r = reply.to_string();
            let h = format!("HTTP/1.1 {code} X\r\ncontent-type: application/json\r\nretry-after: 0.01\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", r.len());
            s.write_all(h.as_bytes()).await.unwrap();
            s.write_all(r.as_bytes()).await.unwrap();
        }
    });
    (url, got)
}

#[test]
fn openai_and_ollama() {
    run_real(async {
        for (provider, key, auth) in [("openai", "sk-x", "bearer sk-x"), ("ollama", "", "bearer ollama")] {
            let msg = json!({"role": "assistant", "content": " 네 ", "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "read_screen", "arguments": "{\"lines\": 3}"}},
                {"id": "c2", "type": "function", "function": {"name": "read_screen", "arguments": "{깨짐"}},
                {"id": "c3", "type": "function", "function": {"name": "read_screen", "arguments": ""}}]});
            let ok = (200, json!({"choices": [{"finish_reason": "tool_calls", "message": msg}]}));
            let replies = if provider == "openai" { vec![(500, json!({})), ok] } else { vec![ok] };
            let n = replies.len();
            let (url, got) = server(replies).await;
            let cfg = AiConfig { base_url: format!("{url}/v1/"), ..AiConfig::new(provider, "m") };
            let p = make_provider(&cfg, key).unwrap();
            let t = p.complete("시스템", &log(), &tools_for(Allow::default())).await.unwrap();
            assert_eq!((t.text.as_str(), t.calls.len(), &t.calls[0].args), ("네", 3, &json!({"lines": 3})));
            assert_eq!((&t.calls[1].args, &t.calls[2].args), (&json!({"__invalid_json__": "{깨짐"}), &json!({})));
            let g = got.borrow();
            assert_eq!(g.len(), n);
            let (h, b) = g.last().unwrap();
            assert!(h.starts_with("post /v1/chat/completions ") && h.contains(auth), "{h}");
            assert_eq!(b["messages"][0], json!({"role": "system", "content": "시스템"}));
            assert_eq!(b["messages"][2]["tool_calls"][0]["function"]["arguments"], "{\"lines\":5}");
            assert_eq!(b["messages"][3], json!({"role": "tool", "tool_call_id": "t1", "content": "오류: $"}));
            assert!(b["messages"][4]["content"].is_null());
            assert_eq!(b["tools"][1]["function"]["name"], "propose_command");
        }
        for (code, want) in [(401, "키가"), (403, "권한이 없습니다(HTTP 403): why"), (404, "찾을 수 없습니다: m"), (400, "거부했습니다: why"), (503, "HTTP 503")] {
            let (url, _g) = server(vec![(code, json!({"error": {"message": "why"}}))]).await;
            let cfg = AiConfig { base_url: url, ..AiConfig::new("ollama", "m") };
            let e = make_provider(&cfg, "").unwrap().complete("s", &log(), &[]).await.unwrap_err().0;
            assert!(e.starts_with("Ollama") && e.contains(want), "{e}");
        }
    });
}

/// Magnitude: 키 없이도 되고, 저장한 키가 있으면(다른 PC의 서버) 그 키를 보낸다
#[test]
fn magnitude() {
    run_real(async {
        for (key, auth) in [("", "bearer magnitude"), ("net-key", "bearer net-key")] {
            let msg = json!({"role": "assistant", "content": "답", "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "read_screen", "arguments": "{\"lines\":3}"}}]});
            let ok = json!({"choices": [{"finish_reason": "tool_calls", "message": msg}]});
            let (url, got) = server(vec![(200, ok), (401, json!({}))]).await;
            let cfg = AiConfig { base_url: format!("{url}/inference/v1"), ..AiConfig::new("magnitude", "gemma-4-e4b-it-qat:gguf:q4") };
            let p = make_provider(&cfg, key).unwrap();
            let t = p.complete("s", &log(), &tools_for(Allow::default())).await.unwrap();
            assert_eq!((t.text.as_str(), &t.calls[0].args), ("답", &json!({"lines": 3})));
            let e = p.complete("s", &log(), &[]).await.unwrap_err().0;
            assert!(e.starts_with("Magnitude") && !e.contains("net-key"), "{e}");
            let g = got.borrow();
            let (h, b) = &g[0];
            assert!(h.starts_with("post /inference/v1/chat/completions ") && h.contains(auth), "{h}");
            assert_eq!(b["model"], "gemma-4-e4b-it-qat:gguf:q4");
            assert!(b.get("reasoning_effort").is_none());
        }
    });
    assert_eq!(OpenAi::new(AiConfig::new("magnitude", "m"), "").unwrap().url, "http://127.0.0.1:10100/inference/v1/chat/completions");
}

/// EXAONE: OpenAI 형식에 추론 강도를 넣고, 추론 글은 답에 섞지 않으며, 이미지는 보내지 않는다
#[test]
fn exaone() {
    run_real(async {
        let msg = json!({"role": "assistant", "content": "\n\n답", "reasoning_content": "속생각", "tool_calls": null});
        let ok = json!({"choices": [{"finish_reason": "stop", "message": msg}]});
        let (url, got) = server(vec![(200, ok), (401, json!({}))]).await;
        let cfg = AiConfig { base_url: url, effort: "low".into(), ..AiConfig::new("exaone", "k-exaone") };
        let p = make_provider(&cfg, "ex-key").unwrap();
        let img = Image { media_type: "image/png".into(), data: "iVBORw0K".into() };
        let l = vec![Entry::User { text: "봐 줘".into(), answer: false, images: vec![img] }];
        let t = p.complete("s", &l, &tools_for(Allow::default())).await.unwrap();
        assert_eq!((t.text.as_str(), t.calls.len()), ("답", 0));
        let e = p.complete("s", &l, &[]).await.unwrap_err().0;
        assert!(e.starts_with("LG EXAONE") && !e.contains("ex-key"), "{e}");
        let g = got.borrow();
        let (h, b) = &g[0];
        assert!(h.starts_with("post /chat/completions ") && h.contains("bearer ex-key"), "{h}");
        assert_eq!((&b["model"], &b["reasoning_effort"]), (&json!("k-exaone"), &json!("low")));
        let user = b["messages"][1]["content"].as_str().unwrap();
        assert!(user.starts_with("봐 줘") && user.contains("1 image(s)") && !b.to_string().contains("iVBORw0K"));
    });
    assert_eq!(OpenAi::new(AiConfig::new("exaone", "m"), "k").unwrap().url, "https://api.exaone.ai/v1/chat/completions");
    assert_eq!(OpenAi::new(AiConfig::new("openai", "m"), "k").unwrap().url, "https://api.openai.com/v1/chat/completions");
    assert!(make_provider(&AiConfig::new("exaone", "m"), "").is_err());
    assert_eq!((AiConfig::new("exaone", "m").effort, AiConfig::new("openai", "m").effort), ("high".into(), String::new()));
}

/// 업스테이지: OpenAI 형식에 추론 강도를 넣고, 도구 호출을 읽으며, 추론 글은 답에 섞지 않고, 이미지는 보내지 않는다
#[test]
fn upstage() {
    run_real(async {
        let msg = json!({"role": "assistant", "content": "답", "reasoning": "속생각", "tool_calls": [
            {"id": "c1", "type": "function", "function": {"name": "read_screen", "arguments": "{\"lines\":3}"}}]});
        let ok = json!({"choices": [{"finish_reason": "tool_calls", "message": msg}]});
        let (url, got) = server(vec![(200, ok), (401, json!({}))]).await;
        let p = make_provider(&AiConfig { base_url: url, ..AiConfig::new("upstage", "solar-pro-4") }, "up-key").unwrap();
        let img = Image { media_type: "image/png".into(), data: "iVBORw0K".into() };
        let l = vec![Entry::User { text: "봐 줘".into(), answer: false, images: vec![img] }];
        let t = p.complete("s", &l, &tools_for(Allow::default())).await.unwrap();
        assert_eq!((t.text.as_str(), t.calls.len()), ("답", 1));
        assert_eq!((t.calls[0].name.as_str(), &t.calls[0].args), ("read_screen", &json!({"lines": 3})));
        let e = p.complete("s", &l, &[]).await.unwrap_err().0;
        assert!(e.starts_with("Upstage Solar") && !e.contains("up-key"), "{e}");
        let g = got.borrow();
        let (h, b) = &g[0];
        assert!(h.starts_with("post /chat/completions ") && h.contains("bearer up-key"), "{h}");
        assert_eq!((&b["model"], &b["reasoning_effort"]), (&json!("solar-pro-4"), &json!("medium")));
        assert!(!b.to_string().contains("iVBORw0K"));
    });
    assert_eq!(OpenAi::new(AiConfig::new("upstage", "m"), "k").unwrap().url, "https://api.upstage.ai/v1/chat/completions");
    assert!(make_provider(&AiConfig::new("upstage", "m"), "").is_err());
    assert!(suggested_models("upstage").iter().all(|m| !m.contains("contributor")));
}

#[test]
fn gemini() {
    run_real(async {
        let content = json!({"role": "model", "parts": [
            {"text": "생각", "thought": true}, {"text": "답"},
            {"functionCall": {"name": "read_screen", "args": {"lines": 2}}, "thoughtSignature": "sig"}]});
        let (url, got) = server(vec![
            (200, json!({"candidates": [{"content": content, "finishReason": "STOP"}]})),
            (200, json!({"promptFeedback": {"blockReason": "SAFETY"}})),
            (200, json!({"candidates": [{"content": {"parts": [{"text": "x"}]}, "finishReason": "PROHIBITED_CONTENT"}]})),
            (403, json!({})),
        ]).await;
        let mut p = Gemini::new(AiConfig::new("gemini", "gemini-4-neon"), "g-key").unwrap();
        p.base = url;
        let t = p.complete("시스템", &log(), &tools_for(Allow::default())).await.unwrap();
        assert_eq!((t.text.as_str(), t.calls[0].id.as_str(), t.refused), ("답", "call_1", false));
        let mut l = log();
        l.push(Entry::Assistant { text: t.text, calls: t.calls, native: t.native });
        let t = p.complete("시스템", &l, &[]).await.unwrap();
        assert!(t.refused && t.stop_reason == "blocked");
        assert!(p.complete("시스템", &l, &[]).await.unwrap().refused);
        let e = p.complete("시스템", &l, &[]).await.unwrap_err().0;
        assert!(e.contains("권한이 없습니다") && !e.contains("g-key"));
        let g = got.borrow();
        assert!(g[0].0.starts_with("post /models/gemini-4-neon:generatecontent ") && g[0].0.contains("x-goog-api-key: g-key"));
        let b = &g[0].1;
        assert_eq!((&b["systemInstruction"]["parts"][0]["text"], &b["generationConfig"]["maxOutputTokens"]), (&json!("시스템"), &json!(16000)));
        assert_eq!(b["contents"][2]["parts"][0]["functionResponse"], json!({"name": "read_screen", "id": "t1", "response": {"error": "$"}}));
        assert_eq!(b["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["type"], "object");
        let back = &g[1].1["contents"][5]["parts"];
        assert_eq!((&back[2]["thoughtSignature"], &back[2]["functionCall"]["id"]), (&json!("sig"), &json!("call_1")));
        assert!(Gemini::new(AiConfig::new("gemini", "a/../b?x"), "k").is_err());
    });
}

#[test]
fn make_provider_requires_key_and_model() {
    let e = |p: &str, m: &str, k: &str| make_provider(&AiConfig::new(p, m), k).err().map(|e| e.0).unwrap_or_default();
    assert!(e("anthropic", "m", "").contains("Anthropic Claude API 키") && e("openai", "", "k").contains("모델 이름"));
    assert!(e("x", "m", "k").contains("지원하지 않는") && e("ollama", "m", "").is_empty() && e("anthropic", "m", "k").is_empty());
}

/// 붙여넣은 이미지가 각 제공사 형식으로 바뀌어 요청에 들어간다
#[test]
fn images_in_user_entries() {
    let img = Image { media_type: "image/png".into(), data: "iVBORw0K".into() };
    let l = vec![Entry::User { text: "이 화면 봐 줘".into(), answer: false, images: vec![img] }];
    // Claude: 이미지 블록 뒤에 글. SDK 요청 형식으로 바뀌는지도 확인한다
    run_real(async {
        let (mock, p) = claude("claude-haiku-5-5");
        mock.push_json(200, message(json!([{"type": "text", "text": "봤습니다"}]), "end_turn"));
        p.complete("s", &l, &[]).await.unwrap();
        assert_eq!(body(&mock, 0)["messages"][0]["content"], json!([
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0K"}},
            {"type": "text", "text": "이 화면 봐 줘"},
        ]));
    });
    // 이미지가 없으면 예전처럼 글자만
    assert_eq!(Claude::messages(&log())[0]["content"], json!("안녕"));
    let m = OpenAi::messages("s", &l, true);
    // 모든 제공사에서 이미지를 글 앞에 둔다
    assert_eq!(m[1]["content"], json!([
        {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0K"}},
        {"type": "text", "text": "이 화면 봐 줘"},
    ]));
    assert_eq!(OpenAi::messages("s", &log(), true)[1]["content"], json!("안녕"));
    assert_eq!(Gemini::contents(&l)[0]["parts"], json!([
        {"inlineData": {"mimeType": "image/png", "data": "iVBORw0K"}}, {"text": "이 화면 봐 줘"},
    ]));
}

/// Gemini의 일시적인 503은 두 번까지 다시 보내고, 계속 실패하면 바쁘다고 알린다
#[test]
fn gemini_retries_busy_server() {
    run_real(async {
        let ok = json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "답"}]}, "finishReason": "STOP"}]});
        let (url, got) = server(vec![(503, json!({})), (503, json!({})), (200, ok)]).await;
        let mut p = Gemini::new(AiConfig::new("gemini", "gemini-4-neon"), "g-key").unwrap();
        p.base = url;
        assert_eq!(p.complete("s", &log(), &[]).await.unwrap().text, "답");
        assert_eq!(got.borrow().len(), 3);
        let (url, got) = server(vec![(503, json!({})), (503, json!({})), (503, json!({}))]).await;
        p.base = url;
        let e = p.complete("s", &log(), &[]).await.unwrap_err().0;
        assert!(e.contains("일시적으로 바쁩니다") && !e.contains("g-key"), "{e}");
        assert_eq!(got.borrow().len(), 3);
    });
}
