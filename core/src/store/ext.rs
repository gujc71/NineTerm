//! 접속의 추가 정보: 폴더, 점프 호스트, SSH 에이전트, 터널, 시리얼 설정.
//!
//! connections 표의 extra 열에 JSON 하나로 둔다(열을 늘리지 않고 스키마 버전을 유지한다). 비밀 정보는 넣지 않는다.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::lang::tr;
use crate::util::{as_int, clen, truthy};

const MAX_GROUP: usize = 40;
pub const MAX_TUNNELS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TunnelKind {
    /// 내 PC의 포트 → 서버에서 본 주소
    Local,
    /// 서버의 포트 → 내 PC에서 본 주소
    Remote,
    /// 내 PC의 SOCKS5 프록시
    Dynamic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tunnel {
    pub kind: TunnelKind,
    /// 연결을 받는 포트(내 PC 또는 서버). 항상 127.0.0.1/localhost에서만 받는다
    pub port: u16,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub to_port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Serial {
    pub baud: u32,
    pub data: u8,
    /// none / odd / even
    pub parity: String,
    pub stop: u8,
    /// none / hardware / software
    pub flow: String,
}

impl Default for Serial {
    fn default() -> Self {
        Serial { baud: 9600, data: 8, parity: "none".into(), stop: 1, flow: "none".into() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileExt {
    pub group: String,
    /// 거쳐 갈 접속의 번호(SSH)
    pub jump: Option<i64>,
    /// 키 파일 대신 SSH 에이전트(OpenSSH, Pageant)의 키를 쓴다
    pub agent: bool,
    pub tunnels: Vec<Tunnel>,
    pub serial: Option<Serial>,
}

/// 터널이 연결할 주소로 쓸 수 있는 글자인가.
fn host_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255 && s.chars().all(|c| c.is_ascii_alphanumeric() || ".-_:".contains(c))
}

pub fn check_tunnel(v: &Value) -> Result<Tunnel, String> {
    let bad = |s: &'static str| Err(s.to_string());
    let port = |v: &Value| as_int(v).filter(|n| (1..=65535).contains(n)).map(|n| n as u16);
    let kind = match v["kind"].as_str() {
        Some("local") => TunnelKind::Local,
        Some("remote") => TunnelKind::Remote,
        Some("dynamic") => TunnelKind::Dynamic,
        _ => return bad(tr("터널 종류가 올바르지 않습니다.", "The tunnel type is not valid.")),
    };
    let Some(from) = port(&v["port"]) else {
        return bad(tr("받는 포트는 1~65535 사이여야 합니다.", "The listening port must be between 1 and 65535."));
    };
    if kind == TunnelKind::Dynamic {
        return Ok(Tunnel { kind, port: from, host: String::new(), to_port: 0 });
    }
    let host = v["host"].as_str().unwrap_or("").trim();
    if !host_ok(host) {
        return bad(tr("연결할 주소가 올바르지 않습니다.", "The destination address is not valid."));
    }
    match port(&v["to_port"]) {
        Some(to_port) => Ok(Tunnel { kind, port: from, host: host.into(), to_port }),
        None => bad(tr("연결할 포트는 1~65535 사이여야 합니다.", "The destination port must be between 1 and 65535.")),
    }
}

pub fn check_tunnels(v: &Value) -> Result<Vec<Tunnel>, String> {
    let list = match v {
        Value::Null => return Ok(vec![]),
        Value::Array(l) if l.len() <= MAX_TUNNELS => l,
        _ => return Err(trf!("터널은 {MAX_TUNNELS}개까지 저장할 수 있습니다.", "You can save up to {MAX_TUNNELS} tunnels.")),
    };
    let mut out: Vec<Tunnel> = Vec::new();
    for t in list {
        let t = check_tunnel(t)?;
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok(out)
}

fn check_serial(v: &Value) -> Result<Serial, String> {
    let d = Serial::default();
    let int = |k: &str, default: i64, ok: &dyn Fn(i64) -> bool| {
        if truthy(&v[k]) { as_int(&v[k]).filter(|n| ok(*n)) } else { Some(default) }
    };
    let word = |k: &str, default: &str, all: &[&str]| {
        let s = if truthy(&v[k]) { v[k].as_str().unwrap_or("?") } else { default };
        all.contains(&s).then(|| s.to_string())
    };
    let made = (|| {
        Some(Serial {
            baud: int("baud", d.baud.into(), &|n| (50..=4_000_000).contains(&n))? as u32,
            data: int("data", d.data.into(), &|n| (5..=8).contains(&n))? as u8,
            parity: word("parity", &d.parity, &["none", "odd", "even"])?,
            stop: int("stop", d.stop.into(), &|n| (1..=2).contains(&n))? as u8,
            flow: word("flow", &d.flow, &["none", "hardware", "software"])?,
        })
    })();
    made.ok_or_else(|| tr("시리얼 설정이 올바르지 않습니다.", "The serial settings are not valid.").into())
}

/// "COM3" 같은 이름을 정리한다. 다른 장치나 파일의 이름은 받지 않는다.
pub fn com_port(s: &str) -> Option<String> {
    let s = s.trim().to_ascii_uppercase();
    let n: u32 = s.strip_prefix("COM").filter(|n| n.bytes().all(|b| b.is_ascii_digit()))?.parse().ok()?;
    (1..=256).contains(&n).then(|| format!("COM{n}"))
}

impl ProfileExt {
    pub fn check(data: &Value, protocol: &str) -> Result<Self, String> {
        let group = data["group"].as_str().unwrap_or("").trim().to_string();
        if clen(&group) > MAX_GROUP || group.chars().any(char::is_control) {
            return Err(trf!("폴더 이름은 {MAX_GROUP}자까지 쓸 수 있습니다.", "A folder name can be up to {MAX_GROUP} characters."));
        }
        let ssh = protocol == "ssh";
        let jump = match &data["jump"] {
            v if !ssh || !truthy(v) => None,
            v => Some(as_int(v).ok_or(tr("점프 호스트가 올바르지 않습니다.", "The jump host is not valid."))?),
        };
        Ok(ProfileExt {
            group,
            jump,
            agent: ssh && data["auth"] == "agent",
            tunnels: if ssh { check_tunnels(&data["tunnels"])? } else { vec![] },
            serial: if protocol == "serial" { Some(check_serial(&data["serial"])?) } else { None },
        })
    }

    pub fn load(raw: Option<String>) -> Self {
        raw.and_then(|s| {
            serde_json::from_str(&s).inspect_err(|e| log::error!("connection extra is damaged: {e}")).ok()
        })
        .unwrap_or_default()
    }

    pub fn stored(&self) -> Option<String> {
        (*self != ProfileExt::default()).then(|| json!(self).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnels_and_serial_are_checked() {
        let t = check_tunnel(&json!({"kind": "local", "port": "8080", "host": " db.internal ", "to_port": 5432})).unwrap();
        assert_eq!((t.port, t.host.as_str(), t.to_port), (8080, "db.internal", 5432));
        assert!(check_tunnel(&json!({"kind": "dynamic", "port": 1080})).is_ok());
        for bad in [
            json!({"kind": "x", "port": 1}), json!({"kind": "local", "port": 0, "host": "a", "to_port": 1}),
            json!({"kind": "remote", "port": 1, "host": "a b", "to_port": 1}), json!({"kind": "local", "port": 1, "host": "a"}),
        ] {
            assert!(check_tunnel(&bad).is_err(), "{bad}");
        }
        assert!(check_tunnels(&json!(vec![json!({"kind": "dynamic", "port": 1}); 21])).is_err());
        assert_eq!(check_serial(&json!({})).unwrap(), Serial::default());
        assert!(check_serial(&json!({"baud": 1})).is_err() && check_serial(&json!({"parity": "x"})).is_err());
        assert_eq!(com_port(" com12 ").as_deref(), Some("COM12"));
        for bad in ["COM0", "COM", "COM1:", r"\\.\C:", "NUL", "COM999"] {
            assert_eq!(com_port(bad), None);
        }
    }

    #[test]
    fn extra_round_trips_and_damage_is_ignored() {
        let e = ProfileExt::check(&json!({"group": " 운영 ", "jump": 3, "auth": "agent", "tunnels": [{"kind": "dynamic", "port": 1080}]}), "ssh").unwrap();
        assert!(e.agent && e.group == "운영" && e.jump == Some(3));
        assert_eq!(ProfileExt::load(e.stored()), e);
        assert_eq!(ProfileExt::default().stored(), None);
        assert_eq!(ProfileExt::load(Some("{broken".into())), ProfileExt::default());
        // 텔넷에는 SSH 전용 항목을 남기지 않는다
        let t = ProfileExt::check(&json!({"group": "a", "jump": 3, "auth": "agent"}), "telnet").unwrap();
        assert!(!t.agent && t.jump.is_none());
    }
}
