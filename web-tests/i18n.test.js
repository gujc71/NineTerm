// 번역 사전(web/i18n/en.js)이 화면의 한국어 문구와 빠짐없이 맞는지 확인한다.
'use strict';
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const path = require('node:path');

const web = path.join(__dirname, '..', 'web');
const read = (f) => fs.readFileSync(path.join(web, f), 'utf8');
const EN = require('../web/i18n/en.js');
const { LANG, T, translate } = require('../web/i18n.js');
const HANGUL = /[가-힣]/;
const slots = (s) => (s.match(/\{\d+\}/g) || []).sort().join();

// JS에서 문자열과 템플릿을 모두 찾는다. [{key, wrapped}] (주석과 정규식은 건너뛴다)
function literals(src) {
  const out = [];
  let i = 0;
  const cook = (raw) => (0, eval)(`\`${raw.replace(/`|\$\{/g, '\\$&')}\``);
  function quoted() {
    const [start, q] = [i, src[i]];
    for (i += 1; src[i] !== q; i += 1) if (src[i] === '\\') i += 1;
    i += 1;
    out.push({ key: (0, eval)(src.slice(start, i)), wrapped: /\bT\($/.test(src.slice(0, start)) });
  }
  function template() {
    const wrapped = /\bT$/.test(src.slice(0, i));
    let [key, n, raw] = ['', 0, ''];
    for (i += 1; src[i] !== '`';) {
      if (src[i] === '\\') { raw += src.slice(i, i + 2); i += 2; }
      else if (src.startsWith('${', i)) { key += `${cook(raw)}{${n}}`; raw = ''; n += 1; i += 2; code(true); }
      else { raw += src[i]; i += 1; }
    }
    i += 1;
    out.push({ key: key + cook(raw), wrapped });
  }
  function code(inTemplate) {
    let depth = 0;
    let before = '(';   // 바로 앞의 뜻 있는 글자들(나누기와 정규식 구분용)
    while (i < src.length) {
      const c = src[i];
      if (src.startsWith('//', i)) { i = src.indexOf('\n', i); if (i < 0) i = src.length; }
      else if (src.startsWith('/*', i)) i = src.indexOf('*/', i) + 2;
      else if (c === "'" || c === '"') { quoted(); before = c; }
      else if (c === '`') { template(); before = c; }
      else if (c === '/' && /(?:[(,=:[!&|?{};+>]|\breturn)$/.test(before)) {
        for (let set = false; ; ) {
          i += 1;
          if (src[i] === '\\') i += 1;
          else if (src[i] === '[') set = true;
          else if (src[i] === ']') set = false;
          else if (src[i] === '/' && !set) break;
        }
        i += 1;
        before = '/';
      } else {
        if (c === '{') depth += 1;
        if (c === '}') { if (inTemplate && !depth) { i += 1; return; } depth -= 1; }
        if (!/\s/.test(c)) before = (before + c).slice(-7);
        i += 1;
      }
    }
  }
  code(false);
  return out;
}

const found = ['prefs.js', 'term.js', 'compare.js', 'editor.js', 'app.js'].flatMap((f) => literals(read(f)))
  // 한국어로 볼 때만 쓰는 조사 고치기
  .filter((x) => HANGUL.test(x.key) && ![')을', ')를'].includes(x.key));

test('코드의 한국어 문구는 모두 T를 거치고 번역이 있다', () => {
  assert.ok(found.length > 700, String(found.length));
  assert.deepStrictEqual(found.filter((x) => !x.wrapped).map((x) => x.key), []);
  assert.deepStrictEqual(found.filter((x) => !Object.hasOwn(EN.js, x.key)).map((x) => x.key), []);
});

test('사전은 값 자리를 지키고 쓰지 않는 키가 없다', () => {
  const used = new Set(found.map((x) => x.key));
  for (const [k, v] of Object.entries(EN.js)) {
    assert.ok(used.has(k.replace(/@\w+$/, '')), `쓰지 않는 키: ${k}`);
    assert.strictEqual(slots(v), slots(k), k);
  }
});

test('index.html의 한국어 글과 속성은 모두 번역이 있다', () => {
  const decode = (s) => s.replace(/&#10;/g, '\n').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&');
  const keys = new Set();
  for (const [part] of (read('index.html') + read('compare.html')).replace(/<!--[\s\S]*?-->/g, '').matchAll(/<(?:[^>"]|"[^"]*")*>|[^<]+/g)) {
    if (part[0] === '<') for (const m of part.matchAll(/[\w-]+="([^"]*)"/g)) keys.add(decode(m[1]));
    else keys.add(decode(part).trim().replace(/\s+/g, ' '));
  }
  const korean = [...keys].filter((k) => HANGUL.test(k));
  assert.deepStrictEqual(korean.filter((k) => !Object.hasOwn(EN.html, k)), []);
  assert.deepStrictEqual(Object.keys(EN.html).filter((k) => !keys.has(k)), []);
});

test('번역한 언어의 어순대로 값을 넣는다', () => {
  assert.strictEqual(LANG, 'ko');
  assert.strictEqual(T`${3}개 파일`, '3개 파일');
  const d = { js: { '{0}의 {1}개': '{1} in {0}', 파일: 'File', '파일@n': 'files' } };
  const E = (s, ...v) => translate(d, s, v);
  assert.strictEqual(E`${'/tmp/{1}'}의 ${2}개`, '2 in /tmp/{1}');
  assert.deepStrictEqual([E('파일'), E('파일', 'n'), E('없는 말'), E('toString')], ['File', 'files', '없는 말', 'toString']);
});
