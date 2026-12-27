//! 작업 지침의 "이 경로는 검색·확인하지 말 것"을 찾아, AI의 제안이 그 경로를 건드리는지 본다.
//!
//! 지침을 글로만 알리면 AI가 `find /`처럼 금지한 폴더까지 훑는 명령을 제안한다. 그런 제안은 승인 창에 띄우기 전에
//! AI에 돌려보내 고치게 한다. 문장과 명령의 모양으로 추정하는 보조 수단이며 보안 경계가 아니다.

use std::sync::LazyLock;

use regex::Regex;

static PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?:^|[^A-Za-z0-9_./:~\-])(/[A-Za-z0-9_.\-]+(?:/[A-Za-z0-9_.\-]+)*)"#).unwrap());
static KO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:검색|확인|조회|접근|탐색|스캔|열람|출입|읽기|읽|보|열|들어가)(?:하지는|하지|지는|지|하면|면|으면|은|는|을|를|도)?\s*(?:절대\s*)?(?:금지|말|마세요|마라|마십|안\s*(?:됨|된|돼|되))",
    )
    .unwrap()
});
static EN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:do not|don['’]t|never|must not|should not|avoid)\s+(?:ever\s+)?(?:search|check|scan|access|look|read|enter|touch|open|browse|list|inspect|explore)").unwrap()
});
/// 나란히 적은 경로 사이에 올 수 있는 글
static JOIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^(?:[\s,·`'"/*()]|와|과|및|나|이나|랑|또는|폴더|디렉터리|디렉토리|경로|and\b|or\b|nor\b)*$"#).unwrap());
/// "/data 외에는 보지 말 것"처럼 그 경로만 허용하는 말
static EXCEPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)외에|외의|외는|이외|제외|말고|except|other than|outside|unless").unwrap());

/// 지침에서 검색하거나 확인하지 말라고 한 경로
pub fn forbidden_paths(guide: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for s in guide.lines().flat_map(|l| l.split(". ")) {
        let paths: Vec<_> = PATH.captures_iter(s).map(|c| c.get(1).unwrap()).collect();
        let mut from = 0;
        for m in KO.find_iter(s) {
            // 한국어는 경로가 앞에 온다. 바로 앞의 경로와, 그 경로와 나란히 적은 경로만 본다
            let before: Vec<_> = paths.iter().filter(|p| p.start() >= from && p.end() <= m.start()).collect();
            from = m.end();
            let mut next = None;
            for p in before.iter().rev() {
                let ok = match next {
                    None => !EXCEPT.is_match(&s[p.end()..m.start()]),
                    Some(n) => JOIN.is_match(&s[p.end()..n]),
                };
                if !ok {
                    break;
                }
                out.push(p.as_str().into());
                next = Some(p.start());
            }
        }
        for m in EN.find_iter(s) {
            let mut end = None;
            for p in paths.iter().filter(|p| p.start() >= m.end()) {
                let ok = match end {
                    None => !EXCEPT.is_match(&s[m.end()..p.start()]),
                    Some(e) => JOIN.is_match(&s[e..p.start()]),
                };
                if !ok {
                    break;
                }
                out.push(p.as_str().into());
                end = Some(p.end());
            }
        }
    }
    for p in &mut out {
        *p = p.trim_end_matches(['/', '.']).into();
    }
    out.retain(|p| p.len() > 1);
    out.sort();
    out.dedup();
    out
}

/// path가 dir이거나 그 안에 있다
fn within(path: &str, dir: &str) -> bool {
    dir == "/" || path.strip_prefix(dir).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// 절대 경로를 겹친 `/`, `.`, `..` 없이 만든다
fn normal(word: &str) -> Option<String> {
    if !word.starts_with('/') {
        return None;
    }
    let mut parts = vec![];
    for p in word.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    Some(format!("/{}", parts.join("/")))
}

/// 명령이 건드리는 금지 경로. 금지 경로를 직접 쓰거나, 그 위에서 시작해 안까지 훑으면 돌려준다.
pub fn conflict<'a>(command: &str, forbidden: &'a [String]) -> Option<&'a str> {
    if forbidden.is_empty() {
        return None;
    }
    segments(command).iter().find_map(|s| forbidden.iter().find(|f| touches(s, f))).map(String::as_str)
}

/// 파일 전송의 서버 경로가 금지 경로 안에 있는지
pub fn path_conflict<'a>(path: &str, forbidden: &'a [String]) -> Option<&'a str> {
    let p = normal(path)?;
    forbidden.iter().find(|f| within(&p, f)).map(String::as_str)
}

/// 명령을 이어진 조각과 낱말로 대강 나눈다(따옴표와 `\`만 해석)
fn segments(command: &str) -> Vec<Vec<String>> {
    let mut out = vec![vec![]];
    let (mut word, mut quote) = (None::<String>, None);
    let mut it = command.chars();
    while let Some(c) = it.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"') | None, '\\') => word.get_or_insert_default().extend(it.next()),
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '|' | ';' | '&' | '(' | ')' | '`') => {
                out.last_mut().unwrap().extend(word.take());
                out.push(vec![]);
            }
            (None, '<' | '>') => out.last_mut().unwrap().extend(word.take()),
            (None, c) if c.is_whitespace() => out.last_mut().unwrap().extend(word.take()),
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    out.last_mut().unwrap().extend(word);
    out
}

/// sudo, timeout 같은 앞말을 건너뛴 명령과 인자
fn main_command(words: &[String]) -> &[String] {
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let wrapper = matches!(w.as_str(), "sudo" | "env" | "nice" | "ionice" | "time" | "timeout" | "nohup" | "command" | "stdbuf" | "xargs");
        let value = i > 0 && w.starts_with(|c: char| c.is_ascii_digit());
        if !(wrapper || value || w.starts_with('-') || w.contains('=')) {
            break;
        }
        i += if matches!(w.as_str(), "-u" | "-g") { 2 } else { 1 };
    }
    words.get(i..).unwrap_or_default()
}

/// `-rn`처럼 묶어 쓴 짧은 옵션에 글자가 있는지
fn short(args: &[String], letters: &[char]) -> bool {
    args.iter().any(|a| a.starts_with('-') && !a.starts_with("--") && a.contains(letters))
}

fn touches(words: &[String], dir: &str) -> bool {
    let Some((cmd, args)) = main_command(words).split_first() else { return false };
    let cmd = cmd.rsplit('/').next().unwrap_or(cmd);
    if matches!(cmd, "sh" | "bash" | "zsh") {
        return args.iter().filter(|a| a.contains(' ')).any(|a| segments(a).iter().any(|s| touches(s, dir)));
    }
    if matches!(cmd, "echo" | "printf") {
        return false;
    }
    let find = cmd == "find";
    let grep = matches!(cmd, "grep" | "egrep" | "fgrep" | "zgrep" | "rgrep");
    let mut targets: Vec<&str> = if find {
        // 시작 폴더는 첫 조건 앞에만 온다
        args.iter().skip_while(|a| matches!(a.as_str(), "-H" | "-L" | "-P")).take_while(|a| !a.starts_with(['-', '(', '!'])).map(String::as_str).collect()
    } else {
        args.iter().filter(|a| !a.starts_with('-')).map(String::as_str).collect()
    };
    if grep && !short(args, &['e', 'f']) && !args.iter().any(|a| a.starts_with("--regexp") || a.starts_with("--file")) && !targets.is_empty() {
        targets.remove(0); // 찾을 글자
    }
    let recursive = match cmd {
        "find" | "du" | "tree" | "rgrep" => true,
        "ls" => short(args, &['R']) || args.iter().any(|a| a == "--recursive"),
        _ if grep => short(args, &['r', 'R']) || args.iter().any(|a| a.ends_with("recursive")),
        _ => false,
    };
    targets.iter().any(|t| {
        // `/*`는 셸이 그 안의 폴더로 펼친다
        let (t, glob) = t.strip_suffix('*').filter(|p| p.ends_with('/')).map_or((*t, false), |p| (p, true));
        let Some(t) = normal(t) else { return false };
        if within(&t, dir) {
            return true;
        }
        within(dir, &t) && (recursive || (glob && cmd == "ls")) && !left_out(cmd, args, &t, dir)
    })
}

/// 훑는 명령이 금지 폴더에 들어가지 않게 되어 있는지. 결과만 숨기는 `-not -path`는 들어가므로 인정하지 않는다.
fn left_out(cmd: &str, args: &[String], start: &str, dir: &str) -> bool {
    let below = dir.strip_prefix(start).unwrap_or(dir).trim_start_matches('/');
    let depth = below.split('/').count();
    let value = |names: &[&str]| {
        args.iter().enumerate().find_map(|(i, a)| {
            names.iter().find_map(|n| if a == n { args.get(i + 1).cloned() } else { a.strip_prefix(&format!("{n}=")).map(String::from) })
        })
    };
    let shallow = |n: Option<String>| n.and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| n <= depth);
    let named = |v: &str| {
        let v = v.trim_end_matches('*').trim_end_matches('/');
        !v.is_empty() && (normal(v).is_some_and(|p| within(dir, &p)) || below.split('/').any(|c| c == v))
    };
    match cmd {
        "find" => {
            let prune = args.iter().rposition(|a| a == "-prune").unwrap_or(0);
            let pruned = args[..prune].windows(2).enumerate().any(|(i, w)| {
                matches!(w[0].as_str(), "-path" | "-wholename" | "-name")
                    && !w[1].ends_with('*')
                    && (i == 0 || !matches!(args[i - 1].as_str(), "-not" | "!"))
                    && named(&w[1])
            });
            pruned || shallow(value(&["-maxdepth"]))
        }
        "tree" => shallow(value(&["-L"])) || value(&["-I"]).is_some_and(|v| v.split('|').any(named)),
        _ => args.iter().enumerate().any(|(i, a)| {
            ["--exclude-dir", "--exclude"].iter().any(|n| {
                let v = if a == n { args.get(i + 1).map(String::as_str) } else { a.strip_prefix(n).and_then(|r| r.strip_prefix('=')) };
                (cmd == "du" || *n == "--exclude-dir") && v.is_some_and(named)
            })
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_from_guide() {
        for (g, want) in [
            ("/mnt 폴더는 검색하거나 확인하지 말것", &["/mnt"][..]),
            ("- `/mnt/`와 /data/backup 폴더는 접근 금지", &["/data/backup", "/mnt"]),
            ("/etc를 확인하고 /mnt는 검색 금지", &["/mnt"]),
            ("/mnt는 확인하지 말고 /var/log를 확인하세요", &["/mnt"]),
            ("/mnt를 보면 안 됨", &["/mnt"]),
            ("Never search or check /mnt or /data. Logs are in /var/log", &["/data", "/mnt"]),
            ("Do not access the /mnt folder", &["/mnt"]),
            ("/var/log 외에는 검색 금지", &[]),
            ("Do not read anything outside /srv", &[]),
            ("nginx 재시작 금지\n로그는 /var/log/nginx에서 확인", &[]),
            ("/etc/nginx 삭제 금지", &[]),
            ("확인 없이 /etc/nginx 수정 금지", &[]),
            ("https://x.y/mnt 는 확인하지 말 것", &[]),
        ] {
            assert_eq!(forbidden_paths(g), want, "{g}");
        }
    }

    #[test]
    fn commands_that_touch() {
        let f = ["/mnt".to_string()];
        for c in [
            "sudo find / -name logback.xml", "find / -name \"*james*\" 2>/dev/null", "find /mnt -name x", "ls /mnt/d", "cat /mnt/d/a.log", "cd /mnt && ls",
            "sudo -u bob find / -name x", "timeout 30 find / -name x", "find / -not -path '/mnt/*' -name x", "find / -name x | grep -v /mnt", "find / /var -name x",
            "grep -rn log /", "sudo grep -r log /*", "du -sh /", "du -sh /*", "ls -R /", "ls /*", "tree /", "bash -c 'find / -name x'", "echo $(find / -name x)",
            "find /var/../ -name x", "find // -name x", "find / -maxdepth 3 -name x", "find / -path /proc -prune -o -name x -print", "find / -path '/mnt/*' -prune -o -name x -print",
        ] {
            assert_eq!(conflict(c, &f), Some("/mnt"), "{c}");
        }
        for c in [
            "ps aux | grep james", "ls /", "df -h", "find /root /opt /var -name logback.xml", "find / -path /mnt -prune -o -name x -print", "find . -name x",
            r"sudo find / \( -path /proc -o -path /mnt \) -prune -o -name x -print", "find / -maxdepth 1", "grep /mnt /etc/fstab", "mount | grep /mnt", "ls /mnt2",
            "grep -rn log / --exclude-dir=mnt", "du -sh / --exclude=/mnt", "tree -L 1 /", "cat /etc/hosts", "echo /mnt", "grep -rn log /root/conf",
        ] {
            assert_eq!(conflict(c, &f), None, "{c}");
        }
        assert_eq!(conflict("find /", &[]), None);
        assert_eq!((path_conflict("/mnt/d/a.log", &f), path_conflict("/var/log/a", &f)), (Some("/mnt"), None));
    }
}
