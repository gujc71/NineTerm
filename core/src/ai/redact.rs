//! AI에 보내거나 저장하기 전에 비밀로 보이는 값을 가린다.
//!
//! 완벽하지 않다. 화면에도 그렇게 알린다. 패턴에 맞지 않는 비밀은 가려지지 않을 수 있다.

use crate::lang::tr;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

fn mask_msg() -> &'static str {
    tr("[가려짐]", "[masked]")
}
pub fn notice_msg() -> &'static str {
    tr("비밀번호·키·토큰 형태는 가린 뒤 보내지만 완벽하지 않습니다.", "Passwords, keys and tokens are masked before sending, but masking is not perfect.")
}

static RULES: LazyLock<Vec<(Regex, String)>> = LazyLock::new(|| {
    let key = tr("[가려짐: 개인 키]", "[masked: private key]");
    let mask = mask_msg();
    let g1 = format!("${{1}}{mask}");
    [
        // PEM 개인 키 블록(끝이 아직 안 왔으면 시작부터 끝까지)
        (r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)", key.to_string()),
        (r"(?s)PuTTY-User-Key-File-\d+:.*?(?:Private-MAC:[^\n]*|\z)", key.to_string()),
        // Authorization 헤더
        (r#"(?i)(authorization\s*[:=]\s*(?:bearer|basic|token)\s+)[^\s'"]+"#, g1.clone()),
        // key=value, key: value 형태
        (
            concat!(
                r"(?i)\b((?:[a-z0-9_.-]*?)(?:password|passwd|pwd|passphrase|secret|token|api[_-]?key|",
                r"access[_-]?key|private[_-]?key|client[_-]?secret|credential)s?[a-z0-9_.-]*)",
                r#"(\s*[:=]\s*)("[^"\n]*"|'[^'\n]*'|[^\s'";,&]+)"#
            ),
            format!("${{1}}${{2}}{mask}"),
        ),
        // 명령줄 옵션: --password xxx
        (r"(?i)(--(?:password|passwd|token|secret|api-key)[= ])(\S+)", g1),
        // URL 안의 사용자:암호@
        (r"(?i)\b([a-z][a-z0-9+.-]*://[^\s/:@]+:)([^\s/@]+)(@)", format!("${{1}}{mask}${{3}}")),
        // 메일·FTP 서버와 직접 주고받을 때의 인증 값: 334(SMTP) 다음 줄, AUTH, 331/+OK 뒤의 PASS, IMAP LOGIN
        (r"(?im)^(334 +(?:UGFzc3dvcmQ6?|VXNlcm5hbWU6?|VXNlciBOYW1l)\S*\s*\n)[^\n]+", format!("${{1}}{mask}")),
        (r"(?m)^(334[ \r]*\n)[A-Za-z0-9+/=]{8,}", format!("${{1}}{mask}")),
        (r"(?im)^(\s*AUTH +(?:PLAIN|LOGIN|XOAUTH2|OAUTHBEARER) +)\S+", format!("${{1}}{mask}")),
        (r"(?im)^((?:331|\+OK)[^\n]*\n\s*PASS +)[^\n]+", format!("${{1}}{mask}")),
        (r"(?im)^(\s*[a-z]*\d+ +LOGIN +\S+ +)[^\n]+", format!("${{1}}{mask}")),
        // 잘 알려진 토큰 형식
        (r"\b(?:sk-ant-|sk-proj-|sk-)[A-Za-z0-9_-]{16,}", mask_msg().to_string()),
        (r"\bgh[pousr]_[A-Za-z0-9]{20,}", mask_msg().to_string()),
        (r"\bgithub_pat_[A-Za-z0-9_]{20,}", mask_msg().to_string()),
        (r"\bxox[abposr]-[A-Za-z0-9-]{10,}", mask_msg().to_string()),
        (r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b", mask_msg().to_string()),
        (r"\bAIza[0-9A-Za-z_-]{30,}", mask_msg().to_string()),
        (r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", mask_msg().to_string()),
    ]
    .into_iter()
    .map(|(re, to)| (Regex::new(re).unwrap(), to))
    .collect()
});

pub fn redact(text: &str) -> String {
    let mut out = text.to_string();
    for (re, to) in RULES.iter() {
        if let std::borrow::Cow::Owned(s) = re.replace_all(&out, to.as_str()) {
            out = s;
        }
    }
    out
}

/// JSON 값 안의 모든 문자열을 가린다.
pub fn redact_value(v: &Value) -> Value {
    match v {
        Value::String(s) => redact(s).into(),
        Value::Array(a) => a.iter().map(redact_value).collect(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), redact_value(v))).collect()),
        v => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets() {
        let pem = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc123secret\n-----END OPENSSH PRIVATE KEY-----";
        let jwt = format!("eyJ{}.eyJ{}.{}", "a".repeat(12), "b".repeat(12), "c".repeat(12));
        for (raw, secret) in [
            ("password=hunter2 next", "hunter2"),
            ("DB_PASSWORD: \"p w\" x", "p w"),
            ("export API_KEY='abc def'", "abc def"),
            ("Authorization: Bearer abc.def", "abc.def"),
            ("mysql --password hunter2 -u root", "hunter2"),
            ("postgres://bob:s3cret@db/app", "s3cret"),
            (&format!("key sk-ant-{}", "z".repeat(20)), "zzzzzzzz"),
            ("ghp_abcdefghijklmnopqrstuvwxyz", "abcdefghijklmnop"),
            ("AKIAABCDEFGHIJKLMNOP", "ABCDEFGHIJKLMNOP"),
            (pem, "abc123secret"),
            ("-----BEGIN RSA PRIVATE KEY-----\n끝이 아직 안 온 키", "끝이"),
            (&jwt, "bbbbbbbb"),
            ("334 UGFzc3dvcmQ6\nc2VjcmV0\n535 no", "c2VjcmV0"),
            ("334\nAHRlc3QAc2VjcmV0\n", "AHRlc3QAc2VjcmV0"),
            ("AUTH PLAIN AHRlc3QAc2VjcmV0", "AHRlc3QAc2VjcmV0"),
            ("331 Please specify the password.\nPASS hunter2\n", "hunter2"),
            ("+OK\nPASS hunter2", "hunter2"),
            ("a1 LOGIN bob hunter2", "hunter2"),
        ] {
            let r = redact(raw);
            assert!(!r.contains(secret) && r.contains("가려짐"), "{raw} → {r}");
        }
        assert_eq!(redact("postgres://bob:s3cret@db/app"), "postgres://bob:[가려짐]@db/app");
        assert_eq!(redact("DB_PASSWORD: x"), "DB_PASSWORD: [가려짐]");
    }

    #[test]
    fn keeps_normal_text() {
        let t = "Filesystem Size Used Avail Use% Mounted on\n/dev/sda1 50G 45G 5G 90% / $1 ${2}";
        assert_eq!(redact(t), t);
        assert_eq!(redact(""), "");
        for t in ["333\n334\n335\n", "PASS src/a.test.js", "250-AUTH PLAIN LOGIN\n250 OK"] {
            assert_eq!(redact(t), t);
        }
    }
}
