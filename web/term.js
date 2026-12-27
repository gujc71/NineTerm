// 터미널 화면의 순수 계산: 찾기, 강조, 주소, 단축키, 접속 목록 묶기, 빠른 접속, 화면 분할.
// app.js보다 먼저 불러온다. 화면(DOM)이나 API는 건드리지 않는다.
'use strict';

const NT_TERM = (() => {
  // ---- 화면 글 ----
  // 터미널의 한 줄(row)은 {text, map, wrapped}. map은 글자 자리 → 칸 번호이며, 모든 글자가 한 칸이면 null이다.
  // 화면 끝에서 접힌 줄은 이어서 하나로 본다. [{text, cells: [[row, col]…]}] 대신 필요한 자리만 at()으로 구한다.
  function joinRows(rows, first = 0) {
    const out = [];
    rows.forEach((r, i) => {
      const last = out[out.length - 1];
      if (r.wrapped && last) { last.parts.push({ at: last.text.length, row: first + i, map: r.map }); last.text += r.text; }
      else out.push({ text: r.text, parts: [{ at: 0, row: first + i, map: r.map }] });
    });
    return out;
  }
  // 이어 붙인 글의 i번째 글자가 놓인 [줄, 칸]
  function cellAt(line, i) {
    let p = line.parts[0];
    for (const x of line.parts) if (x.at <= i) p = x;
    const k = i - p.at;
    return [p.row, p.map ? (p.map[k] ?? p.map[p.map.length - 1] ?? 0) : k];
  }
  // [줄, 칸]에 놓인 글자의 자리(없으면 -1)
  function indexAt(line, row, col) {
    const n = line.parts.findIndex((p) => p.row === row);
    if (n < 0) return -1;
    const p = line.parts[n];
    const end = n + 1 < line.parts.length ? line.parts[n + 1].at : line.text.length;
    const len = end - p.at;
    let k = col;
    if (p.map) {
      k = -1;
      for (let i = 0; i < len && p.map[i] <= col; i += 1) k = i;
    }
    return k >= 0 && k < len ? p.at + k : -1;
  }

  // 글자 그대로 찾는다. [{row, col, len}] (len은 칸 수, 접힌 줄을 넘으면 cols를 곱해 잇는다)
  function find(lines, query, { caseSensitive = false, cols = 80, max = 5000 } = {}) {
    const out = [];
    const fold = (s) => {
      const low = s.toLowerCase();
      return low.length === s.length ? low : s;   // 길이가 달라지는 글자가 있으면 자리가 어긋나므로 그대로 찾는다
    };
    const q = caseSensitive ? query : fold(query);
    if (!q) return out;
    for (const line of lines) {
      const text = caseSensitive ? line.text : fold(line.text);
      for (let i = text.indexOf(q); i >= 0; i = text.indexOf(q, i + q.length)) {
        out.push(span(line, i, i + q.length, cols));
        if (out.length >= max) return out;
      }
    }
    return out;
  }
  function span(line, from, to, cols) {
    const [row, col] = cellAt(line, from);
    const [r2, c2] = cellAt(line, to - 1);
    const wide = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe4f\uff00-\uff60\uffe0-\uffe6]/.test(line.text[to - 1]) ? 2 : 1;
    return { row, col, len: (r2 - row) * cols + c2 - col + wide };
  }

  // ---- 강조 ----
  const IP = String.raw`(?<![\d.])(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?![\d.])`;
  const HL_COLORS = ['red', 'yellow', 'green', 'cyan', 'magenta', 'blue'];
  // 'error=red, fail, {ip}=cyan' → [{re, color}]. 색을 적지 않으면 빨강. 모르는 색은 빨강으로 본다.
  function parseWords(text) {
    const out = [];
    for (const item of String(text).split(',').map((s) => s.trim()).filter(Boolean).slice(0, 50)) {
      const eq = item.lastIndexOf('=');
      const color = eq > 0 ? item.slice(eq + 1).trim().toLowerCase() : '';
      const known = HL_COLORS.includes(color);
      const word = (known ? item.slice(0, eq) : item).trim();
      if (!word) continue;
      const src = word === '{ip}' ? IP : word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      out.push({ re: new RegExp(src, 'gi'), color: known ? color : 'red' });
    }
    return out;
  }
  // 겹치면 먼저 적은 단어가 이긴다. [{from, to, color}]
  function highlights(text, words) {
    const out = [];
    for (const { re, color } of words) {
      for (const m of text.matchAll(re)) {
        const [from, to] = [m.index, m.index + m[0].length];
        if (!out.some((x) => from < x.to && x.from < to)) out.push({ from, to, color });
        if (out.length >= 200) return out;
      }
    }
    return out;
  }

  // ---- 주소 ----
  // 글의 i번째 글자가 든 http(s) 주소. 문장 부호와 짝이 없는 닫는 괄호는 뺀다.
  function urlAt(text, i) {
    // eslint-disable-next-line no-control-regex
    for (const m of text.matchAll(/https?:\/\/[^\s"'<>`\u0000-\u001f\u3000-\u303f]+/gi)) {
      let u = m[0];
      for (;;) {
        const c = u[u.length - 1];
        const open = { ')': '(', ']': '[', '}': '{' }[c];
        if (/[.,;:!?]/.test(c) || (open && u.split(c).length > u.split(open).length)) u = u.slice(0, -1);
        else break;
      }
      if (i >= m.index && i < m.index + u.length) return u;
    }
    return '';
  }

  // ---- 단축키 ----
  const KEYS = {
    find: 'Ctrl+Shift+F', newConn: 'Ctrl+Shift+N', closeTab: 'Ctrl+Shift+W', dupTab: 'Ctrl+Shift+D', reconnect: 'Ctrl+Shift+R',
    quick: 'Ctrl+Shift+K', snippets: 'Ctrl+Shift+S', split: 'Ctrl+Shift+E', nextPane: 'Ctrl+Shift+P',
  };
  // 앱이 이미 쓰는 조합(복사, 붙여넣기)
  const RESERVED = ['Ctrl+Shift+C', 'Ctrl+Shift+V'];
  // 누른 키의 이름. 한글 입력 상태에서도 자판 자리로 본다. 쓸 수 없는 조합이면 ''.
  function comboOf(e) {
    const c = e.code || '';
    const key = /^Key[A-Z]$/.test(c) ? c[3] : /^Digit\d$/.test(c) ? c[5] : /^F([1-9]|1[0-2])$/.test(c) ? c : '';
    const mods = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift'].filter(Boolean);
    if (!key || e.metaKey) return '';
    const fn = key[0] === 'F' && key.length > 1;
    if (fn ? !mods.length : !e.ctrlKey || mods.length < 2) return '';
    return [...mods, key].join('+');
  }
  // Ctrl+Alt+숫자는 탭 바꾸기에 쓴다
  const taken = (combo) => RESERVED.includes(combo) || /^Ctrl\+Alt\+[1-9]$/.test(combo);
  function shortcutFor(combo, saved) {
    if (!combo) return '';
    const all = { ...KEYS, ...saved };
    return Object.keys(KEYS).find((k) => all[k] === combo) || '';
  }

  // ---- 빠른 접속 ----
  // 'user@host:2222', 'ssh -p 2222 user@host', 'telnet host 23', '[::1]:22' → {protocol, username, host, port} 또는 null
  function parseQuick(text, user, port) {
    let words = String(text).trim().split(/\s+/);
    let protocol = 'ssh';
    let typed = false;
    if (/^(ssh|telnet)$/i.test(words[0])) { protocol = words[0].toLowerCase(); typed = true; words = words.slice(1); }
    const url = /^(ssh|telnet):\/\/(.+)$/i.exec(words[0] || '');
    if (url) { protocol = url[1].toLowerCase(); typed = true; words[0] = url[2].replace(/\/$/, ''); }
    let p = null;
    let name = null;
    const rest = [];
    for (let i = 0; i < words.length; i += 1) {
      if (words[i] === '-p') { p = words[i + 1]; i += 1; if (p === undefined) return null; }
      else if (words[i] === '-l') { name = words[i + 1]; i += 1; if (!name) return null; }
      else if (words[i].startsWith('-')) return null;   // 모르는 옵션은 짐작하지 않는다
      else if (words[i]) rest.push(words[i]);
    }
    if (protocol === 'telnet' && rest.length === 2 && p === null) p = rest.pop();
    if (rest.length !== 1) return null;
    const at = rest[0].lastIndexOf('@');
    if (at >= 0) { name = rest[0].slice(0, at); if (!name) return null; }
    let host = rest[0].slice(at + 1);
    const six = /^\[([0-9a-f:.%\w]+)\](?::(\d+))?$/i.exec(host);
    const plain = /^([^:]+):(\d+)$/.exec(host);
    if (six) { host = six[1]; p = six[2] ?? p; }
    else if (plain) { host = plain[1]; p = plain[2]; }
    if (!host || !/^[\w.:%-]+$/.test(host)) return null;
    const n = p === null ? (protocol === 'telnet' ? 23 : Number(port) || 22) : Number(p);
    if (!Number.isInteger(n) || n < 1 || n > 65535) return null;
    // sure: 검색어가 아니라 주소로 적은 것이 분명한가
    return { protocol, username: name ?? (protocol === 'telnet' ? '' : user || ''), host, port: n, sure: typed || at >= 0 };
  }

  // ---- 접속 목록 ----
  function matchConn(c, query) {
    const q = query.trim().toLowerCase();
    if (!q) return true;
    const text = [c.name, c.label, c.group, c.ui && c.ui.envLabel].filter(Boolean).join('\n').toLowerCase();
    return q.split(/\s+/).every((w) => text.includes(w));
  }
  // 보일 줄: {group, count, closed} 또는 {conn}. 폴더 없는 접속이 먼저, 폴더는 이름 순서. 찾는 중에는 접지 않는다.
  function connRows(conns, closed, query) {
    const hit = conns.filter((c) => matchConn(c, query));
    const rows = hit.filter((c) => !c.group).map((conn) => ({ conn }));
    const names = [...new Set(hit.map((c) => c.group).filter(Boolean))].sort((a, b) => a.localeCompare(b));
    for (const group of names) {
      const list = hit.filter((c) => c.group === group);
      const shut = !query.trim() && closed.includes(group);
      rows.push({ group, count: list.length, closed: shut });
      if (!shut) rows.push(...list.map((conn) => ({ conn })));
    }
    return rows;
  }

  // ---- 탭과 화면 분할 ----
  // 목록에서 하나를 다른 것의 앞(before) 또는 뒤로 옮긴다
  function moveTo(list, item, target, before) {
    if (item === target || !list.includes(item) || !list.includes(target)) return list;
    const out = list.filter((x) => x !== item);
    out.splice(out.indexOf(target) + (before ? 0 : 1), 0, item);
    return out;
  }
  const MAX_PANES = 4;
  // 칸의 자리(%). 2칸은 나란히 또는 위아래, 3칸은 마지막을 넓게, 4칸은 2×2
  function layout(n, rows) {
    const box = (left, top, width, height) => ({ left, top, width, height });
    if (n <= 1) return [box(0, 0, 100, 100)];
    if (n === 2) return rows ? [box(0, 0, 100, 50), box(0, 50, 100, 50)] : [box(0, 0, 50, 100), box(50, 0, 50, 100)];
    const top = [box(0, 0, 50, 50), box(50, 0, 50, 50)];
    return n === 3 ? [...top, box(0, 50, 100, 50)] : [...top, box(0, 50, 50, 50), box(50, 50, 50, 50)];
  }

  // ---- 동시 입력 ----
  // 사용자가 친 것이 아니라 터미널이 서버의 물음에 저절로 답한 것이거나 마우스 신호인가. 다른 칸에 보내면 안 된다.
  function notTyped(data) {
    // eslint-disable-next-line no-control-regex
    return /^(?:\x1b\[[?>=]?[\d;]*(?:[cntRy]|\$y)|\x1b\[[IO]|\x1b\[M[\s\S]{3}|\x1b\[<[\d;]+[Mm]|\x1b\][\s\S]*|\x1bP[\s\S]*)+$/.test(data);
  }
  // 화살표와 Home/End는 칸마다 모드가 다를 수 있어 받는 쪽에 맞춘다
  function cursorKey(data, app) {
    // eslint-disable-next-line no-control-regex
    const m = /^\x1b[[O]([A-DFH])$/.exec(data);
    return m ? `\x1b${app ? 'O' : '['}${m[1]}` : data;
  }

  return { joinRows, cellAt, indexAt, find, span, HL_COLORS, parseWords, highlights, urlAt, KEYS, comboOf, taken, shortcutFor,
    parseQuick, matchConn, connRows, moveTo, MAX_PANES, layout, notTyped, cursorKey };
})();
if (typeof module !== 'undefined') module.exports = NT_TERM;
