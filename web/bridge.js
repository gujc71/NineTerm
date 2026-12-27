// 화면(app.js)과 Rust 코어를 잇는다. app.js보다 먼저 불러온다.
// - pywebview.api.이름(...)을 부르면 Tauri 명령 하나(api)로 보낸다. 부를 수 있는 이름은 Rust 쪽이 정한다.
// - 코어가 보낸 출력과 이벤트는 base64로 받아 app.js의 nt.onOutput / nt.onEvent에 넘긴다.
'use strict';

(() => {
  const { invoke, Channel } = window.__TAURI__.core;
  // 짝이 맞지 않는 유니코드 반쪽 글자가 있으면 호출 전체가 실패하므로 바꿔 보낸다.
  const clean = (v) => (typeof v === 'string' ? v.toWellFormed() : v);
  const api = new Proxy({}, {
    get: (_, method) => (...args) => invoke('api', { method: String(method), args: args.map(clean) }),
  });
  // 비교 창(새 윈도우)을 보이거나 닫는다: 'show' | 'close'
  window.pywebview = { api, compareWindow: (action) => invoke('compare_window', { action }) };

  window.addEventListener('DOMContentLoaded', async () => {
    const channel = new Channel();
    channel.onmessage = (m) => (m.length === 2 ? nt.onOutput(m[0], m[1]) : nt.onEvent(m[0]));
    await invoke('attach', { channel });
    window.dispatchEvent(new Event('pywebviewready'));
  });

  // 브라우저 기본 메뉴(새로 고침 등)는 띄우지 않는다. 터미널과 목록의 메뉴는 app.js가 그린다.
  document.addEventListener('contextmenu', (e) => e.preventDefault());
})();
