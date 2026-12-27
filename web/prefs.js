// 화면 설정의 기본값과 터미널 색 구성표. app.js보다 먼저 불러온다. 화면(DOM)이나 API는 건드리지 않는다.
// 허용하는 이름과 범위는 core/src/store/prefs.rs가 정하고 저장할 때 다시 검사한다.
'use strict';

const NT_PREFS = (() => {
  const { T } = typeof NT_I18N === 'undefined' ? require('./i18n.js') : NT_I18N;
  const DEFAULTS = {
    lang: 'system', aiLang: 'app', dateFormat: 'iso',
    notify: 'flash', notifyDone: 1, chatKeep: 100, auditKeep: 0, newPort: 22, newUser: '', newEncoding: 'utf-8',
    keepAlive: 60, groupsClosed: [], snippets: [], keys: {}, logTime: 0, hlOn: 0, hlWords: 'error=red, fail=red, warn=yellow, {ip}=cyan', fvFollow: 0,
    fontSize: 14, termFont: '', termFontKo: '', lineHeight: 100, letterSpacing: 0, fontWeight: 400, fontWeightBold: 700,
    boldBright: 1, cursorStyle: 'block', cursorInactive: 'outline', cursorBlink: 1, scrollback: 5000, scrollSpeed: 1,
    padding: 4, copyOnSelect: 0, rightClick: 'menu', pasteConfirm: 1, bell: 'none',
    theme: 'dark', scheme: 'classic', schemes: [], minContrast: 10,
    zoom: 100, uiFont: '', codeFollow: 0, aiScale: 100, propFontSize: 13, progressOpen: 0,
    sidebarWidth: 260, sidebarAutoHide: 1, aiStart: 0, saveWindow: 1, confirmClose: 0,
    fvHidden: 1, fvTime: 1, fvMode: 1, fvOwner: 1, viewWrap: 1, viewColor: 1, fvDense: 0, fvBytes: 0,
    sortLocal: 'name:asc', sortRemote: 'name:asc', queueHeight: 38, fvLeft: 50,
    cmpWs: 0, cmpCase: 0, cmpBlank: 0, cmpSkip: '', cmpExclude: '', cmpQuick: 0, cmpAllFiles: 0, cmpSort: 'name', cmpTree: 1,
    cmpAllLines: 0, cmpContext: 3, cmpWrap: 1, cmpColor: 1, cmpSpace: 0, cmpDetail: 1, cmpFiles: 320, cmpLeft: 50,
    colLocalName: 0, colLocalSize: 76, colLocalTime: 130,
    colRemoteName: 0, colRemoteSize: 68, colRemoteTime: 122, colRemoteMode: 82, colRemoteOwner: 104,
  };

  // 색 이름은 Windows Terminal의 색 구성표 JSON과 같다(그대로 가져오고 내보낼 수 있게).
  const COLOR_LABELS = {
    background: T('배경'), foreground: T('글자'), cursorColor: T('커서'), selectionBackground: T('선택 영역'),
    black: T('검정'), red: T('빨강'), green: T('초록'), yellow: T('노랑'), blue: T('파랑'), purple: T('자주'), cyan: T('청록'), white: T('흰색'),
    brightBlack: T('밝은 검정'), brightRed: T('밝은 빨강'), brightGreen: T('밝은 초록'), brightYellow: T('밝은 노랑'),
    brightBlue: T('밝은 파랑'), brightPurple: T('밝은 자주'), brightCyan: T('밝은 청록'), brightWhite: T('밝은 흰색'),
  };
  const COLOR_KEYS = Object.keys(COLOR_LABELS);
  const pack = (id, name, list) => {
    const c = list.split(' ');
    return { id, name, colors: Object.fromEntries(COLOR_KEYS.map((k, i) => [k, `#${c[i]}`])) };
  };
  const SCHEMES = [
    pack('classic', T('기본 (검은 배경)'), '000000 ffffff ffffff 4d4d4d 2e3436 cc0000 4e9a06 c4a000 3465a4 75507b 06989a d3d7cf 555753 ef2929 8ae234 fce94f 729fcf ad7fa8 34e2e2 eeeeec'),
    pack('campbell', 'Campbell (Windows Terminal)', '0c0c0c cccccc ffffff 3a3d41 0c0c0c c50f1f 13a10e c19c00 0037da 881798 3a96dd cccccc 767676 e74856 16c60c f9f1a5 3b78ff b4009e 61d6d6 f2f2f2'),
    pack('one-dark', 'One Dark', '282c34 abb2bf 528bff 3e4451 282c34 e06c75 98c379 e5c07b 61afef c678dd 56b6c2 abb2bf 5c6370 e06c75 98c379 e5c07b 61afef c678dd 56b6c2 ffffff'),
    pack('dracula', 'Dracula', '282a36 f8f8f2 f8f8f2 44475a 21222c ff5555 50fa7b f1fa8c bd93f9 ff79c6 8be9fd f8f8f2 6272a4 ff6e6e 69ff94 ffffa5 d6acff ff92df a4ffff ffffff'),
    pack('solarized-dark', 'Solarized Dark', '002b36 839496 839496 073642 073642 dc322f 859900 b58900 268bd2 d33682 2aa198 eee8d5 586e75 cb4b16 93a1a1 657b83 839496 6c71c4 93a1a1 fdf6e3'),
    pack('solarized-light', 'Solarized Light', 'fdf6e3 657b83 657b83 d9d2bf 073642 dc322f 859900 b58900 268bd2 d33682 2aa198 eee8d5 586e75 cb4b16 586e75 657b83 839496 6c71c4 93a1a1 002b36'),
    pack('light', T('밝게'), 'ffffff 1f2328 1f2328 b6d6fb 24292f cf222e 116329 7d4e00 0969da 8250df 1b7c83 6e7781 57606a a40e26 1a7f37 633c01 218bff a475f9 3192aa 8c959f'),
    pack('dark-red', T('짙은 빨강 (운영 서버 구분용)'), '2b0a0d f2dede ffb3b3 6b2028 1f0709 ff6b6b 8fd694 ffd479 8ab8ff e0a3ff 7fdbe0 f2dede 8a5a5e ff9a9a b4eab8 ffe3a3 b3d1ff eec7ff aeeef2 ffffff'),
  ];

  // 저장된 값에서 화면이 쓸 값을 만든다. 없거나 손상된 값(null)은 기본값.
  function merge(saved) {
    const out = { ...DEFAULTS };
    for (const k of Object.keys(DEFAULTS)) if (saved && saved[k] !== null && saved[k] !== undefined) out[k] = saved[k];
    return out;
  }

  // 지워졌거나 모르는 구성표면 기본 구성표.
  function findScheme(id, custom) {
    return [...SCHEMES, ...(custom || [])].find((s) => s.id === id) || SCHEMES[0];
  }

  function toXterm(scheme) {
    // 기본 구성표는 xterm.js의 기본 색을 그대로 쓴다.
    if (scheme.id === 'classic') return {};
    const { cursorColor, purple, brightPurple, ...rest } = scheme.colors;
    return { ...rest, cursor: cursorColor, cursorAccent: rest.background, magenta: purple, brightMagenta: brightPurple };
  }

  // 앱 배율은 창 전체에 걸리므로 터미널 글꼴은 배율로 나눠, 사용자가 정한 크기 그대로 보이게 한다.
  function termFontPx(size, zoom) { return Math.round((size * 100 / zoom) * 100) / 100; }

  function fontFamily(font, ko) {
    return [font, ko].filter(Boolean).map((f) => `"${f}"`)
      .concat(['Consolas', '"D2Coding"', '"Malgun Gothic"', 'monospace']).join(', ');
  }

  // Windows Terminal 형식의 JSON 글자를 읽는다. {name, colors} 또는 {error}.
  function parseScheme(text) {
    let v;
    try { v = JSON.parse(text); } catch (_) { return { error: T('JSON 형식이 아닙니다.') }; }
    if (!v || typeof v !== 'object' || Array.isArray(v)) return { error: T('색 구성표 하나의 JSON이 필요합니다.') };
    const colors = {};
    const bad = [];
    for (const k of COLOR_KEYS) {
      let c = v[k];
      // Windows Terminal에서는 커서와 선택 영역 색을 생략할 수 있다.
      if (c === undefined && (k === 'cursorColor' || k === 'selectionBackground')) c = k === 'cursorColor' ? v.foreground : v.brightBlack;
      if (typeof c === 'string' && /^#[0-9a-f]{3}$/i.test(c)) c = `#${[...c.slice(1)].map((x) => x + x).join('')}`;
      if (typeof c === 'string' && /^#[0-9a-f]{6}$/i.test(c)) colors[k] = c.toLowerCase(); else bad.push(k);
    }
    if (bad.length) return { error: T`색이 없거나 #rrggbb 형식이 아닙니다: ${bad.join(', ')}` };
    // eslint-disable-next-line no-control-regex
    const name = (typeof v.name === 'string' ? v.name : '').replace(/[\p{C}\p{Zl}\p{Zp}]/gu, '').trim();
    return { name: [...name].slice(0, 40).join('').trim() || T('가져온 색'), colors };
  }
  function formatScheme(s) { return JSON.stringify({ name: s.name, ...s.colors }, null, 2); }

  // 서버 파일의 소유자/그룹. 서버가 알려 주지 않으면 빈 글자.
  function ownerText(e) { return e.owner || e.group ? `${e.owner || '?'}/${e.group || '?'}` : ''; }

  // 파일 탭의 목록 차례. 폴더가 늘 앞이고, 이름 오름차순은 코어가 준 차례 그대로다.
  function sortEntries(entries, order, showHidden) {
    const [key, dir] = order.split(':');
    const list = showHidden ? [...entries] : entries.filter((e) => !(e.hidden || e.name.startsWith('.')));
    const sign = dir === 'desc' ? -1 : 1;
    const pos = new Map(list.map((e, i) => [e, i]));
    const field = key === 'time' ? 'mtime' : key;
    const num = (e) => (typeof e[field] === 'number' ? e[field] : -1);
    const diff = (a, b) => {
      if (key !== 'owner') return num(a) - num(b);
      const [x, y] = [ownerText(a), ownerText(b)];
      return x < y ? -1 : x > y ? 1 : 0;
    };
    return list.sort((a, b) => (b.dir ? 1 : 0) - (a.dir ? 1 : 0)
      || (key === 'name' ? 0 : diff(a, b) * sign)
      || (pos.get(a) - pos.get(b)) * (key === 'name' ? sign : 1));
  }

  // 파일 탭 목록의 열 너비. widths: {열: px}(이름의 0은 남는 폭), hidden: 숨긴 열.
  // 이름이 0이면 표가 칸을 채우되 이름이 사라지지 않을 만큼은 넓고, 아니면 표 너비는 열의 합이다.
  const COL_MIN = 36;
  const COL_MAX = 1200;
  const NAME_ROOM = 96;
  function clampCol(px) { return Math.min(COL_MAX, Math.max(COL_MIN, Math.round(px))); }
  function tableWidth(widths, hidden) {
    const sum = Object.keys(widths).filter((k) => !hidden.includes(k)).reduce((a, k) => a + widths[k], 0);
    return widths.name ? { width: `${sum}px`, minWidth: '0' } : { width: '100%', minWidth: `${sum + NAME_ROOM}px` };
  }

  // 파일 탭의 [클립보드로 URL 복사]. 비밀번호는 넣지 않는다.
  function sftpUrl(user, host, port, path) {
    const h = host.includes(':') && !host.startsWith('[') ? `[${host}]` : host;
    return `sftp://${user ? `${encodeURIComponent(user)}@` : ''}${h}${Number(port) === 22 ? '' : `:${port}`}${path.split('/').map(encodeURIComponent).join('/')}`;
  }
  // 날짜와 시각. style: iso(2026-12-25 13:05), us(12/25/2026 1:05 PM), eu(25/12/2026 13:05)
  function formatDate(d, style, seconds) {
    const z = (n) => String(n).padStart(2, '0');
    const [y, mo, day, h] = [d.getFullYear(), z(d.getMonth() + 1), z(d.getDate()), d.getHours()];
    const ms = `${z(d.getMinutes())}${seconds ? `:${z(d.getSeconds())}` : ''}`;
    if (style === 'us') return `${mo}/${day}/${y} ${h % 12 || 12}:${ms} ${h < 12 ? 'AM' : 'PM'}`;
    if (style === 'eu') return `${day}/${mo}/${y} ${z(h)}:${ms}`;
    return `${y}-${mo}-${day} ${z(h)}:${ms}`;
  }
  // 감사 기록: 실제로 보낸 글이 제안과 같은가. 프로그램에 보낸 입력은 제안에만 '(입력) ' 머리말이 붙는다(두 언어).
  function auditSent(command, sent) {
    if (sent === null || sent === undefined) return 'none';
    const input = /^\((?:입력|input)\) /.exec(command);   // T를 거치지 않는다: 저장된 글과 비교한다
    return sent === command || (input && sent === command.slice(input[0].length)) ? 'same' : 'diff';
  }
  // 경로의 마지막 이름. 서버 이름에는 \가 들어갈 수 있어 /로만 나눈다.
  function pathName(path, remote) {
    const s = path.replace(remote ? /\/+$/ : /[\\/]+$/, '');
    return s.slice((remote ? s.lastIndexOf('/') : Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'))) + 1) || path;
  }
  // 설정을 이렇게 바꾸면 전보다 기록이 덜 남는가(지우기 전에 확인받는다). 감사 기록의 0은 계속 보관
  function keepsLess(before, after) {
    const days = (v) => v.auditKeep || Infinity;
    return { chats: after.chatKeep < before.chatKeep, audit: days(after) < days(before) };
  }
  // 권한 숫자: 8진수 3~4자리만. 올바르지 않으면 null.
  function parseMode(text) { return /^[0-7]{3,4}$/.test(text) ? parseInt(text, 8) : null; }

  // 붙여넣으면 여러 줄이 실행될 수 있는가(줄바꿈이 있는가)
  function pasteLines(text) { return text.split(/\r\n|\r|\n/).length; }

  // 파일 탭 경로 칸의 조각(Windows 탐색기처럼 누르면 그 폴더로 이동). [{label, path}], 맨 앞이 가장 위 폴더.
  // 내 PC: '내 PC'(드라이브 목록, '') > 'D:'(D:\) > 폴더…, 네트워크 폴더는 '\\서버\공유'가 한 조각.
  // 서버: '/' > 폴더…. 절대 경로가 아니면 한 조각으로 둔다.
  function crumbs(side, path) {
    const p = path || '';
    if (side === 'remote') {
      if (!p) return [];
      if (!p.startsWith('/')) return [{ label: p, path: p }];
      const out = [{ label: '/', path: '/' }];
      let cur = '';
      for (const part of p.split('/').filter(Boolean)) { cur += `/${part}`; out.push({ label: part, path: cur }); }
      return out;
    }
    const out = [{ label: T('내 PC'), path: '' }];
    if (!p) return out;
    let rest;
    let cur;
    const unc = /^\\\\([^\\]+)\\([^\\]+)\\?(.*)$/.exec(p);
    const drive = /^([A-Za-z]):\\?(.*)$/.exec(p);
    if (unc) { cur = `\\\\${unc[1]}\\${unc[2]}\\`; out.push({ label: `\\\\${unc[1]}\\${unc[2]}`, path: cur }); rest = unc[3]; }
    else if (drive) { cur = `${drive[1].toUpperCase()}:\\`; out.push({ label: `${drive[1].toUpperCase()}:`, path: cur }); rest = drive[2]; }
    else return [...out, { label: p, path: p }];
    for (const part of rest.split('\\').filter(Boolean)) {
      cur = /\\$/.test(cur) ? cur + part : `${cur}\\${part}`;
      out.push({ label: part, path: cur });
    }
    return out;
  }

  // 목록에서 글자를 쳐서 찾기: names에서 text로 시작하는 줄의 번호(없으면 -1).
  // 같은 글자만 되풀이하면 그 글자로 시작하는 다음 줄로 넘어간다(Windows 목록과 같음).
  function typeFind(names, text, cur) {
    const q = text.toLowerCase();
    if (!q || !names.length) return -1;
    const same = [...q].every((c) => c === q[0]);
    const key = same ? q[0] : q;
    const start = same ? cur + 1 : Math.max(0, cur);
    for (let k = 0; k < names.length; k += 1) {
      const i = (start + k) % names.length;
      if (names[i].toLowerCase().startsWith(key)) return i;
    }
    return -1;
  }
  // 메뉴를 놓을 자리: 넘치면 누른 자리의 반대쪽으로 펼치고, 그래도 넘치면 창 안으로 민다
  function menuPos(x, size, room) {
    if (x + size + 4 <= room) return Math.max(0, x);
    return x - size >= 0 ? Math.min(x, room - 4) - size : Math.max(0, room - size - 4);
  }

  return { typeFind, menuPos, DEFAULTS, COLOR_LABELS, COLOR_KEYS, SCHEMES, merge, findScheme, toXterm, termFontPx, fontFamily,
    parseScheme, formatScheme, ownerText, sortEntries, clampCol, tableWidth, pasteLines, sftpUrl, parseMode, crumbs, formatDate, auditSent, pathName, keepsLess };
})();
if (typeof module !== 'undefined') module.exports = NT_PREFS;
