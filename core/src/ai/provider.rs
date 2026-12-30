//! AI 제공사 인터페이스.
//!
//! 대화는 제공사와 무관한 기록(Entry 목록)으로 들고 있고, 요청할 때마다 각 제공사 형식으로 바꾼다.
//! - Claude와 Gemini는 응답의 thinking 블록/서명을 그대로 돌려보내야 하므로, 응답 원본(native)을
//!   메모리에만 두고 다시 보낸다. 대화를 줄일 때는 원본을 버리고 기록에서 다시 만든다.
//! - Claude는 공식 anthropic 크레이트로, 공식 Rust SDK가 없는 OpenAI·Gemini·EXAONE·업스테이지·Ollama·Magnitude는 HTTP로 부른다.
//! - API 키는 호출하는 쪽이 자격 증명 관리자에서 꺼내 넘긴다. 키가 없으면 환경 변수 등으로 몰래 대신하지 않는다.
//! - 오류 메시지에 키나 요청 내용을 넣지 않는다.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use anthropic::CallError;
use async_trait::async_trait;
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::lang::tr;
use super::tools::ToolSpec;
use crate::util::head;

pub const PROVIDERS: [&str; 7] = ["anthropic", "openai", "gemini", "exaone", "upstage", "ollama", "magnitude"];
pub const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434/v1";
/// Magnitude(docs.magnitude.dev): 내 PC에서 모델을 돌리는 추론 서버. OpenAI 호환 주소를 쓴다
pub const MAGNITUDE_URL: &str = "http://127.0.0.1:10100/inference/v1";
pub const EXAONE_URL: &str = "https://api.exaone.ai/v1";
pub const UPSTAGE_URL: &str = "https://api.upstage.ai/v1";
const OPENAI_URL: &str = "https://api.openai.com/v1";
const GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta";

pub fn label(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "Anthropic Claude",
        "openai" => "OpenAI",
        "gemini" => "Google Gemini",
        "exaone" => "LG EXAONE",
        "upstage" => "Upstage Solar",
        "magnitude" => "Magnitude",
        _ => "Ollama",
    }
}

pub fn default_model(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "claude-opus-5-5",
        "exaone" => "k-exaone",
        "upstage" => "solar-pro-4",
        _ => "",
    }
}

pub fn default_url(provider: &str) -> &'static str {
    match provider {
        "ollama" => DEFAULT_OLLAMA_URL,
        "magnitude" => MAGNITUDE_URL,
        "exaone" => EXAONE_URL,
        "upstage" => UPSTAGE_URL,
        _ => "",
    }
}

/// 고를 수 있는 추론 강도(첫 값이 기본). 비어 있으면 고를 수 없고 요청에도 넣지 않는다.
/// EXAONE은 추론을 끌 수 없고, 정하지 않으면 가장 느린 max로 동작한다.
/// 업스테이지는 반대로 정하지 않으면 추론이 꺼진다.
pub fn efforts(provider: &str) -> &'static [&'static str] {
    match provider {
        "exaone" => &["high", "low", "max"],
        "upstage" => &["medium", "none", "low", "high"],
        _ => &[],
    }
}

/// 이미지를 받는 제공사인지. EXAONE(k-exaone)은 글만 받고, 업스테이지는 공식 문서에 이미지 입력이 없다.
pub fn supports_images(provider: &str) -> bool {
    !matches!(provider, "exaone" | "upstage")
}

/// 설정 화면의 모델 선택 목록(2026-12 기준 각 제공사 공식 문서의 최신 모델). 목록에 없는 이름도 직접 입력할 수 있다.
/// OpenAI는 이 앱이 쓰는 Chat Completions + 함수 호출이 되는 모델만 넣었다.
/// 업스테이지의 `-contributor` 모델은 요청을 저장해 학습에 쓰므로 넣지 않는다.
/// Ollama는 도구 호출을 지원하는 널리 쓰이는 모델이며, 먼저 `ollama pull <이름>`으로 받아야 한다.
/// Magnitude의 모델 ID는 받은 모델에 따라 다르다. 공식 문서의 예시 하나만 넣는다.
pub fn suggested_models(provider: &str) -> &'static [&'static str] {
    match provider {
        "anthropic" => &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"],
        "openai" => &["gpt-6.3-astra", "gpt-6.2-sol"],
        "gemini" => &["gemini-4-carbon", "gemini-4-neon", "gemini-helium", "gemini-3.5-flash-lite"],
        "exaone" => &["k-exaone"],
        "upstage" => &["solar-pro-4", "solar-mini-4-5"],
        "magnitude" => &["gemma-4-e4b-it-qat:gguf:q4"],
        _ => &["qwen3:14b", "qwen3:8b", "llama3.1:8b", "llama3.2"],
    }
}

pub fn needs_key(provider: &str) -> bool {
    !is_local(provider)
}

/// 키 없이도 쓰지만 저장하면 함께 보내는 제공사. Magnitude는 다른 PC에서 접속할 때만 키를 확인한다.
pub fn key_optional(provider: &str) -> bool {
    provider == "magnitude"
}

/// 사용자가 직접 띄운 추론 서버인지
fn is_local(provider: &str) -> bool {
    matches!(provider, "ollama" | "magnitude")
}

/// 거절 시 다른 모델로 이어 가는 서버 쪽 대체 기능을 지원하는 Claude 모델
const FALLBACK_MODELS: [&str; 5] =
    ["claude-opus-5-5", "claude-opus-5", "claude-fable-5-2", "claude-fable-5-1", "claude-sonnet-5-5"];
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

// ---------------------------------------------------------------- 대화 기록

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolResult {
    pub id: String,
    pub name: String,
    pub content: String,
    pub is_error: bool,
}

impl ToolResult {
    pub fn error(call: &ToolCall, content: impl Into<String>) -> Self {
        ToolResult { id: call.id.clone(), name: call.name.clone(), content: content.into(), is_error: true }
    }
}

/// 사용자가 요청에 붙인 이미지. data는 base64(images.rs가 형식을 검사한 것)
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub media_type: String,
    pub data: String,
}

impl Image {
    fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.media_type, self.data)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// 사용자의 요청(answer면 질문에 대한 답). images는 메모리에만 두고 채팅 기록에는 저장하지 않는다
    User { text: String, answer: bool, images: Vec<Image> },
    /// native는 제공사 응답 원본(메모리에만)
    Assistant { text: String, calls: Vec<ToolCall>, native: Option<Value> },
    Results(Vec<ToolResult>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Turn {
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub native: Option<Value>,
    pub stop_reason: String,
    pub refused: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AiConfig {
    pub provider: String,
    pub model: String,
    pub base_url: String,
    pub timeout: f64,
    pub max_tokens: u32,
    /// 추론 강도. 빈 글자면 보내지 않는다
    pub effort: String,
}

impl AiConfig {
    pub fn new(provider: &str, model: &str) -> Self {
        AiConfig {
            provider: provider.into(), model: model.into(), base_url: String::new(), timeout: 120.0, max_tokens: 16000,
            effort: efforts(provider).first().copied().unwrap_or("").into(),
        }
    }
}

/// 사용자에게 보여 줄 수 있는 메시지만 담는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderError(pub String);

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn perr<T>(s: impl Into<String>) -> Result<T, ProviderError> {
    Err(ProviderError(s.into()))
}

#[async_trait(?Send)]
pub trait Provider {
    /// 대화 기록을 보내고 다음 응답을 받는다.
    async fn complete(&self, system: &str, log: &[Entry], tools: &[ToolSpec]) -> Result<Turn, ProviderError>;
}

fn short(msg: Option<&str>) -> String {
    let m = msg.unwrap_or("").trim().replace('\n', " ");
    if m.is_empty() { tr("알 수 없는 이유", "unknown reason").into() } else { head(&m, 200).into() }
}

fn object(v: &Value) -> Value {
    if v.is_object() { v.clone() } else { json!({}) }
}

fn join(texts: &[String]) -> String {
    texts.join("\n").trim().to_string()
}

// ---------------------------------------------------------------- Anthropic

pub struct Claude {
    cfg: AiConfig,
    client: anthropic::Client,
}

impl Claude {
    fn new(cfg: AiConfig, key: &str) -> Result<Self, ProviderError> {
        Self::build(cfg, anthropic::Client::builder().api_key(key))
    }

    fn build(cfg: AiConfig, b: anthropic::ClientBuilder) -> Result<Self, ProviderError> {
        let client = b
            .timeout(Duration::from_secs_f64(cfg.timeout))
            .max_retries(2)
            .build()
            .map_err(|_| ProviderError(tr("Claude 연결을 준비하지 못했습니다. API 키를 확인하세요.", "Could not prepare the Claude connection. Check the API key.").into()))?;
        Ok(Claude { cfg, client })
    }

    fn messages(log: &[Entry]) -> Vec<Value> {
        log.iter()
            .map(|e| match e {
                Entry::User { text, images, .. } if images.is_empty() => json!({"role": "user", "content": text}),
                Entry::User { text, images, .. } => {
                    let mut blocks: Vec<Value> = images.iter().map(|i| json!({"type": "image", "source": {
                        "type": "base64", "media_type": i.media_type, "data": i.data}})).collect();
                    blocks.push(json!({"type": "text", "text": text}));
                    json!({"role": "user", "content": blocks})
                }
                Entry::Assistant { native: Some(n), .. } => json!({"role": "assistant", "content": n}),
                Entry::Assistant { text, calls, .. } => {
                    let mut blocks = Vec::new();
                    if !text.is_empty() {
                        blocks.push(json!({"type": "text", "text": text}));
                    }
                    blocks.extend(calls.iter().map(|c| {
                        json!({"type": "tool_use", "id": c.id, "name": c.name, "input": object(&c.args)})
                    }));
                    if blocks.is_empty() {
                        blocks.push(json!({"type": "text", "text": tr("(빈 응답)", "(empty response)")}));
                    }
                    json!({"role": "assistant", "content": blocks})
                }
                Entry::Results(rs) => json!({"role": "user", "content": rs.iter().map(|r| {
                    json!({"type": "tool_result", "tool_use_id": r.id, "content": r.content, "is_error": r.is_error})
                }).collect::<Vec<_>>()}),
            })
            .collect()
    }

    fn error(&self, e: CallError) -> ProviderError {
        ProviderError(match e {
            CallError::Api(e) => match e.status().as_u16() {
                401 => tr("Claude API 키가 올바르지 않습니다.", "The Claude API key is not valid.").into(),
                403 => tr("Claude API 키에 이 모델을 쓸 권한이 없습니다.", "The Claude API key is not allowed to use this model.").into(),
                404 => trf!("Claude 모델을 찾을 수 없습니다: {}", "Claude model not found: {}", self.cfg.model),
                429 => tr("Claude 요청 한도를 넘었습니다. 잠시 뒤 다시 시도하세요.", "The Claude rate limit was exceeded. Try again shortly.").into(),
                400 => trf!("Claude가 요청을 거부했습니다: {}", "Claude rejected the request: {}", short(e.message())),
                s => trf!("Claude 오류(HTTP {s})", "Claude error (HTTP {s})"),
            },
            CallError::Timeout(_) => tr("Claude 응답 시간이 초과됐습니다.", "The Claude response timed out.").into(),
            CallError::Decode(_) => tr("Claude 응답을 해석하지 못했습니다.", "Could not interpret the Claude response.").into(),
            _ => tr("Claude 서버에 연결하지 못했습니다.", "Could not connect to the Claude server.").into(),
        })
    }
}

/// 대체 모델이 이어 받은 응답이면, 거절한 모델이 남긴 생각과 도구 호출(마지막 fallback 앞)을 뺀다.
/// 실행해서도, 다시 보내서도 안 된다. fallback 블록 자체와 글은 그대로 둔다.
fn drop_refused_part(content: Vec<Value>) -> Vec<Value> {
    let Some(at) = content.iter().rposition(|b| b["type"] == "fallback") else { return content };
    content
        .into_iter()
        .enumerate()
        .filter(|(i, b)| *i >= at || matches!(b["type"].as_str(), Some("text" | "fallback")))
        .map(|(_, b)| b)
        .collect()
}

#[async_trait(?Send)]
impl Provider for Claude {
    async fn complete(&self, system: &str, log: &[Entry], tools: &[ToolSpec]) -> Result<Turn, ProviderError> {
        let mut body = json!({
            "model": self.cfg.model, "max_tokens": self.cfg.max_tokens, "system": system, "messages": Self::messages(log),
            "tools": tools.iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema}))
                .collect::<Vec<_>>(),
        });
        let bad = |_| ProviderError(tr("Claude 요청을 만들지 못했습니다.", "Could not build the Claude request.").into());
        let reply = if FALLBACK_MODELS.contains(&self.cfg.model.as_str()) {
            // 안전 분류기가 거절하면 서버가 다른 모델로 이어 간다
            body["fallbacks"] = "default".into();
            let params: anthropic::types::beta::messages::MessageCreateParams = serde_json::from_value(body).map_err(bad)?;
            let r = self.client.beta().messages().create(params.betas([FALLBACK_BETA])).await;
            serde_json::to_value(r.map_err(|e| self.error(e))?)
        } else {
            let params: anthropic::types::messages::MessageCreateParams = serde_json::from_value(body).map_err(bad)?;
            let r = self.client.messages().create(params).await;
            serde_json::to_value(r.map_err(|e| self.error(e))?)
        };
        let reply = reply.map_err(|_| ProviderError(tr("Claude 응답을 해석하지 못했습니다.", "Could not interpret the Claude response.").into()))?;
        let content = drop_refused_part(reply["content"].as_array().cloned().unwrap_or_default());
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let (mut text, mut calls) = (Vec::new(), Vec::new());
        for b in &content {
            match b["type"].as_str() {
                Some("text") => text.push(s(&b["text"])),
                Some("tool_use") => calls.push(ToolCall { id: s(&b["id"]), name: s(&b["name"]), args: b["input"].clone() }),
                _ => {}
            }
        }
        let stop_reason = s(&reply["stop_reason"]);
        Ok(Turn {
            text: join(&text),
            calls,
            // 빈 내용은 다시 보낼 수 없다. 원본 대신 기록에서 만든다
            native: (!content.is_empty()).then_some(Value::Array(content)),
            refused: stop_reason == "refusal",
            stop_reason,
        })
    }
}

// ---------------------------------------------------------------- HTTP 공통

enum HttpError {
    Status(StatusCode, Option<String>),
    Timeout,
    Connection,
}

/// JSON을 보내고 JSON을 받는다. 연결 오류와 일시적인 오류는 retries번까지 다시 보낸다.
async fn post_json(
    client: &reqwest::Client, url: &str, headers: &[(&str, &str)], body: &Value, retries: u32,
) -> Result<Value, HttpError> {
    let mut n = 0;
    loop {
        let mut req = client.post(url).json(body);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let mut wait = None;
        let err = match req.send().await {
            Ok(r) if r.status().is_success() => {
                return r.json().await.map_err(|e| if e.is_timeout() { HttpError::Timeout } else { HttpError::Connection });
            }
            Ok(r) => {
                let h = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
                let code = r.status();
                let again = match h("x-should-retry").as_deref() {
                    Some("true") => true,
                    Some("false") => false,
                    _ => matches!(code.as_u16(), 408 | 409 | 429) || code.is_server_error(),
                };
                wait = h("retry-after").and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| *s > 0.0 && *s <= 60.0);
                let v: Value = r.json().await.unwrap_or_default();
                let err = HttpError::Status(code, v["error"]["message"].as_str().map(str::to_string));
                if !again {
                    return Err(err);
                }
                err
            }
            Err(e) if e.is_timeout() => HttpError::Timeout,
            Err(_) => HttpError::Connection,
        };
        if n >= retries {
            return Err(err);
        }
        let wait = wait.unwrap_or_else(|| (0.5 * f64::from(1u32 << n)).min(8.0) * (1.0 - 0.25 * rand::random::<f64>()));
        n += 1;
        tokio::time::sleep(Duration::from_secs_f64(wait)).await;
    }
}

fn http_client(cfg: &AiConfig) -> Result<reqwest::Client, ProviderError> {
    // 키가 다른 주소로 새지 않게 리디렉션을 따라가지 않는다
    reqwest::Client::builder()
        .timeout(Duration::from_secs_f64(cfg.timeout))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ProviderError(tr("AI 연결을 준비하지 못했습니다.", "Could not prepare the AI connection.").into()))
}

// ---------------------------------------------------------------- OpenAI / EXAONE / Upstage / Ollama / Magnitude

/// OpenAI Chat Completions. EXAONE, 업스테이지, Ollama, Magnitude도 OpenAI 호환 주소로 같은 형식을 쓴다.
pub struct OpenAi {
    cfg: AiConfig,
    key: String,
    url: String,
    local: bool,
    client: reqwest::Client,
}

impl OpenAi {
    fn new(cfg: AiConfig, key: &str) -> Result<Self, ProviderError> {
        let local = is_local(&cfg.provider);
        let default = Some(default_url(&cfg.provider)).filter(|u| !u.is_empty()).unwrap_or(OPENAI_URL);
        let base = if cfg.base_url.is_empty() { default } else { &cfg.base_url };
        Ok(OpenAi {
            url: format!("{}/chat/completions", base.trim_end_matches('/')),
            // 로컬 서버는 키를 확인하지 않는다. 아무 값이나 넣는다
            key: if key.is_empty() && local { &cfg.provider } else { key }.to_string(),
            client: http_client(&cfg)?,
            local,
            cfg,
        })
    }

    fn messages(system: &str, log: &[Entry], with_images: bool) -> Vec<Value> {
        let mut out = vec![json!({"role": "system", "content": system})];
        for e in log {
            match e {
                Entry::User { text, images, .. } if images.is_empty() => out.push(json!({"role": "user", "content": text})),
                // 다른 제공사로 이어 온 대화의 이미지. 글만 받는 모델에는 빼고 그 사실을 알린다
                Entry::User { text, images, .. } if !with_images => out.push(json!({"role": "user", "content": format!(
                    "{text}\n\n(The user attached {} image(s) here, but this model cannot read images, so they were not sent.)", images.len()
                )})),
                Entry::User { text, images, .. } => {
                    // 이미지를 글 앞에 둔다(제공사 권장. 요청이 이미지에 관한 것임을 분명히 한다)
                    let mut parts: Vec<Value> =
                        images.iter().map(|i| json!({"type": "image_url", "image_url": {"url": i.data_url()}})).collect();
                    parts.push(json!({"type": "text", "text": text}));
                    out.push(json!({"role": "user", "content": parts}));
                }
                Entry::Assistant { text, calls, .. } => {
                    let content = if text.is_empty() { Value::Null } else { text.as_str().into() };
                    let mut m = json!({"role": "assistant", "content": content});
                    if !calls.is_empty() {
                        let arg = |v: &Value| if v.is_null() { "{}".to_string() } else { v.to_string() };
                        m["tool_calls"] = calls.iter().map(|c| {
                            json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": arg(&c.args)}})
                        }).collect();
                    }
                    out.push(m);
                }
                Entry::Results(rs) => out.extend(rs.iter().map(|r| {
                    let content = if r.is_error { trf!("오류: {}", "Error: {}", r.content) } else { r.content.clone() };
                    json!({"role": "tool", "tool_call_id": r.id, "content": content})
                })),
            }
        }
        out
    }
}

fn parse_args(raw: &Value) -> Value {
    match raw {
        Value::String(s) if s.trim().is_empty() => json!({}),
        Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({"__invalid_json__": head(s, 200)})),
        v => v.clone(),
    }
}

#[async_trait(?Send)]
impl Provider for OpenAi {
    async fn complete(&self, system: &str, log: &[Entry], tools: &[ToolSpec]) -> Result<Turn, ProviderError> {
        let l = label(&self.cfg.provider);
        let mut body = json!({
            "model": self.cfg.model, "messages": Self::messages(system, log, supports_images(&self.cfg.provider)),
            "tools": tools.iter().map(|t| json!({"type": "function", "function": {
                "name": t.name, "description": t.description, "parameters": t.schema}})).collect::<Vec<_>>(),
        });
        if !self.cfg.effort.is_empty() {
            body["reasoning_effort"] = self.cfg.effort.as_str().into();
        }
        let auth = format!("Bearer {}", self.key);
        let r = post_json(&self.client, &self.url, &[("authorization", &auth)], &body, if self.local { 0 } else { 2 }).await;
        let r = r.map_err(|e| {
            ProviderError(match e {
                HttpError::Status(c, m) => match c.as_u16() {
                    401 => trf!("{l} API 키가 올바르지 않습니다.", "The {l} API key is not valid."),
                    // 크레딧 소진, 약관 미동의 등 이유가 여러 가지라 제공사의 설명을 보인다
                    403 => trf!("{l} 사용 권한이 없습니다(HTTP 403): {}", "{l} denied access (HTTP 403): {}", short(m.as_deref()).replace(&self.key, "***")),
                    404 => trf!("{l} 모델을 찾을 수 없습니다: {}", "{l} model not found: {}", self.cfg.model),
                    429 => trf!("{l} 요청 한도를 넘었습니다. 잠시 뒤 다시 시도하세요.", "The {l} rate limit was exceeded. Try again shortly."),
                    400 => trf!("{l}가 요청을 거부했습니다: {}", "{l} rejected the request: {}", short(m.as_deref())),
                    c => trf!("{l} 오류(HTTP {c})", "{l} error (HTTP {c})"),
                },
                HttpError::Timeout => trf!("{l} 응답 시간이 초과됐습니다.", "The {l} response timed out."),
                HttpError::Connection => trf!("{l} 서버에 연결하지 못했습니다.", "Could not connect to the {l} server."),
            })
        })?;
        let choice = &r["choices"][0];
        if !choice.is_object() {
            return perr(trf!("{l} 응답이 비어 있습니다.", "The {l} response is empty."));
        }
        let msg = &choice["message"];
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let calls = msg["tool_calls"].as_array().into_iter().flatten().filter(|t| t["function"].is_object())
            .map(|t| ToolCall { id: s(&t["id"]), name: s(&t["function"]["name"]), args: parse_args(&t["function"]["arguments"]) })
            .collect();
        Ok(Turn {
            text: s(&msg["content"]).trim().to_string(),
            calls,
            native: None,
            stop_reason: s(&choice["finish_reason"]),
            refused: !s(&msg["refusal"]).is_empty(),
        })
    }
}

// ---------------------------------------------------------------- Gemini

pub struct Gemini {
    cfg: AiConfig,
    key: String,
    base: String,
    client: reqwest::Client,
    ids: Cell<u64>,
}

impl Gemini {
    fn new(cfg: AiConfig, key: &str) -> Result<Self, ProviderError> {
        // 모델 이름이 주소의 일부가 된다. 경로를 벗어나는 글자를 막는다
        if !cfg.model.trim_start_matches("models/").chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
            return perr(tr("Gemini 모델 이름이 올바르지 않습니다.", "The Gemini model name is not valid."));
        }
        Ok(Gemini { client: http_client(&cfg)?, cfg, key: key.into(), base: GEMINI_URL.into(), ids: Cell::new(0) })
    }

    fn contents(log: &[Entry]) -> Vec<Value> {
        log.iter()
            .map(|e| match e {
                Entry::User { text, images, .. } => {
                    // 이미지를 글 앞에 둔다(Gemini 문서 권장)
                    let mut parts: Vec<Value> =
                        images.iter().map(|i| json!({"inlineData": {"mimeType": i.media_type, "data": i.data}})).collect();
                    parts.push(json!({"text": text}));
                    json!({"role": "user", "parts": parts})
                }
                Entry::Assistant { native: Some(n), .. } => n.clone(),
                Entry::Assistant { text, calls, .. } => {
                    let mut parts = Vec::new();
                    if !text.is_empty() {
                        parts.push(json!({"text": text}));
                    }
                    parts.extend(calls.iter().map(|c| {
                        json!({"functionCall": {"id": c.id, "name": c.name, "args": object(&c.args)}})
                    }));
                    if parts.is_empty() {
                        parts.push(json!({"text": tr("(빈 응답)", "(empty response)")}));
                    }
                    json!({"role": "model", "parts": parts})
                }
                Entry::Results(rs) => json!({"role": "user", "parts": rs.iter().map(|r| {
                    let response = if r.is_error { json!({"error": r.content}) } else { json!({"output": r.content}) };
                    json!({"functionResponse": {"name": r.name, "id": r.id, "response": response}})
                }).collect::<Vec<_>>()}),
            })
            .collect()
    }
}

#[async_trait(?Send)]
impl Provider for Gemini {
    async fn complete(&self, system: &str, log: &[Entry], tools: &[ToolSpec]) -> Result<Turn, ProviderError> {
        let body = json!({
            "contents": Self::contents(log),
            "systemInstruction": {"parts": [{"text": system}]},
            "generationConfig": {"maxOutputTokens": self.cfg.max_tokens},
            "tools": [{"functionDeclarations": tools.iter().map(|t| {
                json!({"name": t.name, "description": t.description, "parametersJsonSchema": t.schema})
            }).collect::<Vec<_>>()}],
        });
        let url = format!("{}/models/{}:generateContent", self.base, self.cfg.model.trim_start_matches("models/"));
        // 일시적인 오류(429, 5xx, 연결 오류)는 두 번까지 다시 보낸다(OpenAI와 같게)
        let r = post_json(&self.client, &url, &[("x-goog-api-key", &self.key)], &body, 2).await.map_err(|e| {
            ProviderError(match e {
                HttpError::Status(c, _) => match c.as_u16() {
                    401 | 403 => tr("Gemini API 키가 올바르지 않거나 권한이 없습니다.", "The Gemini API key is not valid or lacks permission.").into(),
                    404 => trf!("Gemini 모델을 찾을 수 없습니다: {}", "Gemini model not found: {}", self.cfg.model),
                    429 => tr("Gemini 요청 한도를 넘었습니다. 잠시 뒤 다시 시도하세요.", "The Gemini rate limit was exceeded. Try again shortly.").into(),
                    503 => tr("Gemini 서버가 일시적으로 바쁩니다(HTTP 503). 잠시 뒤 다시 시도하세요.", "The Gemini server is temporarily busy (HTTP 503). Try again shortly.").into(),
                    c @ 400..=499 => trf!("Gemini가 요청을 거부했습니다(HTTP {c}).", "Gemini rejected the request (HTTP {c})."),
                    c => trf!("Gemini 오류(HTTP {c})", "Gemini error (HTTP {c})"),
                },
                _ => tr("Gemini 서버에 연결하지 못했습니다.", "Could not connect to the Gemini server.").into(),
            })
        })?;
        let cand = &r["candidates"][0];
        if !cand["content"].is_object() {
            return Ok(Turn { refused: r["promptFeedback"].is_object(), stop_reason: "blocked".into(), ..Default::default() });
        }
        let mut content = cand["content"].clone();
        let (mut text, mut calls) = (Vec::new(), Vec::new());
        for part in content["parts"].as_array_mut().into_iter().flatten() {
            if let Some(fc) = part.get_mut("functionCall").filter(|f| f.is_object()) {
                self.ids.set(self.ids.get() + 1);
                if fc["id"].as_str().unwrap_or("").is_empty() {
                    fc["id"] = format!("call_{}", self.ids.get()).into(); // 돌려보낼 때 짝이 맞도록
                }
                let s = |k: &str| fc[k].as_str().unwrap_or("").to_string();
                calls.push(ToolCall { id: s("id"), name: s("name"), args: object(&fc["args"]) });
            } else if part["thought"] != true {
                if let Some(t) = part["text"].as_str().filter(|t| !t.is_empty()) {
                    text.push(t.to_string());
                }
            }
        }
        let stop_reason = cand["finishReason"].as_str().unwrap_or("").to_string();
        let refused = stop_reason.contains("SAFETY") || stop_reason.contains("PROHIBITED");
        Ok(Turn { text: join(&text), calls, native: Some(content), stop_reason, refused })
    }
}

// ----------------------------------------------------------------

pub type ProviderFactory = Rc<dyn Fn(&AiConfig, &str) -> Result<Rc<dyn Provider>, ProviderError>>;

pub fn make_provider(cfg: &AiConfig, key: &str) -> Result<Rc<dyn Provider>, ProviderError> {
    if !PROVIDERS.contains(&cfg.provider.as_str()) {
        return perr(tr("지원하지 않는 AI 제공사입니다.", "This AI provider is not supported."));
    }
    if cfg.model.trim().is_empty() {
        return perr(tr("AI 설정에서 모델 이름을 입력하세요.", "Enter a model name in AI settings."));
    }
    if needs_key(&cfg.provider) && key.is_empty() {
        return perr(trf!("AI 설정에서 {} API 키를 저장하세요.", "Save the {} API key in AI settings.", label(&cfg.provider)));
    }
    let cfg = cfg.clone();
    Ok(match cfg.provider.as_str() {
        "anthropic" => Rc::new(Claude::new(cfg, key)?),
        "gemini" => Rc::new(Gemini::new(cfg, key)?),
        _ => Rc::new(OpenAi::new(cfg, key)?),
    })
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
