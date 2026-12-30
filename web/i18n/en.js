// 영어 번역. 키는 화면 코드(js)와 index.html(html)에 있는 한국어 원문이다(쓰는 법은 i18n.js).
// 한국어 원문을 바꾸면 여기의 키도 함께 바꾼다. 빠지거나 남은 키는 web-tests/i18n.test.js가 찾아낸다.
'use strict';

// eslint-disable-next-line no-unused-vars
const NT_EN = {
  js: {
    '기록을 줄일까요?':
      'Keep fewer records?',
    '지운 기록은 되돌릴 수 없습니다.':
      'Deleted records cannot be recovered.',
    '줄이고 저장':
      'Reduce and save',
    '{0}일이 지난 감사 기록(명령, 파일 전송)을 지금 지웁니다.':
      'Audit records (commands, file transfers) older than {0} days are deleted now.',
    '접속마다 최근 채팅 {0}개만 남깁니다. 넘는 채팅은 새 채팅이 생길 때 지웁니다.':
      'Only the latest {0} chats per connection are kept. Chats beyond that are deleted when a new chat is created.',
    '오래된 감사 기록 {0}건을 지웠습니다.':
      'Deleted {0} old audit record(s).',
    '배경':
      'Background',
    '글자':
      'Text',
    '커서':
      'Cursor',
    '선택 영역':
      'Selection',
    '검정':
      'Black',
    '빨강':
      'Red',
    '초록':
      'Green',
    '노랑':
      'Yellow',
    '파랑':
      'Blue',
    '자주':
      'Purple',
    '청록':
      'Cyan',
    '흰색':
      'White',
    '밝은 검정':
      'Bright black',
    '밝은 빨강':
      'Bright red',
    '밝은 초록':
      'Bright green',
    '밝은 노랑':
      'Bright yellow',
    '밝은 파랑':
      'Bright blue',
    '밝은 자주':
      'Bright purple',
    '밝은 청록':
      'Bright cyan',
    '밝은 흰색':
      'Bright white',
    '기본 (검은 배경)':
      'Default (black background)',
    '밝게':
      'Light',
    '짙은 빨강 (운영 서버 구분용)':
      'Dark red (to mark production servers)',
    'JSON 형식이 아닙니다.':
      'This is not valid JSON.',
    '색 구성표 하나의 JSON이 필요합니다.':
      'JSON for a single color scheme is required.',
    '색이 없거나 #rrggbb 형식이 아닙니다: {0}':
      'Colors are missing or not in #rrggbb format: {0}',
    '가져온 색':
      'Imported colors',
    '내 PC':
      'My PC',
    '복사하지 못했습니다.':
      'Could not copy.',
    '클립보드를 읽지 못했습니다. Ctrl+V로 붙여넣으세요.':
      'Could not read the clipboard. Paste with Ctrl+V.',
    '(빈 줄)':
      '(empty line)',
    '… 외 {0}줄':
      '… and {0} more line(s)',
    '여러 줄을 붙여넣을까요?':
      'Paste multiple lines?',
    '\'{0}\'에 줄바꿈이 든 내용을 붙여넣습니다. 줄마다 바로 실행될 수 있습니다.':
      'This will paste text with line breaks into \'{0}\'. Each line may run immediately.',
    '붙여넣기':
      'Paste',
    '탭 닫기 (연결 끊기)':
      'Close tab (disconnect)',
    '{0} 탭 닫기':
      'Close tab {0}',
    '벨':
      'Bell',
    '터미널 벨이 울렸습니다':
      'The terminal bell rang',
    '텔넷':
      'Telnet',
    '텔넷: 암호화되지 않음':
      'Telnet: not encrypted',
    '탭을 닫을까요?':
      'Close the tab?',
    '\'{0}\' 탭에서 AI 작업이 진행 중입니다.':
      'An AI task is in progress in tab \'{0}\'.',
    '닫으면 연결을 끊고 AI 작업을 취소합니다. 서버에서 이미 실행 중인 명령은 연결이 끊기면서 함께 멈출 수 있습니다.':
      'Closing disconnects and cancels the AI task. Commands already running on the server may stop when the connection closes.',
    '연결 끊고 닫기':
      'Disconnect and close',
    '\'{0}\' ({1}) 연결을 끊고 탭을 닫습니다.':
      'Disconnects \'{0}\' ({1}) and closes the tab.',
    'AI 생각 중':
      'AI thinking',
    '승인 대기':
      'Awaiting approval',
    '답 대기':
      'Awaiting answer',
    'AI 실행 중':
      'AI running',
    'AI 전송 중':
      'AI transferring',
    '입력 대기':
      'Waiting for input',
    '삭제 중':
      'Deleting',
    '전송 중':
      'Transferring',
    '전송 확인':
      'Confirm transfer',
    '\'{0}\' 탭에서 {1} 기다립니다.':
      'Tab \'{0}\': {1}.',
    'AI가 답을':
      'the AI is waiting for an answer',
    '실행 중인 명령이 입력을':
      'a running command is waiting for input',
    'AI 제안이 승인을':
      'an AI proposal is waiting for approval',
    '\r\n\u001b[33m[연결 종료{0}]\u001b[0m\r\n':
      '\r\n\u001b[33m[Disconnected{0}]\u001b[0m\r\n',
    '완료 감지: 꺼짐':
      'Command tracking: off',
    '이 접속은 명령 완료 감지를 쓰지 않습니다(접속 수정에서 켤 수 있음).':
      'This connection does not use command tracking (you can turn it on by editing the connection).',
    '완료 감지: 준비 중':
      'Command tracking: preparing',
    '셸 프롬프트가 나오기를 기다리고 있습니다.':
      'Waiting for the shell prompt to appear.',
    '완료 감지: 적용 중':
      'Command tracking: applying',
    '현재 셸에 설정 한 줄을 입력했습니다.':
      'One setup line was typed into the current shell.',
    '완료 감지: 켜짐':
      'Command tracking: on',
    '명령의 끝과 종료 코드를 셸 표시(OSC 133)로 확인합니다.':
      'The end and exit code of commands are confirmed by shell marks (OSC 133).',
    '완료 감지: 추정 모드':
      'Command tracking: estimating',
    'bash·zsh 프롬프트를 찾지 못했거나 표시가 오지 않았습니다. 명령의 끝은 프롬프트 모양과 출력이 멈춘 시간으로 추정하고, 종료 코드는 알 수 없습니다.':
      'No bash or zsh prompt was found, or no marks arrived. The end of a command is estimated from the shape of the prompt and idle output, and exit codes are unknown.',
    '완료 감지: 적용 안 됨':
      'Command tracking: not applied',
    '접속 직후 입력이 먼저 들어와 자동으로 적용하지 않았습니다. 빈 프롬프트에서 [완료 감지 적용]을 누르세요.':
      'Something was typed right after connecting, so it was not applied automatically. Press [Enable command tracking] at an empty prompt.',
    '이 셸에 완료 감지를 적용할까요?':
      'Apply command tracking to this shell?',
    'sudo su, bash, ssh 등으로 연 안쪽 셸로 보입니다. AI가 명령의 끝을 알 수 있게 설정 한 줄을 입력한 뒤 요청을 시작합니다.':
      'This looks like an inner shell opened with sudo su, bash, ssh, etc. One setup line will be typed so the AI can tell when commands end, and then your request starts.',
    '지금 프롬프트: {0}':
      'Current prompt: {0}',
    '이 셸에만 적용하며 서버 파일은 바꾸지 않습니다.':
      'It applies to this shell only. No server files are changed.',
    '셸이 아닌 프로그램의 프롬프트이면 [취소]를 누르세요.':
      'If this is the prompt of a program that is not a shell, press [Cancel].',
    '적용하고 시작':
      'Apply and start',
    '완료 감지를 적용하지 않아 AI 작업을 시작하지 않았습니다.':
      'Command tracking was not applied, so the AI task was not started.',
    '완료 감지: 안쪽 셸에 없음':
      'Command tracking: not in inner shell',
    'sudo su, bash, ssh 등으로 연 안쪽 셸로 보입니다. 이 셸에서 AI를 쓰려면 빈 프롬프트에서 [완료 감지 적용]을 누르세요. 셸이 아닌 프로그램이면 누르지 마세요.':
      'This looks like an inner shell opened with sudo su, bash, ssh, etc. To use the AI in it, click [Enable command tracking] at an empty prompt. Do not click it if this is not a shell.',
    '명령 실행 중…':
      'Running command…',
    ' · {0}초':
      ' · {0}s',
    '마지막 명령: 종료 코드 {0}{1}{2}':
      'Last command: exit code {0}{1}{2}',
    ' (성공)':
      ' (success)',
    ' (실패)':
      ' (failed)',
    '마지막 명령: 종료 코드 알 수 없음{0}':
      'Last command: exit code unknown{0}',
    '연결 안 됨':
      'Not connected',
    '연결 끊기':
      'Disconnect',
    '연결 끊김: {0}':
      'Disconnected: {0}',
    '연결됨: {0}':
      'Connected: {0}',
    '탭 닫기':
      'Close tab',
    '올리지 않은 파일 {0}개가 지워집니다':
      '{0} file(s) not uploaded will be deleted',
    'AI가 만들거나 고쳤지만 서버에 올리지 않은 임시 파일입니다. 필요하면 취소하고 다른 곳에 복사해 두세요.':
      'These are temporary files that the AI created or edited but that were not uploaded to a server. If you need them, cancel and copy them somewhere else.',
    '… 외 {0}개':
      '… and {0} more',
    '지우고 끝내기':
      'Delete and quit',
    '{0} — 두 번 누르거나 Enter로 접속{1}':
      '{0} — double-click or press Enter to connect{1}',
    ' (열려 있음: 새 탭으로 하나 더 엽니다)':
      ' (already open: opens one more in a new tab)',
    '접속 중…':
      'Connecting…',
    ' · 암호화 안 됨':
      ' · not encrypted',
    '수정 (F2)':
      'Edit (F2)',
    '{0} 수정':
      'Edit {0}',
    '삭제 (Delete)':
      'Delete (Delete)',
    '{0} 삭제':
      'Delete {0}',
    '접속':
      'Connect',
    '수정':
      'Edit',
    '작업 지침 편집':
      'Edit guide',
    '삭제':
      'Delete',
    '접속을 삭제할까요?':
      'Delete this connection?',
    '저장된 비밀번호와 키 암호도 Windows 자격 증명 관리자에서 함께 지웁니다.':
      'The saved password and key passphrase are also deleted from Windows Credential Manager.',
    '열려 있는 탭은 그대로 유지됩니다.':
      'Open tabs stay open.',
    '접속 중: {0}…':
      'Connecting: {0}…',
    '접속 중 오류가 발생했습니다.':
      'An error occurred while connecting.',
    '접속하지 못했습니다.':
      'Could not connect.',
    '비밀번호 입력':
      'Enter password',
    '키 암호 입력':
      'Enter key passphrase',
    '저장된 {0}로 인증하지 못했습니다. 다시 입력하세요.':
      'Authentication with the saved {0} failed. Enter it again.',
    '비밀번호':
      'password',
    '키 암호':
      'key passphrase',
    '사용자 (선택, 표시용)':
      'User (optional, for display)',
    '사용자':
      'User',
    '로그인은 접속 후 터미널에서':
      'Log in from the terminal after connecting',
    '접속 수정':
      'Edit connection',
    '새 접속':
      'New connection',
    '앱 설정을 따름':
      'Follow app settings',
    '저장됨 (바꾸려면 새로 입력)':
      'Saved (type to replace)',
    'AI 사용':
      'AI on',
    'AI 끔':
      'AI off',
    '완료 감지 켬':
      'Command tracking on',
    '완료 감지 끔':
      'Command tracking off',
    '지침 연결됨':
      'Guide linked',
    '집계만 AI에':
      'Only aggregates to AI',
    '이름표: {0}':
      'Label: {0}',
    '접속 정보는 저장했지만 화면 설정은 저장하지 못했습니다. {0}':
      'The connection was saved, but its display settings were not. {0}',
    '제어: 사용자':
      'Control: you',
    '지금은 사용자가 입력합니다.':
      'You have the keyboard.',
    '제어: AI 생각 중':
      'Control: AI thinking',
    'AI가 다음 행동을 정하고 있습니다. 아무 키나 누르거나 [AI 멈추기]로 제어권을 되찾습니다.':
      'The AI is deciding what to do next. Press any key or [Stop AI] to take back control.',
    '제어: 승인 대기':
      'Control: awaiting approval',
    'AI 제안을 실행하려면 Enter 또는 [실행], 거부하려면 Esc 또는 [거부]를 누르세요.':
      'To run the AI\'s proposal press Enter or [Run]. To reject it press Esc or [Reject].',
    '제어: 답 대기':
      'Control: awaiting answer',
    'AI가 작업에 필요한 정보를 묻고 있습니다. AI 창의 질문 창에 답하면 이어서 진행합니다. 터미널에서 키를 누르면 AI 작업을 멈추고 제어권을 되찾습니다.':
      'The AI is asking for information it needs. Answer in the question box in the AI panel and it continues. Pressing a key in the terminal stops the AI task and returns control to you.',
    '제어: AI 명령 실행 중':
      'Control: AI running a command',
    '승인한 명령이 실행 중입니다. 키를 누르거나 [AI 멈추기]를 누르면 AI의 다음 행동을 막지만 명령은 계속 돕니다. 명령까지 멈추려면 [중지 (Ctrl+C)]를 누르세요.':
      'An approved command is running. Pressing a key or [Stop AI] prevents the AI\'s next action, but the command keeps running. To stop the command too, press [Interrupt (Ctrl+C)].',
    '제어: AI 파일 전송 중':
      'Control: AI transferring files',
    '승인한 파일 전송이 진행 중입니다. 터미널에서 키를 누르면 제어권만 돌아오고 전송은 계속합니다. 그만두려면 SFTP 탭의 [전송 멈추기]를 누르세요.':
      'An approved file transfer is in progress. Pressing a key in the terminal returns control to you, but the transfer continues. To cancel it, press [Stop transfer] in the SFTP tab.',
    '위험도(AI 주장): 낮음':
      'Risk (AI\'s claim): low',
    '위험도(AI 주장): 보통':
      'Risk (AI\'s claim): medium',
    '위험도(AI 주장): 높음':
      'Risk (AI\'s claim): high',
    '원문 보기: {0} {1}번째 줄':
      'View original: {0} line {1}',
    '생각 중':
      'Thinking',
    '크게 보기':
      'Enlarge',
    '붙인 이미지 {0} 크게 보기':
      'Enlarge attached image {0}',
    '붙인 이미지 {0} / {1}{2}':
      'Attached image {0} / {1}{2}',
    ' (채팅 기록에는 작은 미리보기만 남습니다)':
      ' (only a small preview is kept in the chat history)',
    '진행 과정':
      'Progress',
    '승인 대기 중 · 터미널에서 Enter 실행 / Esc 거부':
      'Awaiting approval · in the terminal, Enter runs / Esc rejects',
    '승인 대기 중 · 터미널에서 Enter 보내기 / Esc 거부 / 다른 글자를 치면 직접 답하기':
      'Awaiting approval · in the terminal, Enter sends / Esc rejects / typing anything else answers directly',
    '(Enter만 보냄)':
      '(Enter only)',
    '승인 대기 중 · [전송] 버튼으로 승인 / Esc 거부 (Enter는 쓰지 않음)':
      'Awaiting approval · approve with the [Transfer] button / Esc rejects (Enter is not used)',
    '사용자 다운로드':
      'User download',
    '사용자 업로드':
      'User upload',
    '파일 전송 제안':
      'File transfer proposal',
    '{0} 제안 #{1}':
      '{0} proposal #{1}',
    '입력':
      'Input',
    '명령':
      'Command',
    '낮음':
      'Low',
    '보통':
      'Medium',
    '높음':
      'High',
    '방향':
      'Direction',
    '원본':
      'Source',
    '대상':
      'Destination',
    '크기':
      'Size',
    '프로그램의 질문: {0}':
      'Program\'s question: {0}',
    '전송 중… {0} / {1} ({2}%)':
      'Transferring… {0} / {1} ({2}%)',
    '전송 중… {0}':
      'Transferring… {0}',
    '서버 파일을 받는 중…{0}':
      'Downloading server file…{0}',
    '입력을 기다리는 중 · 터미널에 답하면 이어집니다':
      'Waiting for input · answer in the terminal to continue',
    '실행 중…':
      'Running…',
    '자동 승인 · 프로그램에 보냄':
      'Auto-approved · sent to the program',
    '입력 제안 #{0}: {1} (자동 승인)':
      'Input proposal #{0}: {1} (auto-approved)',
    '자동 승인 · 실행 중…':
      'Auto-approved · running…',
    '승인함 · 프로그램에 보냄':
      'Approved · sent to the program',
    '보내지 않음 · 직접 답했거나 프로그램이 더 기다리지 않음':
      'Not sent · you answered directly or the program is no longer waiting',
    '승인함 · 전송 준비 중…':
      'Approved · preparing transfer…',
    '승인함 · 실행 중…':
      'Approved · running…',
    '거부함 · 보내지 않음':
      'Rejected · not sent',
    '취소됨 · 사용자가 제어권을 되찾음':
      'Canceled · you took back control',
    ' · 자동 승인':
      ' · auto-approved',
    '✓ 완료 · 종료 코드 0':
      '✓ Done · exit code 0',
    '✗ 실패 · 종료 코드 {0}':
      '✗ Failed · exit code {0}',
    '끝난 것으로 추정 · 종료 코드 알 수 없음':
      'Assumed finished · exit code unknown',
    '✗ 실행되지 않음 · 셸이 명령을 받아들이지 않음':
      '✗ Not run · the shell did not accept the command',
    '페이저(--More-- 등) 화면에서 멈춤 · 사용자에게 넘김':
      'Stopped at a pager (--More-- etc.) · handed to you',
    '시간 초과로 중지 · 완료 여부 확인 안 됨':
      'Stopped: timed out · completion not confirmed',
    '전체 보기':
      'Show all',
    '? 완료 여부를 판단하지 못함':
      '? Could not determine whether it finished',
    'AI 질문 · 아래 질문 창에 답하세요':
      'AI question · answer in the question box below',
    'AI 질문 · 아래 입력란에 답하세요':
      'AI question · answer in the input box below',
    'AI 질문 · 선택 필요':
      'AI question · choose one',
    'AI 질문 · 입력 필요':
      'AI question · input needed',
    '직접 입력':
      'Type my own answer',
    '방금 나타난 질문입니다. 잠시 뒤에 고르세요.':
      'This question just appeared. Choose in a moment.',
    'AI 질문 · 답함':
      'AI question · answered',
    'AI 질문 · 답하지 않음':
      'AI question · not answered',
    '권한 부족 · {0}':
      'Permission denied · {0}',
    '취소됨 · {0}':
      'Canceled · {0}',
    '알림':
      'Notice',
    '오류':
      'Error',
    'AI 설정 정보가 없습니다. [AI 설정]에서 제공사와 키를 저장하세요.':
      'AI is not set up. Save a provider and key in [AI settings].',
    '{0} API 키가 없습니다. [AI 설정]에서 저장하세요.':
      'No {0} API key. Save it in [AI settings].',
    '{0} 주소가 없습니다. [AI 설정]에서 저장하세요.':
      'No {0} address. Save it in [AI settings].',
    '이 접속은 AI 사용이 꺼져 있습니다(접속 수정에서 켤 수 있음).':
      'AI is turned off for this connection (you can turn it on by editing the connection).',
    'AI 연결됨: {0}':
      'AI connected: {0}',
    'AI 연결 실패: {0}{1}':
      'AI connection failed: {0}{1}',
    'AI 준비됨(아직 요청하지 않음): {0}':
      'AI ready (no request yet): {0}',
    'AI 창 (열기/닫기) · {0}':
      'AI panel (open/close) · {0}',
    'AI 창 · {0}':
      'AI panel · {0}',
    '제어: 비밀 입력 대기':
      'Control: awaiting secret input',
    '제어: 입력 대기':
      'Control: awaiting input',
    '실행 중인 명령이 입력을 기다립니다. 터미널에 직접 답하면 AI가 작업을 이어 갑니다. Esc, Ctrl+C 또는 [AI 멈추기]는 제어권을 되찾습니다.':
      'The running command is waiting for input. If you answer in the terminal, the AI continues. Esc, Ctrl+C or [Stop AI] takes back control.',
    '제어: 서버 파일 삭제 중':
      'Control: deleting server files',
    '확인한 서버 파일을 지우는 중입니다. 터미널에서 키를 누르면 남은 파일은 지우지 않습니다.':
      'Deleting the server files you confirmed. Pressing a key in the terminal keeps the remaining files.',
    '제어: 파일 전송 중':
      'Control: transferring files',
    'AI 요청에 붙인 서버 파일을 받거나 서버 파일을 바꾸는 중입니다. 터미널에서 키를 누르면 남은 작업을 멈춥니다.':
      'Downloading server files attached to the AI request, or changing server files. Pressing a key in the terminal stops what remains.',
    '\'{0}\' 탭에서 파일 전송이 진행 중입니다.':
      'A file transfer is in progress in tab \'{0}\'.',
    '닫으면 연결을 끊고 전송을 멈춥니다. 기존 파일은 그대로입니다.':
      'Closing disconnects and stops the transfer. Existing files are unchanged.',
    '제어: 전송 확인 대기':
      'Control: confirm transfer',
    '전송을 시작하려면 [전송], 그만두려면 Esc 또는 [거부]를 누르세요.':
      'Press [Transfer] to start, or Esc or [Reject] to cancel.',
    '제어: ':
      'Control: ',
    ' · 여기에 답하면 AI가 이어 갑니다':
      ' · answer here and the AI continues',
    '요청':
      'Send',
    '삭제 멈추기':
      'Stop deleting',
    '전송 멈추기':
      'Stop transfer',
    'AI 멈추기':
      'Stop AI',
    '요청 (Enter)':
      'Send (Enter)',
    '{0} (Esc) · 남은 작업을 멈추고 제어권을 되찾습니다':
      '{0} (Esc) · stops the remaining work and takes back control',
    'AI 멈추기 (Esc) · AI의 다음 행동을 막고 제어권을 되찾습니다. 서버에는 아무것도 보내지 않으며, 이미 실행 중인 명령은 계속 돕니다(멈추려면 [중지 (Ctrl+C)])':
      'Stop AI (Esc) · prevents the AI\'s next action and takes back control. Nothing is sent to the server, and a command that is already running keeps running (to stop it, use [Interrupt (Ctrl+C)])',
    '탭을 먼저 여세요.':
      'Open a tab first.',
    'AI 작업 중입니다. Esc나 오른쪽 중지 버튼으로 멈추고, 터미널에서 키를 누르면 제어권을 되찾습니다.':
      'The AI is working. Stop it with Esc or the stop button on the right, or press a key in the terminal to take back control.',
    '예: 디스크 사용량이 높은 원인 찾기 (Enter 요청, Shift+Enter 줄바꿈)':
      'e.g. Find out why disk usage is high (Enter to send, Shift+Enter for a new line)',
    '답을 입력하세요.':
      'Enter an answer.',
    '답을 보내지 못했습니다.':
      'Could not send the answer.',
    '프로그램에 입력 · 아직 보내지 않음':
      'Input to program · not sent yet',
    '명령 실행 · 아직 보내지 않음':
      'Run command · not sent yet',
    '파일 다운로드 · 아직 시작하지 않음':
      'File download · not started yet',
    '파일 업로드 · 아직 시작하지 않음':
      'File upload · not started yet',
    '덮어쓰기':
      'Overwrite',
    '이유: {0}':
      'Reason: {0}',
    '위험도(AI 주장): {0}':
      'Risk (AI\'s claim): {0}',
    '주의: {0}':
      'Caution: {0}',
    '앱 경고: {0}':
      'App warning: {0}',
    '실행 중인 프로그램에 이 입력을 보낼까요?':
      'Send this input to the running program?',
    'AI가 제안한 파일 전송을 시작할까요?':
      'Start the file transfer proposed by the AI?',
    'AI가 제안한 이 명령을 실행할까요?':
      'Run this command proposed by the AI?',
    'AI가 적은 값 그대로 보내기: {0}':
      'Send exactly what the AI wrote: {0}',
    '승인 대기 중 · 아래에서 보낼 방법을 고르세요':
      'Waiting for approval · choose how to send it below',
    '비밀번호가 필요한 줄입니다. 어떻게 보낼까요?':
      'This line needs a password. How should it be sent?',
    '고르거나 누르세요(이 창을 누르면 숫자 키와 ↑↓도 됩니다). 여기에 입력한 비밀번호는 AI에 보내지 않고 저장하지도 않지만, 터미널 화면에는 보일 수 있습니다. 터미널의 Enter로는 보내지 않습니다.':
      'Click an option (after clicking this box, number keys and ↑↓ also work). A password entered here is not sent to the AI or saved, but it may be visible on the terminal screen. Enter in the terminal does not send it.',
    '보내지 못했습니다.':
      'Could not send it.',
    '(Space 키)':
      '(Space key)',
    '예, 이 키만 보내기 (Enter 없음)':
      'Yes, send only this key (no Enter)',
    '예, 보내기 (끝에 Enter)':
      'Yes, send (followed by Enter)',
    '예, 전송하기':
      'Yes, transfer',
    '예, 실행하기':
      'Yes, run',
    '1~2 키나 ↑↓·Enter로 고르거나 누르세요(이 창을 누른 뒤). 파일 전송은 터미널의 Enter로는 승인하지 않습니다. Esc는 거부입니다.':
      'Click a choice, or use 1–2 or ↑↓ and Enter (after clicking this box). File transfers cannot be approved with Enter in the terminal. Esc rejects.',
    '터미널에서 Enter = 1, Esc = {0}. 이 창을 누르면 숫자 키와 ↑↓로 고를 수 있습니다. {1}':
      'In the terminal: Enter = 1, Esc = {0}. After clicking this box you can choose with number keys and ↑↓. {1}',
    '터미널에 다른 글자를 치면 이 제안을 거두고 직접 답한 것으로 보며, AI는 작업을 이어 갑니다.':
      'Typing anything else in the terminal withdraws this proposal and counts as your own answer; the AI continues.',
    '다른 키를 누르면 제어권을 되찾고 그 키는 서버로 갑니다.':
      'Any other key takes back control and goes to the server.',
    '방금 나타난 제안입니다. 잠시 뒤에 고르세요.':
      'This proposal has just appeared. Choose in a moment.',
    '승인하지 못했습니다.':
      'Could not approve.',
    '거부하지 못했습니다.':
      'Could not reject.',
    '위험 안내 창 설정을 저장하지 못했습니다.':
      'Could not save the risk notice setting.',
    '자동 승인(Auto)을 켤까요?':
      'Turn on auto-approve (Auto)?',
    '접속: {0}':
      'Connection: {0}',
    '앱 경고가 없는 명령(예: ls, df, mkdir, mv)과 정해진 sudo 조회(예: sudo docker ps, sudo systemctl status)는 묻지 않고 바로 실행합니다.':
      'Commands without an app warning (e.g. ls, df, mkdir, mv) and certain read-only sudo commands (e.g. sudo docker ps, sudo systemctl status) run immediately without asking.',
    '그 밖에 rm, sudo, systemctl restart, 파일 덮어쓰기 등 경고가 붙는 명령과 AI가 위험도 높음으로 밝힌 명령, 파일 전송은 계속 묻습니다.':
      'Other commands with a warning such as rm, sudo, systemctl restart and overwriting files, commands the AI marks as high risk, and file transfers still ask.',
    'nc, telnet 등으로 접속한 동안 AI가 보내는 줄(메일 발송 포함)도 묻지 않고 보냅니다. 비밀번호가 든 줄, 메일·파일 삭제, (y/N) 같은 질문의 답은 계속 묻습니다.':
      'While connected with nc, telnet and similar, lines from the AI are also sent without asking, including sending mail. Lines with a password, deleting mail or files, and answers to questions such as (y/N) still ask.',
    '경고 검사는 완벽하지 않습니다. 서버 출력 속 문장에 속은 AI가 경고 없는 명령을 실행할 수 있습니다.':
      'Warning checks are not perfect. An AI deceived by text in server output could run a command that has no warning.',
    '실행 중에도 아무 키나 누르면 AI의 다음 행동을 막고, 기록에는 \'자동 승인\'으로 남습니다.':
      'Pressing any key still prevents the AI\'s next action, and the log records these as \'Auto-approved\'.',
    '이 접속에 저장되어, 직접 승인으로 바꿀 때까지 새 채팅, 다시 접속, 앱을 다시 켠 뒤에도 유지됩니다.':
      'This is saved for this connection and stays on in new chats, after reconnecting and after restarting the app, until you switch back to manual approval.',
    '저장하지 않은 접속이라 이 탭에만 적용되며, 다시 접속하면 직접 승인으로 돌아갑니다.':
      'This connection is not saved, so this applies to this tab only and returns to manual approval when you reconnect.',
    '승인 방식을 저장하지 못했습니다. 다음에 접속하면 이전 방식으로 시작할 수 있습니다.':
      'Could not save the approval mode. The next connection may start with the previous mode.',
    '위험을 알고 켜기':
      'I understand the risk, turn on',
    '모드를 바꾸지 못했습니다.':
      'Could not change the mode.',
    '이전 채팅 기록 · 결과가 남지 않음':
      'Earlier chat · no result kept',
    '이전':
      'Earlier',
    '오늘':
      'Today',
    '어제':
      'Yesterday',
    '최근 7일':
      'Last 7 days',
    '이 채팅 삭제 (Del)':
      'Delete this chat (Del)',
    '채팅 삭제: {0}':
      'Delete chat: {0}',
    '{0}\n마지막 대화: {1}':
      '{0}\nLast message: {1}',
    '찾는 채팅이 없습니다.':
      'No matching chats.',
    '이 접속에서 나눈 채팅이 없습니다.':
      'No chats on this connection yet.',
    '최근 {0}개만 보입니다. 이전 채팅은 제목으로 찾으세요. 접속마다 {1}개까지 저장하고 넘으면 오래된 것부터 지웁니다.':
      'Only the latest {0} are shown. Search by title for older chats. Up to {1} are kept per connection, then the oldest are deleted.',
    '채팅 기록을 읽지 못했습니다.':
      'Could not read the chat history.',
    'AI 작업이 끝난 뒤 채팅을 바꿀 수 있습니다. 먼저 [AI 멈추기]를 누르세요.':
      'You can switch chats after the AI task has finished. Press [Stop AI] first.',
    '채팅 삭제':
      'Delete chat',
    '이 채팅을 기록에서 지울까요? 되돌릴 수 없습니다.':
      'Delete this chat from the history? This cannot be undone.',
    '마지막 대화: {0}':
      'Last message: {0}',
    '지금 열어 둔 채팅입니다. 지우면 새 채팅으로 시작합니다.':
      'This chat is open now. Deleting it starts a new chat.',
    '명령과 파일 전송의 감사 기록은 지워지지 않습니다.':
      'The audit log of commands and file transfers is not deleted.',
    '채팅을 지우지 못했습니다.':
      'Could not delete the chat.',
    '앞서 보낸 요청의 파일을 받는 중입니다. 끝난 뒤 다시 보내세요.':
      'Files for your previous request are being downloaded. Send again when that finishes.',
    '이미지를 준비하는 중입니다. 잠시 뒤 다시 보내세요.':
      'Images are being prepared. Send again in a moment.',
    'AI 작업을 시작하지 못했습니다.':
      'Could not start the AI task.',
    '{0} · {1}×{2} · {3}{4}\n눌러서 크게 보기':
      '{0} · {1}×{2} · {3}{4}\nClick to enlarge',
    ' (줄여서 보냄)':
      ' (sent at reduced size)',
    '이미지를 준비하는 중…':
      'Preparing image…',
    '붙여넣은 이미지 {0}{1}':
      'Pasted image {0}{1}',
    ' (준비 중)':
      ' (preparing)',
    '이 이미지 빼기':
      'Remove this image',
    '이미지 {0} 빼기':
      'Remove image {0}',
    '이미지는 요청당 {0}개까지 붙일 수 있습니다.':
      'You can attach up to {0} images per request.',
    '이미지는 요청당 {0}개까지 붙일 수 있어 {1}개는 넣지 않았습니다.':
      'You can attach up to {0} images per request, so {1} were not added.',
    '붙여넣은 이미지':
      'Pasted image',
    '이미지를 읽지 못했습니다. PNG, JPEG, GIF, WebP 이미지를 붙여 주세요.':
      'Could not read the image. Attach a PNG, JPEG, GIF or WebP image.',
    '전송 주소: {0}':
      'Sent to: {0}',
    '동의하지 않아 AI 작업을 시작하지 않았습니다.':
      'The AI task was not started because you did not agree.',
    '기본값: claude-opus-5-5':
      'Default: claude-opus-5-5',
    '먼저 ollama pull <모델>로 받아 두세요. 설치한 다른 모델 이름도 입력할 수 있습니다.':
      'Download it first with ollama pull <model>. You can also enter another installed model.',
    '예: claude-opus-5-5':
      'e.g. claude-opus-5-5',
    '사용할 OpenAI 모델 이름':
      'OpenAI model name to use',
    '사용할 Gemini 모델 이름':
      'Gemini model name to use',
    'LG 약관은 비상업적 이용만 허용합니다. API 키는 발급 후 30일이 지나면 만료되고, 이미지는 읽지 못합니다. 학습 동의 여부는 EXAONE 플랫폼에서 확인하세요.':
      'LG\'s terms allow non-commercial use only. API keys expire 30 days after they are issued, and images cannot be read. Check your training consent on the EXAONE platform.',
    '이미지는 읽지 못합니다. 이름이 -contributor로 끝나는 모델은 보낸 내용을 1년 동안 저장하고 학습에 쓰므로 쓰지 마세요.':
      'Images cannot be read. Do not use models whose names end in -contributor: what you send is stored for one year and used for training.',
    '끔 (빠름)':
      'Off (faster)',
    '{0} (기본)':
      '{0} (default)',
    '최대 (느림)':
      'Max (slower)',
    'Magnitude 앱에서 모델을 먼저 받은 뒤 모델 ID를 그대로 입력하세요(표시 이름은 안 됩니다). ID는 웹 브라우저에서 서버 주소 뒤에 /models를 붙여 열면 보입니다. API 키는 다른 PC의 Magnitude에 접속할 때만 필요합니다.':
      'Download a model in the Magnitude app first, then enter its exact model ID (display names are not accepted). To see the IDs, open the server address followed by /models in a web browser. An API key is needed only to connect to Magnitude on another PC.',
    'Magnitude의 모델 ID':
      'Model ID in Magnitude',
    'Ollama에 설치한 모델 이름':
      'Name of a model installed in Ollama',
    '비우면 기본 주소':
      'Leave empty for the default address',
    '앱에만 입력하세요. 채팅 등에 붙여넣지 마세요.':
      'Enter it only in the app. Do not paste it into chats.',
    '✓ 저장된 키 있음':
      '✓ Key saved',
    '저장된 키 없음':
      'No key saved',
    'AI 설정을 읽지 못했습니다.':
      'Could not read the AI settings.',
    'API 키는 Windows 자격 증명 관리자에만 저장하고 DB나 파일에는 남기지 않습니다. ':
      'The API key is stored only in Windows Credential Manager, never in the database or files. ',
    '제공사를 바꾸면 처음 사용할 때 다시 동의를 받습니다. ':
      'If you change the provider, you will be asked to agree again on first use. ',
    '{0} 저장했습니다. 아직 저장하지 않은 탭: {1}':
      'Saved {0}. Tabs not saved yet: {1}',
    '저장하지 않고 닫을까요?':
      'Close without saving?',
    '저장하지 않은 내용이 사라집니다.':
      'Unsaved changes will be lost.',
    '저장하지 않고 닫기':
      'Close without saving',
    'AI 설정을':
      'AI settings',
    '대기':
      'Pending',
    '승인':
      'Approved',
    '자동 승인':
      'Auto-approved',
    '거부':
      'Rejected',
    '끼어듦':
      'Interrupted',
    '취소':
      'Canceled',
    '사용자 직접(승인 없음)':
      'By user (no approval)',
    '전체':
      'All',
    '{0}건 중 {1}건 표시 · 시각은 이 PC 기준 · 행을 누르면 전체 내용을 봅니다':
      'Showing {1} of {0} · times are in this PC\'s time zone · click a row for full details',
    '업로드':
      'Upload',
    '다운로드':
      'Download',
    '서버 파일 삭제':
      'Delete server file',
    '내 PC 파일 삭제(휴지통)':
      'Delete My PC file (Recycle Bin)',
    '서버 새 폴더':
      'New server folder',
    '서버 새 파일':
      'New server file',
    '서버 이름 바꾸기':
      'Rename on server',
    '서버 권한 바꾸기':
      'Change server permissions',
    '내 PC 새 폴더':
      'New My PC folder',
    '내 PC 새 파일':
      'New My PC file',
    '내 PC 이름 바꾸기':
      'Rename on My PC',
    '완료':
      'Done',
    '건너뜀':
      'Skipped',
    '중단':
      'Aborted',
    '실패':
      'Failed',
    '권한 필요':
      'Permission needed',
    '보내지 않음':
      'Not sent',
    '완료(추정)':
      'Done (estimated)',
    '실행되지 않음':
      'Not run',
    '확인 못 함':
      'Unconfirmed',
    '페이저에서 멈춤':
      'Stopped at pager',
    '결과 기록 없음':
      'No result recorded',
    '[제안과 다르게 전송]':
      '[Sent differs]',
    '제안과 같음':
      'Same as proposed',
    '전송 기록 없음':
      'No record of sending',
    '(빈 글자)':
      '(empty)',
    '제안 명령':
      'Proposed command',
    '실제 전송':
      'Sent',
    '이유':
      'Reason',
    '위험도(AI 주장)':
      'Risk (AI claim)',
    '결과':
      'Result',
    '내 PC 경로':
      'My PC path',
    '서버 경로':
      'Server path',
    '결정':
      'Decision',
    '백업':
      'Backup',
    '파일 전송 기록이 없습니다.':
      'No file transfers recorded.',
    '기록이 없습니다.':
      'No records.',
    '작업 지침은 접속마다 따로 둡니다. 저장된 접속의 탭을 연 뒤 다시 열거나, 접속 목록에서 오른쪽 클릭 > [작업 지침 편집]을 고르세요.':
      'Each connection has its own guide. Open a tab of a saved connection and reopen this, or right-click a connection in the list and choose [Edit guide].',
    '지침을 읽는 중…':
      'Reading the guide…',
    '(아직 없음: 저장하면 앱 데이터 폴더에 만들고 이 접속에 연결합니다)':
      '(none yet: saving creates it in the app data folder and links it to this connection)',
    '작업 지침을':
      'the guide',
    '사용 (끄면 AI에게 알리지 않고 /이름 으로도 쓸 수 없습니다)':
      'Enabled (when off, the AI is not told about it and /name does not work)',
    '{0} 사용':
      'Enable {0}',
    '꺼짐':
      'Off',
    '등록한 스킬이 없습니다. [새 스킬]을 누르세요.':
      'No skills yet. Press [New skill].',
    '{0} / {1}개':
      '{0} / {1}',
    '파일 내용을 불러왔습니다. 확인한 뒤 [저장]을 누르세요.':
      'The file was loaded. Check it, then press [Save].',
    '스킬을 저장했습니다. 다음 요청부터 적용됩니다.':
      'The skill was saved. It applies from the next request.',
    '스킬 삭제':
      'Delete skill',
    '이 스킬을 지울까요? 되돌릴 수 없습니다.':
      'Delete this skill? This cannot be undone.',
    '맞는 스킬이 없습니다.':
      'No matching skills.',
    '켜 둔 스킬이 없습니다. AI 설정의 [스킬] 탭에서 등록하세요.':
      'No skills are enabled. Add one in the [Skills] tab of AI settings.',
    '새 파일':
      'New file',
    '파일 수정':
      'Edited file',
    '(변경 내용이 커서 채팅 기록에는 남기지 않았습니다)':
      '(changes were too large to keep in the chat history)',
    '(변경 내용 없음)':
      '(no changes)',
    '{0}내 PC의 임시 파일만 바뀌었습니다. 서버에 올리려면 따로 전송 승인을 받고, 올리지 않으면 앱을 끝낼 때 지워집니다.':
      '{0}Only a temporary file on My PC changed. Uploading to the server needs a separate transfer approval; otherwise it is deleted when the app closes.',
    '내 PC의 원본은 그대로 두고 사본을 고쳤습니다. ':
      'The original on My PC is unchanged; a copy was edited. ',
    '파일 정보':
      'File info',
    '검색':
      'Search',
    '로그 집계':
      'Log summary',
    'SQL 조회':
      'SQL query',
    '파일 비교':
      'File comparison',
    '항목':
      'Item',
    '값':
      'Value',
    '파일':
      'File',
    '{0} ({1} 바이트)':
      '{0} ({1} bytes)',
    '형식':
      'Type',
    '줄 수':
      'Lines',
    '알 수 없음':
      'Unknown',
    '인코딩':
      'Encoding',
    '앞부분':
      'Beginning',
    '줄':
      'Line',
    '내용':
      'Content',
    '전체 {0}줄 중 {1}건 일치{2} · 인코딩 {3}':
      '{1} match(es) in {0} lines{2} · encoding {3}',
    ' · 앞의 {0}건만 표시':
      ' · only the first {0} shown',
    '{0}줄 · 시각을 읽은 줄 {1} · 기간 {2} ~ {3} · 단위 {4}':
      '{0} lines · {1} with a time · period {2} – {3} · by {4}',
    '분':
      'minute',
    '시간':
      'hour',
    '일':
      'day',
    '시각 형식(추측): {0} — {1}줄':
      'Time format (assumed): {0} — {1} line(s)',
    '시각을 읽지 못한 줄: {0}. {1}':
      'Lines without a readable time: {0}. {1}',
    '기간 밖이라 뺀 줄: {0}':
      'Lines outside the period: {0}',
    '수준':
      'Level',
    '건수':
      'Count',
    'HTTP 상태':
      'HTTP status',
    '오류가 가장 많은 구간: {0} — 오류 {1}건 (구간 평균 {2})':
      'Bucket with the most errors: {0} — {1} error(s) (average {2} per bucket)',
    '구간':
      'Bucket',
    '경고':
      'Warnings',
    '메시지(묶음)':
      'Message (grouped)',
    '처음':
      'First',
    '마지막':
      'Last',
    '오류 메시지 상위':
      'Top error messages',
    '반복 메시지 상위':
      'Top repeated messages',
    '표 t: {0}행 · 열 {1}':
      'Table t: {0} rows · columns {1}',
    '{0}행 표시{1}':
      '{0} rows shown{1}',
    ' · 더 있음(잘림)':
      ' · more available (truncated)',
    '집계 결과만 보내기: 긴 글자 {0}칸을 가렸습니다.':
      'Aggregates only: {0} long text cell(s) were masked.',
    '두 파일의 내용이 같습니다.':
      'The two files have the same content.',
    '{0} ({1}줄) → {2} ({3}줄) · 추가 {4} · 삭제 {5}{6}':
      '{0} ({1} lines) → {2} ({3} lines) · {4} added · {5} removed{6}',
    ' · 일부만 표시':
      ' · partly shown',
    '집계 결과만 AI에 보냄':
      'Only aggregates were sent to the AI',
    '검색어':
      'Search text',
    '정규식':
      'Regex',
    '대소문자 무시':
      'Ignore case',
    '앞뒤 줄':
      'Context lines',
    '단위':
      'By',
    '시작':
      'From',
    '끝':
      'To',
    '예':
      'Yes',
    '아니오':
      'No',
    '실패: {0}':
      'Failed: {0}',
    '결과가 커서 화면에는 표시하지 않았습니다(AI에는 길이 상한까지 보냄).':
      'The result is too large to show here (the AI received it up to the length limit).',
    '결과 없음':
      'No results',
    '결과를 표시하지 못했습니다.':
      'Could not show the result.',
    '{0}: {1}{2} (이전 분석 결과 펼치기)':
      '{0}: {1}{2} (expand earlier analysis result)',
    ' — 실패':
      ' — failed',
    '{0}: {1}{2} (분석 탭에서 보기)':
      '{0}: {1}{2} (see the Analysis tab)',
    'AI 해석':
      'AI\'s interpretation',
    'AI의 판단입니다. 근거 줄을 눌러 원문과 맞는지 확인하세요.':
      'This is the AI\'s judgment. Click the evidence lines to check them against the original.',
    '이 분석 결과는 화면에서 지웠습니다.':
      'This analysis result was cleared from the screen.',
    '원문 보기':
      'View original',
    '원문을 읽지 못했습니다.':
      'Could not read the original.',
    '그 줄은 파일에 없습니다.':
      'The file does not have that line.',
    '아직 앱이 실행한 과정이 없습니다.':
      'The app has not done anything yet.',
    'AI 작업 시작: {0}':
      'AI task started: {0}',
    'AI 질문{0}: {1}':
      'AI question{0}: {1}',
    ' (답을 기다림)':
      ' (waiting for an answer)',
    '질문에 답함 → AI에 전달(터미널로는 보내지 않음)':
      'Question answered → passed to the AI (not sent to the terminal)',
    '질문에 답하지 않음':
      'Question not answered',
    '대화가 길어 오래된 명령 출력 {0}개를 줄였습니다(AI에도 알림).':
      'The conversation is long, so {0} old command output(s) were trimmed (the AI was told).',
    'AI 파일 전송 제안':
      'AI file transfer proposal',
    '   승인 화면에서 [전송]을 누르기 전에는 서버에 아무것도 하지 않습니다':
      '   Nothing is done on the server until you press [Transfer] in the approval box',
    '입력 제안 #{0}: {1} (승인 대기, 아직 보내지 않음)':
      'Input proposal #{0}: {1} (awaiting approval, not sent yet)',
    '명령 제안 #{0}: {1}{2}':
      'Command proposal #{0}: {1}{2}',
    ' (자동 승인)':
      ' (auto-approved)',
    ' (승인 대기, 아직 보내지 않음)':
      ' (awaiting approval, not sent yet)',
    '#{0} 전송 승인 → 시작':
      '#{0} transfer approved → started',
    '#{0} 승인 → 서버로 보냄':
      '#{0} approved → sent to the server',
    '#{0} 자동 승인 → 서버로 보냄':
      '#{0} auto-approved → sent to the server',
    '#{0} 입력 제안을 거둠 · 보내지 않음':
      '#{0} input proposal withdrawn · not sent',
    '#{0} 거부 · 보내지 않음':
      '#{0} rejected · not sent',
    '#{0} 취소 · 사용자가 제어권을 되찾음':
      '#{0} canceled · you took back control',
    '명령 끝: 종료 코드 {0}':
      'Command finished: exit code {0}',
    '명령 끝(추정): 종료 코드 알 수 없음':
      'Command finished (estimated): exit code unknown',
    '명령이 실행되지 않음: 셸이 오류를 내고 프롬프트로 돌아옴':
      'Command not run: the shell reported an error and returned to the prompt',
    '페이저(--More-- 등)에서 멈춤: 사용자에게 넘김':
      'Stopped at a pager (--More-- etc.): handed to you',
    '시간 초과로 AI 작업을 중지함: 명령이 끝났는지 확인하지 못함':
      'AI task stopped because it timed out: could not confirm that the command finished',
    '명령이 끝났는지 판단하지 못함':
      'Could not determine whether the command finished',
    '분석용 받기 결과':
      'Download for analysis: result',
    '전송 결과':
      'Transfer result',
    ' (취소)':
      ' (canceled)',
    ' (권한 부족)':
      ' (permission denied)',
    '임시 파일 {0}: {1} (서버로는 보내지 않음)':
      'Temporary file {0}: {1} (not sent to the server)',
    '새로 만듦':
      'created',
    '분석 {0}: {1} {2}{3}':
      'Analysis {0}: {1} {2}{3}',
    'AI 분석용 서버 파일 받기 #{0} 시작(요청에 붙인 파일): {1}':
      'Downloading server file for AI analysis #{0} started (attached to the request): {1}',
    '사용자 {0} #{1} 시작{2}: {3}':
      'User {0} #{1} started{2}: {3}',
    ' (같은 이름 파일 덮어쓰기)':
      ' (overwriting a file with the same name)',
    '오류: {0}':
      'Error: {0}',
    'AI 작업 끝':
      'AI task finished',
    '한 번에 {0}개까지 분석할 수 있습니다.':
      'You can analyze up to {0} at once.',
    '선택한 {0} 분석해 주세요.':
      'Please analyze the selected {0}.',
    '파일을':
      'file(s)',
    '폴더를':
      'folder(s)',
    '파일과 폴더를':
      'files and folders',
    ' 외 {0}개':
      ' and {0} more',
    '분석할 파일 목록 펼치기/접기':
      'Expand/collapse the list of files to analyze',
    '붙인 파일 모두 빼기 (파일은 지우지 않음)':
      'Remove all attached files (does not delete them)',
    '서버 파일 {0}개({1})':
      '{0} server file(s) ({1})',
    '서버 폴더 {0}개 안의 파일':
      'files in {0} server folder(s)',
    '{0}을 받아 분석':
      'Will download and analyze {0}',
    '서버':
      'Server',
    '{0} 빼기 (파일은 지우지 않음)':
      'Remove {0} (does not delete the file)',
    '선택 해제 (파일은 지우지 않음)':
      'Clear selection (does not delete files)',
    '{0} 선택 해제':
      'Deselect {0}',
    '외 {0}개':
      'and {0} more',
    '마지막에 연 폴더를 열 수 없어 홈 폴더를 엽니다: {0}':
      'Could not open the last folder, so the home folder is shown: {0}',
    '목록을 읽지 못했습니다.':
      'Could not read the list.',
    '연결이 끊겨 서버 목록을 읽을 수 없습니다.':
      'The server list cannot be read because the connection was lost.',
    '이름을 UTF-8로 해석하지 못해 전송할 수 없습니다.':
      'This name cannot be read as UTF-8, so it cannot be transferred.',
    '불러오는 중…':
      'Loading…',
    ' · {0}개 선택':
      ' · {0} selected',
    '{0}개 파일 / {1}개 폴더 · 합계 {2}{3}{4}{5}':
      '{0} file(s) / {1} folder(s) · total {2}{3}{4}{5}',
    ' · 숨김 {0}개':
      ' · {0} hidden',
    ' · 항목이 많아 일부만 표시':
      ' · too many items, only some are shown',
    '드라이브 목록':
      'Drives',
    '{0} 안의 폴더':
      'Folders in {0}',
    '{0} 안의 폴더 목록':
      'List of folders in {0}',
    '앞쪽 폴더':
      'Parent folders',
    '폴더 목록을 읽지 못했습니다.':
      'Could not read the folder list.',
    '현재':
      'Current',
    '폴더가 많아 {0}개만 보입니다':
      'Only {0} folders are shown because there are too many',
    '안에 폴더가 없습니다':
      'No folders inside',
    '최근에 연 폴더가 없습니다':
      'No recent folders',
    '연결이 끊겨 전송할 수 없습니다.':
      'Cannot transfer because the connection was lost.',
    '서버 목록을 먼저 여세요.':
      'Open the server list first.',
    '드라이브 전체는 올릴 수 없습니다.':
      'A whole drive cannot be uploaded.',
    '왼쪽에서 받을 폴더를 먼저 여세요(드라이브 목록에는 받을 수 없음).':
      'First open the folder to download to on the left (you cannot download to the drive list).',
    '대기 중':
      'Waiting',
    '폴더를 넣지 못했습니다. {0}':
      'Could not add the folder. {0}',
    '링크나 특수 파일 {0}개는 넣지 않았습니다.':
      '{0} link(s) or special file(s) were not added.',
    '이름을 해석하지 못한 항목 {0}개는 넣지 않았습니다.':
      '{0} item(s) with unreadable names were not added.',
    '읽지 못한 폴더 {0}개의 안은 빠졌습니다: {1}{2}':
      'The contents of {0} unreadable folder(s) were left out: {1}{2}',
    ' 등':
      ' etc.',
    '폴더 안을 읽지 못했습니다.':
      'Could not read inside the folder.',
    '폴더 만드는 중…':
      'Creating folder…',
    '폴더 준비됨':
      'Folder ready',
    '다른 작업이 끝나기를 기다림':
      'Waiting for another operation to finish',
    '폴더를 만들지 못했습니다.':
      'Could not create the folder.',
    '대상 폴더를 만들지 못해 보내지 않음':
      'Not sent because the destination folder could not be created',
    '덮어쓰기 시작…':
      'Starting overwrite…',
    '시작하는 중…':
      'Starting…',
    '전송을 시작하지 못했습니다.':
      'Could not start the transfer.',
    '전송 중…':
      'Transferring…',
    '같은 이름의 파일이 있어 어떻게 할지 묻는 중':
      'A file with the same name exists; asking what to do',
    '드라이브는 지울 수 없습니다.':
      'Drives cannot be deleted.',
    '내 PC의 폴더 링크는 지울 수 없습니다.':
      'Folder links on My PC cannot be deleted.',
    '이름을 해석하지 못한 항목은 지울 수 없습니다.':
      'Items with unreadable names cannot be deleted.',
    '연결이 끊겨 서버 파일을 지울 수 없습니다.':
      'Server files cannot be deleted because the connection was lost.',
    '전송이나 AI 작업이 끝난 뒤 지울 수 있습니다.':
      'You can delete after the transfer or AI task has finished.',
    '{0} (폴더)':
      '{0} (folder)',
    '{0}개 파일':
      '{0} file(s)',
    '읽을 수 없는 폴더가 있습니다: {0}':
      'There is a folder that cannot be read: {0}',
    '폴더 안에 이름을 해석하지 못한 항목이 {0}개 있습니다.':
      'There are {0} item(s) with unreadable names in the folder.',
    '폴더를 지울 수 없습니다. {0}':
      'The folder cannot be deleted. {0}',
    '{0}개 파일 · {1}개 폴더(안에 든 것 포함)':
      '{0} file(s) · {1} folder(s) (including contents)',
    '{0}개 파일 · {1}개 폴더':
      '{0} file(s) · {1} folder(s)',
    '위치: 내 PC':
      'Location: My PC',
    '{0} · 합계 {1}':
      '{0} · total {1}',
    '폴더 안을 모두 세지 못했습니다: {0}':
      'Could not count everything in the folder: {0}',
    '서버에서 지운 파일은 되돌릴 수 없습니다(백업하지 않음).':
      'Files deleted from the server cannot be recovered (no backup).',
    'Windows 휴지통으로 보냅니다. 휴지통을 쓸 수 없는 위치이면 Windows가 영구 삭제 여부를 따로 묻습니다.':
      'They are moved to the Windows Recycle Bin. If the location does not support it, Windows asks separately about deleting permanently.',
    '폴더는 숨김 파일까지 안에 든 것을 모두 지웁니다.':
      'Folders are deleted with everything inside, including hidden files.',
    '폴더 링크 {0}개는 지우지 않습니다.':
      '{0} folder link(s) will not be deleted.',
    '이름을 해석하지 못한 항목 {0}개는 지우지 않습니다.':
      '{0} item(s) with unreadable names will not be deleted.',
    '심볼릭 링크는 링크만 지우고 가리키는 대상은 그대로 둡니다.':
      'For symbolic links only the link is deleted; its target stays.',
    '서버 {0} 삭제':
      'Delete {0} on the server',
    '내 PC {0} 삭제':
      'Delete {0} on My PC',
    '서버에서 다음 {0} {1}개를 지울까요?':
      'Delete these {1} {0} from the server?',
    '다음 {0} {1}개를 휴지통으로 보낼까요?':
      'Move these {1} {0} to the Recycle Bin?',
    '{0}개 삭제':
      'Delete {0}',
    '{0}개 휴지통으로':
      'Move {0} to Recycle Bin',
    '삭제하지 못했습니다.':
      'Could not delete.',
    '건너뜀 · 같은 이름의 파일이 있어 보내지 않음':
      'Skipped · not sent because a file with the same name exists',
    '올리기 (내 PC → 서버)':
      'Upload (My PC → server)',
    '받기 (서버 → 내 PC)':
      'Download (server → My PC)',
    '기존 파일':
      'Existing file',
    '심볼릭 링크(덮어쓰기를 골라도 멈추고 알립니다)':
      'symbolic link (even if you choose overwrite, it stops and tells you)',
    '크기 알 수 없음':
      'size unknown',
    '덮어쓰면':
      'If you overwrite',
    '서버의 기존 파일을 바꿉니다(백업하지 않음). 내려받은 뒤 서버 파일이 바뀌었으면 멈춥니다.':
      'The existing file on the server is replaced (no backup). It stops if the server file has changed since you downloaded it.',
    '내 PC의 기존 파일을 바꿉니다(백업하지 않음).':
      'The existing file on My PC is replaced (no backup).',
    '서버 폴더에 쓸 권한이 없어 대기열을 멈췄습니다. 나머지를 보내지 않으려면 [목록 비우기]를 누르세요.':
      'The queue was paused because you cannot write to the server folder. Press [Clear list] if you do not want to send the rest.',
    '전송 시작…':
      'Starting transfer…',
    '연결이 끊겨 전송하지 못함':
      'Not transferred because the connection was lost',
    '묻는 중':
      'Asking',
    '성공':
      'Success',
    '→ 올리기':
      '→ Upload',
    '← 받기':
      '← Download',
    ' (폴더)':
      ' (folder)',
    ' (분석)':
      ' (analysis)',
    ' (보기)':
      ' (view)',
    'AI가 제안하고 사용자가 승인한 전송':
      'Transfer proposed by the AI and approved by you',
    'AI 분석 요청에 붙인 서버 파일을 임시 폴더로 받음':
      'Server file attached to an AI analysis request, downloaded to the temporary folder',
    '[다운받아서 보기]로 앱 안에서 읽음(파일로 저장하지 않음)':
      'Read inside the app with [Download and view] (not saved to a file)',
    '대기열에서 빼기':
      'Remove from queue',
    '다시':
      'Retry',
    '대기열에 다시 넣기':
      'Put back in queue',
    '대기열 계속':
      'Resume queue',
    '대기열 시작':
      'Start queue',
    '대기열 멈춤':
      'Pause queue',
    '연결 끊김':
      'Disconnected',
    '대기열을 멈췄습니다. [대기열 계속]을 누르면 다음 파일부터 이어서 전송합니다.':
      'The queue is paused. Press [Resume queue] to continue from the next file.',
    '폴더 안을 훑는 중…':
      'Scanning folders…',
    '같은 이름의 파일이 있습니다. 위쪽 창에서 덮어쓰기 또는 건너뛰기를 고르세요.':
      'A file with the same name exists. Choose overwrite or skip in the box above.',
    '{0}개를 넣어 두었습니다. [대기열 시작]을 누르면 전송합니다.':
      '{0} item(s) are queued. Press [Start queue] to transfer them.',
    '대기열에 추가':
      'Add to queue',
    '폴더 들어가기':
      'Open folder',
    '다운받아서 보기':
      'Download and view',
    '보기':
      'View',
    '서버에서 보기 (less)':
      'View on server (less)',
    '폴더 만들기…':
      'New folder…',
    '새 파일 만들기…':
      'New file…',
    '새로 고침':
      'Refresh',
    '삭제…':
      'Delete…',
    '삭제(휴지통)…':
      'Delete (Recycle Bin)…',
    '이름 바꾸기…':
      'Rename…',
    '클립보드로 URL 복사':
      'Copy URL to clipboard',
    '클립보드로 경로 복사':
      'Copy path to clipboard',
    '파일 권한…':
      'Permissions…',
    '작업하지 못했습니다.':
      'The operation failed.',
    '이름을 입력하세요.':
      'Enter a name.',
    '폴더 만들기':
      'New folder',
    '새 파일 만들기':
      'New file',
    '만들기':
      'Create',
    '이름에 경로를 쓸 수 없습니다.':
      'Names cannot contain a path.',
    '이름 바꾸기':
      'Rename',
    '바꾸기':
      'Rename',
    '{0}개를 복사했습니다.':
      '{0} copied.',
    '소유자':
      'Owner',
    '그룹':
      'Group',
    '다른 사용자':
      'Others',
    '읽기':
      'Read',
    '쓰기':
      'Write',
    '실행':
      'Execute',
    '{0} 의 {1}개 항목{2}':
      '{1} item(s) in {0}{2}',
    '\n지금 권한이 서로 다릅니다. 모두 아래 값으로 바꿉니다.':
      '\nTheir permissions differ now. All will be changed to the value below.',
    '권한은 644나 0755처럼 8진수 3~4자리로 쓰세요.':
      'Write permissions as 3–4 octal digits, such as 644 or 0755.',
    '터미널에 입력하지 못했습니다.':
      'Could not type into the terminal.',
    '(앱 안에서 보기 · 저장하지 않음)':
      '(viewed in the app · not saved)',
    '보기용으로 읽음 · 파일이 커서 앞부분만':
      'Read for viewing · large file, beginning only',
    '보기용으로 읽음':
      'Read for viewing',
    '파일을 읽지 못했습니다.':
      'Could not read the file.',
    '서버 파일 보기 (읽기 전용)':
      'Server file (read only)',
    '내 PC 파일 보기 (읽기 전용)':
      'My PC file (read only)',
    '파일이 커서 앞부분만 보입니다.':
      'The file is large, so only the beginning is shown.',
    '한 줄이 너무 길어 색을 입히지 않습니다.':
      'Not colored because a line is too long.',
    '색을 입힐 수 있는 형식이 아닙니다.':
      'This file type cannot be colored.',
    '찾을 내용':
      'Find',
    '다음 찾기':
      'Next',
    '이전 찾기':
      'Previous',
    '대소문자 구분':
      'Match case',
    '정규식':
      'Regex',
    '단어 단위':
      'Whole word',
    '지금 찾은 곳':
      'Current match',
    '줄 번호':
      'Line number',
    '빈 파일입니다.':
      'The file is empty.',
    '끌어서 열 너비 조절 (더블클릭하면 기본 너비)':
      'Drag to resize the column (double-click for the default width)',
    '{0} 차례로 정렬 (다시 누르면 반대로)':
      'Sort by {0} (press again to reverse)',
    'AI 창 (열기/닫기)':
      'AI panel (open/close)',
    'AI 창':
      'AI panel',
    'AI 창 열기 (새 소식 있음)':
      'Open AI panel (new activity)',
    'AI 창 (새 소식 있음)':
      'AI panel (new activity)',
    '내 색: {0}':
      'My colors: {0}',
    '(끔)':
      '(off)',
    '설치된 글꼴에서 찾지 못했습니다: {0} (기본 글꼴로 보입니다)':
      'Not found among installed fonts: {0} (the default font is used)',
    '고정폭 글꼴이 아니어서 글자 간격이 어색하게 보일 수 있습니다.':
      'This is not a monospaced font, so character spacing may look odd.',
    '~/로그':
      '~/logs',
    '가나다라마바사아자차 │ 한글 10자\n':
      '가나다라마바사아자차 │ 10 Hangul chars\n',
    'abcdefghijklmnopqrst │ 영문 20자 ─┌┐└┘\n':
      'abcdefghijklmnopqrst │ 20 Latin chars ─┌┐└┘\n',
    '내 색 구성표는 30개까지 만들 수 있습니다.':
      'You can create up to 30 color schemes of your own.',
    '{0} 복사':
      '{0} copy',
    '아래 내용을 복사해 두세요(Windows Terminal의 색 구성표와 같은 형식).':
      'Copy the text below (same format as Windows Terminal color schemes).',
    'Windows Terminal 형식의 색 구성표 JSON을 붙여넣으세요.':
      'Paste a color scheme JSON in Windows Terminal format.',
    '복사':
      'Copy',
    '추가':
      'Add',
    '색 구성표를 복사했습니다.':
      'The color scheme was copied.',
    '저장하지 못했습니다. 글꼴이나 구성표 이름에 쓸 수 없는 글자가 있는지 확인하세요.':
      'Could not save. Check that font and scheme names contain only allowed characters.',
    '닫기':
      'Close',
    '알림 닫기':
      'Close notification',
    '확인':
      'OK',
    '잘라내기':
      'Cut',
    '끌어다 놓은 파일을 읽지 못했습니다.':
      'Could not read the dropped files.',
    '끌어다 놓은 것 중 일부를 읽지 못했습니다(드라이브 전체는 올릴 수 없음).':
      'Some dropped items could not be read (whole drives cannot be uploaded).',
    '모두 선택':
      'Select all',
    '글자 크게':
      'Larger text',
    '글자 작게':
      'Smaller text',
    '글자 기본 크기 ({0})':
      'Default text size ({0})',
    '화면 기록 지우기 (이 창에서만)':
      'Clear scrollback (this window only)',
    '닫기 (Esc)':
      'Close (Esc)',
    '입력한 글자 보기/숨기기 (저장된 값은 보이지 않습니다)':
      'Show/hide typed characters (saved values are never shown)',
    'Caps Lock이 켜져 있습니다.':
      'Caps Lock is on.',
    '숨기기':
      'Hide',
    '앱 언어는 앱을 다시 시작하면 바뀝니다.':
      'The app language changes after you restart the app.',
    '보기@pw':
      'Show',
    '항목@n':
      'items',
    '파일@n':
      'files',
    ' (비교)':
      ' (compare)',
    '비교 창에서 고른 줄을 서버 파일에 저장':
      'Lines chosen in the compare window, saved to the server file',
    '[비교]로 앱 안에서 읽음(파일로 저장하지 않음)':
      'Read inside the app with [Compare] (not saved as a file)',
    '내 PC와 서버 비교…':
      'Compare my PC and server…',
    '같음':
      'Same',
    '같음 (형식만 다름)':
      'Same (format differs)',
    '다름':
      'Different',
    '내 PC에만 있음':
      'Only on my PC',
    '서버에만 있음':
      'Only on the server',
    '비교 못 함':
      'Not comparable',
    '확인 안 함':
      'Not checked',
    '파일은 파일끼리, 폴더는 폴더끼리 비교할 수 있습니다.':
      'Compare a file with a file, or a folder with a folder.',
    '{0} 의 {1}개':
      '{1} items in {0}',
    '한쪽이 링크이거나 읽지 못한 폴더 안이라 비교하지 못했습니다.':
      'Could not compare: one side is a link or is inside a folder that could not be read.',
    '링크·특수 파일이나 이름을 다룰 수 없는 항목 {0}개는 비교하지 않았습니다.':
      '{0} links, special files, or items with unusable names were not compared.',
    '비교하지 못했습니다.':
      'Could not compare.',
    '비교를 멈춰 확인하지 않았습니다.':
      'Not checked because the comparison was stopped.',
    '(비교용으로 읽음 · 저장하지 않음)':
      '(read to compare · not saved)',
    '비교용으로 읽음':
      'Read to compare',
    '다름 {0}':
      'Different {0}',
    '같음 {0}':
      'Same {0}',
    '형식만 다름':
      'Format differs',
    '내 PC에만':
      'My PC only',
    '서버에만':
      'Server only',
    '비교 중 {0} / {1} · ':
      'Comparing {0} / {1} · ',
    ' · 저장 안 됨 {0}':
      ' · {0} unsaved',
    '외 {0}개 (목록에서 ↓ 키로 이동)':
      '{0} more (press ↓ in the list to reach them)',
    '다른 파일이 없습니다.':
      'No files differ.',
    '비교할 파일이 없습니다.':
      'There are no files to compare.',
    '내 PC의 이 줄을 서버 파일에 추가 (표시만 하고 [저장]을 눌러야 기록)':
      'Add this line from my PC to the server file (only marked until you press [Save])',
    '서버의 이 줄을 내 PC 내용으로 바꾸기 (표시만 하고 [저장]을 눌러야 기록)':
      'Replace this server line with the one from my PC (only marked until you press [Save])',
    '서버 파일에서 이 줄 삭제 (표시만 하고 [저장]을 눌러야 기록)':
      'Delete this line from the server file (only marked until you press [Save])',
    '저장 중…':
      'Saving…',
    '서버에 저장 ({0}줄)':
      'Save to server ({0} lines)',
    '서버에 저장':
      'Save to server',
    '내 PC (기준)':
      'My PC (reference)',
    '서버 (저장할 곳)':
      'Server (save target)',
    '왼쪽에서 파일을 고르세요.':
      'Choose a file on the left.',
    '내용은 같고 줄바꿈, BOM, 문자 인코딩만 다릅니다.':
      'The content is the same. Only line endings, BOM, or character encoding differ.',
    '내용 보기':
      'View content',
    '이 줄의 표시 지우기':
      'Clear the mark on this line',
    '저장 전':
      'Not saved yet',
    '(비교 창에서 고친 내용)':
      '(edited in the compare window)',
    '저장하지 못했습니다.':
      'Could not save.',
    '서버에 저장했습니다: {0}':
      'Saved to the server: {0}',
    '저장하지 않은 표시':
      'Unsaved marks',
    '아직 서버에 저장하지 않은 표시가 {0}줄 있습니다. 버릴까요?':
      '{0} marked lines are not saved to the server yet. Discard them?',
    '버리기':
      'Discard',
    '삭제함':
      'Deleted',
    '비교':
      'Compare',
    '{0}개':
      '{0} items',
    '서버에 없는 항목입니다.':
      'This item is not on the server.',
    '내 PC에 없는 항목입니다.':
      'This item is not on my PC.',
    '연결이 끊겨 진행할 수 없습니다. 다시 접속해 비교하세요.':
      'Cannot continue because the connection is closed. Connect again and compare.',
    '진행 중인 전송이나 삭제가 끝난 뒤 다시 누르세요.':
      'Try again after the current transfer or deletion finishes.',
    '이 파일을 서버의 같은 위치에 올리기':
      'Upload this file to the same place on the server',
    '이 파일을 내 PC의 같은 위치에 받기':
      'Download this file to the same place on my PC',
    '내 PC의 이 파일을 휴지통으로 보내기 (확인 후)':
      'Move this file on my PC to the Recycle Bin (asks first)',
    '서버의 이 파일 지우기 (확인 후, 되돌릴 수 없음)':
      'Delete this file from the server (asks first, cannot be undone)',
    '그사이 같은 이름의 파일이 생겨 보내지 않았습니다. 다시 비교하세요.':
      'Not transferred because a file with the same name has appeared. Compare again.',
    '서버에 올렸습니다.':
      'Uploaded to the server.',
    '내 PC에 받았습니다.':
      'Downloaded to my PC.',
    '서버에서 지웠습니다.':
      'Deleted from the server.',
    '휴지통으로 보냈습니다.':
      'Moved to the Recycle Bin.',
    '비교 창을 열지 못했습니다.':
      'Could not open the compare window.',
    '시리얼':
      'Serial',
    '시리얼 포트':
      'Serial port',
    '동시 입력':
      'Broadcast',
    '분할에서 빼기 (연결은 유지)':
      'Remove from split (keeps the connection)',
    '[다시 접속함: 새 셸입니다]':
      '[Reconnected: this is a new shell]',
    '같은 탭에서 다시 접속했습니다(새 셸).':
      'Reconnected in the same tab (new shell).',
    '탭 이름 바꾸기':
      'Rename tab',
    '이름은 40자까지 쓸 수 있습니다.':
      'A name can be up to 40 characters.',
    '다시 접속':
      'Reconnect',
    '같은 접속으로 새 탭':
      'New tab with the same connection',
    '접속 목록에 저장…':
      'Save to connections…',
    '분할에서 빼기':
      'Remove from split',
    '지금 탭 옆에 나란히 보기':
      'Show next to the current tab',
    '다른 탭 모두 닫기':
      'Close all other tabs',
    '오른쪽 탭 모두 닫기':
      'Close all tabs to the right',
    '끊긴 탭 모두 닫기':
      'Close all disconnected tabs',
    '이 접속은 접속 목록에서 지워졌습니다.':
      'This connection was deleted from the connection list.',
    '화면 배치가 바뀌어 동시 입력을 껐습니다.':
      'Broadcast input was turned off because the screen layout changed.',
    '화면은 {0}칸까지 나눌 수 있습니다.':
      'The screen can be split into up to {0} panes.',
    '나란히 볼 탭이 없습니다. 탭을 하나 더 여세요.':
      'There is no other tab to show side by side. Open one more tab.',
    '동시 입력 켬: {0}':
      'Broadcast input on: {0}',
    '동시 입력 끔':
      'Broadcast input off',
    '제어권이 사용자에게 없는 칸이 생겨 동시 입력을 껐습니다.':
      'Broadcast input was turned off because you are not in control of one of the panes.',
    '먼저 화면을 나누세요. 나눠 놓은 칸에만 함께 입력합니다.':
      'Split the screen first. Broadcast input only goes to the panes shown side by side.',
    '연결이 끊겼거나 AI가 작업 중인 칸이 있어 켤 수 없습니다.':
      'It cannot be turned on because a pane is disconnected or the AI is working in it.',
    '동시 입력을 켤까요?':
      'Turn on broadcast input?',
    '지금부터 치거나 붙여넣는 내용이 아래 {0}개 서버에 모두 들어갑니다. 지우는 명령도 모든 서버에서 실행됩니다.':
      'From now on, everything you type or paste goes to all {0} servers below. Commands that delete things also run on every server.',
    '켜기':
      'Turn on',
    '[Enter를 누르면 같은 탭에서 다시 접속합니다]':
      '[Press Enter to reconnect in the same tab]',
    '동시 입력: {0}칸':
      'Broadcast input: {0} panes',
    '터널 {0}/{1} (오류)':
      'Tunnels {0}/{1} (error)',
    '터널 {0}/{1}':
      'Tunnels {0}/{1}',
    '펼치기':
      'Expand',
    '접기':
      'Collapse',
    '폴더 이름 바꾸기…':
      'Rename folder…',
    '이 폴더에 새 접속…':
      'New connection in this folder…',
    '폴더 이름 바꾸기':
      'Rename folder',
    '폴더에서 빼기':
      'Remove from folder',
    '새 폴더…':
      'New folder…',
    '새 폴더':
      'New folder',
    '옮기기':
      'Move',
    '사용자 이름을 함께 적으세요. 예: root@web-01':
      'Include the user name, e.g. root@web-01',
    '접속 가져오기…':
      'Import connections…',
    '접속 내보내기…':
      'Export connections…',
    '접속 {0}개를 저장했습니다(비밀번호와 키 내용은 넣지 않음): {1}':
      'Saved {0} connection(s), without passwords or key contents: {1}',
    '바로 접속: {0}':
      'Connect now: {0}',
    ' · {0} 경유':
      ' · via {0}',
    '복제해서 새 접속 만들기…':
      'Duplicate as a new connection…',
    '폴더로 옮기기…':
      'Move to folder…',
    '{0} (점프 호스트 → {1})':
      '{0} (jump host → {1})',
    '시리얼 포트 (예: COM3)':
      'Serial port (e.g. COM3)',
    '호스트':
      'Host',
    '없음 (바로 접속)':
      'None (connect directly)',
    '저장된 호스트 키를 지울까요?':
      'Delete the saved host key?',
    '서버 관리자에게 키가 바뀐 이유와 새 지문을 확인했을 때만 지우세요. 확인하지 않고 지우면 가짜 서버에 비밀번호를 보낼 수 있습니다.':
      'Delete it only if the server administrator has confirmed why the key changed and what the new fingerprint is. If you delete it without checking, you may send your password to a fake server.',
    '지금 서버가 보낸 지문: {0}':
      'Fingerprint the server sent just now: {0}',
    '지우기':
      'Delete',
    '저장된 키를 지웠습니다. 다시 접속하면 새 지문을 확인합니다.':
      'The saved key was deleted. The new fingerprint is checked the next time you connect.',
    '저장된 키를 지우지 못했습니다.':
      'Could not delete the saved key.',
    '답':
      'Answer',
    '터미널의 현재 폴더로 이동: {0}':
      'Go to the terminal\'s current folder: {0}',
    '터미널에서 찾기':
      'Find in terminal',
    '접속 찾기 / 빠른 접속':
      'Find connections / quick connect',
    '자주 쓰는 명령':
      'Saved commands',
    '나란히 볼 탭 고르기':
      'Choose a tab to show side by side',
    '다음 칸으로':
      'Next pane',
    '쓰지 않음':
      'Not used',
    '쓸 수 없는 조합입니다.':
      'This combination cannot be used.',
    '{0}은(는) 앱이 다른 일에 씁니다.':
      '{0} is used by the app for something else.',
    '{0}은(는) \'{1}\'에 쓰고 있습니다.':
      '{0} is already used for \'{1}\'.',
    '{0} 키 지우기':
      'Delete key for {0}',
    '다음에 접속할 때 지문을 다시 확인합니다.':
      'The fingerprint is checked again the next time you connect.',
    '없음':
      'None',
    '찾기…':
      'Find…',
    '자주 쓰는 명령…':
      'Saved commands…',
    '나란히 보기…':
      'Show side by side…',
    '좌우로 놓기':
      'Place side by side',
    '위아래로 놓기':
      'Place one above the other',
    '동시 입력 끄기':
      'Turn off broadcast input',
    '동시 입력 켜기…':
      'Turn on broadcast input…',
    '나란히 보기 끝내기':
      'Stop showing side by side',
    '세션 로그 끝내기':
      'Stop session log',
    '세션 로그 저장…':
      'Save session log…',
    'SSH 터널…':
      'SSH tunnels…',
    '세션 로그를 저장할까요?':
      'Save a session log?',
    '지금부터 \'{0}\' 터미널에 보이는 내용을 고른 파일에 저장합니다.':
      'From now on, what appears in the \'{0}\' terminal is saved to the file you choose.',
    '화면에 나온 비밀번호, 토큰 같은 비밀 정보도 파일에 남을 수 있습니다. 비밀번호를 묻는 줄의 답과 [AI 가리기] 중의 화면은 저장하지 않습니다.':
      'Secrets shown on screen, such as passwords and tokens, may end up in the file. Answers to password prompts and the screen while [Hide from AI] is on are not saved.',
    'vim 같은 전체 화면 프로그램의 내용은 저장하지 않습니다. 탭을 닫거나 연결이 끊기면 저장도 끝납니다.':
      'Full-screen programs such as vim are not saved. Saving stops when you close the tab or the connection drops.',
    '파일 고르기…':
      'Choose a file…',
    '세션 로그 저장 시작: {0}':
      'Session log started: {0}',
    '세션 로그 저장 끝: {0}':
      'Session log stopped: {0}',
    '터널 열림: {0}':
      'Tunnel opened: {0}',
    '터널을 열지 못함: {0} — {1}':
      'Could not open tunnel: {0} — {1}',
    '터널을 열지 못했습니다: {0} — {1}':
      'Could not open the tunnel: {0} — {1}',
    '터널 닫힘: {0}':
      'Tunnel closed: {0}',
    '동적 127.0.0.1:{0} (SOCKS5)':
      'Dynamic 127.0.0.1:{0} (SOCKS5)',
    '원격 서버 localhost:{0} → 내 PC에서 {1}':
      'Remote server localhost:{0} → {1} from my PC',
    '로컬 127.0.0.1:{0} → 서버에서 {1}':
      'Local 127.0.0.1:{0} → {1} from the server',
    '내 PC의 다른 프로그램이 127.0.0.1의 받는 포트로 연결하면 서버를 거쳐 그 주소로 갑니다. 예: 서버에서만 보이는 DB':
      'When another program on this PC connects to the listening port on 127.0.0.1, it reaches that address through the server. Example: a database only the server can see.',
    '서버의 localhost 포트로 들어온 연결을 내 PC에서 보이는 주소로 보냅니다. 서버의 다른 사용자도 그 포트를 쓸 수 있습니다.':
      'Connections to the localhost port on the server are sent to an address this PC can reach. Other users on the server can use that port too.',
    '브라우저 등에서 SOCKS5 프록시로 127.0.0.1의 받는 포트를 쓰면 서버를 거쳐 나갑니다.':
      'When a browser or other program uses the listening port on 127.0.0.1 as a SOCKS5 proxy, its traffic goes out through the server.',
    '터널은 암호로 보호되지 않으므로 이 PC의 다른 프로그램도 쓸 수 있습니다.':
      'Tunnels have no password, so other programs on this PC can use them too.',
    '접속할 때마다 열기':
      'Open every time I connect',
    '열기':
      'Open',
    '열림':
      'Open',
    '닫힘':
      'Closed',
    '바로 실행':
      'Runs right away',
    '명령 관리…':
      'Manage commands…',
    '연결이 끊겼거나 AI가 작업 중이라 넣을 수 없습니다.':
      'It cannot be inserted because the tab is disconnected or the AI is working.',
    ' (Enter까지 보냄)':
      ' (including Enter)',
    '자주 쓰는 명령 넣음{0}: {1}':
      'Saved command inserted{0}: {1}',
    '저장하지 않은 내용이 있습니다':
      'You have unsaved changes',
    '고친 내용을 버릴까요?':
      'Discard your changes?',
    '저장하지 못했습니다. 명령에 쓸 수 없는 글자가 있는지 확인하세요.':
      'Could not save. Check the command for characters that cannot be used.',
    '명령을 입력하세요.':
      'Enter a command.',
    '100개까지 저장할 수 있습니다.':
      'You can save up to 100.',
    '명령을 지울까요?':
      'Delete this command?',
    '가져올 곳을 고르세요. 비밀번호와 키 내용은 가져오지 않습니다.':
      'Choose where to import from. Passwords and key contents are not imported.',
    '폴더: {0}':
      'Folder: {0}',
    '점프 호스트: {0}':
      'Jump host: {0}',
    '터널 {0}개':
      '{0} tunnel(s)',
    '사용자 이름 없음':
      'No user name',
    '이미 있음':
      'Already exists',
    '읽지 못했습니다.':
      'Could not read it.',
    ' 쓸 수 없는 항목 {0}개는 뺐습니다.':
      ' {0} unusable item(s) were left out.',
    '접속 {0}개를 찾았습니다.{1}':
      'Found {0} connection(s).{1}',
    '사용자 이름이 없는 접속이 있습니다. 아래 칸에 사용자 이름을 적으세요.':
      'Some connections have no user name. Enter a user name in the box below.',
    '접속 {0}개를 가져왔습니다.':
      'Imported {0} connection(s).',
    '점프 호스트를 찾지 못해 바로 접속하게 된 접속이 있습니다. 수정에서 점프 호스트를 고르세요: {0}':
      'The jump host could not be found, so these connections now connect directly. Edit them and choose a jump host: {0}',
    '주소 복사':
      'Copy address',
    '같음 (무시한 차이만 있음)':
      'Same (only ignored differences)',
    '같음 (크기·시각만 확인)':
      'Same (size and time only)',
    '제외 규칙으로 {0}개를 뺐습니다.':
      '{0} items were left out by the exclude rule.',
    '비교 옵션을 확인하지 못했습니다.':
      'Could not check the compare options.',
    '공백 개수':
      'amount of whitespace',
    '모든 공백':
      'all whitespace',
    '대소문자':
      'Case',
    '빈 줄':
      'Blank lines',
    '무시하는 차이: {0}':
      'Ignoring: {0}',
    '무시한 차이만':
      'Only ignored differences',
    '크기·시각 같음':
      'Same size and time',
    '빠른 비교':
      'Quick compare',
    ' · 내 PC가 최신':
      ' · my PC is newer',
    ' · 서버가 최신':
      ' · server is newer',
    '수정 시각으로 본 것입니다. 두 컴퓨터의 시계가 다르면 맞지 않을 수 있습니다.':
      'Based on the modified time. It may be wrong if the two clocks differ.',
    '조건에 맞는 파일이 없습니다.':
      'No files match.',
    '있음':
      'yes',
    '문자 인코딩':
      'Text encoding',
    '줄바꿈':
      'Line endings',
    '파일 끝 줄바꿈':
      'Line ending at end of file',
    '{0}: 내 PC {1} ↔ 서버 {2}':
      '{0}: my PC {1} ↔ server {2}',
    '≈ 무시한 차이 {0}줄은 고를 수 없고, 저장해도 서버 내용 그대로 둡니다.':
      '≈ {0} lines with ignored differences cannot be chosen and stay as they are on the server when you save.',
    '⇔ 직접 맞춘 줄 {0}곳':
      '⇔ {0} manually aligned lines',
    '맞출 줄: {0} {1}행. 반대쪽 줄에서 오른쪽 클릭하세요.':
      'Line to align: {0} line {1}. Right-click a line on the other side.',
    '크기와 수정 시각이 같아 내용은 확인하지 않았습니다. 다시 읽기를 누르면 내용을 비교합니다.':
      'The size and modified time are the same, so the content was not checked. Press Read again to compare the content.',
    '위쪽 20줄 더 보기':
      'Show 20 more lines at the top',
    '⋯ 같은 줄 {0}개 생략 (누르면 펼치기) ⋯':
      '⋯ {0} identical lines hidden (click to expand) ⋯',
    '이곳만 펼칩니다':
      'Expands only this place',
    '아래쪽 20줄 더 보기':
      'Show 20 more lines at the bottom',
    '무시하기로 한 차이':
      'Ignored difference',
    '이어진 다른 줄':
      'consecutive differing lines',
    '직접 맞춘 줄':
      'Manually aligned line',
    '서버 {0}행으로 자리만 옮긴 줄':
      'Moved to line {0} on the server',
    '내 PC {0}행에서 자리만 옮긴 줄':
      'Moved from line {0} on my PC',
    '{0} {1}개의 표시 지우기':
      'Clear the marks on {1} {0}',
    '{0} {1}개를 한 번에 반영 (표시만 하고 [저장]을 눌러야 기록)':
      'Apply all {1} {0} (only marked until you press [Save])',
    '행 {0} / {1} · 묶음 {2} / {3}':
      'Line {0} / {1} · Block {2} / {3}',
    '(없음)':
      '(none)',
    '다른 맞춘 줄과 순서가 엇갈려 맞출 수 없습니다.':
      'These lines cannot be aligned because they would cross other aligned lines.',
    '이 줄 복사':
      'Copy this line',
    '이어진 다른 줄 반영 표시 켜기/끄기':
      'Mark or unmark this run of differing lines',
    '{0} {1}행과 나란히 맞추기':
      'Align with {0} line {1}',
    '맞출 줄로 고르기':
      'Choose as the line to align',
    '줄 맞춤 모두 풀기':
      'Remove all line alignments',
    '고른 줄':
      'selected lines',
    '내용 편집':
      'Edit content',
    '서버에서 편집 (vi)':
      'Edit on server (vi)',
    '다운받아서 편집':
      'Download and edit',
    ' (편집)':
      ' (edit)',
    '편집 창에서 고친 내용을 서버 파일에 저장':
      'Save content edited in the edit window to the server file',
    '[다운받아서 편집]으로 앱 안에서 읽음(파일로 저장하지 않음)':
      'Read inside the app with [Download and edit] (not saved to a file)',
    '내 PC 파일 편집':
      'Edit file on My PC',
    '(편집용으로 읽음 · 저장하지 않음)':
      '(read for editing · not saved)',
    '편집용으로 읽음':
      'Read for editing',
    '서버 파일 편집 — {0}':
      'Edit server file — {0}',
    '● {0} (저장하지 않음)':
      '● {0} (not saved)',
    '줄바꿈 섞임(고치지 않은 줄은 그대로 둠)':
      'Mixed line endings (unedited lines are kept as is)',
    '연결이 끊겼습니다. 고친 내용은 그대로 있습니다. [다시 접속]한 뒤 저장하세요.':
      'The connection was lost. Your changes are still here. Press [Reconnect], then save.',
    '연결이 끊겨 저장할 수 없습니다. [다시 접속]한 뒤 저장하세요.':
      'Cannot save because the connection was lost. Press [Reconnect], then save.',
    '저장하는 중…':
      'Saving…',
    '(편집 창에서 고친 내용)':
      '(content edited in the edit window)',
    '저장했습니다.':
      'Saved.',
    '저장했습니다: {0}':
      'Saved: {0}',
    '{0} 저장했습니다.':
      'Saved at {0}.',
    '저장하는 중입니다. 지금 닫으면 저장 결과는 알림과 전송 목록에서 확인하세요. 그 뒤에 고친 내용은 사라집니다.':
      'Saving is in progress. If you close now, check the result in the notification and the transfer list. Changes made after you pressed Save will be lost.',
    '다시 읽었습니다.':
      'Reloaded.',
    '실행 취소':
      'Undo',
    '다시 실행':
      'Redo',
    '바꿀 내용':
      'Replace with',
    '모두 바꾸기':
      'Replace all',
    '바꾼 줄: $':
      'Replaced on line $',
    '바꾼 개수: $':
      'Replaced: $',
    '줄 번호로 이동':
      'Go to line',
    '이동':
      'Go',
  },
  html: {
    '다시 읽기':
      'Reload',
    '파일을 다시 읽어 고친 내용을 버리기':
      'Read the file again and discard your changes',
    '찾기·바꾸기 (Ctrl+F)':
      'Find and replace (Ctrl+F)',
    '시간':
      'Time',
    '전송이 끝난 시각':
      'When the transfer ended',
    '알림':
      'Notifications',
    '앱 창이 뒤에 있을 때':
      'When the app is in the background',
    '알리지 않음':
      'Do not notify',
    '작업 표시줄 깜빡임':
      'Flash the taskbar',
    '작업 표시줄 깜빡임과 Windows 알림':
      'Flash the taskbar and show a Windows notification',
    'AI 작업이 끝났을 때도 알리기':
      'Also notify when an AI task finishes',
    'AI 제안의 승인, AI의 질문, 실행 중인 명령의 입력을 기다릴 때 알립니다. 접속 이름만 보이고 명령이나 질문 내용은 넣지 않습니다.':
      'You are notified when an AI proposal needs approval, the AI asks a question, or a running command waits for input. Only the connection name is shown, never the command or question.',
    '기록 보관':
      'Record keeping',
    '접속마다 저장할 채팅 수':
      'Chats to keep per connection',
    '감사 기록 보관 기간':
      'Keep audit log for',
    '계속 보관':
      'Forever',
    '1년':
      '1 year',
    '180일':
      '180 days',
    '90일':
      '90 days',
    '30일':
      '30 days',
    '채팅은 새 채팅이 생겨 개수를 넘을 때 오래된 것부터 지웁니다. 기간이 지난 감사 기록(명령, 파일 전송)은 저장할 때와 앱을 시작할 때 지우며 되돌릴 수 없습니다.':
      'When a new chat exceeds the number, the oldest chats are deleted. Audit records (commands, file transfers) past the period are deleted when you save and when the app starts, and cannot be recovered.',
    '새 접속 기본값':
      'Defaults for new connections',
    '기본 사용자':
      'Default user',
    'SSH 포트 (1~65535)':
      'SSH port (1–65535)',
    '새 접속을 추가할 때 미리 채워 둘 값입니다. 저장된 접속은 바뀌지 않습니다.':
      'These values are filled in when you add a connection. Saved connections do not change.',
    '왼쪽 도구':
      'Left tools',
    '접속 목록 (열기/닫기)':
      'Connections (open/close)',
    '접속 목록':
      'Connections',
    '접속':
      'Host',
    '설정 (언어, 글꼴, 색, 배율, 파일 탭) Ctrl+,':
      'Settings (language, font, colors, zoom, SFTP tab) Ctrl+,',
    '설정':
      'Settings',
    '새 접속 추가':
      'Add a connection',
    '+ 추가':
      '+ Add',
    '저장된 접속이 없습니다.':
      'No saved connections. Press',
    '를 눌러 만드세요.':
      ' to create one.',
    '접속 목록 너비 조절':
      'Resize connection list',
    '끌어서 접속 목록 너비 조절 (두 번 누르면 기본 너비)':
      'Drag to resize the connection list (double-click for the default width)',
    '터미널 탭':
      'Terminal tabs',
    '보기 전환':
      'Switch view',
    '터미널 화면':
      'Terminal screen',
    '터미널':
      'Terminal',
    '내 PC와 서버의 폴더를 나란히 보고 파일을 올리거나 받습니다(같은 SSH 연결의 SFTP, SSH만)':
      'View My PC and server folders side by side and upload or download files (SFTP on the same SSH connection, SSH only)',
    'AI가 실행한 검색 조건·SQL·결과 표와 AI의 해석':
      'Search conditions, SQL and result tables run by the AI, and the AI\'s interpretation',
    '분석':
      'Analysis',
    'NineTerm 소개':
      'About NineTerm',
    'AI와 사용자가 터미널 세션 하나를 함께 쓰는 Windows용 SSH·텔넷 앱':
      'A Windows SSH and Telnet app where you and the AI share one terminal session.',
    '입니다. AI는 별도 연결이 아니라 사용자가 보고 있는 터미널에서 명령을 실행하고, 사용자는 이를 승인하거나 언제든 끼어들 수 있습니다.':
      ' The AI runs commands in the terminal you are looking at, not over a separate connection, and you can approve them or step in at any time.',
    '특징':
      'Highlights',
    '승인 후 실행':
      'Runs only after approval',
    ': AI가 제안한 명령은 승인 전에 한 글자도 서버로 가지 않고, 승인한 문자열 그대로 전송됩니다.':
      ': Not a single character of a command the AI proposes reaches the server before you approve it, and exactly the approved text is sent.',
    '즉시 끼어들기':
      'Step in instantly',
    ': AI 작업 중에 터미널에서 키를 누르면 제어권이 돌아옵니다. 이미 실행 중인 명령은 [중지]로 따로 끊습니다. 명령이 입력을 기다릴 때 친 답은 작업을 멈추지 않습니다.':
      ': Press a key in the terminal while the AI is working to take back control. Use [Stop] to interrupt a command that is already running. Answers you type while a command is waiting for input do not stop the task.',
    '과정 공개':
      'Nothing hidden',
    ': 명령, 화면 읽기, 파일 전송 단계, 분석을 [실행 과정]에서 볼 수 있고, 명령과 전송은 감사 기록에도 남습니다.':
      ': [Activity] shows commands, screen reads, file transfer steps and analysis. Commands and transfers are also kept in the audit log.',
    '결과를 짐작하지 않음':
      'No guessing at results',
    ': bash와 zsh에서는 명령의 끝과 종료 코드를 확인합니다. 판단할 수 없으면 성공으로 보지 않습니다.':
      ': In bash and zsh the app detects when a command ends and its exit code. If it cannot tell, it does not treat the command as successful.',
    '주요 기능':
      'Main features',
    'SSH·텔넷·시리얼, 여러 탭과 화면 분할, 찾기, 단어 강조, 세션 로그, 다시 접속, 접속별 글꼴·색·이름표(예: 운영)':
      'SSH, Telnet and serial, tabs and split view, find, word highlighting, session logs, reconnect, and fonts, colors and labels per connection (e.g. Production)',
    '폴더와 찾기, 빠른 접속, 점프 호스트, SSH 에이전트, 추가 인증(OTP), SSH 터널, OpenSSH·PuTTY·MobaXterm에서 가져오기':
      'Folders and search, quick connect, jump hosts, SSH agent, extra authentication (OTP), SSH tunnels, import from OpenSSH, PuTTY and MobaXterm',
    '반복 작업':
      'Repeated work',
    '자주 쓰는 명령, 나란히 보는 터미널에 동시 입력(사용자만, AI는 쓸 수 없음)':
      'Saved commands, and typing into side-by-side terminals at once (you only, never the AI)',
    '세션 로그를 켜면 화면에 나온 비밀 정보가 파일에 남을 수 있습니다(기본은 꺼짐).':
      'A session log can keep secrets shown on the screen in a file (off by default).',
    'Ctrl+Shift+F / K / E':
      'Ctrl+Shift+F / K / E',
    '터미널에서 찾기 / 접속 찾기 / 나란히 보기 (바꾸기: 설정 > 단축키)':
      'Find in terminal / find connections / side by side (change in Settings > Shortcuts)',
    'Claude, OpenAI, Gemini, LG EXAONE, Upstage Solar, Ollama·Magnitude(로컬 모델) 중 선택, 이미지 붙여넣기, 채팅 기록':
      'Choose Claude, OpenAI, Gemini, LG EXAONE, Upstage Solar, or Ollama and Magnitude (local models), paste images, chat history',
    '승인 방식':
      'Approval',
    '기본은 모두 직접 승인. 자동 승인(Auto)을 켜면 경고 없는 명령과 정해진 sudo 조회는 바로 실행하고, rm·sudo 변경 등 경고 명령과 AI의 파일 전송은 계속 물음':
      'By default you approve everything. With auto-approve (Auto) on, commands without warnings and certain read-only sudo commands run right away; commands with warnings such as rm and sudo changes, and file transfers by the AI, still ask',
    '대화형 명령':
      'Interactive commands',
    '[Y/n] 같은 질문이나 nc·telnet 접속에서 AI가 다음 입력을 제안':
      'The AI proposes the next input for prompts such as [Y/n] and for nc and telnet connections',
    '내 PC와 서버를 나란히 보며 전송·삭제·권한 변경, 폴더째 전송, 탐색기에서 끌어다 놓기':
      'Transfer, delete and change permissions with My PC and the server side by side, transfer whole folders, drag and drop from Explorer',
    '파일 비교':
      'File compare',
    '내 PC와 서버의 파일·폴더를 비교하고 고른 줄만 서버에 저장':
      'Compare files and folders on My PC and the server, and save only the lines you pick to the server',
    '로그 분석':
      'Log analysis',
    '검색, 시간대별 집계, SQL 조회. 결과의 파일:줄을 누르면 원문으로 이동. 계산은 앱이, 해석은 AI가 맡으므로 파일 전체를 AI에 보내지 않음':
      'Search, counts over time, SQL queries. Click file:line in a result to open the original. The app does the computing and the AI interprets, so whole files are not sent to the AI',
    '맞춤 지침':
      'Custom guidance',
    '서버별 작업 지침과 재사용하는 작업 절차서(스킬) 등록':
      'Instructions per server and reusable procedures (skills)',
    '개발 PC에서 1GB 로그를 검색하는 데 약 10초, 시간대별로 집계하는 데 약 140초 걸렸습니다.':
      'On the development PC, searching a 1 GB log took about 10 seconds and counting it over time took about 140 seconds.',
    '보안':
      'Security',
    '비밀번호와 API 키는 Windows 자격 증명 관리자에만 저장하고, 키 입력 원문은 기록하지 않습니다.':
      'Passwords and API keys are stored only in Windows Credential Manager, and your raw keystrokes are not recorded.',
    '서버의 호스트 키가 바뀌면 접속을 막습니다.':
      'The connection is blocked if the server\'s host key has changed.',
    'AI에 보내기 전에 비밀번호·키·토큰 형태를 가리고, AI가 .env나 개인 키 파일을 다루지 못하게 막습니다.':
      'Text that looks like passwords, keys or tokens is masked before it is sent to the AI, and the AI is blocked from handling .env and private key files.',
    'AI가 업로드로 덮어쓸 때는 기존 파일을 먼저 백업하고, 내려받은 뒤 서버 파일이 바뀌었으면 중단합니다.':
      'When an upload by the AI overwrites a file, the existing file is backed up first, and the upload stops if the server file changed after it was downloaded.',
    '접속별로 AI를 끄거나 집계 결과만 보내게 할 수 있습니다.':
      'For each connection you can turn the AI off or send it only aggregated results.',
    '알아둘 제한':
      'Limitations',
    '외부 AI를 쓰면 화면 내용이 제공사로 전송됩니다. 비밀 정보 가리기는 완벽하지 않고,':
      'With an external AI, screen contents are sent to the provider. Masking of secrets is not perfect, and',
    '이미지 속 내용은 가리지 못합니다.':
      'the contents of images cannot be masked.',
    '비밀번호나 키가 보이는 화면은 붙여넣지 마세요.':
      'Do not paste screenshots that show passwords or keys.',
    '위험 명령 경고도 완벽하지 않습니다. 중요한 서버에서는 직접 승인을 쓰세요. 자동 승인에서는 nc·telnet 등으로 접속한 동안 AI가 보내는 줄도 대부분 묻지 않으며, 메일도 바로 발송됩니다.':
      'Warnings about risky commands are not perfect either. Use manual approval on important servers. With auto-approve on, most lines the AI sends over nc, telnet and similar connections do not ask either, and mail is sent right away.',
    '텔넷은 암호화되지 않으며 파일 전송을 지원하지 않습니다.':
      'Telnet is not encrypted and does not support file transfer.',
    'AI는 한 번에 한 서버에서만 일합니다. RDP/VNC, X11 전달, 로컬 셸, 클라우드 동기화는 지원하지 않습니다.':
      'The AI works on one server at a time. RDP/VNC, X11 forwarding, local shells and cloud sync are not supported.',
    '코드 서명이 없어 처음 실행할 때 Windows SmartScreen 경고가 뜰 수 있습니다.':
      'The app is not code-signed, so Windows SmartScreen may show a warning the first time you run it.',
    '요구 사항':
      'Requirements',
    '실행: Windows 10/11 (64비트), Microsoft Edge WebView2 런타임(Windows 11에는 기본으로 있음)':
      'To run: Windows 10/11 (64-bit), Microsoft Edge WebView2 Runtime (included in Windows 11)',
    '빌드: Rust 1.98 이상(MSVC), Visual Studio C++ 빌드 도구':
      'To build: Rust 1.98 or later (MSVC), Visual Studio C++ build tools',
    '단축키':
      'Keyboard shortcuts',
    '다음 / 이전 탭':
      'Next / previous tab',
    '복사, 붙여넣기 (오른쪽 클릭 메뉴도 있음)':
      'Copy, paste (also in the right-click menu)',
    '터미널 글자 크게 / 작게 / 기본 (Ctrl+휠도 가능)':
      'Larger / smaller / default terminal text (Ctrl+wheel also works)',
    '설정 (언어, 글꼴, 색, 배율)':
      'Settings (language, font, colors, zoom)',
    '승인 대기 중 Enter / Esc':
      'Enter / Esc while awaiting approval',
    'AI 제안 실행 / 거부':
      'Run / reject the AI\'s proposal',
    'AI 작업 중 아무 키':
      'Any key while the AI is working',
    '제어권 되찾기(명령이 입력을 기다리는 동안에는 그 명령에 답하기)':
      'Take back control (while a command is waiting for input, answers that command)',
    '실행 과정':
      'Activity',
    '켜 두면 저절로 닫히지 않습니다':
      'When on, it does not close by itself',
    '고정':
      'Pin',
    '닫기 (상태 표시줄의 [실행 과정]으로 다시 엽니다)':
      'Close (reopen with [Activity] in the status bar)',
    '분석 결과':
      'Analysis results',
    '계산은 앱이 내 PC에서 하고, AI에는 결과만 보냅니다. 파일:줄을 누르면 원문을 엽니다.':
      'The app calculates on My PC and sends only the results to the AI. Click file:line to open the original.',
    '이 탭의 분석 기록을 화면에서 지우고 터미널로 돌아갑니다':
      'Clears this tab\'s analysis results from the screen and returns to the terminal',
    '화면 지우기':
      'Clear',
    '파일 전송':
      'File transfer',
    '내 PC':
      'My PC',
    '폴더 이름을 누르면 이동, ›를 누르면 하위 폴더, 빈 곳을 누르면 경로 입력 (Ctrl+L)':
      'Click a folder name to go there, › for subfolders, or an empty area to type a path (Ctrl+L)',
    '내 PC 폴더 경로':
      'My PC folder path',
    '내 PC 폴더 경로 입력':
      'Type a My PC folder path',
    '드라이브 목록':
      'Drives',
    '최근에 연 폴더 10개 (Alt+↓)':
      '10 recent folders (Alt+↓)',
    '최근 폴더':
      'Recent folders',
    '상위 폴더':
      'Parent folder',
    '내 PC에서 선택한 파일과 폴더를 AI 요청에 붙입니다. AI 창에서 전송을 눌러야 시작합니다':
      'Attaches the files and folders selected on My PC to an AI request. It starts only after you press send in the AI panel',
    '선택한 파일과 폴더를 서버의 현재 폴더로 올리기(대기열에 넣음)':
      'Upload the selected files and folders to the current server folder (adds them to the queue)',
    '올리기':
      'Upload',
    '이름':
      'Name',
    '크기':
      'Size',
    '수정한 날짜':
      'Modified',
    '내 PC 파일 목록':
      'My PC file list',
    '서버':
      'Server',
    '서버 폴더 경로':
      'Server folder path',
    '서버 폴더 경로 입력':
      'Type a server folder path',
    '서버에서 선택한 파일과 폴더를 AI 요청에 붙입니다. AI 창에서 전송을 눌러야 시작합니다':
      'Attaches the files and folders selected on the server to an AI request. It starts only after you press send in the AI panel',
    '선택한 파일과 폴더를 내 PC의 현재 폴더로 받기(대기열에 넣음)':
      'Download the selected files and folders to the current My PC folder (adds them to the queue)',
    '받기':
      'Download',
    '권한':
      'Permissions',
    '소유자/그룹':
      'Owner/group',
    '서버 파일 목록':
      'Server file list',
    '내 PC와 서버 칸 너비 조절':
      'Resize the My PC and server panes',
    '끌어서 내 PC와 서버 칸 너비 조절 (두 번 누르면 반반)':
      'Drag to resize the My PC and server panes (double-click for equal widths)',
    '전송 목록 높이 조절':
      'Resize transfer list',
    '끌어서 전송 목록 높이 조절 (두 번 누르면 기본 높이)':
      'Drag to resize the transfer list (double-click for the default height)',
    '전송 목록':
      'Transfer list',
    '대기':
      'Queued',
    '전송 실패':
      'Failed',
    '전송 성공':
      'Succeeded',
    '대기열의 다음 파일을 시작하지 않습니다':
      'Does not start the next file in the queue',
    '대기열 멈춤':
      'Pause queue',
    '진행 중인 전송을 멈추고 임시 파일을 지웁니다(기존 파일은 그대로)':
      'Stops the current transfer and deletes the temporary file (the existing file is unchanged)',
    '전송 멈추기':
      'Stop transfer',
    '이 목록을 비웁니다(대기 중인 항목은 취소)':
      'Clears this list (cancels waiting items)',
    '목록 비우기':
      'Clear list',
    '내 PC 파일':
      'My PC file',
    '방향':
      'Direction',
    '서버 파일':
      'Server file',
    '상태':
      'Status',
    '파일을 더블클릭하거나 반대쪽 칸으로 끌어다 놓으면 바로 전송합니다. 같은 이름의 파일이 있을 때만 묻고, 모든 단계는 [실행 과정]에 보입니다. 폴더를 고르면 안에 든 것까지 보냅니다(링크는 건너뜀). 오른쪽 클릭하면 폴더 만들기, 이름 바꾸기, 권한 같은 메뉴가 나옵니다. Del 키를 누르면 확인한 뒤 지웁니다(내 PC는 휴지통으로, 서버는 되돌릴 수 없음).':
      'Double-click a file or drag it to the other side to transfer it right away. You are asked only when a file with the same name exists, and every step appears in [Activity]. Choosing a folder sends everything inside it (links are skipped). Right-click for a menu with new folder, rename, permissions and more. Press Del to delete after a confirmation (My PC items go to the Recycle Bin; server deletions cannot be undone).',
    '같은 이름의 파일이 있습니다':
      'A file with the same name exists',
    '어떻게 할까요?':
      'What do you want to do?',
    '덮어쓰기':
      'Overwrite',
    '건너뛰기':
      'Skip',
    '남은 파일에도 같은 선택 적용':
      'Do the same for the remaining files',
    '제어: 사용자':
      'Control: you',
    '경고 없는 AI 명령과 정해진 sudo 조회를 묻지 않고 실행합니다. AI 창에서 직접 승인으로 바꿀 수 있습니다':
      'Runs AI commands without warnings, and certain read-only sudo commands, without asking. You can switch to manual approval in the AI panel',
    'AI 자동 승인':
      'AI auto-approve',
    '텔넷은 암호화되지 않습니다. 입력한 비밀번호와 화면 내용이 네트워크에 그대로 보입니다':
      'Telnet is not encrypted. Passwords you type and screen contents are visible on the network as is',
    '텔넷 · 암호화 안 됨':
      'Telnet · not encrypted',
    '연결 안 됨':
      'Not connected',
    '셸 프롬프트에서 아무것도 치지 않은 상태일 때 누르세요':
      'Press this when nothing is typed at the shell prompt',
    '완료 감지 적용':
      'Enable command tracking',
    '앱이 실행한 과정(명령, 파일, 분석, 전송 단계)을 봅니다':
      'Shows what the app has done (commands, files, analysis, transfer steps)',
    'AI가 실행 중인 명령에 Ctrl+C를 보내 멈추고 제어권을 되찾습니다':
      'Sends Ctrl+C to the command the AI is running to stop it, and takes back control',
    '중지 (Ctrl+C)':
      'Interrupt (Ctrl+C)',
    '연결을 끊고 이 탭을 닫습니다':
      'Disconnects and closes this tab',
    '연결 끊기':
      'Disconnect',
    'AI 창 너비 조절':
      'Resize AI panel',
    '끌어서 AI 창 너비 조절 (두 번 누르면 기본 너비)':
      'Drag to resize the AI panel (double-click for the default width)',
    'AI 패널':
      'AI panel',
    '작업 중…':
      'Working…',
    '새 채팅 (지금 대화는 채팅 기록에 남고, AI는 새 대화로 시작합니다)':
      'New chat (this conversation stays in the chat history and the AI starts fresh)',
    '새 채팅':
      'New chat',
    '채팅 기록 (이전 채팅을 골라 이어서 하기)':
      'Chat history (choose an earlier chat to continue)',
    '채팅 기록':
      'Chat history',
    '감사 기록 (명령·전송·삭제의 승인과 결과)':
      'Audit log (approvals and results of commands, transfers and deletions)',
    '감사 기록':
      'Audit log',
    'AI 설정 (일반, 작업 지침, 스킬)':
      'AI settings (general, guide, skills)',
    '채팅 찾기 (전체 기록의 제목)':
      'Find chats (titles in the whole history)',
    '채팅 제목 찾기':
      'Search chat titles',
    '이 접속에서 나눈 채팅이 없습니다.':
      'No chats on this connection yet.',
    '탭을 연 뒤 아래에 작업을 요청하세요. AI가 제안한 명령은 승인해야만 실행됩니다.':
      'Open a tab, then type a request below. Commands proposed by the AI run only when you approve them.',
    '명령 실행':
      'Run command',
    '접속:':
      'Connection:',
    '변경 내용 (diff)':
      'Changes (diff)',
    '이 명령을 실행할까요?':
      'Run this command?',
    '예':
      'Yes',
    '예, 이 접속에서는 앞으로 경고 없는 명령을 묻지 않기 (자동 승인)':
      'Yes, and from now on don\'t ask for commands without warnings on this connection (auto-approve)',
    '비밀번호를 입력해 보내기':
      'Enter the password and send',
    '터미널에 직접 입력하기':
      'Type it in the terminal myself',
    '비밀번호 · Enter로 보내기':
      'Password · Enter to send',
    '보낼 비밀번호':
      'Password to send',
    '아니요, AI에게 다르게 하라고 알려 주기':
      'No, tell the AI what to do differently',
    'AI에게 다르게 할 일을 알려 주세요 (선택) · Enter로 거부':
      'Tell the AI what to do differently (optional) · Enter to reject',
    '거부 이유':
      'Reason for rejecting',
    'AI 질문 · 입력 필요':
      'AI question · input needed',
    '답을 입력하세요 (Enter 보내기, Shift+Enter 줄바꿈)':
      'Type an answer (Enter to send, Shift+Enter for a new line)',
    '답하면 AI가 하던 작업을 이어 갑니다. 답은 AI에만 전달되며 터미널에는 입력되지 않습니다. 비밀번호나 키는 적지 마세요.':
      'When you answer, the AI continues its task. The answer goes only to the AI, not to the terminal. Do not enter passwords or keys.',
    '답하지 않고 AI 작업을 멈춥니다 (Esc)':
      'Stops the AI task without answering (Esc)',
    '답하지 않고 멈추기':
      'Stop without answering',
    '답 보내기':
      'Send answer',
    '스킬 고르기':
      'Choose a skill',
    '붙여넣은 이미지':
      'Pasted images',
    '예: 디스크 사용량이 높은 원인 찾기 (Enter 요청, Shift+Enter 줄바꿈)':
      'e.g. Find out why disk usage is high (Enter to send, Shift+Enter for a new line)',
    '켜면 AI가 화면을 읽지 못합니다':
      'When on, the AI cannot read the screen',
    'AI 가리기':
      'Hide from AI',
    'AI 요청에 쓸 파일':
      'Files for the AI request',
    'AI 명령 승인 모드':
      'AI command approval mode',
    '모든 명령을 실행 전에 묻습니다':
      'Asks before running every command',
    '직접 승인':
      'Manual',
    '경고 없는 명령과 정해진 sudo 조회는 바로 실행하고, rm·sudo 변경 등 경고 명령과 위험도 높음은 묻습니다':
      'Runs commands without warnings and certain read-only sudo commands right away, and asks for commands with warnings (rm, sudo changes, etc.) and high risk',
    '자동 승인':
      'Auto-approve',
    '요청 (Enter)':
      'Send (Enter)',
    '요청':
      'Send',
    '오른쪽 도구':
      'Right tools',
    'AI 창 (열기/닫기)':
      'AI panel (open/close)',
    'AI 창':
      'AI panel',
    '새 접속':
      'New connection',
    '방식':
      'Type',
    '텔넷':
      'Telnet',
    '텔넷은':
      'Telnet is',
    '암호화되지 않습니다.':
      'not encrypted.',
    '입력한 비밀번호와 화면 내용이 네트워크에 그대로 보입니다. 로그인은 접속 후 터미널에서 직접 하며, 앱은 비밀번호를 저장하지 않습니다. 텔넷 접속에서는 파일 전송을 제공하지 않습니다.':
      'Passwords you type and screen contents are visible on the network as is. You log in from the terminal after connecting, and the app does not save the password. File transfer is not available over telnet.',
    '이름 (비우면 사용자@호스트)':
      'Name (empty: user@host)',
    '호스트':
      'Host',
    '사용자':
      'User',
    '포트':
      'Port',
    '인증':
      'Authentication',
    '비밀번호':
      'Password',
    '키 파일':
      'Key file',
    '비밀번호 저장 (Windows 자격 증명 관리자)':
      'Save password (Windows Credential Manager)',
    '저장할 비밀번호':
      'Password to save',
    '저장하지 않으면 접속할 때마다 묻습니다.':
      'If you do not save it, you are asked each time you connect.',
    '찾기':
      'Browse',
    '키 암호 저장 (Windows 자격 증명 관리자)':
      'Save key passphrase (Windows Credential Manager)',
    '저장할 키 암호':
      'Key passphrase to save',
    '키 파일은 경로만 저장하고 파일을 복사하지 않습니다.':
      'Only the path of the key file is saved; the file is not copied.',
    '비밀번호와 키 암호는 DB나 파일에 남기지 않고, 저장을 고르면 Windows 자격 증명 관리자에만 저장합니다.':
      'Passwords and key passphrases are never kept in the database or files. If you choose to save them, they are stored only in Windows Credential Manager.',
    '고급 설정':
      'Advanced settings',
    '문자 인코딩':
      'Text encoding',
    '이 접속에서 AI 사용':
      'Use AI on this connection',
    '작업 지침 파일 (마크다운, 선택)':
      'Guide file (Markdown, optional)',
    '비우면 AI 설정의 [작업 지침] 탭에서 저장할 때 앱 폴더에 새로 만듭니다':
      'If empty, one is created in the app folder when you save in the [Guide] tab of AI settings',
    '지침은 AI의 판단을 돕는 자료일 뿐이며 승인 절차나 보안 규칙을 바꾸지 못합니다. 서버에서 받은 파일은 지침으로 쓰지 마세요.':
      'The guide only helps the AI\'s judgment and cannot change approval or security rules. Do not use files received from a server as a guide.',
    '집계 결과만 AI에 보내기':
      'Send only aggregated results to the AI',
    '켜면 원문을 돌려주는 파일 읽기·검색·비교·SQL 조회를 AI에 주지 않고, 건수·시간대 같은 집계 결과만 보냅니다.':
      'When on, the AI does not get file reading, search, comparison or SQL queries that return original text; only aggregates such as counts and time periods are sent.',
    '화면 (비우면 앱 설정을 따름)':
      'Display (empty: follow app settings)',
    '구분 이름표 (예: 운영)':
      'Label (e.g. Production)',
    '이름표 색':
      'Label color',
    '회색':
      'Gray',
    '빨강':
      'Red',
    '주황':
      'Orange',
    '초록':
      'Green',
    '파랑':
      'Blue',
    '보라':
      'Purple',
    '터미널 색 구성표':
      'Terminal color scheme',
    '글꼴':
      'Font',
    '한글 글꼴':
      'Korean font',
    '글꼴 크기 (8~32)':
      'Font size (8–32)',
    '운영':
      'Production',
    '개발':
      'Development',
    '테스트':
      'Test',
    '이름표는 접속 목록, 탭, 상태 표시줄, AI 승인 창에 글자로 보입니다. 글꼴 크기를 정하면 이 접속의 탭에서 Ctrl+휠은 이 접속의 크기만 바꿉니다.':
      'The label is shown as text in the connection list, tabs, status bar and AI approval box. If you set a font size, Ctrl+wheel in this connection\'s tabs changes only this connection\'s size.',
    '명령 완료 감지 (bash·zsh)':
      'Command tracking (bash, zsh)',
    '켜 두면 접속 직후 셸 프롬프트가 보일 때':
      'When on, as soon as a shell prompt appears after connecting,',
    '지금 연 셸에만':
      'only in the shell opened now,',
    '설정 한 줄을 입력해 명령이 언제 끝났는지와 종료 코드를 알아냅니다. 서버의':
      'one setup line is typed to learn when commands finish and their exit codes. Server files such as',
    '같은 파일은 바꾸지 않으며 접속을 끊으면 사라집니다. 네트워크 장비처럼 셸이 아닌 곳에 접속한다면 끄세요.':
      'are not changed, and it disappears when you disconnect. Turn it off for things that are not shells, such as network devices.',
    '취소':
      'Cancel',
    '저장':
      'Save',
    '저장 후 접속':
      'Save and connect',
    '비밀번호 입력':
      'Enter password',
    '인증에 성공하면 저장 (Windows 자격 증명 관리자)':
      'Save after successful authentication (Windows Credential Manager)',
    '처음 접속하는 서버입니다':
      'This is your first connection to this server',
    '서버:':
      'Server:',
    '키 종류:':
      'Key type:',
    '지문(SHA256):':
      'Fingerprint (SHA256):',
    '서버 관리자에게 받은 지문과 같은지 확인한 뒤에만 신뢰하세요.':
      'Trust it only after checking that it matches the fingerprint from the server administrator.',
    '신뢰하고 접속':
      'Trust and connect',
    '경고: 호스트 키가 바뀌었습니다':
      'Warning: the host key has changed',
    '의 호스트 키가 저장된 키와 다릅니다. 누군가 연결을 가로채고 있을 수 있어':
      '— its host key differs from the saved key. Someone may be intercepting the connection, so',
    '접속을 막았습니다.':
      'the connection was blocked.',
    '저장된 지문:':
      'Saved fingerprint:',
    '지금 서버가 보낸 지문:':
      'Fingerprint sent by the server now:',
    '닫기':
      'Close',
    'AI 사용 동의':
      'Agree to use AI',
    'AI를 쓰면':
      'When you use AI,',
    '터미널 화면 내용과 명령 결과, 요청 내용':
      'terminal contents, command results and your requests',
    '이 외부 AI 제공사':
      ' are sent to this external AI provider:',
    '(으)로 전송됩니다.':
      '.',
    'AI가 제안한 명령은 사용자가 승인해야만 서버로 보냅니다.':
      'Commands proposed by the AI are sent to the server only when you approve them.',
    '비밀번호 입력 화면에서는 AI의 화면 읽기를 멈춥니다. 필요하면 [AI 가리기]를 켜세요.':
      'The AI stops reading the screen during password prompts. Turn on [Hide from AI] when needed.',
    '접속마다 AI를 끌 수 있습니다(접속 수정).':
      'You can turn AI off per connection (edit the connection).',
    '동의하고 계속':
      'Agree and continue',
    'AI 설정':
      'AI settings',
    'AI 설정 항목':
      'AI settings sections',
    '일반':
      'General',
    '작업 지침':
      'Guide',
    '스킬':
      'Skills',
    'AI 제공사':
      'AI provider',
    '모델':
      'Model',
    '(▾ 목록에서 고르거나 직접 입력)':
      '(choose from the ▾ list or type)',
    '모델 목록 열기':
      'Open model list',
    '모델 목록':
      'Model list',
    '추론 강도':
      'Reasoning effort',
    '서버 주소 (Base URL)':
      'Server address (Base URL)',
    'API 키':
      'API key',
    '(Windows 자격 증명 관리자에만 저장. 보안상 저장된 키는 다시 표시하지 않습니다)':
      '(stored only in Windows Credential Manager; for security a saved key is never shown again)',
    '저장된 키 지우기':
      'Delete saved key',
    '제한':
      'Limits',
    '작업당 최대 명령 수':
      'Max commands per task',
    'AI에 보내는 출력 길이(자)':
      'Output length sent to the AI (characters)',
    '요청 시간 제한(초)':
      'Request timeout (seconds)',
    '대화 길이 상한(자)':
      'Max conversation length (characters)',
    '파일·분석':
      'Files and analysis',
    '다운로드 크기 상한(MB)':
      'Download size limit (MB)',
    '분석 시간 제한(초)':
      'Analysis time limit (seconds)',
    '서버에서 받아 분석한 파일과 AI가 만든 파일은 임시 폴더에 두고, 앱을 시작하고 끝낼 때 자동으로 지웁니다.':
      'Files downloaded from servers for analysis and files created by the AI are kept in a temporary folder that is emptied automatically when the app starts and closes.',
    '자동 승인을 켤 때 위험 안내 창 보기':
      'Show the risk notice when turning on auto-approve',
    '파일:':
      'File:',
    '비밀번호, API 키, 개인 키 같은 비밀 정보는 적지 마세요. 지침 내용은 AI 제공사로 전송됩니다.':
      'Do not write secrets such as passwords, API keys or private keys. The guide is sent to the AI provider.',
    '서버 용도, 주의사항, 금지 작업, 점검 절차를 적으세요.':
      'Describe what the server is for, cautions, forbidden operations and check procedures.',
    '지침은 AI의 판단을 돕는 자료입니다. 승인 절차나 보안 규칙을 바꾸지 못합니다.':
      'The guide helps the AI\'s judgment. It cannot change approval or security rules.',
    'AI가 참고할 작업 절차서입니다. AI에게는 켜 둔 스킬의 이름과 설명만 알리고, 필요할 때 본문을 읽습니다. 요청을':
      'Skills are procedures the AI can refer to. The AI is told only the names and descriptions of enabled skills and reads the body when needed. Start a request with',
    '/이름':
      '/name',
    '으로 시작하면(예:':
      ' (e.g.',
    '/disk-usage 원인 찾아줘':
      '/disk-usage find the cause',
    ') 그 스킬로 작업합니다.':
      ') to work with that skill.',
    '새 스킬':
      'New skill',
    '내 PC의 마크다운 파일(--- name/description 머리말 가능)을 편집 화면으로 불러옵니다':
      'Loads a Markdown file on My PC into the editor (it may have a --- name/description header)',
    '파일에서 가져오기':
      'Import from file',
    '등록한 스킬':
      'Registered skills',
    '(영문자·숫자·-, 대문자는 소문자로 저장, 요청에서 /이름 으로 씀)':
      '(letters, digits and -; saved in lowercase; used as /name in requests)',
    '사용':
      'Enabled',
    '설명':
      'Description',
    '(언제 쓰는 스킬인지. AI가 이 설명을 보고 고릅니다)':
      '(when to use this skill; the AI chooses by this description)',
    '디스크 사용량이 높은 원인을 찾을 때':
      'When finding out why disk usage is high',
    '본문 (절차)':
      'Body (steps)',
    '1. df -h 로 가득 찬 파티션을 확인한다\n2. du -xh --max-depth=1 경로 | sort -h | tail 로 큰 폴더를 찾는다\n3. 큰 로그는 지우지 말고 사용자에게 보고한다':
      '1. Find full partitions with df -h\n2. Find large folders with du -xh --max-depth=1 path | sort -h | tail\n3. Do not delete large logs; report them to the user',
    '비밀번호, API 키, 개인 키 같은 비밀 정보는 적지 마세요. 스킬 내용은 AI 제공사로 전송됩니다.':
      'Do not write secrets such as passwords, API keys or private keys. Skills are sent to the AI provider.',
    '스킬은 AI의 판단을 돕는 자료입니다. 승인 절차나 보안 규칙을 바꾸지 못하며, 스킬에 적힌 명령도 하나씩 승인받습니다.':
      'Skills help the AI\'s judgment. They cannot change approval or security rules, and commands written in a skill are still approved one by one.',
    '삭제':
      'Delete',
    '설정 항목':
      'Settings sections',
    '색':
      'Colors',
    '화면':
      'Display',
    '파일 탭':
      'SFTP tab',
    '터미널 미리보기':
      'Terminal preview',
    '언어와 지역':
      'Language and region',
    '앱 언어':
      'App language',
    'Windows 설정 따르기':
      'Follow Windows settings',
    '한국어':
      '한국어',
    'AI 답변 언어':
      'AI response language',
    '앱 언어와 같게':
      'Same as app language',
    '날짜 형식':
      'Date format',
    '앱 언어는 앱을 다시 시작하면 바뀌고, AI 답변 언어는 다음 요청부터 바뀝니다. 이미 남은 채팅과 기록은 번역하지 않습니다.':
      'The app language changes after you restart the app, and the AI response language changes from the next request. Existing chats and logs are not translated.',
    '시작과 종료':
      'Startup and closing',
    '창 크기와 위치 기억':
      'Remember window size and position',
    '시작할 때 AI 창 열기':
      'Open the AI panel at startup',
    '접속하면 접속 목록 접기':
      'Collapse the connection list after connecting',
    '연결된 탭을 닫을 때 확인 (AI 작업 중이면 항상 확인합니다)':
      'Confirm when closing a connected tab (always asked while an AI task is running)',
    '글꼴 (비우면 Consolas)':
      'Font (empty: Consolas)',
    '한글 글꼴 (비우면 D2Coding, 맑은 고딕)':
      'Korean font (empty: D2Coding, Malgun Gothic)',
    '크기 (8~32)':
      'Size (8–32)',
    '줄 간격 (%, 100~200)':
      'Line height (%, 100–200)',
    '글자 간격 (px, 0~4)':
      'Letter spacing (px, 0–4)',
    '일반 글자 굵기':
      'Normal text weight',
    '가늘게':
      'Light',
    '보통':
      'Normal',
    '조금 굵게':
      'Medium',
    '굵게':
      'Semibold',
    '굵은 글자 굵기':
      'Bold text weight',
    '더 굵게':
      'Bold',
    '아주 굵게':
      'Black',
    '터미널에서 한글 한 글자는 영문 두 칸에 맞춥니다. 위 미리보기에서 한글 줄과 영문 줄의 끝이 많이 어긋나면 한글 사이가 벌어지거나 겹쳐 보이므로 다른 한글 글꼴을 고르세요.':
      'In the terminal, one Korean character takes the width of two Latin characters. If the ends of the Korean and Latin lines in the preview above are far apart, Korean text will look spaced out or overlapped, so choose another Korean font.',
    '커서와 스크롤':
      'Cursor and scrolling',
    '커서 모양':
      'Cursor shape',
    '블록':
      'Block',
    '밑줄':
      'Underline',
    '세로줄':
      'Bar',
    '초점이 없을 때':
      'When not focused',
    '테두리':
      'Outline',
    '숨김':
      'Hidden',
    '스크롤백 (줄, 1,000~100,000)':
      'Scrollback (lines, 1,000–100,000)',
    '휠 스크롤 속도 (배, 1~10)':
      'Wheel scroll speed (×, 1–10)',
    '안쪽 여백 (px, 0~20)':
      'Padding (px, 0–20)',
    '벨':
      'Bell',
    '없음':
      'None',
    '화면 깜빡임':
      'Flash screen',
    '탭에 표시':
      'Mark tab',
    '커서 깜빡임':
      'Blinking cursor',
    '스크롤백은 클수록 메모리를 많이 쓰고, 줄이면 넘치는 출력은 사라집니다(저장할 때 적용). AI가 읽는 화면 범위는 바뀌지 않습니다.':
      'A larger scrollback uses more memory, and reducing it discards the excess output (applied when you save). It does not change how much of the screen the AI reads.',
    '복사와 붙여넣기':
      'Copy and paste',
    '오른쪽 클릭':
      'Right-click',
    '메뉴 열기':
      'Open menu',
    '바로 붙여넣기 (Shift+오른쪽 클릭은 메뉴)':
      'Paste immediately (Shift+right-click opens the menu)',
    '선택하면 바로 복사 (화면의 비밀번호 같은 내용이 클립보드에 남을 수 있습니다)':
      'Copy on select (passwords and similar text on the screen may stay in the clipboard)',
    '여러 줄을 붙여넣을 때 확인 (붙여넣기 묶음을 지원하는 셸에서는 바로 실행되지 않으므로 묻지 않습니다)':
      'Confirm when pasting multiple lines (not asked in shells with bracketed paste, where lines do not run immediately)',
    '앱 테마':
      'App theme',
    '어둡게':
      'Dark',
    '밝게':
      'Light',
    '최소 대비':
      'Minimum contrast',
    '굵은 글자를 밝은 색으로':
      'Show bold text in bright colors',
    '최소 대비를 올리면 배경과 비슷해 읽기 어려운 글자색을 자동으로 고칩니다(1은 끔). AI 제안 명령 상자의 색은 항상 같습니다.':
      'Raising the minimum contrast automatically adjusts text colors that are hard to read against the background (1 is off). The color of the AI proposal box never changes.',
    '내 색 구성표':
      'My color schemes',
    '지금 구성표를 복사해 편집':
      'Copy the current scheme and edit',
    '가져오기':
      'Import',
    '내보내기':
      'Export',
    '이 구성표 지우기':
      'Delete this scheme',
    '접기':
      'Collapse',
    '크기와 글꼴':
      'Size and font',
    '앱 배율':
      'App zoom',
    '앱 글꼴 (비우면 맑은 고딕)':
      'App font (empty: Malgun Gothic)',
    'AI 대화 글자 크기 (%, 80~200)':
      'AI chat text size (%, 80–200)',
    '승인 창 명령 글자 크기 (11~28)':
      'Command text size in the approval box (11–28)',
    '명령과 코드 표시에도 터미널 글꼴 쓰기':
      'Use the terminal font for commands and code too',
    '배율은 메뉴, 접속 목록, AI 창, 파일 탭의 크기를 바꿉니다. 터미널 글자는 [터미널] 탭에서 정한 크기 그대로입니다.':
      'Zoom changes the size of menus, the connection list, the AI panel and the SFTP tab. Terminal text keeps the size set in the [Terminal] tab.',
    'AI 대화':
      'AI chat',
    'AI 진행 과정 목록을 끝난 뒤에도 펼쳐 두기':
      'Keep the AI progress list expanded after it finishes',
    '목록':
      'List',
    '숨김 파일 보기 (이름이 .으로 시작하거나 Windows에서 숨긴 파일)':
      'Show hidden files (names starting with . or hidden in Windows)',
    '수정한 날짜 열 보기':
      'Show modified date column',
    '권한 열 보기 (서버)':
      'Show permissions column (server)',
    '소유자/그룹 열 보기 (서버)':
      'Show owner/group column (server)',
    '크기를 바이트로 표시':
      'Show sizes in bytes',
    '촘촘하게 보기':
      'Compact rows',
    '열 제목을 누르면 그 열로 정렬하고, 열 제목 사이의 경계를 끌면 열 너비가 바뀝니다(더블클릭하면 기본 너비). 목록과 전송 목록 사이의 선을 끌면 높이가 바뀝니다. 덮어쓰기 질문과 삭제 확인은 끌 수 없습니다.':
      'Click a column header to sort by it, and drag the border between headers to change column width (double-click for the default width). Drag the line above the transfer list to change its height. The overwrite question and delete confirmation cannot be turned off.',
    '기본값으로 되돌리기':
      'Reset to defaults',
    '감사 기록 (최근 300건)':
      'Audit log (latest 300)',
    '전체':
      'All',
    '결정':
      'Decision',
    '검색 (명령, 경로, 이유)':
      'Search (command, path, reason)',
    '기록을 다시 읽습니다':
      'Reads the log again',
    '새로고침':
      'Refresh',
    '시각':
      'Time',
    '명령':
      'Command',
    '파일':
      'File',
    '결과':
      'Result',
    '원문 보기':
      'View original',
    '▲ 앞쪽 더 보기':
      '▲ Show earlier lines',
    '▼ 뒤쪽 더 보기':
      '▼ Show later lines',
    '줄 번호':
      'Line number',
    '이동':
      'Go',
    '자동 줄바꿈':
      'Word wrap',
    '색으로 구분':
      'Syntax colors',
    '찾기 (Ctrl+F)':
      'Find (Ctrl+F)',
    '이미지 보기':
      'View image',
    '위치:':
      'Location:',
    '파일 권한':
      'File permissions',
    '읽기':
      'Read',
    '쓰기':
      'Write',
    '실행':
      'Execute',
    '숫자 값':
      'Numeric value',
    '선택한 항목에만 적용합니다. 폴더 안의 파일과 심볼릭 링크는 바꾸지 않습니다.':
      'Applies only to the selected items. Files inside folders and symbolic links are not changed.',
    '바꾸기':
      'Change',
    '다시 안 보기':
      'Don\'t show again',
    '내 PC와 서버에서 비교할 파일이나 폴더를 각각 고르면 다른 부분을 보여 줍니다':
      'Select files or folders on both my PC and the server to see what differs',
    '비교':
      'Compare',
    '내 PC와 서버 비교':
      'Compare my PC and server',
    '비교 멈추기':
      'Stop comparing',
    '다른 파일만':
      'Different files only',
    '비교한 파일':
      'Compared files',
    '다른 부분만':
      'Differences only',
    '다시 읽기':
      'Read again',
    '이 파일에서 고른 줄의 표시를 모두 지웁니다':
      'Clear all marks in this file',
    '표시 모두 취소':
      'Clear all marks',
    '서버에 저장':
      'Save to server',
    '이전 행':
      'Previous line',
    '다음 행':
      'Next line',
    '가져오기와 내보내기':
      'Import and export',
    '접속 목록 메뉴':
      'Connection list menu',
    '접속 찾기 또는 빠른 접속':
      'Find connections or quick connect',
    '찾기 또는 user@host:22':
      'Find or user@host:22',
    '이름, 주소, 폴더로 찾습니다. user@host:22처럼 적고 Enter를 누르면 저장하지 않고 바로 접속합니다':
      'Finds by name, address or folder. Type something like user@host:22 and press Enter to connect right away without saving',
    '찾는 접속이 없습니다.':
      'No matching connections.',
    '터미널에서 찾기':
      'Find in terminal',
    '찾을 글자':
      'Text to find',
    '대소문자 구분':
      'Match case',
    '위쪽에서 찾기 (Shift+Enter)':
      'Find above (Shift+Enter)',
    '위쪽에서 찾기':
      'Find above',
    '아래쪽에서 찾기 (Enter)':
      'Find below (Enter)',
    '아래쪽에서 찾기':
      'Find below',
    '닫기 (Esc)':
      'Close (Esc)',
    '터미널의 현재 폴더로 이동':
      'Go to the terminal\'s current folder',
    '터미널 폴더':
      'Terminal folder',
    '지금 치는 글자가 화면에 나눠 놓은 모든 칸의 서버로 갑니다':
      'What you type now goes to the servers in every pane shown',
    '로그 저장 중':
      'Saving log',
    '이 접속의 SSH 터널':
      'SSH tunnels of this connection',
    '찾기, 자주 쓰는 명령, 화면 분할, 세션 로그, 터널':
      'Find, saved commands, split screen, session log, tunnels',
    '도구':
      'Tools',
    '같은 탭에서 새 셸로 다시 접속합니다':
      'Connect again with a new shell in the same tab',
    '다시 접속':
      'Reconnect',
    '시리얼':
      'Serial',
    '폴더 (선택)':
      'Folder (optional)',
    '속도 (bps)':
      'Speed (bps)',
    '데이터 비트':
      'Data bits',
    '패리티':
      'Parity',
    '홀수':
      'Odd',
    '짝수':
      'Even',
    '정지 비트':
      'Stop bits',
    '흐름 제어':
      'Flow control',
    '하드웨어 (RTS/CTS)':
      'Hardware (RTS/CTS)',
    '소프트웨어 (XON/XOFF)':
      'Software (XON/XOFF)',
    'SSH 에이전트':
      'SSH agent',
    'Windows의 OpenSSH 인증 에이전트나 Pageant에 등록한 키로 로그인합니다. 키는 에이전트가 가지고 있고 앱은 서명만 요청합니다.':
      'Signs in with a key registered in the Windows OpenSSH authentication agent or Pageant. The agent keeps the key; the app only asks it to sign.',
    '점프 호스트 (거쳐서 접속할 서버, 선택)':
      'Jump host (server to go through, optional)',
    '추가 인증':
      'Additional authentication',
    '아래 문구는 서버가 보낸 것입니다. 답은 이 서버의 인증에만 쓰고 저장하지 않습니다.':
      'The text below was sent by the server. Your answer is used only to sign in to this server and is not saved.',
    '확인':
      'OK',
    'SSH 터널':
      'SSH tunnels',
    '터널 목록':
      'Tunnel list',
    '열어 둔 터널이 없습니다.':
      'There are no tunnels.',
    '터널 추가':
      'Add a tunnel',
    '종류':
      'Type',
    '로컬: 내 PC → 서버 쪽 주소':
      'Local: my PC → an address the server can reach',
    '원격: 서버 → 내 PC 쪽 주소':
      'Remote: server → an address my PC can reach',
    '동적: 내 PC의 SOCKS5 프록시':
      'Dynamic: SOCKS5 proxy on my PC',
    '받는 포트':
      'Listen on',
    '연결할 주소':
      'Destination address',
    '이 접속에 저장하고 접속할 때마다 열기':
      'Save to this connection and open every time I connect',
    '추가':
      'Add',
    '자주 쓰는 명령':
      'Saved commands',
    '새 명령':
      'New command',
    '자주 쓰는 명령 목록':
      'List of saved commands',
    '명령 (여러 줄 가능)':
      'Command (can have several lines)',
    '넣은 뒤 Enter까지 보내기 (바로 실행)':
      'Also send Enter after inserting (runs right away)',
    '비밀번호나 키는 적지 마세요. 앱 데이터에 그대로 저장됩니다.':
      'Do not write passwords or keys here. They are stored as is in the app data.',
    '접속 가져오기':
      'Import connections',
    'OpenSSH 설정':
      'OpenSSH config',
    'NineTerm 내보내기 파일, MobaXterm(.mxtsessions), OpenSSH 설정 파일':
      'NineTerm export file, MobaXterm (.mxtsessions), OpenSSH config file',
    '파일 선택…':
      'Choose a file…',
    '가져올 곳을 고르세요. 비밀번호와 키 내용은 가져오지 않습니다.':
      'Choose where to import from. Passwords and key contents are not imported.',
    '모두 선택':
      'Select all',
    '찾은 접속':
      'Connections found',
    '넣을 폴더 (비우면 원래 폴더)':
      'Put in folder (leave empty to keep the original folder)',
    '사용자가 없는 접속의 사용자 이름':
      'User name for connections without one',
    '서버를 다시 설치하는 등 키가 정상적으로 바뀐 것이 확실할 때만 저장된 키를 지우세요. 지워도 바로 접속하지 않으며, 다시 접속할 때 새 지문을 확인합니다. 키는 아래 파일에 있습니다.':
      'Delete the saved key only if you are sure the key changed for a legitimate reason, such as reinstalling the server. Deleting does not connect right away; the new fingerprint is checked when you connect again. The key is in the file below.',
    '저장된 키 지우기…':
      'Delete saved key…',
    '연결 유지':
      'Keep connections alive',
    '신호를 보내는 간격':
      'Interval between signals',
    '보내지 않음':
      'Do not send',
    '15초':
      '15 seconds',
    '30초':
      '30 seconds',
    '60초':
      '60 seconds',
    '2분':
      '2 minutes',
    '5분':
      '5 minutes',
    '입력이 없을 때 방화벽이 연결을 끊지 않게 합니다. SSH와 텔넷에 쓰며 다음 접속부터 적용합니다.':
      'Keeps firewalls from closing the connection when you are not typing. Used for SSH and Telnet, starting with the next connection.',
    '세션 로그':
      'Session log',
    '줄마다 시각 붙이기':
      'Add the time to each line',
    '세션 로그는 탭마다 [도구]에서 켭니다. 터미널에 보인 내용을 고른 파일에 저장합니다.':
      'Turn on the session log for each tab in [Tools]. It saves what appears in the terminal to the file you choose.',
    '저장된 호스트 키':
      'Saved host keys',
    '저장된 호스트 키가 없습니다.':
      'There are no saved host keys.',
    '지우면 그 서버에 다음에 접속할 때 지문을 다시 확인합니다.':
      'If you delete a key, the fingerprint is checked again the next time you connect to that server.',
    '칸을 고르고 새 조합을 누르세요. Backspace는 단축키를 쓰지 않게 합니다. Ctrl+Shift+글자, Ctrl+Alt+글자, Ctrl이나 Alt와 함께 누르는 F1~F12를 쓸 수 있습니다. Ctrl+Alt+1~9는 탭을 바꿉니다.':
      'Select a box and press a new combination. Backspace turns the shortcut off. You can use Ctrl+Shift+letter, Ctrl+Alt+letter, or F1 to F12 with Ctrl or Alt. Ctrl+Alt+1 to 9 switches tabs.',
    '단어 강조':
      'Word highlighting',
    '터미널에서 단어를 색으로 강조':
      'Highlight words in the terminal with colors',
    '강조할 단어':
      'Words to highlight',
    '쉼표로 나누고, 색은 단어=색으로 적습니다(red, yellow, green, cyan, magenta, blue). {ip}는 IP 주소입니다. 보이는 색만 바꾸며 vim 같은 전체 화면 프로그램에는 적용하지 않습니다.':
      'Separate words with commas and set a color with word=color (red, yellow, green, cyan, magenta, blue). {ip} means IP addresses. Only the displayed color changes, and full-screen programs such as vim are not affected.',
    '터미널에서 폴더를 옮기면 서버 칸도 따라가기 (완료 감지가 켜진 bash·zsh)':
      'When I change folders in the terminal, the server side follows (bash and zsh with command tracking on)',
    '무시한 차이는 다른 줄로 세지 않습니다. [비교 옵션]에서 바꿉니다.':
      'Ignored differences are not counted as differing lines. Change this in [Compare options].',
    '폴더를 다시 훑고 모두 다시 비교합니다 (Shift+F5)':
      'Scans the folders again and compares everything again (Shift+F5)',
    '모두 다시 비교':
      'Compare all again',
    '비교 옵션':
      'Compare options',
    '무시할 차이':
      'Differences to ignore',
    '공백':
      'Whitespace',
    '구분함':
      'Compare',
    '개수와 줄 끝 공백 무시':
      'Ignore amount and trailing',
    '모두 무시':
      'Ignore all',
    '대소문자':
      'Case',
    '빈 줄':
      'Blank lines',
    '정규식에 맞는 글자는 없는 것으로 보고 비교합니다. 예: #.*$ 는 주석을 무시합니다. 무시할 글자만 있는 줄은 한쪽에만 있어도 무시합니다.':
      'Text that matches the regular expression is treated as absent. Example: #.*$ ignores comments. A line made up only of ignored text is ignored even if it is on one side only.',
    '무시할 글자(정규식)':
      'Text to ignore (regular expression)',
    '폴더 비교':
      'Folder comparison',
    '쉼표로 나눠 적습니다. *와 ?를 쓸 수 있고 대소문자는 구분하지 않습니다.':
      'Separate names with commas. You can use * and ?. Case is ignored.',
    '제외할 이름':
      'Names to exclude',
    '크기가 다르면 \'다름\', 크기와 수정 시각이 같으면 \'같음\'으로 보고 서버 파일을 읽지 않습니다. 내용이 다른데 같다고 볼 수 있습니다.':
      'Files of different sizes count as different, and files with the same size and modified time count as the same, without reading the server file. Files that really differ may be reported as the same.',
    '빠른 비교(크기와 수정 시각)':
      'Quick compare (size and modified time)',
    '적용하고 다시 비교':
      'Apply and compare again',
    '보기 (바로 적용)':
      'View (applies right away)',
    '폴더별로 묶기':
      'Group by folder',
    '공백과 줄바꿈 표시':
      'Show whitespace and line endings',
    '지금 행 자세히':
      'Current line in detail',
    '다른 줄 앞뒤로 보일 줄 수':
      'Lines shown around differences',
    '보일 파일':
      'Files to show',
    '모든 파일':
      'All files',
    '내용이 다름':
      'Different content',
    '내 PC에만 있음':
      'Only on my PC',
    '서버에만 있음':
      'Only on the server',
    '같음':
      'Same',
    '비교 못 함':
      'Not comparable',
    '정렬':
      'Sort',
    '이름순':
      'By name',
    '상태순':
      'By status',
    '큰 파일 먼저':
      'Largest first',
    '최근 수정 먼저':
      'Newest first',
    '이름으로 찾기':
      'Find by name',
    '파일 목록 너비':
      'File list width',
    '이전 묶음 (이어진 다른 줄 단위로 이동, Alt+↑)':
      'Previous block (go to the previous run of differing lines, Alt+↑)',
    '이전 묶음':
      'Previous block',
    '이전 행 (앞쪽의 다른 행으로 이동, F7)':
      'Previous line (go to the previous different line, F7)',
    '다음 행 (뒤쪽의 다른 행으로 이동, F8)':
      'Next line (go to the next different line, F8)',
    '다음 묶음 (이어진 다른 줄 단위로 이동, Alt+↓)':
      'Next block (go to the next run of differing lines, Alt+↓)',
    '다음 묶음':
      'Next block',
    '찾기 (Ctrl+F), 줄 번호로 이동 (Ctrl+G)':
      'Find (Ctrl+F), go to line (Ctrl+G)',
    '다시 읽기 (두 파일을 다시 읽어 비교합니다, F5)':
      'Read again (read both files again and compare, F5)',
    '이전 찾기 (Shift+F3)':
      'Find previous (Shift+F3)',
    '이전 찾기':
      'Find previous',
    '다음 찾기 (F3)':
      'Find next (F3)',
    '다음 찾기':
      'Find next',
    '줄 번호의 기준':
      'Side of the line number',
    '줄 번호를 적고 Enter를 누르면 그 줄로 갑니다':
      'Type a line number and press Enter to go to that line',
    '끌어서 양쪽 칸의 너비를 바꿉니다. 더블클릭하면 똑같이 나눕니다.':
      'Drag to change the width of the two sides. Double-click to split them evenly.',
    '양쪽 칸 너비':
      'Width of the two sides',
    '다른 곳의 위치. 누르면 그곳으로 갑니다':
      'Where the differences are. Click to go there',
    '→를 누르면 그 줄을, ⇒를 누르면 이어진 다른 줄이나 끌어 고른 줄을 내 PC 내용으로 맞춥니다(서버에만 있는 줄은 지움). 저장을 누르기 전에는 서버를 바꾸지 않으며, 저장해도 백업 파일은 만들지 않습니다. 줄에서 오른쪽 클릭하면 복사와 줄 맞추기를 할 수 있습니다.':
      'Press → to make that line match my PC, or ⇒ for a run of differing lines or the lines you dragged over (lines only on the server are deleted). The server is not changed until you save, and saving does not create a backup file. Right-click a line to copy it or align lines.',
  },
};
if (typeof module !== 'undefined') module.exports = NT_EN;
