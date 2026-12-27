// 파일 보기 창의 형식 판단과 글자 색: node --test web-tests/editor.test.js
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const E = require('../web/editor.js');
const CM = require('../web/vendor/codemirror.js');

// [글자, 클래스] 목록
function paint(kind, code) {
  const lang = E.language(kind);
  const tree = (lang.language || lang).parser.parse(code);
  const out = [];
  CM.highlightCode(code, tree, CM.classHighlighter, (text, cls) => out.push([text, cls]), () => out.push(['\n', '']));
  assert.equal(out.map((x) => x[0]).join(''), code, `${kind}: 글자가 그대로여야 한다`);
  return out;
}
const classOf = (kind, code, text) => (paint(kind, code).find((x) => x[0] === text) || [])[1];

test('이름과 확장자로 형식을 판단한다', () => {
  for (const [path, kind] of Object.entries({
    '/etc/app/config.yml': 'yaml', 'C:\\work\\App.JSON': 'json', '/etc/nginx/nginx.conf': 'nginx', '/etc/nginx/sites-enabled/default': 'nginx',
    '/etc/nginx/ssl.sh': 'shell', '/etc/ssh/sshd_config': 'conf', '/etc/httpd/conf/httpd.conf': 'conf', '/usr/lib/systemd/system/a.service': 'properties',
    '/root/.bashrc': 'shell', '/app/Dockerfile': 'docker', '/app/Dockerfile.prod': 'docker', '/app/Makefile': 'make', '/app/.env.local': 'properties',
    '/var/log/app.log.1': 'log', '/var/log/access.log-20261226': 'log', '/var/log/dmesg': 'log', '/etc/my.conf.bak': 'conf', '/a/b.tsx': 'tsx',
    '/a/readme': '', '/a/data.csv': '', '/a/constructor': '', '/a/x.constructor': '', '/a/.1': '',
  })) assert.equal(E.kindOf(path, ['']), kind, path);
});

test('확장자가 없으면 첫 줄로 판단한다', () => {
  for (const [line, kind] of [['#!/bin/bash', 'shell'], ['#!/usr/bin/env python3', 'python'], ['#!/usr/bin/env node', 'javascript'],
    ['<?xml version="1.0"?>', 'xml'], ['<!DOCTYPE html>', 'html'], ['hello', '']]) assert.equal(E.kindOf('/usr/local/bin/run', [line]), kind, line);
  assert.equal(E.kindOf('/a/b', []), '');
});

test('모든 형식은 어떤 글자가 와도 내용을 바꾸지 않는다', () => {
  const code = '# 한글 주석\nkey: "값" [a] <b> $x ${y} \'열린 따옴표\n\t<script>alert(1)</script>\n2026-12-26 10:00:00 ERROR x=1\n/* 끝나지 않음';
  for (const k of E.KINDS) paint(k, code);
  assert.deepEqual(E.language(''), []);
  assert.deepEqual(E.language('constructor'), []);
});

test('설정 파일, 로그, Makefile의 색', () => {
  const conf = '# 주석\nListen 80\nServerName "a b"\n[main]\nUseDNS no\nurl http://a/#x\n';
  assert.equal(classOf('conf', conf, '# 주석'), 'tok-comment');
  assert.equal(classOf('conf', conf, 'Listen'), 'tok-propertyName');
  assert.equal(classOf('conf', conf, '80'), 'tok-number');
  assert.equal(classOf('conf', conf, '"a b"'), 'tok-string');
  assert.equal(classOf('conf', conf, '[main]'), 'tok-heading');
  assert.equal(classOf('conf', conf, 'no'), 'tok-atom');
  assert.equal(classOf('conf', conf, '#x'), undefined);
  const log = '2026-12-26 10:00:01,123 ERROR 10.0.0.1 java.io.IOException: terror\n[26/Dec/2026:10:00:00 +0900] WARN "GET /"\nDec  6 01:02:03 h INFO errors=0';
  assert.equal(classOf('log', log, '2026-12-26 10:00:01,123'), 'tok-meta');
  assert.equal(classOf('log', log, '26/Dec/2026:10:00:00 +0900'), 'tok-meta');
  assert.equal(classOf('log', log, 'Dec  6 01:02:03'), 'tok-meta');
  assert.equal(classOf('log', log, 'ERROR'), 'tok-deleted');
  assert.equal(classOf('log', log, 'IOException'), 'tok-deleted');
  assert.equal(classOf('log', log, 'WARN'), 'tok-macroName');
  assert.equal(classOf('log', log, 'INFO'), 'tok-inserted');
  assert.equal(classOf('log', log, '10.0.0.1'), 'tok-number');
  assert.ok(!paint('log', log).some(([t, c]) => c && /^error$/.test(t)));
  const make = 'CC := gcc\nall: main.o\n\t$(CC) -o x # 끝\n';
  assert.equal(classOf('make', make, 'CC'), 'tok-propertyName');
  assert.equal(classOf('make', make, 'all'), 'tok-heading');
});

test('여러 줄 문자열과 주석을 이어서 칠한다', () => {
  assert.ok(paint('python', '"""a\nb = 1\n"""\n').filter((x) => x[0].trim()).every((x) => x[1] === 'tok-string'));
  assert.ok(paint('java', '/* a\nint b;\n*/').filter((x) => x[0].trim()).every((x) => x[1] === 'tok-comment'));
});

test('아주 긴 줄이 있으면 색을 입히지 않는다', () => {
  assert.equal(E.tooLong(['a', 'x'.repeat(E.MAX_LINE)]), false);
  assert.equal(E.tooLong(['a', 'x'.repeat(E.MAX_LINE + 1)]), true);
});

test('비교 창에 쓸 색 구간은 줄마다 나뉘고 글자를 벗어나지 않는다', () => {
  for (const [kind, rows] of [['yaml', ['a: 1 # x', '', 'b: "가"']], ['shell', ['#!/bin/sh', 'if true; then', '  echo "a', 'b"', 'fi']], ['nginx', ['server {', '  listen 80;', '}']], ['html', ['<p>', '<script>let a=1</script>']]]) {
    const out = E.paint(kind, rows);
    assert.strictEqual(out.length, rows.length, kind);
    assert.ok(out.some((r) => r.length), kind);
    out.forEach((r, i) => r.forEach(([a, b]) => assert.ok(a < b && b <= rows[i].length, `${kind} ${i}`)));
  }
  assert.strictEqual(E.paint('nope', ['a']), null);
  assert.strictEqual(E.paint('json', ['1'.repeat(E.MAX_LINE + 1)]), null);
});

// 편집기 없이 글과 변경만으로 저장할 내용을 확인한다
function editing(text) {
  const ends = E.lineEnds(text);
  let doc = ends.doc;
  return {
    ends,
    get doc() { return doc; },
    change(spec) { const c = CM.ChangeSet.of(spec, doc.length, '\n'); doc = c.apply(doc); ends.changed(c); },
    save() { return ends.snapshot(doc); },
  };
}

test('고치지 않은 파일은 줄바꿈까지 원본과 같다', () => {
  for (const text of ['', 'a', 'a\n', 'a\r\nb', '\r\n', 'a\r\nb\nc\r\n\r\n', 'a\rb\nc', 'a\r\r\nb\n', '한글\r\n']) assert.equal(editing(text).save().text, text);
  assert.deepEqual(['a\nb', 'a\r\nb', 'a\r\nb\n', 'a'].map((x) => E.lineEnds(x).name), ['LF', 'CRLF', 'mixed', 'LF']);
});

test('CRLF 파일에 넣은 줄도 CRLF로 저장한다', () => {
  const e = editing('a\r\nb\r\n');
  e.change({ from: 1, insert: '\nx$&' });
  assert.equal(e.save().text, 'a\r\nx$&\r\nb\r\n');
});

test('줄바꿈이 섞인 파일은 고치지 않은 줄을 그대로 둔다', () => {
  const e = editing('a\r\nb\nc\r\nd\r\n');     // 문서: a b c d
  e.change({ from: 3, insert: '!' });          // b!
  e.change({ from: 0, insert: 'new\n' });      // 새 줄은 많이 쓰인 CRLF
  let snap = e.save();
  assert.equal(snap.text, 'new\r\na\r\nb!\nc\r\nd\r\n');
  // 저장하는 동안 더 고친 것은 저장한 내용에 없고, 다음 저장에 들어간다
  e.change({ from: e.doc.length, insert: 'z' });
  assert.ok(!snap.text.includes('z'));
  e.ends.saved(snap, e.doc);
  assert.ok(e.ends.doc.eq(snap.doc) && !e.doc.eq(e.ends.doc));
  snap = e.save();
  assert.equal(snap.text, 'new\r\na\r\nb!\nc\r\nd\r\nz');
  e.ends.saved(snap, e.doc);
  e.change({ from: 0, to: 4 });
  assert.equal(e.save().text, 'a\r\nb!\nc\r\nd\r\nz');
});

test('줄바꿈이 섞인 파일을 아무렇게나 고쳐도 손대지 않은 줄은 그대로다', () => {
  let seed = 7;
  const rnd = (n) => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed % n; };
  for (let round = 0; round < 200; round += 1) {
    const lines = Array.from({ length: 12 }, (_, i) => `line${i}`);
    const eols = lines.map((_, i) => (i === 0 ? '\n' : i === 1 ? '\r\n' : rnd(2) ? '\n' : '\r\n'));
    const e = editing(lines.map((l, i) => l + eols[i]).join(''));
    for (let k = 0; k < 6; k += 1) {
      const from = rnd(e.doc.length + 1);
      e.change({ from, to: Math.min(e.doc.length, from + rnd(9)), insert: ['', 'X', 'X\nY'][rnd(3)] });
      if (rnd(3) === 0) e.ends.saved(e.save(), e.doc);
    }
    const { text } = e.save();
    assert.equal(text.replace(/\r\n/g, '\n'), e.doc.toString());
    // 앞뒤 줄까지 온전히 남은 줄은 원래 줄바꿈이어야 한다
    lines.forEach((l, i) => {
      const next = lines[i + 1];
      if (next && e.doc.toString().includes(`${l}\n${next}\n`)) assert.ok(text.includes(`${l}${eols[i]}${next}`), `${round}: ${l}`);
    });
  }
});

test('들여쓰기는 파일에 쓰인 것을 따른다', () => {
  for (const [kind, text, want] of [['', 'a\n\tb', '\t'], ['', 'a\n  b\n    c', '  '], ['yaml', 'a:\n', '  '], ['yaml', 'a:\n\tb', '  '],
    ['make', 'a:\n  b', '\t'], ['', '', '\t'], ['python', 'x', '    '], ['conf', 'a {\n    b\n}', '    ']]) assert.equal(E.indentOf(kind, text), want, `${kind} ${text}`);
});
