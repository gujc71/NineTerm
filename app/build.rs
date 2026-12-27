fn main() {
    // tauri-build는 아이콘 변경을 살피지 않아, 바꿔도 exe에 예전 아이콘이 남는다
    println!("cargo:rerun-if-changed=icons/icon.ico");
    // 화면이 부를 수 있는 명령은 이 셋뿐이다. capabilities/main.json이 허용한다
    let manifest = tauri_build::AppManifest::new().commands(&["api", "attach", "compare_window"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest)).expect("tauri 빌드 준비 실패");
}
