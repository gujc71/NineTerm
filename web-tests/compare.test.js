// 비교 창의 계산: 고르지 않은 줄은 한 글자도 바뀌지 않아야 한다.
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const C = require('../web/compare.js');

const side = (s) => {
  const parts = s.match(/[^\n]*\n|[^\n]+$/g) || [];
  return { lines: parts.map((x) => x.replace(/\r?\n$/, '')), eols: parts.map((x) => (/\r\n$/.test(x) ? 2 : /\n$/.test(x) ? 1 : 0)).join('') };
};
const doc = (l, r, ops) => ({ local: side(l), remote: side(r), rows: C.rowsFromOps(ops), applied: new Set() });

test('줄을 맞춰 짝짓는다', () => {
  assert.deepStrictEqual(C.rowsFromOps([[0, 1, 0, 1, 1], [1, 3, 1, 2, 0], [3, 3, 2, 3, 0], [3, 4, 3, 4, 1]]), [
    { t: '=', a: 0, b: 0 }, { t: '~', a: 1, b: 1 }, { t: '~', a: 2, b: 2 }, { t: '=', a: 3, b: 3 },
  ]);
  assert.deepStrictEqual(C.rowsFromOps([[0, 2, 0, 1, 0]]).map((r) => r.t), ['~', '-']);
  assert.deepStrictEqual(C.rowsFromOps([[0, 0, 0, 2, 0]]).map((r) => r.t), ['+', '+']);
});

test('고른 줄만 반영하고 서버의 줄바꿈을 지킨다', () => {
  const d = doc('a\nB\nn\nc', 'a\r\nb\r\nc\r\nold', [[0, 1, 0, 1, 1], [1, 3, 1, 2, 0], [3, 4, 2, 3, 1], [4, 4, 3, 4, 0]]);
  assert.deepStrictEqual(d.rows.map((r) => r.t), ['=', '~', '-', '=', '+']);
  const build = (...on) => C.buildText({ ...d, applied: new Set(on) });
  assert.strictEqual(build(), 'a\r\nb\r\nc\r\nold');
  assert.strictEqual(build(1), 'a\r\nB\r\nc\r\nold');
  assert.strictEqual(build(2), 'a\r\nb\r\nn\r\nc\r\nold');
  assert.strictEqual(build(4), 'a\r\nb\r\nc\r\n');
  assert.strictEqual(build(1, 2, 4), 'a\r\nB\r\nn\r\nc\r\n');
});

test('섞인 줄바꿈과 줄바꿈 없는 끝줄', () => {
  const mixed = doc('a\nb\nc\n', 'a\nb\r\nc', [[0, 3, 0, 3, 1]]);
  assert.strictEqual(C.buildText(mixed), 'a\nb\r\nc');
  const tail = doc('a\nb', 'a', [[0, 1, 0, 1, 1], [1, 2, 1, 1, 0]]);
  assert.strictEqual(C.buildText({ ...tail, applied: new Set([1]) }), 'a\nb');
  const empty = doc('a\r\nb\r\n', '', [[0, 2, 0, 0, 0]]);
  assert.strictEqual(C.buildText({ ...empty, applied: new Set([0, 1]) }), 'a\r\nb\r\n');
});

test('한 줄에서 다른 곳을 단어 단위로 여러 군데 찾는다', () => {
  const cut = (x, y) => C.inlineDiff(x, y).map((side, k) => side.map(([a, b]) => [x, y][k].slice(a, b)));
  assert.deepStrictEqual(cut('port=80;', 'port=8080;'), [['80'], ['8080']]);
  assert.deepStrictEqual(cut('host a port 1 ssl on', 'host b port 2 ssl on'), [['a', '1'], ['b', '2']]);
  assert.deepStrictEqual(cut('😀', '😁'), [['😀'], ['😁']]);
  assert.deepStrictEqual(cut('', 'x'), [[], ['x']]);
  assert.deepStrictEqual(cut('같음', '같음'), [[], []]);
  const long = 'a1 '.repeat(400);
  assert.deepStrictEqual(cut(`x ${long}`, `y ${'b2 '.repeat(400)}`).map((v) => v.length), [1, 1]);
});

test('바뀐 구간 안에서 비슷한 줄끼리 짝짓는다', () => {
  const [a, b] = [['listen 80;', 'root /var/www;'], ['# 새로 넣은 설명', 'listen 8080;', 'root /srv/www;']];
  const rows = C.rowsFromOps([[0, 2, 0, 3, 0]], a, b);
  assert.deepStrictEqual(rows, [{ t: '+', b: 0 }, { t: '~', a: 0, b: 1 }, { t: '~', a: 1, b: 2 }]);
  // 비슷한 줄이 없으면 차례대로
  assert.deepStrictEqual(C.rowsFromOps([[0, 2, 0, 1, 0]], ['aaaa', 'bbbb'], ['cccc']).map((r) => r.t), ['~', '-']);
  // 어떤 짝이든 양쪽 줄은 차례대로 한 번씩 나온다
  const words = ['alpha one', 'alpha two', 'beta one', '', '}', 'gamma three four', 'alpha one two'];
  for (let s = 1; s < 200; s += 1) {
    const pick = (k) => Array.from({ length: (s * k) % 7 }, (_, i) => words[(s * (i + k) * 7 + i) % words.length]);
    const [x, y] = [pick(3), pick(5)];
    const out = C.rowsFromOps([[0, x.length, 0, y.length, 0]], x, y);
    assert.deepStrictEqual(out.filter((r) => r.a !== undefined).map((r) => r.a), x.map((_, i) => i));
    assert.deepStrictEqual(out.filter((r) => r.b !== undefined).map((r) => r.b), y.map((_, i) => i));
  }
});

test('무시한 차이는 고를 수 없고 저장해도 서버 내용 그대로다', () => {
  const [l, r] = [side('a  b\nX\n\nz\n'), side('a b\r\nY\r\n\r\n\r\nz\r\n')];
  const rows = C.rowsFromOps([[0, 1, 0, 1, 1], [1, 2, 1, 2, 0], [2, 3, 2, 3, 1], [3, 3, 3, 4, 2], [3, 4, 4, 5, 1]], l.lines, r.lines);
  assert.deepStrictEqual(rows.map((x) => [x.t, !!x.ig]), [['=', true], ['~', false], ['=', false], ['+', true], ['=', false]]);
  assert.deepStrictEqual(C.blocks(rows), [[1, 1]]);
  assert.strictEqual(C.buildText({ local: l, remote: r, rows, applied: new Set([1]) }), 'a b\r\nX\r\n\r\n\r\nz\r\n');
  assert.deepStrictEqual(C.visibleRows(rows, true, 0), [{ gap: 1, at: 0 }, 1, { gap: 3, at: 2 }]);
});

test('사용자가 맞춘 줄은 나란히 둔다', () => {
  assert.deepStrictEqual(C.rowsFromOps([[0, 1, 0, 2, 0], [1, 2, 2, 3, 3]], ['q', 'w'], ['e', 'r', 't']),
    [{ t: '~', a: 0, b: 0 }, { t: '+', b: 1 }, { t: '~', a: 1, b: 2, pin: true }]);
  assert.deepStrictEqual(C.addSync([[1, 1], [5, 6]], 3, 4), [[1, 1], [3, 4], [5, 6]]);
  assert.deepStrictEqual(C.addSync([[1, 1]], 1, 3), [[1, 3]]);
  assert.strictEqual(C.addSync([[5, 6]], 3, 7), null);
});

test('옮긴 줄과 다른 줄 묶음', () => {
  const [a, b] = [['moved line', 'x', '}'], ['x', 'moved line', '}']];
  const rows = C.markMoved(C.rowsFromOps([[0, 1, 0, 0, 0], [1, 2, 0, 1, 1], [2, 2, 1, 2, 0], [2, 3, 2, 3, 1]], a, b), a, b);
  assert.deepStrictEqual([rows[0].ma, rows[2].mb], [1, 0]);
  assert.deepStrictEqual(C.blocks(rows), [[0, 0], [2, 2]]);
  const twice = [['same text', 'same text'], ['same text']];
  assert.ok(C.markMoved([{ t: '-', a: 0 }, { t: '-', a: 1 }, { t: '=', a: 0, b: 0 }, { t: '+', b: 0 }], ...twice).every((r) => r.ma === undefined));
});

test('겹치는 구간을 조각으로 나눈다', () => {
  assert.deepStrictEqual(C.pieces(6, [[0, 4, 'key'], [2, 6, 'ch'], [3, 3, 'none'], [5, 99, 'hit']]),
    [[0, 2, 'key'], [2, 4, 'key ch'], [4, 5, 'ch'], [5, 6, 'ch hit']]);
  assert.deepStrictEqual(C.pieces(0, []), []);
});

test('같은 줄은 앞뒤만 남기고 생략하며 고른 곳만 펼친다', () => {
  const rows = C.rowsFromOps([[0, 10, 0, 10, 1], [10, 11, 10, 11, 0], [11, 13, 11, 13, 1]]);
  assert.deepStrictEqual(C.visibleRows(rows, true, 2), [{ gap: 8, at: 0 }, 8, 9, 10, 11, 12]);
  assert.deepStrictEqual(C.visibleRows(rows, true, 2, [[6, 8]]), [{ gap: 6, at: 0 }, 6, 7, 8, 9, 10, 11, 12]);
  assert.strictEqual(C.visibleRows(rows, false).length, 13);
  assert.deepStrictEqual(C.visibleRows(C.rowsFromOps([[0, 4, 0, 4, 1]]), true), [{ gap: 4, at: 0 }]);
});

test('찾기는 양쪽을 보되 같은 줄은 한 번만 센다', () => {
  const [a, b] = [['Port 80 port', 'a.b'], ['Port 80 port', 'axb PORT']];
  const rows = C.rowsFromOps([[0, 1, 0, 1, 1], [1, 2, 1, 2, 0]], a, b);
  assert.deepStrictEqual(C.findAll(rows, a, b, 'port', false).map((h) => [h.i, h.side, h.from, h.to]), [[0, 'l', 0, 4], [0, 'l', 8, 12], [1, 'r', 4, 8]]);
  assert.strictEqual(C.findAll(rows, a, b, 'port', true).length, 1);
  assert.strictEqual(C.findAll(rows, a, b, 'a.b', true).length, 1, '정규식이 아니라 글자 그대로 찾는다');
  assert.strictEqual(C.findAll(rows, a, b, '', true).length, 0);
  assert.strictEqual(C.findAll(rows, a, b, 'o', false, 2).length, 2);
});

test('차이 위치 막대', () => {
  assert.deepStrictEqual(C.strip(['', '~', '~', '+'], 400), [{ kind: '~', at: 0.25, len: 0.5 }, { kind: '+', at: 0.75, len: 0.25 }]);
  assert.deepStrictEqual(C.strip(['', '', '+', '~'], 2), [{ kind: '~', at: 0.5, len: 0.5 }]);
  assert.deepStrictEqual(C.strip([]), []);
});

test('빠른 비교는 확실할 때만 판단한다', () => {
  assert.strictEqual(C.quick({ ls: 1, rs: 2 }), 'diff');
  assert.strictEqual(C.quick({ ls: 1, rs: 1, lt: 100, rt: 101 }), 'quick');
  assert.strictEqual(C.quick({ ls: 1, rs: 1, lt: 100, rt: 110 }), '');
  assert.strictEqual(C.quick({ ls: 1, rs: 1, lt: 100, rt: null }), '');
  assert.strictEqual(C.quick({ ls: 1, rs: 2, stale: true }), '');
  assert.deepStrictEqual([C.newer({ lt: 10, rt: 5 }), C.newer({ lt: 5, rt: 10 }), C.newer({ lt: 5, rt: 6 }), C.newer({ lt: 5 })], ['local', 'remote', '', '']);
});

test('파일 목록: 거르기, 정렬, 폴더 접기', () => {
  const rows = [['b/x', 'diff', 1], ['a', 'same', 9], ['b/c/y', 'local', 5], ['z', 'ignored', 2], ['q', 'error', 3]]
    .map(([name, status, size]) => ({ name, status, size, lt: size, rt: 0 }));
  const show = (o) => C.listItems(rows, { show: 'changed', text: '', sort: 'name', tree: false, closed: new Set(), ...o }).map((x) => (x.dir ? `${x.dir}/${x.count}${x.closed ? '-' : ''}` : rows[x.i].name));
  assert.deepStrictEqual(show({}), ['b/c/y', 'b/x', 'q']);
  assert.deepStrictEqual(show({ show: 'same' }), ['a', 'z']);
  assert.deepStrictEqual(show({ show: 'all', sort: 'size' }), ['a', 'b/c/y', 'q', 'z', 'b/x']);
  assert.deepStrictEqual(show({ tree: true }), ['b/2', 'b/c/1', 'b/c/y', 'b/x', 'q']);
  assert.deepStrictEqual(show({ tree: true, closed: new Set(['b']) }), ['b/2-', 'q']);
  assert.deepStrictEqual(show({ tree: true, closed: new Set(['b']), text: 'Y' }), ['b/1', 'b/c/1', 'b/c/y']);
});

test('줄바꿈 이름과 글자 칸', () => {
  assert.deepStrictEqual(['11', '22', '120', '0', ''].map(C.eolName), ['LF', 'CRLF', 'LF+CRLF', '', '']);
  assert.deepStrictEqual(['ab', '가a', '\tb', 'a\tb'].map(C.columns), [2, 3, 9, 9]);
});

test('반대쪽에 둘 폴더와 새로 만들 폴더', () => {
  const dirs = new Map([['', '/s'], ['a', '/s/a']]);
  assert.deepStrictEqual(C.targetDir(dirs, 'x'), { base: '/s', make: [] });
  assert.deepStrictEqual(C.targetDir(dirs, 'a/x'), { base: '/s/a', make: [] });
  assert.deepStrictEqual(C.targetDir(dirs, 'a/b/c/x'), { base: '/s/a', make: ['a/b', 'a/b/c'] });
});

test('폴더 이름이 달라도 안의 상대 경로로 짝짓고, 확인하지 못한 곳은 한쪽에만 있다고 하지 않는다', () => {
  const f = (path, rel, kind = 'file') => ({ path, rel, kind, size: 1 });
  const local = { dirs: [{ path: 'C:\\c', rel: 'c' }], bad: 0, unread: [],
    files: [f('C:\\c\\a', 'c/a'), f('C:\\c\\d\\x', 'c/d/x'), f('C:\\c\\ln', 'c/ln'), f('C:\\c\\only', 'c/only')] };
  const remote = { dirs: [{ path: '/s', rel: 's' }, { path: '/s/d', rel: 's\\d' }], bad: 1, unread: ['/s/d'],
    files: [f('/s/a', 's\\a'), f('/s/ln', 's\\ln', 'link'), f('/s/z', 's\\z')] };
  const { rows, skipped } = C.pairTrees(local, remote);
  assert.deepStrictEqual(rows.map((r) => [r.name, r.local, r.remote, r.blocked]), [
    ['a', 'C:\\c\\a', '/s/a', false], ['d/x', 'C:\\c\\d\\x', null, true], ['ln', 'C:\\c\\ln', null, true],
    ['only', 'C:\\c\\only', null, false], ['z', null, '/s/z', false],
  ]);
  assert.strictEqual(skipped, 2);
});
