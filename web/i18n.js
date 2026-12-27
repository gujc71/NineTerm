// 화면 문구 번역. prefs.js와 app.js보다 먼저 불러온다.
// - 코드와 HTML에는 한국어 원문을 쓰고, 다른 언어는 그 원문을 키로 하는 사전(i18n/en.js)에서 찾는다.
//   사전에 없으면 한국어 원문을 보인다. 빠진 번역은 web-tests/i18n.test.js가 찾아낸다.
// - 코드에서는 T('저장') 또는 T`${n}개 파일`로 쓴다. 사전의 키는 값 자리에 {0}, {1}을 넣은 글이다.
//   같은 말의 번역이 자리에 따라 다르면 T('파일', 'n')처럼 구분을 붙이고 사전에는 '파일@n'으로 적는다.
// - 언어는 앱을 시작할 때 코어가 정해 window.__ntLang으로 넘긴다(core/src/lang.rs).
'use strict';

const NT_I18N = (() => {
  const LANG = typeof window !== 'undefined' && window.__ntLang === 'en' ? 'en' : 'ko';
  const dict = LANG === 'en' ? NT_EN : null;
  const get = (map, key) => (Object.hasOwn(map, key) ? map[key] : undefined);

  function translate(d, s, values) {
    if (typeof s === 'string') {
      if (!d) return s;
      return (values.length ? get(d.js, `${s}@${values[0]}`) : undefined) ?? get(d.js, s) ?? s;
    }
    const key = s.reduce((a, part, i) => `${a}{${i - 1}}${part}`);
    const text = (d ? get(d.js, key) : undefined) ?? key;
    // 한 번만 훑어 바꾸므로 값 속에 {0} 같은 글자가 있어도 다시 바꾸지 않는다
    return text.replace(/\{(\d+)\}/g, (m, i) => (Number(i) < values.length ? String(values[i]) : m));
  }
  const T = (s, ...values) => translate(dict, s, values);

  // HTML의 글과 속성(title 등)을 바꾼다. 앞뒤 공백은 그대로 두고 가운데 줄바꿈은 빈칸 하나로 본다.
  const ATTRS = ['title', 'aria-label', 'placeholder', 'value', 'label'];
  function translatePage(doc) {
    const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const n = walker.currentNode;
      const [, before, text, after] = /^(\s*)([\s\S]*?)(\s*)$/.exec(n.nodeValue);
      const to = text && get(dict.html, text.replace(/\s+/g, ' '));
      if (to !== undefined && to !== '') n.nodeValue = before + to + after;
    }
    for (const a of ATTRS) {
      for (const e of doc.querySelectorAll(`[${a}]`)) {
        const to = get(dict.html, e.getAttribute(a));
        if (to !== undefined) e.setAttribute(a, to);
      }
    }
  }
  if (typeof document !== 'undefined') {
    document.documentElement.lang = LANG;
    if (dict) translatePage(document);
  }
  return { LANG, T, translate, translatePage: (doc) => { doc.documentElement.lang = LANG; if (dict) translatePage(doc); } };
})();
if (typeof module !== 'undefined') module.exports = NT_I18N;
