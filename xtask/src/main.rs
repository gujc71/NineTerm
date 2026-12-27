//! 배포에 들어가는 라이브러리의 라이선스를 모아 THIRD_PARTY_LICENSES.txt를 만든다.
//!
//! 실행: cargo run -p xtask
//! - NineTerm.exe에 들어가는 crate(빌드·테스트 전용 제외)와 web/vendor의 xterm.js, CodeMirror를 대상으로 한다.
//! - 각 crate의 라이선스 이름과 함께 받은 라이선스 파일 원문을 붙인다.
//! - 원문을 찾지 못한 것은 따로 출력해 사람이 확인하게 한다.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const TARGET: &str = "x86_64-pc-windows-msvc";

fn is_license(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    ["LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"].iter().any(|p| n.starts_with(p))
}

/// 라이선스 파일. crate 안에 함께 묶인 C/C++ 소스(SQLite 등)의 것도 찾는다.
fn license_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut list: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    list.sort();
    for p in list {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if p.is_dir() {
            if depth > 0 && !["tests", "target", "examples", "benches"].contains(&name.as_str()) {
                license_files(&p, depth - 1, out);
            }
        } else if is_license(&name) && !name.ends_with(".rs") {
            out.push(p);
        }
    }
}

/// crate에 원문이 없을 때 대신 싣는 원문. 저작자와 라이선스 이름은 crate가 스스로 밝힌 것을 쓴다.
fn standard_text(name: &str, lic: &str, authors: &str, texts: &BTreeMap<String, usize>) -> Option<String> {
    let known = |head: &str| {
        texts.iter().find(|(t, _)| t.lines().next().is_some_and(|l| l.trim().starts_with(head)))
            .map(|(_, n)| format!("(crate에 원문 파일이 없어 같은 라이선스의 원문 [{n}]으로 대신함. 저작자: {authors})"))
    };
    match lic {
        "Apache-2.0" => known("Apache License"),
        "MPL-2.0" => known("Mozilla Public License"),
        "MIT" => Some(format!("(crate에 원문 파일이 없어 MIT 표준 문구로 대신함)\n\nCopyright (c) {authors}\n\n{MIT}")),
        // 같은 저장소에서 나온 crate의 원문을 쓴다
        "BSD-3-Clause" if name == "alloc-stdlib" => texts.iter().find(|(t, _)| t.contains("Dropbox"))
            .map(|(_, n)| format!("(crate에 원문 파일이 없음. 같은 저장소(alloc-no-stdlib)의 원문 [{n}]과 같음)")),
        _ => None,
    }
}

const MIT: &str = "\
Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated \
documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation \
the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to \
permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the \
Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE \
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR \
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR \
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let meta = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET])
        .current_dir(&root)
        .output()
        .expect("cargo metadata 실행 실패");
    assert!(meta.status.success(), "{}", String::from_utf8_lossy(&meta.stderr));
    let meta: Value = serde_json::from_slice(&meta.stdout).unwrap();
    let arr = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let packages: BTreeMap<String, Value> =
        arr(&meta["packages"]).into_iter().map(|p| (p["id"].as_str().unwrap().to_string(), p)).collect();
    let nodes: BTreeMap<String, Value> =
        arr(&meta["resolve"]["nodes"]).into_iter().map(|n| (n["id"].as_str().unwrap().to_string(), n)).collect();

    // 앱에서 시작해 실행용 의존성만 따라간다. proc-macro는 exe에 들어가지 않는다
    let proc_macro = |id: &str| arr(&packages[id]["targets"]).iter().any(|t| t["kind"][0] == "proc-macro");
    let start = packages.iter().find(|(_, p)| p["name"] == "nineterm").expect("nineterm 패키지").0.clone();
    let (mut seen, mut todo) = (BTreeSet::new(), vec![start]);
    while let Some(id) = todo.pop() {
        if proc_macro(&id) || !seen.insert(id.clone()) {
            continue;
        }
        for d in arr(&nodes[&id]["deps"]) {
            if arr(&d["dep_kinds"]).iter().any(|k| k["kind"].is_null()) {
                todo.push(d["pkg"].as_str().unwrap().to_string());
            }
        }
    }

    let (mut rows, mut body, mut missing) = (Vec::new(), String::new(), Vec::new());
    // 같은 원문은 한 번만 싣는다
    let mut texts: BTreeMap<String, usize> = BTreeMap::new();
    let mut used: Vec<&Value> = seen.iter().map(|id| &packages[id]).filter(|p| !p["source"].is_null()).collect();
    used.sort_by_key(|p| p["name"].as_str().unwrap().to_lowercase());
    for p in used {
        let (name, ver) = (p["name"].as_str().unwrap(), p["version"].as_str().unwrap());
        let lic = p["license"].as_str().or(p["license_file"].as_str()).unwrap_or("알 수 없음");
        rows.push((name.to_string(), ver.to_string(), lic.to_string()));
        let line = "=".repeat(78);
        let _ = write!(body, "\n{line}\n{name} {ver}\n라이선스: {lic}\n홈페이지: {}\n{line}\n", p["repository"].as_str().unwrap_or(""));
        let dir = Path::new(p["manifest_path"].as_str().unwrap()).parent().unwrap();
        let mut files = Vec::new();
        license_files(dir, 6, &mut files);
        if files.is_empty() {
            // 원문 번호를 가리켜야 하므로 자리만 만들고 아래에서 채운다
            let authors: Vec<String> = arr(&p["authors"]).iter().filter_map(|a| a.as_str().map(String::from)).collect();
            let who = if authors.is_empty() { format!("The {name} authors") } else { authors.join(", ") };
            let _ = writeln!(body, "@@{name}@@");
            missing.push((name.to_string(), ver.to_string(), lic.to_string(), who));
        }
        for f in files {
            let text = String::from_utf8_lossy(&fs::read(&f).unwrap_or_default()).trim().replace("\r\n", "\n");
            let rel = f.strip_prefix(dir).unwrap_or(&f).display().to_string();
            let n = texts.len() + 1;
            match texts.get(&text) {
                Some(n) => drop(writeln!(body, "--- {rel} --- (원문 [{n}]과 같음)")),
                None => {
                    let _ = writeln!(body, "--- {rel} --- 원문 [{n}]\n{text}");
                    texts.insert(text, n);
                }
            }
        }
    }
    missing.retain(|(name, ver, lic, who)| {
        let text = standard_text(name, lic, who, &texts);
        body = body.replace(
            &format!("@@{name}@@"),
            text.as_deref().unwrap_or("(crate에 라이선스 파일이 없음. 위 라이선스 이름과 홈페이지를 확인하세요.)"),
        );
        println!("원문 파일 없음: {name} {ver} ({lic})");
        text.is_none()
    });
    let vendor = root.join("web/vendor");
    let versions = fs::read_to_string(vendor.join("VERSIONS.txt")).unwrap_or_default();
    for (file, label) in [("LICENSE.xterm", "xterm.js"), ("LICENSE.addon-fit", "@xterm/addon-fit"), ("LICENSE.codemirror", "CodeMirror 6")] {
        rows.push((label.into(), "web/vendor".into(), "MIT".into()));
        let text = fs::read_to_string(vendor.join(file)).expect("web/vendor의 라이선스 파일");
        let _ = write!(body, "\n{0}\n{label} (web/vendor, 버전: {1})\n라이선스: MIT\n{0}\n{text}\n", "=".repeat(78), versions.trim());
    }
    let mut out = format!("NineTerm에 포함된 제3자 소프트웨어와 라이선스\n\n{:<36} {:<18} 라이선스\n{}\n", "이름", "버전", "-".repeat(78));
    for (n, v, l) in &rows {
        let _ = writeln!(out, "{n:<36} {v:<18} {l}");
    }
    fs::write(root.join("THIRD_PARTY_LICENSES.txt"), out + &body).expect("파일 쓰기");

    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &rows {
        *by.entry(&r.2).or_default() += 1;
    }
    println!("{}개 라이브러리", rows.len());
    for (l, n) in by {
        println!("{n:>5}  {l}");
    }
    if !missing.is_empty() {
        println!("\n확인 필요:");
        for (name, ver, lic, _) in missing {
            println!("  {name} {ver} ({lic})");
        }
    }
}
