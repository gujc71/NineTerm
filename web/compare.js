// 비교 창의 순수 계산: 폴더 짝짓기, 줄 맞추기, 고른 줄을 반영한 내용 만들기. app.js보다 먼저 불러온다.
// 왼쪽(내 PC)은 기준이라 바꾸지 않고, 오른쪽(서버)만 사용자가 고른 줄로 바꾼다. 저절로 합치지 않는다.
'use strict';

const NT_COMPARE = (() => {
  // 고른 폴더부터의 상대 경로(폴더 자신은 '')
  const key = (rel) => rel.split(/[\\/]/).slice(1).join('/');

  // 두 폴더 안의 파일을 고른 폴더부터의 상대 경로로 짝짓는다(user_tree 결과).
  // 한쪽이 링크이거나 읽지 못한 폴더 안이면 '한쪽에만 있음'이라고 할 수 없으므로 blocked로 둔다.
  function pairTrees(local, remote) {
    const side = (t) => {
      const files = new Map();
      const blocked = [];
      let skipped = t.bad || 0;
      const unread = new Set(t.unread);
      for (const d of t.dirs) if (unread.has(d.path)) blocked.push(key(d.rel));
      for (const f of t.files) {
        const k = key(f.rel);
        if (f.kind !== 'file') { blocked.push(k); skipped += 1; }
        else if (files.has(k)) skipped += 1;   // Windows에서 쓸 수 없는 글자를 바꾸다 이름이 겹친 것
        else files.set(k, f);
      }
      return { files, skipped, hides: (k) => blocked.some((b) => b === '' || k === b || k.startsWith(`${b}/`)) };
    };
    const [a, b] = [side(local), side(remote)];
    const rows = [...new Set([...a.files.keys(), ...b.files.keys()])].sort().map((name) => {
      const [l, r] = [a.files.get(name), b.files.get(name)];
      return {
        name, local: l ? l.path : null, remote: r ? r.path : null, l: l || null, r: r || null,
        blocked: (!l && a.hides(name)) || (!r && b.hides(name)),
      };
    });
    return { rows, skipped: a.skipped + b.skipped };
  }

  // 한쪽에만 있는 파일을 반대쪽에 둘 폴더. dirs: 그쪽에 있는 폴더(상대 경로 → 실제 경로, ''은 맨 위).
  // {base: 이미 있는 가장 가까운 폴더, make: 그 아래에 차례로 만들 폴더의 상대 경로}
  function targetDir(dirs, name) {
    const parts = name.split('/').slice(0, -1);
    let k = parts.length;
    while (k > 0 && !dirs.has(parts.slice(0, k).join('/'))) k -= 1;
    return { base: dirs.get(parts.slice(0, k).join('/')), make: parts.slice(k).map((_, j) => parts.slice(0, k + j + 1).join('/')) };
  }

  // 바꿀 수 있는 다른 줄인지. ig: 사용자가 무시하기로 한 차이(≈로 보이고 저장해도 서버 내용 그대로)
  const isDiff = (r) => r.t !== '=' && !r.ig;

  // 두 줄이 얼마나 비슷한가(0~1): 이웃한 두 글자 묶음이 겹치는 정도
  const SIM_CHARS = 300;
  function grams(s) {
    const t = s.trim().slice(0, SIM_CHARS);
    const m = new Map();
    for (let i = 0; i + 1 < t.length; i += 1) { const g = t.slice(i, i + 2); m.set(g, (m.get(g) || 0) + 1); }
    return { t, n: Math.max(0, t.length - 1), m };
  }
  function similar(x, y) {
    if (x.t === y.t) return 1;
    if (!x.n || !y.n || (2 * Math.min(x.n, y.n)) / (x.n + y.n) <= 0.5) return 0;
    let hit = 0;
    for (const [g, k] of x.m) hit += Math.min(k, y.m.get(g) || 0);
    return (2 * hit) / (x.n + y.n);
  }
  // 바뀐 구간 안에서 비슷한 줄끼리 짝짓는다: [[앞쪽 번호, 뒤쪽 번호], ...] 차례대로
  function matchLines(del, ins) {
    const [n, m] = [del.length, ins.length];
    const [x, y] = [del.map(grams), ins.map(grams)];
    const w = m + 1;
    const best = new Float64Array((n + 1) * w);
    const sim = new Float64Array(n * m);
    for (let i = n - 1; i >= 0; i -= 1) {
      for (let j = m - 1; j >= 0; j -= 1) {
        const s = similar(x[i], y[j]);
        sim[i * m + j] = s > 0.5 ? s : 0;
        best[i * w + j] = Math.max(best[(i + 1) * w + j], best[i * w + j + 1], s > 0.5 ? s + best[(i + 1) * w + j + 1] : 0);
      }
    }
    const out = [];
    for (let i = 0, j = 0; i < n && j < m;) {
      const s = sim[i * m + j];
      if (s && best[i * w + j] === s + best[(i + 1) * w + j + 1]) { out.push([i, j]); i += 1; j += 1; }
      else if (best[(i + 1) * w + j] >= best[i * w + j + 1]) i += 1;
      else j += 1;
    }
    return out;
  }

  // 코어가 준 구간을 화면 줄로 바꾼다. t: '=' 같음, '~' 값이 다름, '-' 내 PC에만, '+' 서버에만
  // 구간의 종류: 0 다름, 1 같음, 2 무시할 빈 줄, 3 사용자가 맞춘 줄(pin)
  // 줄의 글(local, remote)을 주면 비슷한 줄끼리 짝짓고, 무시한 차이가 있는 줄에 ig를 붙인다.
  function rowsFromOps(ops, local, remote) {
    const rows = [];
    let [del, ins] = [[], []];
    let budget = 400000;   // 줄 짝짓기에 쓸 계산량. 넘으면 차례대로 짝짓는다
    const flush = () => {
      const cost = del.length * ins.length;
      let pairs = [];
      if (local && cost > 1 && cost <= Math.min(budget, 90000)) {
        budget -= cost;
        pairs = matchLines(del.map((i) => local[i]), ins.map((i) => remote[i]));
      }
      let [x, y] = [0, 0];
      for (const [p, q] of [...pairs, [del.length, ins.length]]) {
        for (; x < p && y < q; x += 1, y += 1) rows.push({ t: '~', a: del[x], b: ins[y] });
        for (; x < p; x += 1) rows.push({ t: '-', a: del[x] });
        for (; y < q; y += 1) rows.push({ t: '+', b: ins[y] });
        if (p < del.length) { rows.push({ t: '~', a: del[p], b: ins[q] }); [x, y] = [p + 1, q + 1]; }
      }
      [del, ins] = [[], []];
    };
    for (const [a0, a1, b0, b1, kind] of ops) {
      if (!kind) {
        for (let x = a0; x < a1; x += 1) del.push(x);
        for (let x = b0; x < b1; x += 1) ins.push(x);
        continue;
      }
      flush();
      if (kind === 1) {
        for (let x = 0; x < a1 - a0; x += 1) {
          const r = { t: '=', a: a0 + x, b: b0 + x };
          if (local && local[r.a] !== remote[r.b]) r.ig = true;
          rows.push(r);
        }
      } else if (kind === 3) rows.push({ t: '~', a: a0, b: b0, pin: true });
      else {
        for (let x = a0; x < a1; x += 1) rows.push({ t: '-', a: x, ig: true });
        for (let x = b0; x < b1; x += 1) rows.push({ t: '+', b: x, ig: true });
      }
    }
    flush();
    return rows;
  }

  // 이어진 다른 줄의 묶음: [[첫 줄, 끝 줄], ...]
  function blocks(rows) {
    const out = [];
    rows.forEach((r, i) => {
      if (!isDiff(r)) return;
      const last = out[out.length - 1];
      if (last && last[1] === i - 1) last[1] = i; else out.push([i, i]);
    });
    return out;
  }

  // 자리만 옮긴 줄에 상대 줄 번호를 붙인다(ma: 내 PC 줄이 옮겨 간 서버 줄, mb: 서버 줄이 있던 내 PC 줄).
  // 양쪽의 바뀐 줄 가운데 하나씩만 있는 글만 본다. 괄호 하나 같은 짧은 줄은 우연히 같을 수 있어 뺀다.
  function markMoved(rows, local, remote) {
    const seen = new Map();
    const add = (text, side, r, line) => {
      const k = text.trim();
      if (k.length < 4) return;
      const e = seen.get(k) || { a: [], b: [] };
      e[side].push([r, line]);
      seen.set(k, e);
    };
    for (const r of rows) {
      if (!isDiff(r)) continue;
      if (r.a !== undefined) add(local[r.a], 'a', r, r.a);
      if (r.b !== undefined) add(remote[r.b], 'b', r, r.b);
    }
    for (const { a, b } of seen.values()) {
      if (a.length !== 1 || b.length !== 1 || a[0][0] === b[0][0]) continue;
      a[0][0].ma = b[0][1];
      b[0][0].mb = a[0][1];
    }
    return rows;
  }

  // 값이 다른 두 줄에서 실제로 다른 구간: [[[시작, 끝], ...], [[시작, 끝], ...]]. 단어 단위로 여러 곳을 찾는다.
  const WORDS = /[\p{L}\p{M}\p{N}_]+|\s+|[^\p{L}\p{M}\p{N}_\s]/gu;
  function inlineDiff(x, y) {
    const [a, b] = [x.match(WORDS) || [], y.match(WORDS) || []];
    let p = 0;
    while (p < a.length && p < b.length && a[p] === b[p]) p += 1;
    let [n, m] = [a.length, b.length];
    while (n > p && m > p && a[n - 1] === b[m - 1]) { n -= 1; m -= 1; }
    const keep = [new Set(), new Set()];
    const [h, w] = [n - p, m - p];
    if (h && w && h * w <= 40000) {
      const len = new Uint16Array((h + 1) * (w + 1));
      for (let i = h - 1; i >= 0; i -= 1) {
        for (let j = w - 1; j >= 0; j -= 1) {
          len[i * (w + 1) + j] = a[p + i] === b[p + j] ? len[(i + 1) * (w + 1) + j + 1] + 1
            : Math.max(len[(i + 1) * (w + 1) + j], len[i * (w + 1) + j + 1]);
        }
      }
      for (let i = 0, j = 0; i < h && j < w;) {
        if (a[p + i] === b[p + j]) { keep[0].add(p + i); keep[1].add(p + j); i += 1; j += 1; }
        else if (len[(i + 1) * (w + 1) + j] >= len[i * (w + 1) + j + 1]) i += 1;
        else j += 1;
      }
    }
    return [[a, n], [b, m]].map(([t, end], side) => {
      const out = [];
      let at = 0;
      t.forEach((s, i) => {
        if (i >= p && i < end && !keep[side].has(i)) {
          const last = out[out.length - 1];
          if (last && last[1] === at) last[1] += s.length; else out.push([at, at + s.length]);
        }
        at += s.length;
      });
      return out;
    });
  }

  // 겹칠 수 있는 구간들([시작, 끝, 이름])을 겹치지 않는 조각으로 나눈다: [[시작, 끝, '이름 이름'], ...]
  function pieces(len, ranges) {
    const cuts = new Set([0, len]);
    const [open, close] = [new Map(), new Map()];
    for (const r of ranges) {
      const [from, to] = [Math.max(0, r[0]), Math.min(len, r[1])];
      if (from >= to) continue;
      cuts.add(from).add(to);
      open.set(from, [...(open.get(from) || []), r]);
      close.set(to, [...(close.get(to) || []), r]);
    }
    const at = [...cuts].sort((a, b) => a - b);
    const on = new Set();
    const out = [];
    for (let i = 0; i + 1 < at.length; i += 1) {
      for (const r of close.get(at[i]) || []) on.delete(r);
      for (const r of open.get(at[i]) || []) on.add(r);
      out.push([at[i], at[i + 1], [...on].map((r) => r[2]).join(' ')]);
    }
    return out;
  }

  // 보일 줄 번호와 생략한 줄 {gap: 줄 수, at: 첫 줄}. only이면 다른 줄과 그 앞뒤 ctx줄, 사용자가 펼친 줄(open)만.
  function visibleRows(rows, only, ctx = 3, open = null) {
    const keep = new Uint8Array(rows.length).fill(only ? 0 : 1);
    if (only) {
      rows.forEach((r, i) => {
        if (isDiff(r)) keep.fill(1, Math.max(0, i - ctx), i + ctx + 1);
      });
      if (open) for (const [from, to] of open) keep.fill(1, from, to);
    }
    const out = [];
    let gap = 0;
    rows.forEach((_, i) => {
      if (!keep[i]) { gap += 1; return; }
      if (gap) out.push({ gap, at: i - gap });
      gap = 0;
      out.push(i);
    });
    if (gap) out.push({ gap, at: rows.length - gap });
    return out;
  }

  // 찾기: [{i: 줄, side: 'l'|'r', from, to}]. 양쪽이 같은 줄은 한 번만 센다.
  function findAll(rows, local, remote, text, matchCase, max = 10000) {
    const out = [];
    if (!text) return out;
    const re = new RegExp(text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), matchCase ? 'gu' : 'giu');
    for (let i = 0; i < rows.length; i += 1) {
      const r = rows[i];
      const both = r.t === '=' && !r.ig;
      for (const [side, line] of [['l', r.a === undefined ? null : local[r.a]], ['r', r.b === undefined || both ? null : remote[r.b]]]) {
        if (line === null) continue;
        for (const m of line.matchAll(re)) {
          out.push({ i, side, from: m.index, to: m.index + m[0].length });
          if (out.length >= max) return out;
        }
      }
    }
    return out;
  }

  // 차이 위치 막대: 보이는 줄을 많아야 n칸으로 나눠 다른 곳만 [{at, len, kind}](0~1 비율)로 돌려준다
  function strip(kinds, n = 400) {
    const cells = Math.min(n, kinds.length);
    const rank = { on: 4, '~': 3, '-': 2, '+': 1 };
    const cell = new Array(cells).fill('');
    kinds.forEach((k, i) => {
      const c = Math.floor((i * cells) / kinds.length);
      if ((rank[k] || 0) > (rank[cell[c]] || 0)) cell[c] = k;
    });
    const out = [];
    cell.forEach((k, i) => {
      const last = out[out.length - 1];
      if (!k) return;
      if (last && last.kind === k && last.end === i) last.end = i + 1; else out.push({ kind: k, from: i, end: i + 1 });
    });
    return out.map((x) => ({ kind: x.kind, at: x.from / cells, len: (x.end - x.from) / cells }));
  }

  // 줄 맞춤 지점 하나를 더한다. 같은 줄의 예전 지점은 바꾸고, 다른 지점과 엇갈리면 null
  function addSync(list, a, b) {
    const out = [...list.filter((p) => p[0] !== a && p[1] !== b), [a, b]].sort((x, y) => x[0] - y[0]);
    return out.every((p, i) => !i || p[1] > out[i - 1][1]) ? out : null;
  }

  // ---- 파일 목록 ----
  // 내용을 받지 않고 판단한다: 크기가 다르면 다름, 크기와 수정 시각(2초 이내)이 같으면 같은 것으로 본다. 모르면 ''
  function quick(row) {
    if (row.stale || typeof row.ls !== 'number' || typeof row.rs !== 'number') return '';
    if (row.ls !== row.rs) return 'diff';
    return row.lt && row.rt && Math.abs(row.lt - row.rt) <= 2 ? 'quick' : '';
  }
  // 수정 시각이 더 늦은 쪽. 모르거나 같으면 ''
  const newer = (row) => (!row.lt || !row.rt || Math.abs(row.lt - row.rt) <= 2 ? '' : row.lt > row.rt ? 'local' : 'remote');

  const SHOW = {
    all: () => true,
    changed: (s) => !['same', 'format', 'ignored', 'quick', 'wait', 'gone'].includes(s),
    diff: (s) => s === 'diff', local: (s) => s === 'local', remote: (s) => s === 'remote',
    same: (s) => ['same', 'format', 'ignored', 'quick'].includes(s),
    other: (s) => s === 'error' || s === 'skip',
  };
  const ORDER = ['diff', 'local', 'remote', 'error', 'skip', 'ignored', 'format', 'quick', 'same', 'gone', 'wait'];
  // 보일 목록: 파일 {i, depth}, 폴더 {dir, depth, count, closed}
  function listItems(rows, { show, text, sort, tree, closed }) {
    const want = (text || '').trim().toLowerCase();
    const ok = SHOW[show] || SHOW.changed;
    const picked = [];
    rows.forEach((r, i) => { if (ok(r.status) && (!want || r.name.toLowerCase().includes(want))) picked.push(i); });
    const time = (r) => Math.max(r.lt || 0, r.rt || 0);
    const by = { status: (a, b) => ORDER.indexOf(a.status) - ORDER.indexOf(b.status), size: (a, b) => b.size - a.size, time: (a, b) => time(b) - time(a) }[sort];
    const cmp = (x, y) => (by ? by(rows[x], rows[y]) : 0) || (rows[x].name < rows[y].name ? -1 : rows[x].name > rows[y].name ? 1 : x - y);
    if (!tree) return picked.sort(cmp).map((i) => ({ i, depth: 0 }));
    const top = { dirs: new Map(), files: [], count: 0 };
    for (const i of picked) {
      let at = top;
      for (const p of rows[i].name.split('/').slice(0, -1)) {
        if (!at.dirs.has(p)) at.dirs.set(p, { dirs: new Map(), files: [], count: 0 });
        at = at.dirs.get(p);
        at.count += 1;
      }
      at.files.push(i);
    }
    const out = [];
    const walk = (node, path, depth) => {
      for (const [name, d] of [...node.dirs].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
        const dir = path ? `${path}/${name}` : name;
        const shut = !want && !!closed && closed.has(dir);   // 찾는 중에는 펼친다
        out.push({ dir, name, depth, count: d.count, closed: shut });
        if (!shut) walk(d, dir, depth + 1);
      }
      for (const i of node.files.sort(cmp)) out.push({ i, depth });
    };
    walk(top, '', 0);
    return out;
  }

  // 줄바꿈의 종류: 'LF', 'CRLF', 'LF+CRLF', 줄바꿈이 없으면 ''
  const eolName = (eols) => [eols.includes('1') && 'LF', eols.includes('2') && 'CRLF'].filter(Boolean).join('+');
  // 화면에서 차지하는 너비(글자 칸). 탭은 8칸, 한글과 한자는 2칸
  function columns(s) {
    let n = 0;
    for (const ch of s) n += ch === '\t' ? 8 - (n % 8) : /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff00-\uff60\uffe0-\uffe6\u{1f300}-\u{1faff}\u{20000}-\u{3fffd}]/u.test(ch) ? 2 : 1;
    return n;
  }

  // 고른 줄(applied)을 반영한 서버 파일의 내용. 고르지 않은 줄은 줄바꿈까지 그대로 둔다.
  // local, remote: {lines, eols}. eols는 줄마다 0(없음), 1(LF), 2(CRLF)
  const EOL = { 0: '', 1: '\n', 2: '\r\n' };
  function buildText({ local, remote, rows, applied }) {
    const crlf = remote.eols.split('2').length * 2 > remote.eols.length + 1;
    const base = /[12]/.test(remote.eols) ? (crlf ? '\r\n' : '\n') : (local.eols.includes('2') ? '\r\n' : '\n');
    const out = [];
    rows.forEach((r, i) => {
      const on = applied.has(i);
      if (r.t === '-') { if (on) out.push([local.lines[r.a], local.eols[r.a] === '0' ? '' : base]); }
      else if (r.t !== '+' || !on) out.push([on && r.t === '~' ? local.lines[r.a] : remote.lines[r.b], EOL[remote.eols[r.b]]]);
    });
    return out.map(([text, eol], i) => text + (eol || (i < out.length - 1 ? base : ''))).join('');
  }

  return { key, pairTrees, targetDir, isDiff, rowsFromOps, blocks, markMoved, inlineDiff, pieces, visibleRows, findAll, strip, addSync,
    quick, newer, listItems, eolName, columns, buildText };
})();
if (typeof module !== 'undefined') module.exports = NT_COMPARE;
