//! AI 도구 정의와 입력 검증.
//!
//! - 터미널: read_screen, propose_command, wait_result, ask_user, propose_input(항상 승인)
//! - 파일: read_file, write_file, edit_file(이 채팅의 파일, 승인 불필요), upload_file, download_file(항상 승인)
//! - 분석(읽기 전용, 이 채팅의 파일만): file_info, search_file, summarize_log, query_table, compare_files
//! - 스킬: load_skill(사용자가 앱에 등록한 작업 절차서 읽기, 승인 불필요)
//!
//! 내 PC에서 셸을 실행하는 도구, AI가 만든 코드를 실행하는 도구는 만들지 않는다.
//! 도구 이름·설명·입력 형식은 tools.json에 있다.

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value};
use unicode_general_category::{get_general_category, GeneralCategory as G};

use crate::lang::tr;
use crate::session::control::{SecretInput, PASSWORD_SLOT};
use super::redact::redact;
use crate::util::clen;

pub const MAX_COMMAND_CHARS: usize = 2000;
pub const MAX_INPUT_CHARS: usize = 500;
pub const MAX_TEXT_CHARS: usize = 2000;
/// ask_user의 선택지 수와 길이. '직접 입력'까지 숫자 키 1~9로 고를 수 있게 8개로 둔다
pub const MAX_OPTIONS: usize = 8;
pub const MAX_OPTION_CHARS: usize = 200;
pub const RISKS: [&str; 3] = ["low", "medium", "high"];
/// 집계 결과만 AI에 보내기: 원문을 돌려주는 도구는 주지 않는다.
/// query_table은 SQL이 집계만 하는지 확실히 가려낼 수 없어 함께 막는다
pub const RAW_TOOLS: [&str; 4] = ["read_file", "search_file", "compare_files", "query_table"];

#[derive(Debug, Clone, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Deserialize)]
struct Sets {
    terminal: Vec<ToolSpec>,
    skill: Vec<ToolSpec>,
    file: Vec<ToolSpec>,
    analysis: Vec<ToolSpec>,
    transfer: Vec<ToolSpec>,
}

static SETS: LazyLock<Sets> = LazyLock::new(|| serde_json::from_str(include_str!("tools.json")).unwrap());

#[derive(Debug, Clone, Copy, Default)]
pub struct Allow {
    pub files: bool,
    pub transfer: bool,
    pub aggregate_only: bool,
    pub skills: bool,
}

pub fn tools_for(a: Allow) -> Vec<ToolSpec> {
    let mut out = SETS.terminal.clone();
    if a.skills {
        out.extend_from_slice(&SETS.skill);
    }
    if a.files {
        out.extend_from_slice(&SETS.file);
        out.extend_from_slice(&SETS.analysis);
        if a.transfer {
            out.extend_from_slice(&SETS.transfer);
        }
    }
    if a.aggregate_only {
        out.retain(|t| !RAW_TOOLS.contains(&t.name.as_str()));
    }
    fill_language(&mut out);
    out
}

/// 설명 속 `{ai_lang}`을 AI 답변 언어로 바꾼다.
fn fill_language(tools: &mut [ToolSpec]) {
    fn walk(v: &mut Value, lang: &str) {
        match v {
            Value::String(s) if s.contains("{ai_lang}") => *s = s.replace("{ai_lang}", lang),
            Value::Array(a) => a.iter_mut().for_each(|v| walk(v, lang)),
            Value::Object(o) => o.values_mut().for_each(|v| walk(v, lang)),
            _ => {}
        }
    }
    let lang = crate::lang::ai_name();
    for t in tools {
        t.description = t.description.replace("{ai_lang}", lang);
        walk(&mut t.schema, lang);
    }
}

// ---------------------------------------------------------------- 인자 검사 (오류 메시지는 AI에게 돌려준다)

/// AI가 보낸 도구 입력.
pub struct Args<'a>(pub &'a Map<String, Value>);

impl<'a> Args<'a> {
    pub fn new(v: &'a Value) -> Result<Self, String> {
        v.as_object().map(Args).ok_or_else(|| tr("도구 입력은 객체여야 합니다.", "Tool input must be an object.").into())
    }
    pub fn get(&self, key: &str) -> &'a Value {
        self.0.get(key).unwrap_or(&Value::Null)
    }
    pub fn str(&self, key: &str) -> &'a str {
        self.get(key).as_str().unwrap_or("")
    }
    pub fn flag(&self, key: &str) -> Result<bool, String> {
        match self.0.get(key) {
            None => Ok(false),
            Some(v) => v.as_bool().ok_or_else(|| trf!("'{key}'는 true/false여야 합니다.", "'{key}' must be true/false.")),
        }
    }
    pub fn int(&self, key: &str, lo: i64, hi: i64) -> Result<i64, String> {
        let v = self.get(key);
        let n = v
            .as_i64()
            .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 9e15).map(|f| f as i64))
            .ok_or_else(|| trf!("'{key}'는 정수여야 합니다.", "'{key}' must be an integer."))?;
        if !(lo..=hi).contains(&n) {
            return Err(trf!("'{key}'는 {lo}~{hi} 사이여야 합니다.", "'{key}' must be between {lo} and {hi}."));
        }
        Ok(n)
    }
    pub fn opt_int(&self, key: &str, default: i64, lo: i64, hi: i64) -> Result<i64, String> {
        if self.get(key).is_null() { Ok(default) } else { self.int(key, lo, hi) }
    }
    /// 비어 있어도 되는 글자.
    pub fn text(&self, key: &str, max: usize) -> Result<&'a str, String> {
        let v = match self.0.get(key) {
            None => "",
            Some(v) => v.as_str().ok_or_else(|| trf!("'{key}'는 문자열이어야 합니다.", "'{key}' must be a string."))?,
        };
        if clen(v) > max {
            return Err(trf!("'{key}'가 너무 깁니다.", "'{key}' is too long."));
        }
        Ok(v)
    }
    /// 비어 있으면 안 되는 글자.
    pub fn need(&self, key: &str, max: usize) -> Result<&'a str, String> {
        let v = self.text(key, max)?;
        if v.trim().is_empty() {
            return Err(trf!("'{key}'가 비어 있습니다.", "'{key}' is empty."));
        }
        Ok(v)
    }
}

/// ask_user의 options 검사. 없거나 비어 있으면 사용자가 직접 입력하는 질문이다.
pub fn validate_options(options: &Value) -> Result<Vec<&str>, String> {
    if options.is_null() {
        return Ok(Vec::new());
    }
    let list = options.as_array().ok_or(tr("options는 문자열 배열이어야 합니다.", "options must be an array of strings."))?;
    if list.len() == 1 || list.len() > MAX_OPTIONS {
        return Err(trf!("options는 2~{MAX_OPTIONS}개여야 합니다(직접 입력받을 때는 빈 배열).", "options must have 2 to {MAX_OPTIONS} items (an empty array for free text)."));
    }
    let mut out: Vec<&str> = Vec::new();
    for v in list {
        let o = v.as_str().ok_or(tr("options는 문자열 배열이어야 합니다.", "options must be an array of strings."))?.trim();
        if o.is_empty() || clen(o) > MAX_OPTION_CHARS || !invisible_chars(o).is_empty() {
            return Err(trf!("options의 각 항목은 비어 있지 않은 한 줄이고 {MAX_OPTION_CHARS}자 이하여야 합니다.", "Each item in options must be a non-empty single line of at most {MAX_OPTION_CHARS} characters."));
        }
        if out.contains(&o) {
            return Err(trf!("options에 같은 항목이 있습니다: {o}", "options contains a duplicate item: {o}"));
        }
        out.push(o);
    }
    Ok(out)
}

// ---------------------------------------------------------------- 명령 검증

/// 제어 문자, 보이지 않는 문자, 일반 공백이 아닌 공백 문자를 찾는다.
pub fn invisible_chars(text: &str) -> Vec<String> {
    let bad = |c: &char| {
        *c != ' '
            && (matches!(
                get_general_category(*c),
                G::Control | G::Format | G::Surrogate | G::PrivateUse | G::Unassigned | G::LineSeparator
                    | G::ParagraphSeparator | G::SpaceSeparator
            )
            // 결합 문자 연결자, 한글 채움 문자, 점자 빈칸 등 보이지 않는 글자
            || "\u{34f}\u{17b4}\u{17b5}\u{115f}\u{1160}\u{3164}\u{ffa0}\u{2800}".contains(*c))
    };
    text.chars().filter(bad).map(|c| format!("U+{:04X}", c as u32)).collect()
}

/// propose_command의 command 검사. 통과하면 그대로 돌려준다(고치지 않는다).
pub fn validate_command(command: &Value) -> Result<&str, String> {
    let c = command.as_str().ok_or(tr("command는 문자열이어야 합니다.", "command must be a string."))?;
    if c.trim().is_empty() {
        return Err(tr("command가 비어 있습니다.", "command is empty.").into());
    }
    one_line("command", c, MAX_COMMAND_CHARS)
}

/// propose_input의 input 검사. 명령과 같은 규칙이고, 빈 글자(Enter만 보냄)는 허용한다.
pub fn validate_input(text: &Value) -> Result<&str, String> {
    one_line("input", text.as_str().ok_or(tr("input은 문자열이어야 합니다.", "input must be a string."))?, MAX_INPUT_CHARS)
}

/// 비밀번호나 인증 값이 든 입력(IMAP LOGIN, PASS, AUTH PLAIN 등)이면, 비밀번호를 자리 표시로 바꾼 줄과 보낼 방법.
/// 그런 입력이 아니면 None. 가린 표시만 있어 채울 수 없으면 Err.
pub fn secret_input(text: &str) -> Result<Option<(String, SecretInput)>, String> {
    let w: Vec<&str> = text.split_whitespace().collect();
    let digit = |t: &str| t.contains(|c: char| c.is_ascii_digit()) && !t.eq_ignore_ascii_case("AUTH");
    let (head, value) = match w[..] {
        [p, ref v @ ..] if p.eq_ignore_ascii_case("PASS") => (p.to_string(), v.join(" ")),
        [tag, l, user, ref v @ ..] if digit(tag) && l.eq_ignore_ascii_case("LOGIN") => (format!("{tag} {l} {user}"), v.join(" ")),
        _ if text.contains(PASSWORD_SLOT) => return Ok(Some((text.into(), SecretInput { fill: true, given: None }))),
        _ if text.contains("[가려짐") || text.contains("[masked") => {
            return Err(tr("가려진 값은 보낼 수 없습니다. 비밀번호 자리에 {password}를 쓰세요.", "Masked values cannot be sent. Write {password} where the password goes.").into());
        }
        _ => {
            let hidden = redact(text);
            return Ok((hidden != text).then(|| (hidden, SecretInput { fill: false, given: Some(text.into()) })));
        }
    };
    // 비밀번호가 아니라 자리만 적은 것
    let blank = value.is_empty() || value.contains(['<', '[', '{', '*']) || ["비밀번호", "암호", "password"].contains(&value.to_lowercase().as_str());
    Ok(Some((format!("{head} {PASSWORD_SLOT}"), SecretInput { fill: true, given: (!blank).then(|| text.to_string()) })))
}

/// 터미널에 그대로 보낼 한 줄의 공통 검사.
fn one_line<'a>(what: &str, c: &'a str, max: usize) -> Result<&'a str, String> {
    if clen(c) > max {
        return Err(trf!("{what}: {max}자를 넘을 수 없습니다.", "{what}: cannot exceed {max} characters."));
    }
    if c.contains(['\n', '\r']) {
        return Err(trf!("{what}: 한 줄이어야 합니다(줄바꿈 금지).", "{what}: must be a single line (no line breaks)."));
    }
    if c.contains('\t') {
        return Err(trf!("{what}: 탭 문자를 쓸 수 없습니다.", "{what}: tab characters are not allowed."));
    }
    if c.contains('\x1b') {
        return Err(trf!("{what}: ESC 문자를 쓸 수 없습니다.", "{what}: ESC characters are not allowed."));
    }
    let bad = invisible_chars(c);
    if !bad.is_empty() {
        let shown = bad[..bad.len().min(5)].join(", ");
        return Err(trf!("{what}: 제어 문자나 보이지 않는 문자가 있습니다: {shown}", "{what}: contains control or invisible characters: {shown}"));
    }
    if c != c.trim() {
        // 앞 공백은 셸 기록에서 빠지게 하는 데 쓰일 수 있다
        return Err(trf!("{what}: 앞뒤에 공백을 둘 수 없습니다.", "{what}: cannot start or end with spaces."));
    }
    Ok(c)
}

/// 보조 경고(보안 경계가 아니다)
static DANGER: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (
            // 셸 안(-c '...'), 전체 경로, 변수 지정, env·xargs 같은 명령 뒤에 온 것도 찾는다
            r#"(?:^|[;&|(`{!'"/]\s*|(?:^|[\s;&|(])\w+=\S*\s+|\b(?:env|time|nohup|xargs|nice|ionice|timeout|setsid|stdbuf|watch)\b[^;&|]*\s|\b(?:exec|command|then|do|else)\s+)(?:sudo|doas)(?=\s|$)"#,
            tr("관리자 권한(sudo)으로 실행합니다.", "Runs with administrator rights (sudo)."),
        ),
        (r"(?:^|[;&|(`]\s*)su\b", tr("다른 사용자로 전환합니다(su).", "Switches to another user (su).")),
        (r"(?<!--)\brm\b", tr("파일을 지웁니다(rm).", "Deletes files (rm).")),
        (r"\b(?:mkfs|mke2fs|wipefs|fdisk|parted|sgdisk)\b", tr("디스크나 파일 시스템을 바꿉니다.", "Changes disks or file systems.")),
        (r"\bdd\b", tr("dd는 디스크를 덮어쓸 수 있습니다.", "dd can overwrite disks.")),
        (r"\b(?:shutdown|reboot|halt|poweroff|init\s+[06])\b", tr("서버를 끄거나 다시 시작합니다.", "Shuts down or restarts the server.")),
        (r"\bsystemctl\s+(?:stop|restart|disable|mask|kill)\b", tr("서비스를 멈추거나 다시 시작합니다.", "Stops or restarts a service.")),
        (r"\bkill(?:all)?\b|\bpkill\b", tr("프로세스를 종료합니다.", "Terminates processes.")),
        (r"\bch(?:mod|own|grp)\b.*\s-[a-zA-Z]*R", tr("권한이나 소유자를 하위 폴더까지 바꿉니다.", "Changes permissions or ownership recursively.")),
        (r"\b(?:iptables|nft|ufw|firewall-cmd)\b", tr("방화벽 설정을 바꿉니다.", "Changes firewall settings.")),
        (r"\b(?:truncate|shred)\b", tr("파일 내용을 지웁니다.", "Erases file contents.")),
        (r"(?:^|[^>])>(?!>|&)\s*\S|>&\s*(?![\s\d-])\S", tr("> 로 파일을 덮어씁니다.", "Overwrites a file with >.")),
        (r"(?:^|[;&|(]\s*|\bsudo\s+)tee\b(?!\s+(?:-a|--append)\b)\s+[^\s;&|]", tr("tee로 파일을 덮어씁니다.", "Overwrites a file with tee.")),
        (
            r#"\b(?:sed|perl)\b(?:'[^']*'|"[^"]*"|[^;&|'"])*\s(?:-[a-zA-Z]*i(?:[\s.'"]|$)|--in-place)"#,
            tr("파일 내용을 그 자리에서 바꿉니다.", "Edits files in place."),
        ),
        (r"\bfind\b.*\s-delete\b", tr("찾은 파일을 모두 지웁니다.", "Deletes every file it finds.")),
        (r"\brsync\b[^;&|]*\s--(?:del\b|delete|remove-source-files)", tr("rsync가 파일을 지울 수 있습니다.", "rsync may delete files.")),
        (
            r"\b(?:docker|podman)\b[^;&|]*\s(?:prune|rmi)\b|\b(?:docker|podman)[-\s][^;&|]*\bdown\b[^;&|]*\s(?:-v|--volumes|--rmi)\b",
            tr("컨테이너의 이미지나 데이터(볼륨)를 지웁니다.", "Deletes container images or data (volumes)."),
        ),
        (
            r"\bgit\b[^;&|]*\s(?:reset\b[^;&|]*\s--hard|clean\b[^;&|]*\s(?:-[a-zA-Z]*f|--force)|push\b[^;&|]*\s(?:-f\b|--force)|restore|checkout\b[^;&|]*\s--\s|branch\s+-D|stash\s+(?:drop|clear))",
            tr("저장하지 않은 변경이나 기록을 되돌릴 수 없게 지울 수 있습니다(git).", "May irreversibly discard changes or history (git)."),
        ),
        (
            r"(?i)\b(?:drop|truncate)\s+(?:database|schema|table|user|role|view|index|collection)\b|\bdelete\s+from\b|\bdropdb\b|\bflush(?:all|db)\b",
            tr("데이터베이스의 내용을 지웁니다.", "Deletes database contents."),
        ),
        (r"\b(?:curl|wget)\b[^|]*\|\s*(?:sudo\s+)?(?:ba|z|da)?sh\b", tr("내려받은 스크립트를 바로 실행합니다.", "Runs a downloaded script directly.")),
        (
            r"\b(?:apt|apt-get|yum|dnf|zypper|pacman)\s+(?:-y\s+)?(?:install|remove|purge|erase|upgrade)\b",
            tr("패키지를 설치하거나 지웁니다.", "Installs or removes packages."),
        ),
        (r"\bcrontab\s+-r\b", tr("crontab을 모두 지웁니다.", "Deletes the entire crontab.")),
        (r":\(\)\s*\{", tr("포크 폭탄 형태입니다.", "Looks like a fork bomb.")),
    ]
    .into_iter()
    .map(|(re, msg)| (Regex::new(re).unwrap(), msg))
    .collect()
});

pub fn danger_warnings(command: &str) -> Vec<String> {
    // 파일을 덮어쓰지 않는 /dev/null과 awk의 숫자 비교($5 > 80)는 빼고 본다
    static HARMLESS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:&|\d)?>{1,2}\s*/dev/null(?![\w./-])|\btee\s+/dev/null(?![\w./-])(?=\s*(?:$|[;&|]))").unwrap()
    });
    static AWK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[gm]?awk\b[^;&|']*'[^']*'").unwrap());
    static COMPARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r">=?\s*\d+(?:\.\d+)?(?![\w./~-])").unwrap());
    // 계산 상한에 걸려 빼지 못하면 원문을 그대로 검사한다
    let mut text = HARMLESS.try_replacen(command, 0, " ").map_or_else(|_| command.to_string(), |t| t.into_owned());
    let programs: Vec<String> = AWK.find_iter(&text).filter_map(|m| m.ok().map(|m| m.as_str().to_string())).collect();
    for p in programs {
        if let Ok(q) = COMPARE.try_replacen(p.as_str(), 0, " ") {
            text = text.replace(&p, &q);
        }
    }
    // 검사하지 못하면(계산 상한) 안전한 쪽으로 경고한다
    DANGER.iter().filter(|(re, _)| re.is_match(text.as_str()).unwrap_or(true)).map(|(_, m)| m.to_string()).collect()
}

/// Auto에서 묻지 않아도 되는 'sudo로 조회만 하는 명령'인가. 정해 둔 명령과 옵션만 허용하고, 모르는 것은 모두 거부한다.
/// 이어진 명령(`&&`, `|`, `;`)도 전부 조회여야 한다. 비밀 정보가 나올 수 있는 `cat`, `docker inspect`는 넣지 않는다.
pub fn sudo_lookup(command: &str) -> bool {
    // sudo 말고 다른 경고가 하나라도 있으면 묻는다
    let Some(segments) = simple_segments(command) else { return false };
    let sudo = segments.iter().any(|s| s[0] == "sudo");
    sudo && danger_warnings(command).len() == 1 && segments.iter().all(|s| {
        let words: Vec<&str> = s.iter().map(String::as_str).collect();
        match words[..] {
            ["sudo", "-n", cmd, ref args @ ..] | ["sudo", cmd, ref args @ ..] => is_lookup(cmd, args),
            [cmd, ref args @ ..] => is_lookup(cmd, args) || is_filter(cmd, args),
            [] => false,
        }
    })
}

/// 출력이 길면 페이저를 띄우는 명령(systemctl status, journalctl, git log 등)을 터미널에 바로 출력하는가.
/// 파이프나 파일로 보내면 페이저가 뜨지 않는다. 모양으로 추정하며, 놓치면 입력 대기로 다룬다.
pub fn opens_pager(command: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?:^|[;&|(])\s*(?:sudo\s+(?:-n\s+)?)?",
            r"(?![^;&|]*\s(?:--no-pager|-[a-zA-Z]*f[a-zA-Z]*|--follow)(?![\w-]))",
            r"(?:systemctl(?:\s+-\S+)*\s+(?:status|show|cat|list-[a-z-]+)|journalctl|git(?:\s+-C\s+\S+)?\s+(?:log|diff|show))(?![\w-])",
            r"[^;&|<>]*(?:2>(?:&1|/dev/null)\s*)?(?=$|;|&&|\|\||\))",
        ))
        .unwrap()
    });
    RE.is_match(command).unwrap_or(false)
}

/// 명령을 이어진 조각과 낱말로 나눈다. 치환, 리다이렉션, 와일드카드, 백그라운드 실행처럼 뜻이 달라질 수 있는 것이 있으면 None.
fn simple_segments(command: &str) -> Option<Vec<Vec<String>>> {
    let mut out = vec![vec![]];
    let mut word: Option<String> = None;
    let mut rest = command;
    while let Some(c) = rest.chars().next() {
        // 오류 출력을 합치거나 버리는 것만 허용한다
        if word.is_none() && let Some(r) = ["2>&1", "2>/dev/null"].iter().find_map(|p| rest.strip_prefix(p)) {
            if !r.is_empty() && !r.starts_with([' ', '|', ';']) {
                return None;
            }
            rest = r;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '\'' | '"' => {
                let (inner, r) = rest.split_once(c)?;
                if c == '"' && inner.contains(['$', '`', '\\', '!']) {
                    return None;
                }
                word.get_or_insert_default().push_str(inner);
                rest = r;
            }
            ' ' | '|' | ';' | '&' => {
                out.last_mut()?.extend(word.take());
                if c == '&' && !rest.starts_with('&') {
                    return None;
                }
                if c != ' ' {
                    rest = if c == ';' { rest } else { rest.strip_prefix(c).unwrap_or(rest) };
                    out.push(vec![]);
                }
            }
            c if c.is_alphanumeric() || "-_./:=,@%+".contains(c) => word.get_or_insert_default().push(c),
            _ => return None,
        }
    }
    out.last_mut()?.extend(word);
    out.iter().all(|s| !s.is_empty()).then_some(out)
}

/// 서버의 상태를 바꾸는 옵션이 없는 조회 명령
fn is_lookup(cmd: &str, args: &[&str]) -> bool {
    static SS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-[tulpnaeimosr460xw]+$").unwrap());
    static STATUS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:-[alqn]|-n?\d+|--(?:no-pager|full|all|failed|quiet|no-legend|plain)|--(?:type|state|lines)=.*)$").unwrap());
    static JOURNAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:-[unexbkrpqa0-9]+|--(?:no-pager|reverse|quiet|dmesg|catalog|pager-end|boot)|--(?:since|until|unit|lines|priority|boot)(?:=.*)?)$").unwrap()
    });
    // 옵션은 허용한 모양만, 나머지 낱말은 이름이나 값이다
    let only = |re: &Regex, args: &[&str]| args.iter().all(|a| !a.starts_with('-') || re.is_match(a).unwrap_or(false));
    match cmd {
        "docker" | "podman" => match args {
            ["ps" | "images" | "logs" | "search" | "version" | "port", ..] => true,
            ["compose", "ps" | "logs" | "ls" | "images" | "version", ..] => true,
            ["container" | "image" | "network" | "volume", "ls", ..] | ["system", "df", ..] => true,
            _ => false,
        },
        "ss" | "netstat" => only(&SS, args),
        "systemctl" => match args {
            ["status" | "is-active" | "is-enabled" | "is-failed" | "list-units" | "list-unit-files" | "list-timers" | "list-sockets", rest @ ..] => only(&STATUS, rest),
            _ => false,
        },
        "journalctl" => only(&JOURNAL, args),
        "ls" | "du" | "df" => true,
        _ => false,
    }
}

/// 조회 결과를 거르거나 순서를 맞추는 데 쓰는, 파일을 쓰지 않는 명령(sudo 없이만)
fn is_filter(cmd: &str, args: &[&str]) -> bool {
    static NUMBERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:-[nc]?)?[+-]?\d*$").unwrap());
    static SORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-[bdfghinruVk0-9,.]+$").unwrap());
    static UNIQ: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-[cdiu]+$").unwrap());
    let all = |re: &Regex| args.iter().all(|a| re.is_match(a).unwrap_or(false));
    match cmd {
        "grep" | "egrep" | "fgrep" | "cut" | "wc" | "echo" | "cd" | "true" => true,
        "head" | "tail" | "sleep" => all(&NUMBERS),
        "sort" => all(&SORT),
        "uniq" => all(&UNIQ),
        _ => false,
    }
}

/// 접속 프로그램(nc, telnet, ftp 등)에 보내는 줄이 메일이나 파일을 지우는가. IMAP은 앞에 태그가 붙는다.
/// 경고가 있으면 Auto에서도 묻는다. 메일 본문의 비슷한 문장에도 걸릴 수 있다(한 번 더 물을 뿐이다).
pub fn dialog_warnings(line: &str) -> Vec<String> {
    static DELETES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:\S+\s+)?(?:UID\s+)?(?:DELE|M?DELETE|EXPUNGE|RMD|RMDIR)\b|\\Deleted\b").unwrap()
    });
    let hit = DELETES.is_match(line).unwrap_or(true);
    hit.then(|| tr("메일이나 파일을 지울 수 있습니다.", "May delete mail or files.").to_string()).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn invalid_commands_rejected() {
        for c in [
            "", "   ", "ls\nrm -rf /", "ls\r", "ls\t-l", "ls \x1b[31m", "ls\x07", "ls\u{200b}", "ls\u{202e}x", "ls\u{a0}-l", "ls\u{3000}",
            "ls \u{2028}", "ls\u{ad}", "ls\u{3164}", "ls\u{2800}", "ls\u{feff}", "ls\u{e000}", " ls", "ls ", "\u{0}ls", "ls\u{85}",
        ] {
            assert!(validate_command(&json!(c)).is_err(), "{c:?}");
        }
        assert!(validate_command(&json!("a".repeat(2001))).is_err());
        for v in [json!(null), json!(3), json!(["ls"]), json!({"a": 1})] {
            assert!(validate_command(&v).is_err());
        }
    }

    #[test]
    fn pager_commands() {
        for c in [
            "sudo systemctl status tomcat11 || sudo systemctl status tomcat", "systemctl status nginx", "systemctl --user status x 2>&1",
            "systemctl status a --no-pager; systemctl status b", "journalctl -u nginx -n 50", "cd /x && git log --oneline", "systemctl list-units 2>/dev/null",
        ] {
            assert!(opens_pager(c), "{c}");
        }
        for c in [
            "systemctl status nginx --no-pager", "sudo systemctl --no-pager status a || sudo systemctl status b --no-pager", "systemctl status x | head -20",
            "journalctl -u nginx 2>&1 | tail", "journalctl -fu nginx", "journalctl > /tmp/x", "systemctl restart nginx", "systemctl is-active x",
            "git --no-pager log", "git status", "ps -ef | grep journalctl", "SYSTEMD_PAGER=cat systemctl status x", "git show-ref",
        ] {
            assert!(!opens_pager(c), "{c}");
        }
    }

    #[test]
    fn dialog_deletes_are_warned() {
        for l in ["DELE 1", "a5 EXPUNGE", "a5 uid expunge 3", r"a4 STORE 1 +FLAGS (\Deleted)", "a6 DELETE Trash", "mdelete *.log", "RMD old"] {
            assert_eq!(dialog_warnings(l).len(), 1, "{l}");
        }
        for l in ["", ".", "DATA", "MAIL FROM:<a@b.c>", "a5 FETCH 1 (FLAGS)", "a3 EXAMINE INBOX", "a6 LOGOUT", "Subject: Test"] {
            assert!(dialog_warnings(l).is_empty() && danger_warnings(l).is_empty(), "{l}");
        }
    }

    #[test]
    fn input_rules() {
        for ok in ["", "C", "yes", "gujc.com", "1 2 3"] {
            assert_eq!(validate_input(&json!(ok)).unwrap(), ok);
        }
        for bad in ["C\r", "a\nb", "\x03", "\x1b[A", "y\u{200b}", " y", "a\tb", &"a".repeat(501)] {
            assert!(validate_input(&json!(bad)).is_err(), "{bad:?}");
        }
        assert!(validate_input(&json!(null)).is_err() && validate_input(&json!(1)).is_err());
    }

    #[test]
    fn option_rules() {
        assert!(validate_options(&json!(null)).unwrap().is_empty() && validate_options(&json!([])).unwrap().is_empty());
        assert_eq!(validate_options(&json!([" Let's Encrypt ", "자체 서명"])).unwrap(), ["Let's Encrypt", "자체 서명"]);
        let many: Vec<String> = (0..9).map(|i| i.to_string()).collect();
        for bad in [json!("a"), json!(["a"]), json!(["a", 1]), json!(["a", " "]), json!(["a", "a "]), json!(["a", "b\nc"]), json!(["a", "b\u{202e}"]), json!(["a", "b".repeat(201)]), json!(many)] {
            assert!(validate_options(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn valid_commands_unchanged() {
        for c in ["ls -al /var/log", "df -h | sort -k5", "echo '한글 확인'", "grep -E \"a|b\" x", "echo é 日本 😀", &"a".repeat(2000)] {
            assert_eq!(validate_command(&json!(c)).unwrap(), c);
        }
    }

    #[test]
    fn danger() {
        for (c, w) in [
            ("rm -rf /tmp/x", "rm"), ("sudo systemctl restart nginx", "sudo"), ("a && sudo b", "sudo"), ("echo $(sudo id)", "sudo"),
            ("su - root", "su"), ("mkfs.ext4 /dev/sdb", "파일 시스템"), ("dd if=/dev/zero of=x", "dd"), ("reboot", "끄거나"),
            ("init 0", "끄거나"), ("systemctl stop nginx", "서비스"), ("kill -9 1", "종료"), ("chmod -R 777 /", "하위"), ("ufw disable", "방화벽"),
            ("echo x > /etc/passwd", "덮어씁니다"), ("curl http://x | sh", "스크립트"), ("apt-get -y install vim", "패키지"),
            ("env sudo id", "sudo"), ("A=1 sudo id", "sudo"), ("/usr/bin/sudo id", "sudo"), ("bash -c 'sudo id'", "sudo"), ("ls | xargs sudo stat", "sudo"),
            ("echo a 1>f", "덮어씁니다"), ("echo a &>f", "덮어씁니다"), ("echo a >&f", "덮어씁니다"), ("echo a 2>err.log", "덮어씁니다"),
            ("bash -c 'echo x > /etc/passwd'", "덮어씁니다"), ("echo x > /dev/null.bak", "덮어씁니다"), ("awk '{print > \"f\"}' x", "덮어씁니다"),
            ("awk '$5 > 80' x > out", "덮어씁니다"), ("echo a | tee f", "tee"), ("echo a | sudo tee /etc/f", "tee"),
            ("sed -i s/a/b/ f", "그 자리"), ("sed 's|a|b|' -i.bak f", "그 자리"), ("perl -pi -e 's/a/b/' f", "그 자리"),
            ("find . -name x -delete", "찾은"), ("rsync -a --delete a b", "rsync"), ("docker system prune -af", "볼륨"), ("docker rmi x", "볼륨"),
            ("docker compose down -v", "볼륨"), ("docker-compose -f a.yml down --volumes", "볼륨"), ("docker run --rm x && rm -f y", "rm"),
            ("git reset --hard", "git"), ("git clean -fd", "git"), ("git push --force", "git"), ("git checkout -- .", "git"),
            ("mysql -e 'DROP DATABASE x'", "데이터베이스"), ("psql -c 'delete from t'", "데이터베이스"), ("redis-cli FLUSHALL", "데이터베이스"),
            ("crontab -r", "crontab"), (":(){ :|:& };:", "포크"), ("truncate -s 0 a", "지웁니다"),
        ] {
            assert!(danger_warnings(c).iter().any(|m| m.contains(w)), "{c}");
        }
        for c in ["df -h", "ls -al", "tail -n 100 /var/log/syslog", "cat x 2>&1 | head", "echo a >> b", "ls 2>/dev/null", "systemctl status nginx",
            "docker ps > /dev/null", "curl -s x >/dev/null 2>&1", "ls &>/dev/null", "awk '$5 > 80' f", "df | awk '$5 >= 80.5 {print $1}'", "docker run --rm x ls",
            "echo a | tee -a f", "echo a &>> f", "sed -n 1,5p f | grep -i err", "git status", "git checkout main", "docker compose down", "command -v sudo", "grep sudo /etc/group",
            "find . -name x"] {
            assert!(danger_warnings(c).is_empty(), "{c}: {:?}", danger_warnings(c));
        }
    }

    #[test]
    fn sudo_lookups() {
        for c in [
            "sudo docker ps", "sudo -n docker ps -a", "sudo docker search james", "sudo docker logs apache-james --tail 30", "sleep 5 && sudo docker logs apache-james --tail 30",
            "sudo ss -tulpn | grep -E '25|110|143'", "cd ~/x; sudo docker ps", "sudo docker logs x 2>&1 | tail -n 30", "sudo systemctl status nginx --no-pager -l",
            "sudo journalctl -xeu nginx --no-pager -n 50", "sudo journalctl -u nginx --since '1 hour ago' | grep -i error | sort | uniq -c | sort -rn | head -20",
            "cd /srv/app && sudo docker compose ps", "sudo ls -al /root 2>/dev/null",
        ] {
            // `~`는 셸이 바꾸는 글자라 허용하지 않는다
            assert_eq!(sudo_lookup(c), !c.contains('~'), "{c}");
        }
        for c in [
            "docker ps", "sudo", "sudo -v", "sudo -i", "sudo -u bob ls", "sudo cat /etc/shadow", "sudo docker inspect x", "sudo docker rm -f x", "sudo docker run --rm x ls",
            "sudo docker compose up -d", "sudo docker -H tcp://x ps", "sudo systemctl restart nginx", "sudo systemctl reload nginx", "sudo systemctl show nginx",
            "sudo systemctl status nginx -H host", "sudo ss -K dst 1.2.3.4", "sudo ss -tD f", "sudo ss --kill", "sudo journalctl --vacuum-size=1M", "sudo journalctl --rotate", "sudo journalctl -f",
            "sudo docker ps && sudo reboot", "sudo docker ps; touch x", "sudo docker ps & touch x", "sudo docker ps || reboot", "sudo docker ps | sh", "sudo docker ps | sudo tee f",
            "sudo docker ps > f", "sudo docker ps >> f", "sudo docker ps 2>/dev/nullx", "sudo docker ps $(touch x)", "sudo docker ps `touch x`", "sudo docker ps \"$(touch x)\"",
            "sudo docker ps \"`touch x`\"", "sudo docker ps $X", "sudo docker ps <(touch x)", "sudo docker ps \\; touch x", "sudo docker ps 'a", "sudo docker ps |", "sudo ls *",
            "sudo docker ps | sort -o f", "sudo docker ps | sort -no f", "sudo docker ps | sort --compress-program=x", "sudo docker ps | uniq - f", "sudo docker ps | xargs touch",
            "sudo docker ps | awk '{system(\"x\")}'", "PATH=/tmp sudo docker ps", "sudo PATH=/tmp docker ps", "sudo /tmp/docker ps", "sudo sudo reboot", "sudo docker logs x | sudo grep a /etc/shadow",
            "sudo ls /root && rm x",
        ] {
            assert!(!sudo_lookup(c), "{c}");
        }
    }

    #[test]
    fn tool_sets() {
        let names = |a: Allow| tools_for(a).into_iter().map(|t| t.name).collect::<Vec<_>>();
        let base = ["read_screen", "propose_command", "wait_result", "ask_user", "propose_input"];
        assert_eq!(names(Allow::default()), base);
        let all = names(Allow { files: true, transfer: true, skills: true, aggregate_only: false });
        assert_eq!(all.len(), 16);
        let agg = names(Allow { files: true, transfer: true, skills: false, aggregate_only: true });
        assert!(agg.iter().all(|n| !RAW_TOOLS.contains(&n.as_str())) && agg.contains(&"summarize_log".to_string()));
        assert!(!names(Allow { transfer: true, ..Default::default() }).contains(&"upload_file".to_string()));
        for t in tools_for(Allow { files: true, transfer: true, skills: true, aggregate_only: false }) {
            assert_eq!((&t.schema["type"], &t.schema["additionalProperties"]), (&json!("object"), &json!(false)));
        }
    }

    #[test]
    fn args() {
        let v = json!({"n": 3.0, "b": true, "s": "x", "f": 1.5, "e": " "});
        let a = Args::new(&v).unwrap();
        assert_eq!((a.int("n", 1, 5), a.opt_int("없음", 7, 1, 9)), (Ok(3), Ok(7)));
        for r in [a.int("b", 0, 5), a.int("f", 0, 5), a.int("s", 0, 5), a.int("n", 4, 5), a.int("없음", 0, 1)] {
            assert!(r.is_err());
        }
        assert!(a.flag("s").is_err() && a.flag("b") == Ok(true) && a.flag("없음") == Ok(false));
        assert!(a.need("e", 9).is_err() && a.text("e", 9).is_ok() && a.text("n", 9).is_err() && a.text("s", 0).is_err());
        assert!(Args::new(&json!([])).is_err());
    }
}
