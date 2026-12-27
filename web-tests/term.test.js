// 터미널 화면의 순수 계산 확인: node --test web-tests/term.test.js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const N = require('../web/term.js');

const row = (text, wrapped = false, map = null) => ({ text, wrapped, map });

test('찾기: 대소문자, 접힌 줄, 두 칸 글자의 자리', () => {
  const lines = N.joinRows([row('Error one'), row('xxxxer', false), row('ror end', true), row('가나 error', false, [0, 2, 4, 5, 6, 7, 8, 9])], 100);
  assert.equal(lines.length, 3);
  const hits = N.find(lines, 'error', { cols: 6 });
  assert.deepEqual(hits, [{ row: 100, col: 0, len: 5 }, { row: 101, col: 4, len: 5 }, { row: 103, col: 5, len: 5 }]);
  assert.equal(N.find(lines, 'error', { caseSensitive: true }).length, 2);
  assert.deepEqual(N.find(lines, '가나'), [{ row: 103, col: 0, len: 4 }]);
  assert.deepEqual(N.find(lines, ''), []);
  assert.equal(N.find(N.joinRows([row('aaaa')]), 'a', { max: 2 }).length, 2);
});

test('칸과 글자 자리를 서로 바꾼다', () => {
  const [line] = N.joinRows([row('가a나', false, [0, 2, 3]), row('bc', true)], 5);
  assert.deepEqual([0, 1, 2, 3, 4].map((i) => N.cellAt(line, i)), [[5, 0], [5, 2], [5, 3], [6, 0], [6, 1]]);
  assert.deepEqual([[5, 0], [5, 1], [5, 2], [5, 4], [6, 1], [6, 9], [7, 0]].map(([r, c]) => N.indexAt(line, r, c)), [0, 0, 1, 2, 4, -1, -1]);
});

test('강조: 색, IP, 겹침, 정규식 글자는 글자 그대로', () => {
  const w = N.parseWords('error, fail=yellow, {ip}=cyan, a.b=green, x=pink, ,');
  assert.deepEqual(w.map((x) => x.color), ['red', 'yellow', 'cyan', 'green', 'red']);
  const hit = (t) => N.highlights(t, w).map((x) => [t.slice(x.from, x.to), x.color]);
  assert.deepEqual(hit('ERROR Fail 10.0.0.1 a.b acb'), [['ERROR', 'red'], ['Fail', 'yellow'], ['10.0.0.1', 'cyan'], ['a.b', 'green']]);
  assert.deepEqual(hit('1.2.3.4.5 999.1.1.1'), []);
  assert.equal(N.highlights('errorfail', N.parseWords('error, rorf')).length, 1);
});

test('주소: 문장 부호와 짝 없는 괄호를 뺀다', () => {
  const t = '(참고 https://a.io/x(1)?q=2). 끝';
  assert.equal(N.urlAt(t, t.indexOf('a.io')), 'https://a.io/x(1)?q=2');
  assert.equal(N.urlAt(t, 1), '');
  assert.equal(N.urlAt(t, t.length - 1), '');
  assert.equal(N.urlAt('javascript:alert(1)', 3), '');
});

test('단축키: 이름은 코어와 같고 터미널에서 쓰는 키는 가리지 않는다', () => {
  const src = fs.readFileSync(path.join(__dirname, '../core/src/store/prefs.rs'), 'utf8').split('SHORTCUTS:')[1].split('];')[0];
  assert.deepEqual([...src.matchAll(/"(\w+)"/g)].map((m) => m[1]), Object.keys(N.KEYS));
  const e = (code, mods) => ({ code, ctrlKey: mods.includes('c'), altKey: mods.includes('a'), shiftKey: mods.includes('s') });
  assert.equal(N.comboOf(e('KeyF', 'cs')), 'Ctrl+Shift+F');
  assert.equal(N.comboOf(e('F5', 'c')), 'Ctrl+F5');
  for (const x of [e('KeyC', 'c'), e('KeyB', 'a'), e('KeyB', 'as'), e('F5', ''), e('Enter', 'cs'), e('KeyA', '')]) assert.equal(N.comboOf(x), '');
  assert.equal(N.shortcutFor('Ctrl+Shift+F', {}), 'find');
  assert.equal(N.shortcutFor('Ctrl+Shift+F', { find: 'Ctrl+F5' }), '');
  assert.equal(N.shortcutFor('Ctrl+F5', { find: 'Ctrl+F5' }), 'find');
  assert.equal(N.shortcutFor('', { find: '' }), '');
  assert.ok(N.taken('Ctrl+Shift+C') && N.taken('Ctrl+Alt+3') && !N.taken('Ctrl+Alt+0'));
  assert.equal(new Set(Object.values(N.KEYS)).size, Object.keys(N.KEYS).length);
  assert.ok(Object.values(N.KEYS).every((k) => !N.taken(k)));
});

test('빠른 접속 주소를 읽는다', () => {
  const q = (t) => { const r = N.parseQuick(t, 'me', 2200); return r && [r.protocol, r.username, r.host, r.port, r.sure]; };
  assert.deepEqual(q('root@web-01:2222'), ['ssh', 'root', 'web-01', 2222, true]);
  assert.deepEqual(q('web-01'), ['ssh', 'me', 'web-01', 2200, false]);
  assert.deepEqual(q('ssh -p 22 -l kim 10.0.0.1'), ['ssh', 'kim', '10.0.0.1', 22, true]);
  assert.deepEqual(q('telnet sw-01 2323'), ['telnet', '', 'sw-01', 2323, true]);
  assert.deepEqual(q('telnet://sw-01'), ['telnet', '', 'sw-01', 23, true]);
  assert.deepEqual(q('a@[fe80::1]:22'), ['ssh', 'a', 'fe80::1', 22, true]);
  assert.deepEqual(q('a@fe80::1'), ['ssh', 'a', 'fe80::1', 2200, true]);
  assert.deepEqual(q('user@corp@host'), ['ssh', 'user@corp', 'host', 2200, true]);
  for (const bad of ['', '@host', 'a@', 'host:0', 'host:70000', 'ssh', 'ssh -o X=1 host', 'ssh host ls', 'ho$t', 'ssh -p']) assert.equal(q(bad), null, bad);
});

test('접속 목록: 폴더로 묶고, 찾을 때는 펼친다', () => {
  const c = (name, group, label = '') => ({ name, group, label });
  const list = [c('web', 'prod', 'u@10.0.0.1'), c('solo', ''), c('db', 'dev'), c('app', 'prod')];
  const show = (closed, q) => N.connRows(list, closed, q).map((r) => (r.conn ? r.conn.name : `[${r.group} ${r.count}${r.closed ? ' 접힘' : ''}]`));
  assert.deepEqual(show(['prod'], ''), ['solo', '[dev 1]', 'db', '[prod 2 접힘]']);
  assert.deepEqual(show(['prod'], 'PROD 10.0'), ['[prod 1]', 'web']);
  assert.deepEqual(show([], '없음'), []);
});

test('탭 옮기기와 분할 자리', () => {
  assert.deepEqual(N.moveTo([1, 2, 3, 4], 4, 2, true), [1, 4, 2, 3]);
  assert.deepEqual(N.moveTo([1, 2, 3, 4], 1, 3, false), [2, 3, 1, 4]);
  assert.deepEqual(N.moveTo([1, 2], 9, 1, true), [1, 2]);
  for (const rows of [false, true]) for (const n of [1, 2, 3, 4]) {
    const l = N.layout(n, rows);
    assert.equal(l.length, n);
    assert.equal(l.reduce((a, b) => a + b.width * b.height, 0), 10000);
  }
});

test('동시 입력: 터미널의 자동 응답과 마우스는 다른 칸에 보내지 않는다', () => {
  for (const s of ['\x1b[?1;2c', '\x1b[>0;276;0c', '\x1b[0n', '\x1b[12;40R', '\x1b[I', '\x1b[O', '\x1b[<0;1;1M', '\x1b[M !!', '\x1b]11;rgb:0/0/0\x1b\\',
    '\x1bP1$r0m\x1b\\', '\x1b[?2004;1$y', '\x1b[?1;2c\x1b[1;1R']) assert.ok(N.notTyped(s), JSON.stringify(s));
  for (const s of ['ls\r', '\r', '\x1b', '\x1b[A', '\x1bOA', '\x1b[3~', '\x03', '가', '\x1bb', 'Rc']) assert.ok(!N.notTyped(s), JSON.stringify(s));
  assert.equal(N.cursorKey('\x1b[A', true), '\x1bOA');
  assert.equal(N.cursorKey('\x1bOH', false), '\x1b[H');
  assert.equal(N.cursorKey('A', true), 'A');
});
