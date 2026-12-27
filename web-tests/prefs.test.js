// 화면 설정의 순수 계산 확인: node --test web-tests/prefs.test.js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const P = require('../web/prefs.js');

const read = (f) => fs.readFileSync(path.join(__dirname, '..', f), 'utf8');

test('기본값의 이름은 코어가 허용하는 이름과 같다', () => {
  const src = read('core/src/store/prefs.rs').split('pub const PREFS')[1].split('];')[0];
  const core = [...src.matchAll(/^\s*\("(\w+)", "ui\./gm)].map((m) => m[1]);
  assert.deepEqual(core.filter((n) => !(n in P.DEFAULTS)).sort(), ['aiWidth', 'autoNoticeOff']);
  assert.deepEqual(Object.keys(P.DEFAULTS).filter((n) => !core.includes(n)), []);
});

test('색 이름은 코어와 같고 내장 구성표의 색이 모두 올바르다', () => {
  const src = read('core/src/store/prefs.rs').split('const COLORS')[1].split('];')[0];
  assert.deepEqual([...src.matchAll(/"(\w+)"/g)].map((m) => m[1]), P.COLOR_KEYS);
  for (const s of P.SCHEMES) for (const k of P.COLOR_KEYS) assert.match(s.colors[k], /^#[0-9a-f]{6}$/, `${s.id} ${k}`);
});

test('설정 창의 칸은 모두 있는 설정이다', () => {
  const names = [...read('web/index.html').matchAll(/data-pref="(\w+)"/g)].map((m) => m[1]);
  assert.ok(names.length > 25);
  assert.equal(new Set(names).size, names.length);
  for (const n of names) assert.ok(n in P.DEFAULTS, n);
});

test('배율을 바꿔도 터미널 글자는 정한 크기로 보인다', () => {
  for (const zoom of [90, 100, 110, 125, 150]) for (const size of [8, 14, 32]) {
    assert.ok(Math.abs(P.termFontPx(size, zoom) * zoom / 100 - size) < 0.02);
  }
  assert.equal(P.termFontPx(14, 125), 11.2);
});

test('손상된 값은 기본값, 없는 구성표는 기본 구성표', () => {
  assert.equal(P.merge({ fontSize: null, theme: 'light' }).fontSize, 14);
  assert.equal(P.merge({ theme: 'light' }).theme, 'light');
  assert.deepEqual(P.merge(null), P.DEFAULTS);
  assert.equal(P.findScheme('my-gone', []).id, 'classic');
});

test('색 구성표 내보내기와 가져오기', () => {
  const s = P.SCHEMES[3];
  assert.deepEqual(P.parseScheme(P.formatScheme(s)), { name: s.name, colors: s.colors });
  const { cursorColor, selectionBackground, ...min } = JSON.parse(P.formatScheme(s));
  assert.equal(P.parseScheme(JSON.stringify(min)).colors.cursorColor, s.colors.foreground);
  assert.ok(P.parseScheme('{').error && P.parseScheme('[]').error && P.parseScheme('null').error);
  assert.match(P.parseScheme(JSON.stringify({ ...min, red: 'url(x)' })).error, /red/);
});

test('파일 목록 차례: 폴더가 늘 앞, 숨김 파일 가리기', () => {
  const f = (name, size, extra) => ({ name, size, dir: false, ...extra });
  const list = [{ name: 'd1', dir: true, size: null }, { name: 'd2', dir: true, size: null },
    f('.env', 5), f('a', 30), f('b', 10), f('c', 30), f('ntuser', 1, { hidden: true })];
  const names = (o, h = true) => P.sortEntries(list, o, h).map((e) => e.name).join(' ');
  assert.equal(names('name:asc'), 'd1 d2 .env a b c ntuser');
  assert.equal(names('name:desc'), 'd2 d1 ntuser c b a .env');
  assert.equal(names('size:desc'), 'd1 d2 a c b .env ntuser');
  assert.equal(names('size:asc', false), 'd1 d2 b a c');
  const by = (l, o) => P.sortEntries(l, o, true).map((e) => e.name).join(' ');
  const timed = [f('a', 1, { mtime: 30 }), f('b', 1, { mtime: 10 }), f('c', 1, { mtime: 20 })];
  assert.equal(by(timed, 'time:asc'), 'b c a');
  assert.equal(by(timed, 'time:desc'), 'a c b');
  const owned = [f('a', 1, { owner: 'root', group: 'root' }), f('b', 1, { owner: 'kim', group: 'staff' }), f('c', 1, { owner: 'root', group: 'adm' })];
  assert.equal(by(owned, 'owner:asc'), 'b c a');
  assert.equal(by(owned, 'owner:desc'), 'a c b');
  assert.equal(P.ownerText(owned[1]), 'kim/staff');
  assert.equal(P.ownerText(f('x', 1)), '');
});

test('파일 목록의 열 너비', () => {
  assert.deepEqual([10, 80.4, 9999].map(P.clampCol), [36, 80, 1200]);
  // 이름이 남는 폭을 채울 때는 칸을 채우되 이름 자리를 남긴다
  assert.deepEqual(P.tableWidth({ name: 0, size: 70, time: 130 }, []), { width: '100%', minWidth: '296px' });
  assert.deepEqual(P.tableWidth({ name: 200, size: 70, time: 130 }, ['time']), { width: '270px', minWidth: '0' });
});

test('붙여넣기 줄 수', () => {
  assert.equal(P.pasteLines('ls'), 1);
  assert.equal(P.pasteLines('ls\n'), 2);
  assert.equal(P.pasteLines('a\r\nb\rc'), 3);
});

test('SFTP 주소와 권한 숫자', () => {
  assert.equal(P.sftpUrl('u', 'h', 22, '/a b/가#?.txt'), 'sftp://u@h/a%20b/%EA%B0%80%23%3F.txt');
  assert.equal(P.sftpUrl('a@b', '::1', 2222, '/x'), 'sftp://a%40b@[::1]:2222/x');
  assert.equal(P.parseMode('640'), 0o640);
  assert.equal(P.parseMode('1777'), 0o1777);
  for (const bad of ['', '64', '888', '77777', '-10', '0x7']) assert.equal(P.parseMode(bad), null);
});

test('파일 탭 경로 조각', () => {
  const c = (side, p) => P.crumbs(side, p).map((x) => `${x.label}=${x.path}`);
  assert.deepEqual(c('local', ''), ['내 PC=']);
  assert.deepEqual(c('local', null), ['내 PC=']);
  assert.deepEqual(c('local', 'C:\\'), ['내 PC=', 'C:=C:\\']);
  assert.deepEqual(c('local', 'd:\\database\\damotalk'), ['내 PC=', 'D:=D:\\', 'database=D:\\database', 'damotalk=D:\\database\\damotalk']);
  assert.deepEqual(c('local', '\\\\nas\\share\\a'), ['내 PC=', '\\\\nas\\share=\\\\nas\\share\\', 'a=\\\\nas\\share\\a']);
  assert.deepEqual(c('remote', ''), []);
  assert.deepEqual(c('remote', '/'), ['/=/']);
  assert.deepEqual(c('remote', '/var/log/'), ['/=/', 'var=/var', 'log=/var/log']);
  assert.deepEqual(c('remote', 'home'), ['home=home']);
});

test('기록을 덜 남기게 바꿀 때만 확인받는다', () => {
  const v = (chatKeep, auditKeep) => ({ chatKeep, auditKeep });
  assert.deepStrictEqual(P.keepsLess(v(100, 0), v(50, 90)), { chats: true, audit: true });
  assert.deepStrictEqual(P.keepsLess(v(100, 90), v(200, 0)), { chats: false, audit: false });
  assert.deepStrictEqual(P.keepsLess(v(100, 90), v(100, 30)), { chats: false, audit: true });
});

test('날짜 형식', () => {
  const at = (h) => new Date(2026, 11, 5, h, 7, 9);
  assert.strictEqual(P.formatDate(at(13), 'iso', true), '2026-12-05 13:07:09');
  assert.strictEqual(P.formatDate(at(13), 'us', false), '12/05/2026 1:07 PM');
  assert.strictEqual(P.formatDate(at(0), 'us', true), '12/05/2026 12:07:09 AM');
  assert.strictEqual(P.formatDate(at(9), 'eu', false), '05/12/2026 09:07');
});

test('감사 기록: 보낸 글이 제안과 다르거나 보내지 않은 것을 가려낸다', () => {
  assert.equal(P.auditSent('df -h', 'df -h'), 'same');
  assert.equal(P.auditSent('df -h', 'df -h '), 'diff');
  assert.equal(P.auditSent('df -h', ''), 'diff');
  assert.equal(P.auditSent('df -h', null), 'none');
  assert.equal(P.auditSent('(입력) Enter', 'Enter'), 'same');
  assert.equal(P.auditSent('(input) QUIT', 'QUIT'), 'same');
  assert.equal(P.auditSent('(입력) y', 'n'), 'diff');
});

test('경로의 마지막 이름', () => {
  assert.equal(P.pathName('/etc/nginx/a.conf', true), 'a.conf');
  assert.equal(P.pathName('/var/log/', true), 'log');
  assert.equal(P.pathName('/tmp/a\\b', true), 'a\\b');
  assert.equal(P.pathName('C:\\Users\\me\\a.txt', false), 'a.txt');
  assert.equal(P.pathName('/', true), '/');
});

test('글자로 찾기: 앞부분이 같은 줄로, 같은 글자를 되풀이하면 다음 줄로', () => {
  const names = ['..', 'apple', 'Banana', 'berry', 'bin', '설정'];
  assert.equal(P.typeFind(names, 'b', -1), 2);
  assert.equal(P.typeFind(names, 'b', 2), 3);
  assert.equal(P.typeFind(names, 'bb', 4), 2);
  assert.equal(P.typeFind(names, 'be', 2), 3);
  assert.equal(P.typeFind(names, 'be', 3), 3);
  assert.equal(P.typeFind(names, 'x', 0), -1);
  assert.equal(P.typeFind([], 'a', -1), -1);
});

test('메뉴는 넘치면 반대쪽으로 펼치고 창 밖으로 나가지 않는다', () => {
  assert.equal(P.menuPos(10, 100, 500), 10);
  assert.equal(P.menuPos(450, 100, 500), 350);
  assert.equal(P.menuPos(60, 100, 120), 16);
  assert.equal(P.menuPos(60, 200, 120), 0);
});
