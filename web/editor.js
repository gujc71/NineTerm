// 파일 보기 창과 편집 창(CodeMirror 6): 글자 색, 찾기, 편집, 줄바꿈 유지. 형식 판단은 화면(DOM)을 쓰지 않는 순수 계산이다.
// 색은 style.css의 --syn-* 변수로 정한다. 글자는 CodeMirror가 텍스트로만 넣는다(HTML로 해석하지 않음).
// create는 읽기 전용(보기), edit는 편집이다. 저장은 app.js가 한다.
'use strict';

const NT_EDITOR = (() => {
  const { T } = typeof NT_I18N === 'undefined' ? require('./i18n.js') : NT_I18N;
  const CM = typeof NT_CM === 'undefined' ? require('./vendor/codemirror.js') : NT_CM;
  const MAX_LINE = 10000;   // 이보다 긴 줄(압축된 JS 등)이 있으면 느려질 수 있어 색을 입히지 않는다

  // ---- 라이브러리에 없는 형식 ----
  // 그 밖의 서버 설정: Apache, sshd_config, hosts, crontab, [구역]과 이름=값
  const conf = {
    name: 'conf',
    token(s) {
      const start = s.sol();
      if (s.eatSpace()) return null;
      const first = start || !s.string.slice(0, s.pos).trim();
      if (s.peek() === '#' && (first || /\s/.test(s.string[s.pos - 1]))) { s.skipToEnd(); return 'comment'; }
      if (first) {
        if (s.peek() === ';') { s.skipToEnd(); return 'comment'; }
        if (s.match(/^\[[^\]]*\]/)) return 'heading';
        if (s.match(/^<\/?\w+/)) return 'keyword';
        if (s.match(/^[A-Za-z_][\w.\-/]*/)) return 'propertyName';
      }
      if (s.match(/^"(?:[^"\\]|\\.)*"/) || s.match(/^'[^']*'/)) return 'string';
      if (s.match(/^[$%]\{[^}]*\}/) || s.match(/^\$\w+/)) return 'variableName';
      if (s.match(/^(?:on|off|yes|no|true|false|none|all)(?![\w.\-/])/i)) return 'atom';
      if (s.match(/^\d+(?:[.:]\d+)*(?:\/\d+)?[kmgshd]?(?![\w.\-/])/i)) return 'number';
      if (!s.match(/^[\p{L}\w.\-/]+/u)) s.next();
      return null;
    },
  };
  const LOG_TIMES = [
    /^\d{4}[-/.]\d\d[-/.]\d\d(?:[T ]\d\d:\d\d(?::\d\d(?:[.,]\d+)?)?(?:Z|[+-]\d\d:?\d\d)?)?/,
    /^\d{1,2}\/[A-Z][a-z]{2}\/\d{4}:\d\d:\d\d:\d\d(?: [+-]\d{4})?/,
    /^[A-Z][a-z]{2} [ \d]\d \d\d:\d\d:\d\d/,
    /^\d\d:\d\d:\d\d(?:[.,]\d+)?/,
  ];
  const log = {
    name: 'log',
    tokenTable: { time: CM.tags.meta, logError: CM.tags.deleted, logWarn: CM.tags.macroName, logInfo: CM.tags.inserted, ip: CM.tags.number },
    token(s) {
      if (s.eatSpace()) return null;
      if (LOG_TIMES.some((re) => s.match(re))) return 'time';
      if (s.match(/^(?:\d{1,3}\.){3}\d{1,3}(?::\d+)?(?![\w.])/)) return 'ip';
      if (s.match(/^(?:fatal|critical|crit|emerg|severe|panic|error|err|failed|failure|[a-z]\w*(?:Exception|Error))(?!\w)/i)) return 'logError';
      if (s.match(/^warn(?:ing)?(?!\w)/i)) return 'logWarn';
      if (s.match(/^(?:INFO|NOTICE|DEBUG|TRACE)(?!\w)/) || s.match(/^(?:info|notice|debug|trace)(?=\])/)) return 'logInfo';
      if (s.match(/^"(?:[^"\\]|\\.)*"/)) return 'string';
      if (!s.match(/^[\p{L}\w]+/u)) s.next();
      return null;
    },
  };
  const make = {
    name: 'make',
    token(s) {
      if (s.sol()) {
        if (s.match(/^(?:-?include|ifeq|ifneq|ifdef|ifndef|else|endif|define|endef|export|override)(?!\S)/)) return 'keyword';
        if (s.match(/^[\w.\-]+(?=\s*(?:[?+!]|::?)?=)/)) return 'propertyName';
        if (s.match(/^[^\s#:=][^#:=]*(?=:)/)) return 'heading';
      }
      if (s.peek() === '#') { s.skipToEnd(); return 'comment'; }
      if (s.match(/^\$(?:\([^)]*\)|\{[^}]*\}|[@<^+?*%$])/)) return 'variableName';
      if (s.match(/^"(?:[^"\\]|\\.)*"/) || s.match(/^'[^']*'/)) return 'string';
      s.next();
      return null;
    },
  };

  const stream = (mode) => () => CM.StreamLanguage.define(mode);
  const LANGS = {
    yaml: CM.yaml, json: CM.json, python: CM.python, java: CM.java, go: CM.go, rust: CM.rust, cpp: CM.cpp, php: CM.php,
    sql: CM.sql, html: CM.html, css: CM.css, xml: CM.xml, markdown: CM.markdown,
    javascript: () => CM.javascript({ jsx: true }), typescript: () => CM.javascript({ typescript: true }),
    tsx: () => CM.javascript({ typescript: true, jsx: true }),
    shell: stream(CM.shell), toml: stream(CM.toml), properties: stream(CM.properties), nginx: stream(CM.nginx),
    docker: stream(CM.dockerFile), powershell: stream(CM.powerShell), ruby: stream(CM.ruby), perl: stream(CM.perl),
    lua: stream(CM.lua), diff: stream(CM.diff), conf: stream(conf), log: stream(log), make: stream(make),
  };
  const cache = new Map();
  function language(kind) {
    if (!Object.hasOwn(LANGS, kind)) return [];
    if (!cache.has(kind)) cache.set(kind, LANGS[kind]());
    return cache.get(kind);
  }

  // ---- 형식 판단: 이름, 확장자, 첫 줄 순서 ----
  const table = (o) => new Map(Object.entries(o).flatMap(([kind, names]) => names.split(' ').map((n) => [n, kind])));
  const EXTS = table({
    yaml: 'yml yaml', json: 'json jsonc json5 ndjson jsonl', toml: 'toml',
    properties: 'ini properties env service socket timer mount target desktop repo editorconfig',
    conf: 'conf cnf cfg config htaccess', xml: 'xml xsd xsl xslt svg plist pom wsdl csproj', log: 'log out err',
    shell: 'sh bash zsh ksh bashrc bash_profile bash_aliases bash_logout profile zshrc zprofile zshenv',
    python: 'py pyw', javascript: 'js mjs cjs jsx', typescript: 'ts mts cts', tsx: 'tsx', java: 'java', go: 'go', rust: 'rs',
    cpp: 'c h cc cpp cxx hpp hh ino', php: 'php phtml', ruby: 'rb rake gemspec', perl: 'pl pm', lua: 'lua', sql: 'sql ddl dml',
    powershell: 'ps1 psm1 psd1', html: 'html htm xhtml jsp vue', css: 'css scss less', markdown: 'md markdown',
    diff: 'diff patch', make: 'mk mak', docker: 'dockerfile containerfile',
  });
  const NAMES = table({
    docker: 'dockerfile containerfile', make: 'makefile gnumakefile', ruby: 'gemfile rakefile vagrantfile',
    toml: 'cargo.lock poetry.lock', json: '.babelrc .eslintrc .prettierrc composer.lock',
    conf: 'sshd_config ssh_config hosts fstab crontab sudoers exports sysctl.conf resolv.conf', nginx: 'nginx.conf',
    log: 'syslog messages secure maillog catalina.out', properties: '.gitconfig my.cnf php.ini os-release',
  });
  const SHEBANGS = [[/\b(?:ba|z|k|da|a)?sh\b/, 'shell'], [/\bpython/, 'python'], [/\bnode\b/, 'javascript'], [/\bperl/, 'perl'],
    [/\bruby/, 'ruby'], [/\bphp/, 'php'], [/\blua/, 'lua'], [/\bpwsh\b/, 'powershell']];

  // 알려진 형식의 이름, 모르면 ''
  function kindOf(path, rows) {
    const full = String(path).replace(/\\/g, '/').toLowerCase();
    let name = full.slice(full.lastIndexOf('/') + 1);
    // app.log.1, my.conf.bak, access.log-20261226처럼 뒤에 붙은 것은 떼고 본다
    for (let prev = ''; prev !== name;) {
      prev = name;
      name = name.replace(/(?<=.)(?:~|\.(?:bak|old|orig|save|sample|example|dist|rpmnew|rpmsave|dpkg-\w+|swp)|\.\d{1,3}|[.\-_]\d{4}-?\d\d-?\d\d)$/, '');
    }
    if (NAMES.has(name)) return NAMES.get(name);
    if (/^(?:dockerfile|containerfile)\./.test(name)) return 'docker';
    if (/^\.env(?:\.|$)/.test(name)) return 'properties';
    const ext = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1) : '';
    let kind = EXTS.get(ext) || '';
    if ((!kind || kind === 'conf') && /\/nginx\//.test(full)) return 'nginx';
    if (!kind && /\/etc\/(?:cron\.d|apache2|httpd)\//.test(full)) return 'conf';
    if (kind) return kind;
    const first = (rows && rows[0]) || '';
    if (first.startsWith('#!')) kind = (SHEBANGS.find(([re]) => re.test(first)) || [])[1] || '';
    else if (/^<\?xml\b/.test(first)) kind = 'xml';
    else if (/^<\?php\b/.test(first)) kind = 'php';
    else if (/^\s*<(?:!doctype html|html)\b/i.test(first)) kind = 'html';
    if (!kind && /\/var\/log\//.test(full)) kind = 'log';
    return kind;
  }
  // 줄마다 색을 입힐 구간 [시작, 끝, 이름]. 화면(DOM)을 만들지 않는다(비교 창). 모르는 형식이나 너무 긴 줄이 있으면 null
  function paint(kind, rows) {
    if (!Object.hasOwn(LANGS, kind) || tooLong(rows)) return null;
    const lang = language(kind);
    const code = rows.join('\n');
    const out = rows.map(() => []);
    let [line, at] = [0, 0];
    CM.highlightCode(code, (lang.language || lang).parser.parse(code), CM.classHighlighter,
      (text, cls) => { if (cls) out[line].push([at, at + text.length, cls]); at += text.length; },
      () => { line += 1; at = 0; });
    return out;
  }
  const tooLong = (rows) => rows.some((r) => r.length > MAX_LINE);

  // ---- 줄바꿈 유지 ----
  // 편집기는 줄바꿈을 LF 하나로 다루므로, 저장할 때 원래 줄바꿈(LF, CRLF)으로 되돌린다.
  // 둘이 섞인 파일은 줄마다 기억해 고치지 않은 줄은 그대로 두고, 새 줄에는 더 많이 쓰인 쪽을 쓴다.
  function lineEnds(text) {
    const eols = (text.match(/\r?\n/g) || []);
    const crlf = eols.filter((x) => x === '\r\n').length;
    const main = crlf > eols.length / 2 ? '\r\n' : '\n';
    const mixed = crlf > 0 && crlf < eols.length;
    let base = { doc: CM.Text.of(text.split(/\r?\n/)), eols: mixed ? eols : null };
    let since = mixed ? CM.ChangeSet.empty(base.doc.length) : null;   // base 뒤에 고친 것
    function endsOf(doc) {
      const out = new Array(doc.lines - 1).fill(main);
      since.iterGaps((a, b, len) => {
        // 고치지 않은 구간 안의 줄바꿈은 원래 줄의 것을 쓴다
        const [la, lb] = [base.doc.lineAt(a), doc.lineAt(b)];
        for (let n = 0; lb.number + n < doc.lines + 1; n += 1) {
          const at = doc.line(lb.number + n).to;
          if (at >= b + len) break;
          out[lb.number + n - 1] = base.eols[la.number + n - 1];
        }
      });
      return out;
    }
    return {
      name: mixed ? 'mixed' : crlf ? 'CRLF' : 'LF',
      get doc() { return base.doc; },
      changed(changes) { if (since) since = since.compose(changes); },
      // 저장할 내용. 저장하는 동안 더 고칠 수 있으므로, 저장이 끝나면 saved에 그대로 넘긴다
      snapshot(doc) {
        if (!mixed) return { doc, text: doc.toString().replace(/\n/g, () => main), eols: null };
        const ends = endsOf(doc);
        let text = '';
        for (let n = 1; n <= doc.lines; n += 1) text += doc.line(n).text + (ends[n - 1] || '');
        return { doc, text, eols: ends };
      },
      saved(snap, doc) {
        base = { doc: snap.doc, eols: snap.eols };
        if (!mixed) return;
        // 저장하는 동안 고친 줄은 바뀐 구간 하나로 본다
        const [a, b] = [snap.doc.toString(), doc.toString()];
        const max = Math.min(a.length, b.length);
        let [head, tail] = [0, 0];
        while (head < max && a[head] === b[head]) head += 1;
        while (tail < max - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail += 1;
        since = CM.ChangeSet.of(head + tail === a.length && a.length === b.length ? []
          : { from: head, to: a.length - tail, insert: CM.Text.of(b.slice(head, b.length - tail).split('\n')) }, a.length);
      },
    };
  }

  // Tab 키로 넣을 들여쓰기: 이미 쓰인 것을 따르고, 없으면 탭을 허용하지 않는 형식만 빈칸으로 한다
  function indentOf(kind, text) {
    if (kind === 'make') return '\t';
    const used = text.split('\n', 2000).map((l) => (/^(\t| {2,8})(?=\S)/.exec(l) || [])[1]).filter(Boolean);
    const tabs = used.filter((x) => x === '\t').length;
    if (used.length && tabs * 2 >= used.length && kind !== 'yaml') return '\t';
    const spaces = used.filter((x) => x !== '\t').map((x) => x.length);
    if (spaces.length) return ' '.repeat(Math.min(...spaces));
    return kind === 'yaml' || kind === 'json' ? '  ' : kind === 'python' ? '    ' : '\t';
  }

  // ---- 화면 ----
  const phrases = {
    Find: T('찾을 내용'), next: T('다음 찾기'), previous: T('이전 찾기'), all: T('모두 선택'), 'match case': T('대소문자 구분'),
    regexp: T('정규식'), 'by word': T('단어 단위'), close: T('닫기'), 'current match': T('지금 찾은 곳'), 'on line': T('줄 번호'),
    Replace: T('바꿀 내용'), replace: T('바꾸기'), 'replace all': T('모두 바꾸기'),
    'replaced match on line $': T('바꾼 줄: $'), 'replaced $ matches': T('바꾼 개수: $'),
    'Go to line': T('줄 번호로 이동'), go: T('이동'),
  };
  const wrapExt = (on) => (on ? CM.EditorView.lineWrapping : []);
  // 찾기 칸은 키를 뗄 때만 검색어를 읽으므로, 붙여넣기와 한글 조합도 바로 반영되게 알린다
  function watchSearch(view) {
    view.dom.addEventListener('input', (e) => {
      if (e.target.matches('.cm-search .cm-textfield')) e.target.dispatchEvent(new Event('change'));
    });
  }
  // kind가 ''이면 색 없이 보인다
  function create(host, { rows, kind, wrap, label }) {
    const [lang, wrapping] = [new CM.Compartment(), new CM.Compartment()];
    const view = new CM.EditorView({
      parent: host,
      state: CM.EditorState.create({
        // 줄 안에 남은 CR을 줄바꿈으로 세면 줄 번호가 달라지므로 LF로만 나눈다
        doc: rows.join('\n'),
        extensions: [
          CM.EditorState.lineSeparator.of('\n'),
          CM.EditorState.readOnly.of(true), CM.EditorView.editable.of(false),
          CM.EditorView.contentAttributes.of({ tabindex: '0', 'aria-label': label || '', 'aria-readonly': 'true' }),
          CM.EditorState.phrases.of(phrases),
          CM.lineNumbers(), CM.highlightSpecialChars(), CM.search({ top: true }),
          CM.keymap.of([...CM.searchKeymap, { key: 'Mod-a', run: CM.selectAll }]),
          CM.syntaxHighlighting(CM.classHighlighter),
          lang.of(language(kind)), wrapping.of(wrapExt(wrap)),
        ],
      }),
    });
    watchSearch(view);
    return {
      setKind: (k) => view.dispatch({ effects: lang.reconfigure(language(k)) }),
      setWrap: (on) => view.dispatch({ effects: wrapping.reconfigure(wrapExt(on)) }),
      find: () => CM.openSearchPanel(view),
      focus: () => view.focus(),
      destroy: () => view.destroy(),
    };
  }

  // 편집 화면. text는 파일의 글 전체(줄바꿈 포함), onChange는 내용이 바뀔 때마다 부른다
  function edit(host, { text, kind, format, wrap, label, onChange }) {
    const [lang, wrapping] = [new CM.Compartment(), new CM.Compartment()];
    const ends = lineEnds(text);
    const unit = indentOf(format, text);
    // 새 줄은 윗줄의 들여쓰기만 따른다(형식에 따라 멋대로 바꾸지 않는다)
    const newline = ({ state, dispatch }) => {
      dispatch(state.update(state.changeByRange((r) => {
        const line = state.doc.lineAt(r.from);
        const pad = /^[ \t]*/.exec(line.text.slice(0, r.from - line.from))[0];
        const at = r.from + 1 + pad.length;
        return { changes: { from: r.from, to: r.to, insert: `\n${pad}` }, range: CM.EditorSelection.cursor(at) };
      }), { scrollIntoView: true, userEvent: 'input' }));
      return true;
    };
    const tab = (v) => {
      if (v.state.selection.ranges.some((r) => !r.empty)) return CM.indentMore(v);
      v.dispatch(v.state.update(v.state.replaceSelection(unit), { scrollIntoView: true, userEvent: 'input' }));
      return true;
    };
    const view = new CM.EditorView({
      parent: host,
      state: CM.EditorState.create({
        doc: ends.doc,
        extensions: [
          // 줄 안에 남은 CR을 줄바꿈으로 바꾸지 않도록 LF로만 나누고, 붙여넣는 글은 LF로 맞춘다
          CM.EditorState.lineSeparator.of('\n'),
          CM.EditorView.clipboardInputFilter.of((s) => s.replace(/\r\n?/g, '\n')),
          CM.EditorView.contentAttributes.of({ tabindex: '0', 'aria-label': label || '', spellcheck: 'false' }),
          // 끌어다 놓은 파일의 내용을 본문에 넣지 않는다
          CM.EditorView.domEventHandlers({ drop: (e) => { if (!e.dataTransfer || !e.dataTransfer.files.length) return false; e.preventDefault(); return true; } }),
          CM.EditorState.phrases.of(phrases), CM.indentUnit.of(unit),
          CM.lineNumbers(), CM.highlightSpecialChars(), CM.history(), CM.search({ top: true }),
          CM.keymap.of([{ key: 'Enter', run: newline, shift: newline }, { key: 'Tab', run: tab, shift: CM.indentLess },
            ...CM.searchKeymap, ...CM.historyKeymap, ...CM.defaultKeymap]),
          CM.syntaxHighlighting(CM.classHighlighter),
          CM.EditorView.updateListener.of((u) => { if (u.docChanged) { ends.changed(u.changes); onChange(); } }),
          lang.of(language(kind)), wrapping.of(wrapExt(wrap)),
        ],
      }),
    });
    watchSearch(view);
    const run = (f) => () => { view.focus(); f(view); };
    return {
      eol: ends.name,
      dirty: () => !view.state.doc.eq(ends.doc),
      snapshot: () => ends.snapshot(view.state.doc),
      saved: (snap) => ends.saved(snap, view.state.doc),
      picked: () => !view.state.selection.main.empty,
      canUndo: () => CM.undoDepth(view.state) > 0,
      canRedo: () => CM.redoDepth(view.state) > 0,
      undo: run(CM.undo), redo: run(CM.redo), selectAll: run(CM.selectAll),
      setKind: (k) => view.dispatch({ effects: lang.reconfigure(language(k)) }),
      setWrap: (on) => view.dispatch({ effects: wrapping.reconfigure(wrapExt(on)) }),
      find: () => CM.openSearchPanel(view),
      focus: () => view.focus(),
      destroy: () => view.destroy(),
    };
  }

  return { kindOf, tooLong, language, paint, create, edit, lineEnds, indentOf, KINDS: Object.keys(LANGS), MAX_LINE };
})();
if (typeof module !== 'undefined') module.exports = NT_EDITOR;
