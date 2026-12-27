# NineTerm 개발 문서

설계와 개발 규칙, 폴더 구조는 [CLAUDE.md](../CLAUDE.md)에 있습니다. 요구 사항과 빌드·실행 방법은 [README](../README_ko.md)에, 창에서 직접 확인할 항목은 [수동 확인 항목](manual-checklist.md)에 있습니다.

## 테스트

### 자동 테스트

```powershell
cargo test
```

- 테스트 프로세스 안에서 띄우는 SSH·텔넷·HTTP 서버와 메모리 자격 증명 저장소를 쓰므로 외부 서버가 필요 없습니다. 실제 AI API는 부르지 않습니다.
- 자격 증명 관리자 테스트 하나만 실제 저장소에 임의의 이름으로 항목을 만들었다가 지웁니다.
- 명령 완료 감지 테스트 일부는 설정 줄을 실제 bash(Git Bash)에 넣어 확인합니다.

### 실서버 확인 (WSL)

**운영 서버에 접속해 테스트하지 마세요.** [core/tests/live.rs](../core/tests/live.rs)는 로컬 WSL의 sshd와 telnetd에 실제로 접속해 터미널, 많은 출력, vim, AI 승인 흐름, SFTP 왕복, 삭제를 확인합니다. 평소 `cargo test`에서는 건너뜁니다.

```powershell
wsl -d Ubuntu -- bash core/tests/live-server.sh /mnt/c/Users/<나>/live_key   # 임시 서버(그대로 켜 둠)
$env:NINETERM_LIVE_SSH_PORT = "20222"; $env:NINETERM_LIVE_TELNET_PORT = "20223"
$env:NINETERM_LIVE_USER = "<WSL 사용자>"; $env:NINETERM_LIVE_KEY = "C:\Users\<나>\live_key"
cargo test -p nineterm-core --test live -- --ignored
```

앱에서 직접 확인할 때는 WSL에서 `sudo service ssh start`를 하고 호스트 `localhost`, 포트 `22`로 접속합니다.

## 배포

```powershell
.\packaging\dist.ps1     # 라이선스 목록 생성, 릴리스 빌드, dist\NineTerm에 모으기
```

- `dist\NineTerm` 폴더를 통째로 복사해 `NineTerm.exe`를 실행합니다. 화면 파일은 exe 안에 들어 있습니다.
- WebView2 런타임이 필요합니다(Windows 11에는 기본으로 있음).
- 코드 서명을 하지 않았으므로 처음 실행할 때 Windows SmartScreen 경고가 뜰 수 있습니다.
- 사용자 데이터는 개발 실행과 같은 `%APPDATA%\nineTerm`을 씁니다.
