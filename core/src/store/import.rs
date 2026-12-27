//! 다른 프로그램의 접속 정보 읽기(OpenSSH, PuTTY, MobaXterm)와 NineTerm의 가져오기·내보내기 파일.
//!
//! - 읽은 것은 화면에 보여 주기만 하고, 사용자가 고른 것만 저장한다(저장할 때 validate_profile로 다시 검사).
//! - 비밀번호, 키 암호, 개인 키 내용은 가져오지도 내보내지도 않는다. 키는 파일 경로만 옮긴다.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{json, Map, Value};

use super::db::{validate_profile, ConnectionProfile};
use crate::lang::tr;

/// 한 번에 가져올 수 있는 접속 수
const MAX_ITEMS: usize = 1000;
pub const MAX_FILE: u64 = 5 * 1024 * 1024;

/// 읽은 접속과, 쓸 수 없어 뺀 수
#[derive(Default)]
pub struct Found {
    pub items: Vec<Value>,
    pub skipped: usize,
}

impl Found {
    /// 저장할 수 있는 모양이면 넣는다. 거쳐 갈 접속은 이름(jumpName)으로 둔다.
    fn push(&mut self, mut v: Value) {
        let text = |k: &str| v[k].as_str().unwrap_or("").trim().is_empty();
        // 사용자 이름이 없으면 가져온 뒤 화면에서 채우게 한다
        let no_user = v["protocol"].as_str().unwrap_or("ssh") == "ssh" && text("username");
        let mut probe = v.clone();
        if no_user {
            probe["username"] = "user".into();
        }
        match validate_profile(&probe) {
            Ok(p) if self.items.len() < MAX_ITEMS => {
                v["name"] = if text("name") { p.name.into() } else { v["name"].clone() };
                v["label"] = p_label(&v, no_user).into();
                v["needUser"] = no_user.into();
                self.items.push(v);
            }
            _ => self.skipped += 1,
        }
    }
}

fn p_label(v: &Value, no_user: bool) -> String {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let port = v["port"].as_i64().filter(|p| *p > 0).map(|p| format!(":{p}")).unwrap_or_default();
    match s("protocol").as_str() {
        "telnet" => format!("telnet://{}{port}", s("host")),
        "serial" => s("host"),
        _ if no_user => format!("{}{port}", s("host")),
        _ => format!("{}@{}{port}", s("username"), s("host")),
    }
}

/// 파일 내용으로 형식을 알아낸다.
pub fn from_file(path: &Path) -> Result<Found, String> {
    let bad = || tr("파일을 읽지 못했습니다.", "Could not read the file.").to_string();
    let size = std::fs::metadata(path).map_err(|_| bad())?.len();
    if size > MAX_FILE {
        return Err(tr("파일이 너무 큽니다.", "The file is too large.").into());
    }
    let raw = std::fs::read(path).map_err(|_| bad())?;
    let text = match String::from_utf8(raw) {
        Ok(s) => s,
        // MobaXterm은 Windows의 기본 코드 페이지로 저장한다
        Err(e) => encoding_rs::EUC_KR.decode(e.as_bytes()).0.into_owned(),
    };
    let text = text.trim_start_matches('\u{feff}');
    let found = if text.trim_start().starts_with('{') {
        nineterm(text)?
    } else if text.contains("[Bookmarks") {
        mobaxterm(text)
    } else {
        ssh_config(text, &home())
    };
    if found.items.is_empty() && found.skipped == 0 {
        return Err(tr("이 파일에서 접속 정보를 찾지 못했습니다. NineTerm, MobaXterm(.mxtsessions), OpenSSH(config) 파일을 읽을 수 있습니다.", "No connections were found in this file. NineTerm, MobaXterm (.mxtsessions), and OpenSSH (config) files can be read.").into());
    }
    Ok(found)
}

fn home() -> String {
    std::env::var("USERPROFILE").unwrap_or_default()
}

pub fn openssh() -> Result<Found, String> {
    let p = Path::new(&home()).join(".ssh").join("config");
    if !p.is_file() {
        return Err(tr("OpenSSH 설정 파일(.ssh\\config)이 없습니다.", "There is no OpenSSH configuration file (.ssh\\config).").into());
    }
    from_file(&p)
}

// ---------------------------------------------------------------- OpenSSH config

/// "8080 host:80", "[::1]:80" 같은 전달 설정을 터널로 바꾼다.
fn forward(kind: &str, v: &str) -> Option<Value> {
    let mut parts = v.split_whitespace();
    let port: u16 = parts.next()?.rsplit(':').next()?.parse().ok()?;
    if kind == "dynamic" {
        return Some(json!({"kind": kind, "port": port}));
    }
    let (host, to) = parts.next()?.rsplit_once(':')?;
    let host = host.trim_matches(['[', ']']);
    let t = json!({"kind": kind, "port": port, "host": host, "to_port": to.parse::<u16>().ok()?});
    super::ext::check_tunnel(&t).ok().map(|_| t)
}

pub fn ssh_config(text: &str, home: &str) -> Found {
    struct Block {
        names: Vec<String>,
        set: Vec<(String, String)>,
    }
    let mut blocks = vec![Block { names: vec!["*".into()], set: vec![] }];
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let cut = line.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(line.len());
        let key = line[..cut].to_lowercase();
        let val = line[cut..].trim_start_matches(|c: char| c.is_whitespace() || c == '=').trim();
        match key.as_str() {
            "host" => {
                let names = val.split_whitespace().map(|n| n.trim_matches('"').to_string()).collect();
                blocks.push(Block { names, set: vec![] });
            }
            // 조건을 따질 수 없으므로 이 묶음은 쓰지 않는다
            "match" => blocks.push(Block { names: vec![], set: vec![] }),
            _ => blocks.last_mut().expect("첫 묶음이 있다").set.push((key, val.trim_matches('"').to_string())),
        }
    }
    let like = |pat: &str, name: &str| {
        let re = format!("^{}$", regex::escape(pat).replace(r"\*", ".*").replace(r"\?", "."));
        regex::Regex::new(&re).is_ok_and(|r| r.is_match(name))
    };
    let mut out = Found::default();
    let plain = |n: &&String| !n.contains(['*', '?', '!']);
    let names: Vec<String> = blocks.iter().flat_map(|b| b.names.iter().filter(plain).cloned()).collect();
    for name in &names {
        let mut one: HashMap<&str, &str> = HashMap::new();
        let mut tunnels = Vec::new();
        for b in &blocks {
            let no = b.names.iter().any(|p| p.strip_prefix('!').is_some_and(|p| like(p, name)));
            if no || !b.names.iter().any(|p| like(p, name)) {
                continue;
            }
            for (k, v) in &b.set {
                match k.as_str() {
                    "localforward" => tunnels.extend(forward("local", v)),
                    "remoteforward" => tunnels.extend(forward("remote", v)),
                    "dynamicforward" => tunnels.extend(forward("dynamic", v)),
                    // 먼저 나온 값이 이긴다
                    _ => drop(one.entry(k).or_insert(v)),
                }
            }
        }
        let get = |k: &str| one.get(k).copied().unwrap_or("");
        let host = if get("hostname").is_empty() { name.clone() } else { get("hostname").replace("%h", name) };
        let mut v = json!({"name": name, "protocol": "ssh", "host": host, "username": get("user"), "auth": "password"});
        if let Ok(p) = get("port").parse::<u16>() {
            v["port"] = p.into();
        }
        let key = get("identityfile");
        if !key.is_empty() && !key.eq_ignore_ascii_case("none") {
            let key = key.strip_prefix('~').map_or(key.to_string(), |r| format!("{home}{r}")).replace("%d", home).replace('/', "\\");
            v["auth"] = "key".into();
            v["keyPath"] = key.into();
        }
        // 여러 곳을 거치면 마지막 것만 이름으로 잇는다(그 접속이 다시 자기 점프 호스트를 가진다)
        let jump = get("proxyjump").rsplit(',').next().unwrap_or("").trim();
        if !jump.is_empty() && !jump.eq_ignore_ascii_case("none") {
            v["jumpName"] = jump.into();
        }
        if !tunnels.is_empty() {
            v["tunnels"] = tunnels.into();
        }
        out.push(v);
    }
    out
}

// ---------------------------------------------------------------- MobaXterm

pub fn mobaxterm(text: &str) -> Found {
    let mut out = Found::default();
    let (mut inside, mut folder) = (false, String::new());
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.starts_with("[Bookmarks");
            folder.clear();
            continue;
        }
        let Some((name, val)) = line.split_once('=').filter(|_| inside) else { continue };
        if name == "SubRep" {
            folder = val.rsplit('\\').next().unwrap_or("").chars().take(40).collect();
            continue;
        }
        if name == "ImgNum" {
            continue;
        }
        // 이름=#아이콘#종류%호스트%포트%사용자%...
        let Some(body) = val.trim_start().strip_prefix('#').and_then(|v| v.split_once('#')).map(|x| x.1) else { continue };
        let f: Vec<&str> = body.split('%').collect();
        let protocol = match f.first() {
            Some(&"0") => "ssh",
            Some(&"1") => "telnet",
            _ => {
                out.skipped += 1;
                continue;
            }
        };
        let at = |i: usize| f.get(i).copied().unwrap_or("").trim();
        // "[이름]"은 MobaXterm에 저장한 계정이나 묻기 표시라 쓸 수 없다
        let user = Some(at(3)).filter(|u| !u.starts_with(['[', '<'])).unwrap_or("");
        out.push(json!({"name": name.trim(), "protocol": protocol, "host": at(1), "port": at(2).parse::<u16>().ok(),
                        "username": user, "auth": "password", "group": folder}));
    }
    out
}

// ---------------------------------------------------------------- PuTTY (레지스트리)

/// "%20"처럼 적은 이름을 되돌린다.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    match String::from_utf8(out) {
        Ok(s) => s,
        Err(e) => encoding_rs::EUC_KR.decode(e.as_bytes()).0.into_owned(),
    }
}

/// 레지스트리에서 읽은 세션 하나.
pub fn putty_session(name: &str, get: &dyn Fn(&str) -> String, num: &dyn Fn(&str) -> u32) -> Value {
    let protocol = match get("Protocol").as_str() {
        "telnet" => "telnet",
        "serial" => "serial",
        "" | "ssh" => "ssh",
        _ => "?",
    };
    let host = get("HostName");
    let (user, host) = host.rsplit_once('@').map_or((get("UserName"), host.clone()), |(u, h)| (u.to_string(), h.to_string()));
    let mut v = json!({"name": unescape(name), "protocol": protocol, "host": host, "username": user, "auth": "password"});
    if protocol == "serial" {
        v["host"] = get("SerialLine").into();
        v["serial"] = json!({"baud": num("SerialSpeed")});
        return v;
    }
    if num("PortNumber") > 0 {
        v["port"] = num("PortNumber").into();
    }
    let key = get("PublicKeyFile");
    if !key.is_empty() && protocol == "ssh" {
        v["auth"] = "key".into();
        v["keyPath"] = key.into();
    }
    // "L8080=host:80,D1080=" (4·6 접두사는 주소 종류)
    let tunnels: Vec<Value> = get("PortForwardings")
        .split(',')
        .filter_map(|t| {
            let (from, to) = t.trim().trim_start_matches(['4', '6']).split_once('=')?;
            let kind = match from.chars().next()? {
                'L' => "local",
                'R' => "remote",
                'D' => "dynamic",
                _ => return None,
            };
            forward(kind, &format!("{} {to}", &from[1..]))
        })
        .collect();
    if !tunnels.is_empty() && protocol == "ssh" {
        v["tunnels"] = tunnels.into();
    }
    v
}

pub fn putty() -> Result<Found, String> {
    use windows_sys::Win32::System::Registry as reg;
    const ROOT: &str = r"Software\SimonTatham\PuTTY\Sessions";
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let mut out = Found::default();
    let mut names = Vec::new();
    // SAFETY: 0으로 끝나는 이름과 크기를 맞춘 버퍼만 넘기고, 연 키는 닫는다
    unsafe {
        let mut key = std::mem::zeroed();
        if reg::RegOpenKeyExW(reg::HKEY_CURRENT_USER, wide(ROOT).as_ptr(), 0, reg::KEY_READ, &mut key) != 0 {
            return Err(tr("PuTTY에 저장된 세션이 없습니다.", "There are no saved PuTTY sessions.").into());
        }
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut n = buf.len() as u32;
            let r = reg::RegEnumKeyExW(key, i, buf.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if r != 0 {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..n as usize]));
        }
        reg::RegCloseKey(key);
    }
    for name in names {
        let path = wide(&format!(r"{ROOT}\{name}"));
        let text = |k: &str| {
            let mut buf = vec![0u16; 4096];
            let mut n = (buf.len() * 2) as u32;
            // SAFETY: 위와 같다
            let r = unsafe {
                reg::RegGetValueW(reg::HKEY_CURRENT_USER, path.as_ptr(), wide(k).as_ptr(), reg::RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut n)
            };
            if r != 0 { String::new() } else { String::from_utf16_lossy(&buf[..n as usize / 2]).trim_end_matches('\0').to_string() }
        };
        let num = |k: &str| {
            let (mut v, mut n) = (0u32, 4u32);
            // SAFETY: 위와 같다
            let r = unsafe {
                reg::RegGetValueW(reg::HKEY_CURRENT_USER, path.as_ptr(), wide(k).as_ptr(), reg::RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut v).cast(), &mut n)
            };
            if r != 0 { 0 } else { v }
        };
        let v = putty_session(&name, &text, &num);
        // 주소 없이 설정만 담은 항목(Default Settings)은 세지 않는다
        if v["host"] != "" {
            out.push(v);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- NineTerm 파일

/// 내보낼 내용. 비밀 정보와 이 PC에만 있는 지침 파일 경로는 넣지 않는다.
pub fn export(list: &[ConnectionProfile]) -> Value {
    let name_of = |id: i64| list.iter().find(|p| p.id == Some(id)).map(|p| p.name.clone());
    let items: Vec<Value> = list
        .iter()
        .map(|p| {
            let mut m = Map::new();
            let mut put = |k: &str, v: Value| drop(m.insert(k.into(), v));
            put("name", p.name.clone().into());
            put("protocol", p.protocol.clone().into());
            put("host", p.host.clone().into());
            put("port", p.port.into());
            put("username", p.username.clone().into());
            put("auth", if p.ext.agent { "agent".into() } else { p.auth.clone().into() });
            put("keyPath", json!(p.key_path));
            put("encoding", p.encoding.clone().into());
            put("shellIntegration", p.shell_integration.into());
            put("aiEnabled", p.ai_enabled.into());
            put("aggregateOnly", p.aggregate_only.into());
            put("group", p.ext.group.clone().into());
            put("jumpName", json!(p.ext.jump.and_then(name_of)));
            put("tunnels", json!(p.ext.tunnels));
            put("serial", json!(p.ext.serial));
            Value::Object(m)
        })
        .collect();
    json!({"nineterm": 1, "connections": items})
}

fn nineterm(text: &str) -> Result<Found, String> {
    let v: Value = serde_json::from_str(text).map_err(|_| tr("파일의 형식이 올바르지 않습니다.", "The file format is not valid."))?;
    if v["nineterm"] != 1 {
        return Err(tr("NineTerm에서 내보낸 파일이 아닙니다.", "This file was not exported from NineTerm.").into());
    }
    const KEYS: [&str; 15] = [
        "name", "protocol", "host", "port", "username", "auth", "keyPath", "encoding", "shellIntegration", "aiEnabled",
        "aggregateOnly", "group", "jumpName", "tunnels", "serial",
    ];
    let mut out = Found::default();
    for c in v["connections"].as_array().into_iter().flatten() {
        // 모르는 항목(지침 파일 경로, 비밀번호 등)은 버린다
        out.push(Value::Object(KEYS.iter().filter(|k| !c[**k].is_null()).map(|k| (k.to_string(), c[*k].clone())).collect()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openssh_config() {
        let f = ssh_config(
            "User root\n# 주석\nHost gw\n  HostName 203.0.113.5\n  Port=2200\nHost web-* !web-9\n  User deploy\n  IdentityFile ~/.ssh/id_web\n\
             Host web-1 web-9\n  HostName 10.0.0.1\n  ProxyJump gw\n  LocalForward 8080 db:5432\n  DynamicForward 127.0.0.1:1080\n\
             Match user x\n  Port 1\nHost *\n  Port 22\n",
            r"C:\Users\me",
        );
        let names: Vec<_> = f.items.iter().map(|v| v["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["gw", "web-1", "web-9"]);
        assert_eq!((&f.items[0]["host"], &f.items[0]["port"], &f.items[0]["username"]), (&json!("203.0.113.5"), &json!(2200), &json!("root")));
        let w = &f.items[1];
        assert_eq!((&w["auth"], &w["keyPath"], &w["jumpName"]), (&json!("key"), &json!(r"C:\Users\me\.ssh\id_web"), &json!("gw")));
        assert_eq!(w["tunnels"], json!([{"kind": "local", "port": 8080, "host": "db", "to_port": 5432}, {"kind": "dynamic", "port": 1080}]));
        assert_eq!(w["username"], "root", "먼저 나온 값이 이긴다");
        assert_eq!(f.items[2]["auth"], "password", "!로 뺀 이름에는 적용하지 않는다");
    }

    #[test]
    fn mobaxterm_file() {
        let f = mobaxterm("[Misc]\nx=#1#0%no%22%u\n[Bookmarks]\nSubRep=\nImgNum=42\nweb=#109#0%10.0.0.2%2222%admin%%-1%-1\n[Bookmarks_1]\nSubRep=회사\\운영\n\
             sw=#98#1%10.0.0.3%23%%\nrdp=#91#4%10.0.0.4%3389%u\nask=#109#0%h%22%[계정]%\n");
        assert_eq!((f.items.len(), f.skipped), (3, 1));
        assert_eq!((&f.items[0]["port"], &f.items[0]["group"], &f.items[0]["label"]), (&json!(2222), &json!(""), &json!("admin@10.0.0.2:2222")));
        assert_eq!((&f.items[1]["protocol"], &f.items[1]["group"]), (&json!("telnet"), &json!("운영")));
        assert_eq!((&f.items[2]["needUser"], &f.items[2]["username"]), (&json!(true), &json!("")));
    }

    #[test]
    fn putty_values() {
        let get = |k: &str| match k {
            "HostName" => "me@srv",
            "PublicKeyFile" => r"C:\k.ppk",
            "PortForwardings" => "L8080=db:80,4D1080=,R9000=127.0.0.1:3000",
            _ => "",
        }.to_string();
        let v = putty_session("my%20srv", &get, &|k| if k == "PortNumber" { 2222 } else { 0 });
        assert_eq!((&v["name"], &v["host"], &v["username"], &v["port"], &v["auth"]), (&json!("my srv"), &json!("srv"), &json!("me"), &json!(2222), &json!("key")));
        assert_eq!(v["tunnels"].as_array().unwrap().len(), 3);
        let s = putty_session("c", &|k| match k { "Protocol" => "serial", "SerialLine" => "COM4", _ => "" }.into(), &|_| 115200);
        assert_eq!((&s["host"], &s["serial"]["baud"]), (&json!("COM4"), &json!(115200)));
    }

    #[test]
    fn own_file_round_trips_without_secrets_or_guide() {
        let gw = ConnectionProfile { id: Some(1), ..validate_profile(&json!({"name": "gw", "host": "g", "username": "u", "guidePath": "C:/secret.md"})).unwrap() };
        let web = ConnectionProfile {
            id: Some(2),
            ..validate_profile(&json!({"name": "web", "host": "w", "username": "u", "auth": "agent", "jump": 1, "group": "운영", "password": "PW-X", "tunnels": [{"kind": "dynamic", "port": 1080}]})).unwrap()
        };
        let text = export(&[gw, web]).to_string();
        assert!(!text.contains("PW-X") && !text.contains("secret.md"));
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.json");
        std::fs::write(&p, &text).unwrap();
        let f = from_file(&p).unwrap();
        assert_eq!((&f.items[1]["jumpName"], &f.items[1]["auth"], &f.items[1]["group"]), (&json!("gw"), &json!("agent"), &json!("운영")));
        std::fs::write(&p, text.replacen("\"name\"", "\"guidePath\":\"C:/x\",\"password\":\"p\",\"name\"", 1)).unwrap();
        let f = from_file(&p).unwrap();
        assert!(f.items[0].get("guidePath").is_none() && f.items[0].get("password").is_none());
        for bad in ["{}", "{\"nineterm\":2}", "{broken", "hello"] {
            std::fs::write(&p, bad).unwrap();
            assert!(from_file(&p).is_err(), "{bad}");
        }
    }
}
