// NineTerm 화면 로직.
// - 서버/코어에서 온 문자열은 textContent로만 넣는다(innerHTML 금지).
// - API 호출은 비동기라 끝나는 순서가 보장되지 않으므로, 키 입력이 뒤섞이지 않게
//   입력은 한 번에 한 호출만 보내고, 그 사이에 들어온 입력은 모아서 다음에 보낸다.
// - 저장된 비밀번호는 코어가 돌려주지 않는다. 화면은 "저장됨" 여부만 안다.
'use strict';

const nt = (() => {
  const $ = (id) => document.getElementById(id);
  let apiReady = false;
  const api = () => window.pywebview.api;

  // ================= 탭과 터미널 =================
  // sid -> {sid, name, label, term, fit, box, pane, tabEl, closed}. 순서는 탭 막대의 순서와 같다.
  // 다시 접속하면 같은 탭 객체에 새 sid가 붙으므로, 처리기에서는 sid를 기억하지 않고 tab.sid를 읽는다.
  const tabs = new Map();
  let activeSid = null;
  // sid -> 세션별 화면 상태. 탭이 생기기 전에 이벤트가 올 수 있어 따로 둔다.
  //   marks, cmd: 명령 완료 감지 / control: 입력 제어 상태 / busy: AI 작업 중
  //   proposal: 승인 대기 중인 제안 / question: 답을 기다리는 AI 질문 / mask: AI 가리기 / logEl: AI 대화 기록 요소
  const sinfo = new Map();
  function info(sid) {
    if (!sinfo.has(sid)) {
      sinfo.set(sid, { marks: null, cmd: null, control: 'USER', busy: false,
        proposal: null, question: null, mask: false, auto: false, logEl: null });
    }
    return sinfo.get(sid);
  }

  // ================= 화면 설정 =================
  // prefs: 지금 화면에 적용된 값(설정 창에서 미리보는 동안에는 편집 중인 값). 저장은 설정 DB에 한다.
  const P = NT_PREFS;
  const { T } = NT_I18N;   // 화면 문구 번역(i18n.js)
  const TM = NT_TERM;
  let prefs = P.merge(null);
  function savePrefs(values) {
    if (!apiReady) return Promise.resolve(false);
    return Promise.resolve(api().save_ui_prefs(values)).then((r) => !!(r && r.ok) && r).catch(() => false);
  }
  function setPref(name, value) { prefs = { ...prefs, [name]: value }; savePrefs({ [name]: value }); }

  // 접속별 설정(글꼴, 색 구성표, 이름표). 없는 항목은 전체 설정을 따른다.
  function connUI(connId) {
    const c = connections.find((x) => x.id === connId);
    return (c && c.ui) || {};
  }
  function termOptions(ui) {
    return {
      fontFamily: P.fontFamily(ui.termFont || prefs.termFont, ui.termFontKo || prefs.termFontKo),
      fontSize: P.termFontPx(ui.fontSize || prefs.fontSize, prefs.zoom),
      lineHeight: prefs.lineHeight / 100,
      letterSpacing: prefs.letterSpacing,
      fontWeight: prefs.fontWeight,
      fontWeightBold: prefs.fontWeightBold,
      drawBoldTextInBrightColors: !!prefs.boldBright,
      cursorStyle: prefs.cursorStyle,
      cursorInactiveStyle: prefs.cursorInactive,
      cursorBlink: !!prefs.cursorBlink,
      scrollSensitivity: prefs.scrollSpeed,
      minimumContrastRatio: prefs.minContrast / 10,
    };
  }
  function applyTermPrefs(tab) {
    const ui = connUI(tab.connId);
    const opts = termOptions(ui);
    for (const [k, v] of Object.entries(opts)) if (tab.term.options[k] !== v) tab.term.options[k] = v;
    const scheme = P.findScheme(ui.scheme || prefs.scheme, prefs.schemes);
    const key = JSON.stringify(scheme);
    if (tab.schemeKey !== key) {
      tab.schemeKey = key;
      tab.term.options.theme = P.toXterm(scheme);
      tab.pane.style.background = scheme.colors.background;
    }
    showEnv(tab.envEl, ui);
  }
  // 서버 구분 이름표: 글자가 있을 때만 보인다(색만으로 구분하지 않음).
  function showEnv(node, ui) {
    node.hidden = !ui.envLabel;
    node.textContent = ui.envLabel || '';
    node.className = `env-tag ${ui.envColor || ''}`;
  }

  const lightQuery = window.matchMedia('(prefers-color-scheme: light)');
  function applyTheme(theme) {
    const light = theme === 'light' || (theme === 'system' && lightQuery.matches);
    document.documentElement.dataset.theme = light ? 'light' : 'dark';
    return light;
  }
  // 창의 제목 표시줄도 앱 테마에 맞춘다(그냥 두면 Windows 테마를 따른다)
  function syncTheme() {
    const light = applyTheme(prefs.theme);
    if (apiReady) api().preview_theme(light).catch(() => {});
  }
  applyTheme(window.__ntTheme);   // 설정을 읽기 전 첫 화면(app/src/main.rs가 넣어 준다)
  lightQuery.addEventListener('change', syncTheme);

  // preview: 설정 창의 미리보기. 되돌릴 수 없는 것(스크롤백 줄이기)은 저장한 뒤에만 적용한다.
  function applyPrefs(preview) {
    const root = document.documentElement;
    const css = (name, value) => (value ? root.style.setProperty(name, value) : root.style.removeProperty(name));
    syncTheme();
    css('--ui-font', prefs.uiFont && `"${prefs.uiFont}", "Malgun Gothic", "Segoe UI", sans-serif`);
    css('--mono', prefs.codeFollow ? P.fontFamily(prefs.termFont, prefs.termFontKo) : '');
    css('--ai-zoom', String(prefs.aiScale / 100));
    css('--prop-size', `${prefs.propFontSize}px`);
    css('--term-pad', `${prefs.padding}px`);
    css('--side-width', `${prefs.sidebarWidth}px`);
    css('--queue-height', `${prefs.queueHeight}%`);
    css('--fv-left', String(prefs.fvLeft));
    css('--cmp-files', `${prefs.cmpFiles}px`);
    css('--cmp-left', String(prefs.cmpLeft));
    const fv = $('files-view').classList;
    fv.toggle('no-time', !prefs.fvTime);
    fv.toggle('no-mode', !prefs.fvMode);
    fv.toggle('no-owner', !prefs.fvOwner);
    fvApplyCols();
    showViewWrap();
    fv.toggle('dense', !!prefs.fvDense);
    for (const t of tabs.values()) {
      applyTermPrefs(t);
      if (!preview && t.term.options.scrollback !== prefs.scrollback) t.term.options.scrollback = prefs.scrollback;
      queueHighlights(t);
    }
    const files = fvTab();
    if (files) fvRenderAll(files);
    fitActive();
  }

  // 터미널 글꼴 크기(Ctrl+= / Ctrl+- / Ctrl+0, Ctrl+휠): 모든 탭에 같게 적용한다.
  // 접속에 크기를 따로 정해 두었으면 그 접속의 크기만 바꾼다.
  const FONT_MIN = 8;
  const FONT_MAX = 32;
  let fontSaveTimer = null;
  let fontSaveJob = null;
  function termFontSize(tab) { return (tab && connUI(tab.connId).fontSize) || prefs.fontSize; }
  function setFontSize(tab, n) {
    const v = Math.min(FONT_MAX, Math.max(FONT_MIN, Math.round(Number(n) || P.DEFAULTS.fontSize)));
    if (v === termFontSize(tab)) return;
    const conn = tab && connections.find((x) => x.id === tab.connId);
    const own = !!(conn && conn.ui && conn.ui.fontSize);
    if (own) conn.ui = { ...conn.ui, fontSize: v };
    else prefs = { ...prefs, fontSize: v };
    for (const t of tabs.values()) applyTermPrefs(t);
    fitActive();
    // 다른 대상의 저장이 남아 있으면 먼저 끝낸다
    const target = own ? conn.id : 'all';
    if (fontSaveJob && fontSaveJob.target !== target) fontSaveJob.run();
    clearTimeout(fontSaveTimer);
    const run = () => {
      clearTimeout(fontSaveTimer);
      fontSaveJob = null;
      if (!own) savePrefs({ fontSize: v });
      else if (apiReady) Promise.resolve(api().save_conn_ui(conn.id, conn.ui)).catch(() => {});
    };
    fontSaveJob = { target, run };
    fontSaveTimer = setTimeout(run, 400);
  }

  function makeTerminal(container, connId) {
    const term = new Terminal({
      ...termOptions(connUI(connId)),
      scrollback: prefs.scrollback,
      allowProposedApi: true,   // 단어 강조(registerDecoration)
      // OSC 8 링크를 눌러도 아무 곳으로도 이동하지 않는다.
      linkHandler: { activate() {} },
    });
    const fit = new FitAddon.FitAddon();
    term.loadAddon(fit);
    term.open(container);
    return { term, fit };
  }

  function attachKeys(tab) {
    const { term } = tab;
    // 붙여넣기 속 줄바꿈은 승인으로 보지 않는다. xterm은 paste 이벤트 처리 중에
    // onData를 동기적으로 부르므로, 캡처 단계에서 표시해 두고 이벤트가 끝나면 지운다.
    let pasting = false;
    tab.pane.addEventListener('paste', (e) => {
      const text = e.clipboardData ? e.clipboardData.getData('text/plain') : '';
      if (needPasteConfirm(tab, text)) {
        // xterm이 붙여넣기 전에 멈추고, 확인하면 같은 내용을 '붙여넣기'로 보낸다.
        e.preventDefault();
        e.stopImmediatePropagation();
        confirmPaste(tab, text);
        return;
      }
      if (syncOn && text) {
        e.preventDefault();
        e.stopImmediatePropagation();
        pasteAll(tab, text);
        return;
      }
      pasting = true;
      setTimeout(() => { pasting = false; }, 0);
    }, true);
    term.onData((d) => {
      if (tab.closed) {
        // 끊긴 탭에서 Enter: 다시 접속. 끊기는 순간에 치던 Enter로 접속하지 않게 잠시 기다린다.
        if (d === '\r' && !pasting && Date.now() - tab.closedAt > 1000) reconnectTab(tab);
        return;
      }
      enqueueInput(tab.sid, pasting ? 'paste' : 'text', d);
      if (syncOn && !pasting) mirrorInput(tab, d);
    });
    term.onBinary((d) => enqueueInput(tab.sid, 'binary', d));
    term.onRender(() => queueHighlights(tab));
    // 메뉴의 [붙여넣기]와 오른쪽 클릭: 키보드 붙여넣기와 똑같이 '붙여넣기'로 표시해 줄바꿈을 승인으로 보지 않게 한다.
    tab.pasteText = (text) => {
      if (!text) return;
      pasting = true;
      try { term.paste(text); } finally { pasting = false; }
    };
    tab.pane.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      if (prefs.rightClick === 'paste' && !e.shiftKey) {
        // Windows Terminal처럼 선택 영역이 있으면 복사하고, 없으면 붙여넣는다.
        if (term.hasSelection()) copySelection(tab, true);
        else pasteClipboard(tab);
        return;
      }
      showTermMenu(tab, e.clientX, e.clientY);
    });
    // 선택하면 복사: 터미널에서 시작한 끌기가 끝났을 때 한 번만 복사한다.
    tab.pane.addEventListener('mousedown', (e) => {
      if (e.button !== 0 || !prefs.copyOnSelect) return;
      window.addEventListener('mouseup', () => setTimeout(() => {
        if (tabs.has(tab.sid) && term.hasSelection()) copySelection(tab, false);
      }, 0), { once: true });
    });
    term.onBell(() => ringBell(tab));
    // Ctrl+휠: 글자 크기
    tab.pane.addEventListener('wheel', (e) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      e.stopPropagation();
      setFontSize(tab, termFontSize(tab) + (e.deltaY < 0 ? 1 : -1));
    }, { capture: true, passive: false });
    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== 'keydown') return true;
      const key = e.key.toLowerCase();
      if (runShortcut(e)) { e.preventDefault(); return false; }
      // Ctrl+Tab / Ctrl+Shift+Tab: 탭 전환(서버로 보내지 않음)
      if (e.ctrlKey && !e.altKey && e.key === 'Tab') {
        e.preventDefault();
        cycleTab(e.shiftKey ? -1 : 1);
        return false;
      }
      // Ctrl+= / Ctrl+- / Ctrl+0: 글자 크기 (Windows Terminal과 같은 키)
      if (e.ctrlKey && !e.altKey && !e.shiftKey && (key === '=' || key === '+' || key === '-' || key === '0')) {
        e.preventDefault();
        setFontSize(tab, key === '0' ? P.DEFAULTS.fontSize : termFontSize(tab) + (key === '-' ? -1 : 1));
        return false;
      }
      if (e.ctrlKey && !e.altKey && !e.shiftKey && e.key === ',') return false;   // 화면 설정(아래 문서 처리기)
      // Ctrl+Shift+C 또는 선택 영역이 있을 때 Ctrl+C: 복사
      if (e.ctrlKey && !e.altKey && key === 'c' && (e.shiftKey || term.hasSelection())) {
        const text = term.getSelection();
        if (text) navigator.clipboard.writeText(text).catch(() => {});
        term.clearSelection();
        e.preventDefault();
        return false;
      }
      // Ctrl+V, Ctrl+Shift+V: 브라우저 붙여넣기에 맡긴다(xterm이 paste 이벤트로 처리).
      if (e.ctrlKey && !e.altKey && key === 'v') return false;
      return true;
    });
    let resizeTimer = null;
    term.onResize(({ cols, rows }) => {
      if (tab.closed || !apiReady) return;
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => api().resize(tab.sid, cols, rows), 80);
    });
  }

  function copySelection(tab, clear) {
    const text = tab.term.getSelection();
    if (text) navigator.clipboard.writeText(text).catch(() => notify(T('복사하지 못했습니다.'), 'error'));
    if (clear) tab.term.clearSelection();
  }
  async function pasteClipboard(tab) {
    tab.term.focus();
    let text;
    try {
      text = await navigator.clipboard.readText();
    } catch (_) {
      notify(T('클립보드를 읽지 못했습니다. Ctrl+V로 붙여넣으세요.'), 'warn');
      return;
    }
    if (needPasteConfirm(tab, text)) confirmPaste(tab, text);
    else if (tabs.has(tab.sid)) pasteAll(tab, text);
  }
  // 셸이 붙여넣기 묶음(bracketed paste)을 지원하면 줄바꿈이 바로 실행되지 않으므로 묻지 않는다.
  function needPasteConfirm(tab, text) {
    return !!(prefs.pasteConfirm && text && !tab.closed && P.pasteLines(text) > 1
      && inputTabs(tab).some((t) => !t.term.modes.bracketedPasteMode));
  }
  // 붙여넣기를 받을 탭. 동시 입력 중이면 나눠 놓은 칸 모두다.
  function inputTabs(tab) { return syncOn && syncReady() ? shownTabs() : [tab]; }
  function pasteAll(tab, text) { for (const t of inputTabs(tab)) t.pasteText(text); }
  async function confirmPaste(tab, text) {
    const lines = text.split(/\r\n|\r|\n/);
    const shown = lines.slice(0, 8).map((l) => (l.length > 200 ? `${l.slice(0, 200)}…` : l) || T('(빈 줄)'));
    if (lines.length > 8) shown.push(T`… 외 ${lines.length - 8}줄`);
    const ok = await confirmDialog({
      title: T('여러 줄을 붙여넣을까요?'),
      lead: T`'${tab.name}'에 줄바꿈이 든 내용을 붙여넣습니다. 줄마다 바로 실행될 수 있습니다.`,
      body: shown, yes: T('붙여넣기'), key: 'P',
    });
    if (ok && tabs.has(tab.sid)) pasteAll(tab, text);
  }

  function ringBell(tab) {
    if (prefs.bell === 'tab' && tab.sid !== activeSid) tab.bellEl.hidden = false;
    // 벨이 쏟아져도 깜빡임은 한 번에 하나만
    if (prefs.bell !== 'flash' || tab.bellTimer) return;
    tab.pane.classList.add('bell');
    setTimeout(() => tab.pane.classList.remove('bell'), 120);
    tab.bellTimer = setTimeout(() => { tab.bellTimer = null; }, 500);
  }

  // 암호화되지 않거나 SSH가 아닌 접속은 탭에 늘 글자로 보인다(색 + 글자)
  const PROTO = { telnet: [T('텔넷'), T('텔넷: 암호화되지 않음')], serial: [T('시리얼'), T('시리얼 포트')] };

  // res: connect의 결과, conn: 접속에 쓴 접속 정보(다시 접속과 복제에 쓴다)
  function openTab(res, conn) {
    const { sid, name, label, connId, aiEnabled, protocol, transfer } = res;
    const box = el('div', 'term-box');
    const head = el('div', 'pane-head');
    const headEnv = el('span', 'env-tag');
    headEnv.hidden = true;
    const headSync = el('span', 'pane-sync', T('동시 입력'));
    const headOut = el('button', null, '×');
    headOut.type = 'button';
    headOut.tabIndex = -1;
    headOut.title = T('분할에서 빼기 (연결은 유지)');
    headOut.setAttribute('aria-label', headOut.title);
    head.append(headEnv, el('span', 'pane-name', name), el('span', 'pane-ctl'), headSync, headOut);
    const pane = document.createElement('div');
    pane.className = 'term-pane';
    box.append(head, pane);
    $('terminals').appendChild(box);
    const { term, fit } = makeTerminal(pane, connId);

    const tabEl = document.createElement('div');
    tabEl.className = 'tab';
    tabEl.setAttribute('role', 'tab');
    tabEl.tabIndex = -1;
    tabEl.title = label;
    const title = document.createElement('span');
    title.className = 'tab-title';
    title.textContent = name;
    const state = document.createElement('span');
    state.className = 'tab-state';
    state.hidden = true;
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'tab-close';
    close.tabIndex = -1;
    close.title = T('탭 닫기 (연결 끊기)');
    close.setAttribute('aria-label', T`${name} 탭 닫기`);
    close.textContent = '×';
    const env = el('span', 'env-tag');
    env.hidden = true;
    const bell = el('span', 'tab-bell', T('벨'));
    bell.hidden = true;
    bell.title = T('터미널 벨이 울렸습니다');
    tabEl.append(env, title);
    if (PROTO[protocol]) {
      const pr = el('span', `tab-proto${protocol === 'telnet' ? '' : ' plain'}`, PROTO[protocol][0]);
      pr.title = PROTO[protocol][1];
      tabEl.append(pr);
    }
    tabEl.append(bell, state, close);
    $('tabbar').appendChild(tabEl);

    const tab = { sid, name, label, connId, conn, alias: '', aiEnabled: aiEnabled !== false, term, fit, box, head, pane, tabEl, titleEl: title,
      stateEl: state, envEl: env, headEnv, headSync, bellEl: bell, closed: false, closedAt: 0, protocol: PROTO[protocol] ? protocol : 'ssh', transfer: !!transfer };
    tabs.set(sid, tab);
    applyTermPrefs(tab);
    attachKeys(tab);
    // 나눠 놓은 칸을 누르거나 초점이 가면 그 탭이 지금 탭이 된다
    for (const type of ['pointerdown', 'focusin']) {
      box.addEventListener(type, () => { if (tab.sid !== activeSid && tabs.has(tab.sid)) activate(tab.sid, false); });
    }
    head.addEventListener('click', () => activate(tab.sid));
    headOut.addEventListener('click', (e) => { e.stopPropagation(); splitRemove(tab.sid); });
    tabEl.addEventListener('click', () => activate(tab.sid));
    tabEl.addEventListener('auxclick', (e) => { if (e.button === 1) { e.preventDefault(); requestCloseTab(tab.sid); } });
    tabEl.addEventListener('contextmenu', (e) => { e.preventDefault(); showTabMenu(tab, e.clientX, e.clientY); });
    dragTab(tab);
    // 탭 막대 키보드: ←/→ 이동, Ctrl+Shift+←/→ 순서 바꾸기, Home/End, F2 이름, Delete 닫기, Enter 터미널로
    tabEl.addEventListener('keydown', (e) => {
      const sid = tab.sid;
      const list = [...tabs.keys()];
      const i = list.indexOf(sid);
      if (e.ctrlKey && e.shiftKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
        e.preventDefault();
        const to = list[i + (e.key === 'ArrowRight' ? 1 : -1)];
        if (to) { orderTabs(TM.moveTo(list, sid, to, e.key === 'ArrowLeft')); tabEl.focus(); }
        return;
      }
      if (e.key === 'F2') { e.preventDefault(); renameTab(tab); return; }
      if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
        e.preventDefault();
        const r = tabEl.getBoundingClientRect();
        showTabMenu(tab, r.left + 10, r.bottom);
        return;
      }
      let next = null;
      if (e.key === 'ArrowRight') next = list[(i + 1) % list.length];
      else if (e.key === 'ArrowLeft') next = list[(i - 1 + list.length) % list.length];
      else if (e.key === 'Home') next = list[0];
      else if (e.key === 'End') next = list[list.length - 1];
      else if (e.key === 'Delete') { e.preventDefault(); requestCloseTab(sid); return; }
      else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); activate(sid); return; }
      else return;
      e.preventDefault();
      activate(next, false);
      tabs.get(next).tabEl.focus();
    });
    close.addEventListener('click', (e) => { e.stopPropagation(); requestCloseTab(tab.sid); });
    activate(sid);
    // 접속 직후 실제 화면 크기를 보낸다.
    if (apiReady) api().resize(sid, term.cols, term.rows);
    return tab;
  }

  // 끊긴 탭에서 다시 접속했다: 화면의 글은 남기고 새 세션을 잇는다. 서버에서는 새 셸이며 AI 작업은 이어지지 않는다.
  function rebindTab(tab, res) {
    const old = tab.sid;
    const before = info(old);
    const si = info(res.sid);
    si.act = [...(before.act || []), ...(si.act || [])];
    if (before.logEl) before.logEl.remove();   // 이전 채팅은 [채팅 기록]에 있다
    if (before.anEl) { si.anEl = before.anEl; si.anUnseen = 0; }
    if (before.fv) {
      // 폴더 위치와 끝난 전송의 목록은 남기고 서버 목록은 다시 읽는다
      si.fv = { ...before.fv, starting: false, current: null, asking: null,
        remote: { path: before.fv.remote.path, entries: [], sel: new Set(), anchor: -1, cur: -1, loaded: false, error: '' } };
    }
    sinfo.delete(old);
    const list = [...tabs.values()];
    tabs.clear();
    Object.assign(tab, { sid: res.sid, closed: false, closedAt: 0, name: res.name, label: res.label, aiEnabled: res.aiEnabled !== false });
    for (const t of list) tabs.set(t.sid, t);
    split.sids = split.sids.map((s) => (s === old ? res.sid : s));
    if (activeSid === old) activeSid = res.sid;
    if (fvShownSid === old) fvShownSid = null;
    tab.tabEl.classList.remove('closed');
    showTabTitle(tab);
    // 이전 프로그램이 남긴 모드(대체 화면, 마우스, 붙여넣기 묶음, 커서 숨김)를 되돌린다.
    // 일반 화면에서 1049l을 보내면 커서가 옛 위치로 돌아가 이전 글을 덮어쓰므로 대체 화면일 때만 보낸다
    const leaveAlt = tab.term.buffer.active.type === 'alternate' ? '\x1b[?1049l' : '';
    tab.term.write(`${leaveAlt}\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1004l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b>\x1b[!p\x1b[?25h\x1b[0m\r\n${T('[다시 접속함: 새 셸입니다]')}\r\n`);
    tab.hlKey = '';
    addActivity(res.sid, T('같은 탭에서 다시 접속했습니다(새 셸).'), 'group');
    updateTabState(res.sid);
    activate(res.sid);
    api().resize(res.sid, tab.term.cols, tab.term.rows);
    return tab;
  }

  function activate(sid, focus = true) {
    const tab = tabs.get(sid);
    if (!tab) return;
    if (sid !== activeSid) { closeChatHistory(); closeFind(false); }   // 채팅 기록 목록과 찾기는 탭마다 다르다
    activeSid = sid;
    layoutPanes();
    for (const t of tabs.values()) {
      const on = t.sid === sid;
      t.tabEl.classList.toggle('active', on);
      t.tabEl.setAttribute('aria-selected', on ? 'true' : 'false');
      t.tabEl.tabIndex = on ? 0 : -1;
    }
    tab.tabEl.classList.remove('attention');
    tab.bellEl.hidden = true;
    $('welcome').hidden = true;
    fitActive();
    if (focus) tab.term.focus();
    updateStatus();
  }

  // ---- 탭 순서, 이름, 메뉴 ----
  function orderTabs(sids) {
    const list = sids.map((s) => tabs.get(s));
    tabs.clear();
    for (const t of list) { tabs.set(t.sid, t); $('tabbar').appendChild(t.tabEl); }
  }
  const DRAG_TAB = 'application/x-nineterm-tab';
  let draggedTab = null;
  function dragTab(tab) {
    const node = tab.tabEl;
    const clear = () => node.classList.remove('drop-before', 'drop-after');
    const before = (e) => { const r = node.getBoundingClientRect(); return e.clientX < r.left + r.width / 2; };
    const ours = (e) => draggedTab && [...e.dataTransfer.types].includes(DRAG_TAB);
    node.draggable = true;
    node.addEventListener('dragstart', (e) => { draggedTab = tab; e.dataTransfer.setData(DRAG_TAB, '1'); e.dataTransfer.effectAllowed = 'move'; });
    node.addEventListener('dragend', () => { draggedTab = null; });
    node.addEventListener('dragover', (e) => {
      if (!ours(e)) return;
      e.preventDefault();
      clear();
      if (draggedTab !== tab) node.classList.add(before(e) ? 'drop-before' : 'drop-after');
    });
    node.addEventListener('dragleave', clear);
    node.addEventListener('drop', (e) => {
      clear();
      if (!ours(e)) return;
      e.preventDefault();
      orderTabs(TM.moveTo([...tabs.keys()], draggedTab.sid, tab.sid, before(e)));
    });
  }
  // 바꾼 이름은 탭에만 보인다. 승인 창과 확인 창에는 늘 접속 이름을 쓴다.
  const tabTitle = (tab) => tab.alias || tab.name;
  function showTabTitle(tab) {
    tab.titleEl.textContent = tabTitle(tab);
    tab.head.querySelector('.pane-name').textContent = tab.alias ? `${tab.alias} (${tab.name})` : tab.name;
    updateTabState(tab.sid);
  }
  async function renameTab(tab) {
    await fvAskName({ title: T('탭 이름 바꾸기'), where: `${tab.name} (${tab.label})`, value: tabTitle(tab), yes: T('바꾸기'), key: 'C' }, async (name) => {
      if ([...name].length > 40) return { ok: false, error: T('이름은 40자까지 쓸 수 있습니다.') };
      tab.alias = name.trim() === tab.name ? '' : name.trim();
      return { ok: true };
    });
    showTabTitle(tab);
  }
  async function closeTabs(list) {
    for (const t of list) if (tabs.has(t.sid)) await requestCloseTab(t.sid);
  }
  function showTabMenu(tab, x, y) {
    const list = [...tabs.values()];
    const dead = list.filter((t) => t.closed);
    const inSplit = split.sids.includes(tab.sid);
    showMenu(x, y, [
      { label: T('다시 접속'), key: keyText('reconnect'), mn: 'R', disabled: !tab.closed, run: () => reconnectTab(tab) },
      { label: T('같은 접속으로 새 탭'), key: keyText('dupTab'), mn: 'D', run: () => dupTab(tab) },
      { label: T('이름 바꾸기…'), key: 'F2', mn: 'N', run: () => renameTab(tab) },
      ...(tab.connId ? [] : [{ label: T('접속 목록에 저장…'), mn: 'S', run: () => openEditor({ ...tab.conn.quick, name: tab.name }, true) }]),
      { sep: true },
      inSplit ? { label: T('분할에서 빼기'), mn: 'U', run: () => splitRemove(tab.sid) }
        : { label: T('지금 탭 옆에 나란히 보기'), mn: 'E', disabled: tab.sid === activeSid || split.sids.length >= TM.MAX_PANES, run: () => splitAdd(tab.sid) },
      { sep: true },
      { label: T('닫기'), key: keyText('closeTab'), mn: 'C', run: () => requestCloseTab(tab.sid) },
      { label: T('다른 탭 모두 닫기'), mn: 'O', disabled: list.length < 2, run: () => closeTabs(list.filter((t) => t !== tab)) },
      { label: T('오른쪽 탭 모두 닫기'), mn: 'G', disabled: list[list.length - 1] === tab, run: () => closeTabs(list.slice(list.indexOf(tab) + 1)) },
      { label: T('끊긴 탭 모두 닫기'), mn: 'L', disabled: !dead.length, run: () => closeTabs(dead) },
    ]);
  }
  function dupTab(tab) {
    const c = tab.connId ? connections.find((x) => x.id === tab.connId) : tab.conn;
    if (c) connectTo(c, {});
    else notify(T('이 접속은 접속 목록에서 지워졌습니다.'), 'warn');
  }
  function reconnectTab(tab) {
    if (!tab.closed || tab.reconnecting) return;
    const c = tab.connId ? connections.find((x) => x.id === tab.connId) : tab.conn;
    if (!c) { notify(T('이 접속은 접속 목록에서 지워졌습니다.'), 'warn'); return; }
    connectTo(c, {}, tab);
  }

  // ---- 화면 분할: 탭을 네 칸까지 함께 보인다 ----
  // 지금 탭이 분할에 든 탭일 때만 나눠 보이고, 다른 탭을 고르면 그 탭만 보인다(분할은 기억한다).
  // 글자가 들어가는 칸은 늘 하나(테두리와 머리글로 표시)이며, 칸마다 제어 상태를 글자로 보인다.
  const split = { sids: [], rows: false };
  const splitShown = () => split.sids.length > 1 && split.sids.includes(activeSid);
  function shownTabs() {
    return (splitShown() ? split.sids : [activeSid]).map((s) => tabs.get(s)).filter(Boolean);
  }
  function layoutPanes() {
    const shown = shownTabs();
    const boxes = TM.layout(shown.length, split.rows);
    for (const t of tabs.values()) {
      const i = shown.indexOf(t);
      t.box.hidden = i < 0;
      t.box.classList.toggle('split', i >= 0 && shown.length > 1);
      t.box.classList.toggle('current', t.sid === activeSid);
      if (i < 0) continue;
      const b = boxes[i];
      Object.assign(t.box.style, { left: `${b.left}%`, top: `${b.top}%`, width: `${b.width}%`, height: `${b.height}%`, right: 'auto', bottom: 'auto' });
      updatePaneHead(t);
    }
    $('terminals').classList.toggle('split-on', shown.length > 1);
    if (syncOn && (shown.length < 2 || shown.map((t) => t.sid).join() !== syncOn)) setSync(false, T('화면 배치가 바뀌어 동시 입력을 껐습니다.'));
  }
  function updatePaneHead(tab) {
    const ct = tab.closed ? [T('연결 끊김'), ''] : controlText(tab);
    const node = tab.head.querySelector('.pane-ctl');
    node.textContent = ct[0] + (!tab.closed && info(tab.sid).auto ? T(' · 자동 승인') : '');
    node.className = `pane-ctl ${ct[1]}`;
    showEnv(tab.headEnv, connUI(tab.connId));
    tab.headSync.hidden = !syncOn;
  }
  function splitChanged(focus) {
    split.sids = split.sids.filter((s) => tabs.has(s));
    if (split.sids.length < 2) split.sids = [];
    if (activeSid) activate(activeSid, focus);
  }
  function splitAdd(sid) {
    if (!activeSid || sid === activeSid) return;
    if (!splitShown()) split.sids = [activeSid];
    if (split.sids.length >= TM.MAX_PANES) { notify(T`화면은 ${TM.MAX_PANES}칸까지 나눌 수 있습니다.`, 'warn'); return; }
    if (!split.sids.includes(sid)) split.sids.push(sid);
    setView('terminal');
    splitChanged(true);
  }
  function splitRemove(sid) {
    const next = split.sids.find((s) => s !== sid);
    split.sids = split.sids.filter((s) => s !== sid);
    if (split.sids.length < 2) split.sids = [];
    activate(sid === activeSid && next ? next : activeSid);
  }
  // 나란히 볼 탭을 고른다. 하나뿐이면 바로 나눈다.
  function splitPick() {
    if (!activeSid) return;
    const rest = [...tabs.values()].filter((t) => t.sid !== activeSid && !(splitShown() && split.sids.includes(t.sid)));
    if (!rest.length) { notify(T('나란히 볼 탭이 없습니다. 탭을 하나 더 여세요.')); return; }
    if (rest.length === 1) { splitAdd(rest[0].sid); return; }
    menuAtCenter(rest.map((t) => ({ label: tabTitle(t), key: t.label, run: () => splitAdd(t.sid) })));
  }
  function nextPane() {
    const list = shownTabs();
    if (list.length > 1) activate(list[(list.findIndex((t) => t.sid === activeSid) + 1) % list.length].sid);
  }
  function menuAtCenter(items) {
    const r = $('terminals').getBoundingClientRect();
    showMenu(r.left + r.width / 3, r.top + 60, items);
  }

  // ---- 동시 입력(사용자 전용): 친 글자를 나눠 놓은 모든 칸에 보낸다 ----
  // 모든 칸의 제어권이 사용자에게 있을 때만 켜지고, 하나라도 아니게 되면 저절로 꺼진다.
  // 다른 칸에는 '붙여넣기'로 표시해 보내므로 그 사이에 나타난 AI 제안을 승인하는 일이 없다.
  let syncOn = '';   // 켰을 때의 칸 목록(sid를 이은 글). 꺼져 있으면 빈 글자
  function syncReady() { return shownTabs().every((t) => !t.closed && info(t.sid).control === 'USER' && !info(t.sid).busy); }
  function setSync(on, why) {
    if (!!syncOn === !!on) return;
    const list = shownTabs();
    syncOn = on ? list.map((t) => t.sid).join() : '';
    for (const t of tabs.values()) updatePaneHead(t);
    const names = list.map((t) => t.name).join(', ');
    for (const t of on ? list : tabs.values()) if (on || t.synced) addActivity(t.sid, on ? T`동시 입력 켬: ${names}` : T('동시 입력 끔'), 'group');
    for (const t of tabs.values()) t.synced = !!on && list.includes(t);
    if (why) notify(why, 'warn');
    updateStatus();
  }
  function syncGuard() {
    if (syncOn && !syncReady()) setSync(false, T('제어권이 사용자에게 없는 칸이 생겨 동시 입력을 껐습니다.'));
    return !!syncOn;
  }
  function mirrorInput(tab, data) {
    if (TM.notTyped(data) || !syncGuard()) return;
    for (const t of shownTabs()) {
      if (t !== tab) enqueueInput(t.sid, 'paste', TM.cursorKey(data, t.term.modes.applicationCursorKeysMode));
    }
  }
  async function askSync() {
    if (syncOn) { setSync(false); return; }
    if (!splitShown()) { notify(T('먼저 화면을 나누세요. 나눠 놓은 칸에만 함께 입력합니다.')); return; }
    if (!syncReady()) { notify(T('연결이 끊겼거나 AI가 작업 중인 칸이 있어 켤 수 없습니다.'), 'warn'); return; }
    const list = shownTabs();
    const ok = await confirmDialog({
      title: T('동시 입력을 켤까요?'),
      lead: T`지금부터 치거나 붙여넣는 내용이 아래 ${list.length}개 서버에 모두 들어갑니다. 지우는 명령도 모든 서버에서 실행됩니다.`,
      body: list.map((t) => ({ text: `${t.name} (${t.label})${connUI(t.connId).envLabel ? ` · ${connUI(t.connId).envLabel}` : ''}`, strong: true })),
      yes: T('켜기'), key: 'T', danger: true,
    });
    if (ok && splitShown() && syncReady() && shownTabs().map((t) => t.sid).join() === list.map((t) => t.sid).join()) setSync(true);
  }

  function cycleTab(d) {
    const list = [...tabs.keys()];
    if (list.length < 2) return;
    const i = Math.max(0, list.indexOf(activeSid));
    activate(list[(i + d + list.length) % list.length]);
  }

  // AI가 승인 대기·실행 중인 탭은 닫기 전에 확인한다.
  function aiActive(sid) {
    const si = sinfo.get(sid);
    return !!(si && (si.busy || si.control !== 'USER'));
  }
  async function requestCloseTab(sid) {
    const tab = tabs.get(sid);
    if (!tab) return;
    if (!tab.closed && !aiActive(sid) && fvSending(sid)) {
      const ok = await confirmDialog({
        title: T('탭을 닫을까요?'),
        body: [T`'${tab.name}' 탭에서 파일 전송이 진행 중입니다.`, T('닫으면 연결을 끊고 전송을 멈춥니다. 기존 파일은 그대로입니다.')],
        yes: T('연결 끊고 닫기'), key: 'D', danger: true,
      });
      if (!ok) return;
    } else if (!tab.closed && aiActive(sid)) {
      const ok = await confirmDialog({
        title: T('탭을 닫을까요?'),
        body: [T`'${tab.name}' 탭에서 AI 작업이 진행 중입니다.`,
          T('닫으면 연결을 끊고 AI 작업을 취소합니다. 서버에서 이미 실행 중인 명령은 연결이 끊기면서 함께 멈출 수 있습니다.')],
        yes: T('연결 끊고 닫기'), key: 'D', danger: true,
      });
      if (!ok) return;
    } else if (!tab.closed && prefs.confirmClose) {
      const ok = await confirmDialog({
        title: T('탭을 닫을까요?'), body: [T`'${tab.name}' (${tab.label}) 연결을 끊고 탭을 닫습니다.`], yes: T('연결 끊고 닫기'), key: 'D',
      });
      if (!ok) return;
    }
    closeTab(sid);
  }

  // 탭 제목 옆 상태: 뒤쪽 탭의 승인 대기도 보이게 한다.
  const TAB_STATE = {
    AI_THINKING: [T('AI 생각 중'), 'ai'],
    AWAITING_APPROVAL: [T('승인 대기'), 'awaiting'],
    AWAITING_ANSWER: [T('답 대기'), 'awaiting'],
    AI_RUNNING: [T('AI 실행 중'), 'running'],
    AI_TRANSFERRING: [T('AI 전송 중'), 'running'],
  };
  function updateTabState(sid) {
    const tab = tabs.get(sid);
    if (!tab) return;
    const si = info(sid);
    let st = !tab.closed && TAB_STATE[si.control];
    if (st && si.inputWait && si.control === 'AI_RUNNING') st = [T('입력 대기'), 'awaiting'];
    if (st && si.origin === 'user') st = si.control === 'AI_TRANSFERRING' ? [si.deleting ? T('삭제 중') : T('전송 중'), 'running'] : [T('전송 확인'), 'awaiting'];
    if (!st && !tab.closed && fvSending(sid)) st = [T('전송 중'), 'running'];   // 전송은 제어 상태를 바꾸지 않는다
    if (!tab.box.hidden) updatePaneHead(tab);
    tab.stateEl.hidden = !st;
    if (st) { tab.stateEl.textContent = st[0]; tab.stateEl.className = `tab-state ${st[1]}`; }
    const real = tab.alias ? `${tab.name} (${tab.label})` : tab.label;
    tab.tabEl.title = st ? `${real} — ${st[0]}` : real;
    const asking = si.control === 'AWAITING_ANSWER';
    const typing = !!si.inputWait && si.control === 'AI_RUNNING';   // 실행 중인 명령이 입력을 기다린다
    const want = (asking || typing || si.control === 'AWAITING_APPROVAL') && sid !== activeSid;
    if (want && !tab.tabEl.classList.contains('attention')) {
      tab.tabEl.classList.add('attention');
      notify(T`'${tab.name}' 탭에서 ${asking ? T('AI가 답을') : typing ? T('실행 중인 명령이 입력을') : T('AI 제안이 승인을')} 기다립니다.`, 'warn', 8000);
    } else if (!want) tab.tabEl.classList.remove('attention');
  }

  // 앱 창이 뒤에 있으면 작업 표시줄이나 Windows 알림으로 부른다(설정의 [알림]). 문구는 코어가 정한다.
  // 자동 승인처럼 금방 지나가는 상태는 알리지 않도록 잠시 뒤에도 그대로인지 본다.
  function callUser(sid, kind, still) {
    if (document.hasFocus()) return;
    setTimeout(() => {
      if (tabs.has(sid) && still() && !document.hasFocus()) Promise.resolve(api().request_attention(sid, kind)).catch(() => {});
    }, 300);
  }

  function closeTab(sid) {
    const tab = tabs.get(sid);
    if (!tab) return;
    if (!tab.closed && apiReady) api().disconnect(sid);
    tabs.delete(sid);
    fvClosed(sid);
    const si = sinfo.get(sid);
    if (si && si.logEl) si.logEl.remove();
    if (si && si.anEl) si.anEl.remove();
    sinfo.delete(sid);
    tab.term.dispose();
    tab.box.remove();
    tab.tabEl.remove();
    if (tunnelTab === tab) closeTunnels();
    const beside = split.sids.includes(sid) ? split.sids.filter((s) => s !== sid) : [];
    split.sids = split.sids.filter((s) => s !== sid);
    if (split.sids.length < 2) split.sids = [];
    if (activeSid === sid) {
      activeSid = null;
      closeFind(false);
      const next = beside[0] || [...tabs.keys()].pop();
      if (next) activate(next);
      else { $('welcome').hidden = false; updateStatus(); }
    } else if (activeSid && beside.length) activate(activeSid, false);
    renderList();
  }

  function markClosed(sid, reason) {
    const tab = tabs.get(sid);
    if (!tab || tab.closed) return;
    tab.closed = true;
    tab.closedAt = Date.now();
    tab.tabEl.classList.add('closed');
    tab.term.write(T`\r\n\x1b[33m[연결 종료${reason ? ': ' + reason : ''}]\x1b[0m\r\n`);
    tab.term.write(`\x1b[33m${T('[Enter를 누르면 같은 탭에서 다시 접속합니다]')}\x1b[0m\r\n`);
    for (let i = inputQueue.length - 1; i >= 0; i--) {
      if (inputQueue[i].sid === sid) inputQueue.splice(i, 1);
    }
    const si = info(sid);
    si.control = 'USER'; si.busy = false; si.proposal = null; si.question = null;
    si.tunnels = []; si.log = ''; si.cwd = '';
    if (tunnelTab === tab) closeTunnels();
    syncGuard();
    fvClosed(sid);
    feLook();
    updateTabState(sid);
    renderList();
    updateStatus();
  }

  const MARK_TEXT = {
    off: [T('완료 감지: 꺼짐'), T('이 접속은 명령 완료 감지를 쓰지 않습니다(접속 수정에서 켤 수 있음).')],
    waiting: [T('완료 감지: 준비 중'), T('셸 프롬프트가 나오기를 기다리고 있습니다.')],
    applying: [T('완료 감지: 적용 중'), T('현재 셸에 설정 한 줄을 입력했습니다.')],
    active: [T('완료 감지: 켜짐'), T('명령의 끝과 종료 코드를 셸 표시(OSC 133)로 확인합니다.')],
    unavailable: [T('완료 감지: 추정 모드'),
      T('bash·zsh 프롬프트를 찾지 못했거나 표시가 오지 않았습니다. 명령의 끝은 프롬프트 모양과 출력이 멈춘 시간으로 추정하고, 종료 코드는 알 수 없습니다.')],
    skipped: [T('완료 감지: 적용 안 됨'),
      T('접속 직후 입력이 먼저 들어와 자동으로 적용하지 않았습니다. 빈 프롬프트에서 [완료 감지 적용]을 누르세요.')],
  };

  const INNER_TEXT = [T('완료 감지: 안쪽 셸에 없음'),
    T('sudo su, bash, ssh 등으로 연 안쪽 셸로 보입니다. 이 셸에서 AI를 쓰려면 빈 프롬프트에서 [완료 감지 적용]을 누르세요. 셸이 아닌 프로그램이면 누르지 마세요.')];

  function cmdText(cmd) {
    if (!cmd) return '';
    if (cmd.running) return T('명령 실행 중…');
    const sec = cmd.durationMs >= 100 ? T` · ${(cmd.durationMs / 1000).toFixed(1)}초` : '';
    if (cmd.status === 'done' && cmd.exitCode !== null) {
      return T`마지막 명령: 종료 코드 ${cmd.exitCode}${cmd.exitCode === 0 ? T(' (성공)') : T(' (실패)')}${sec}`;
    }
    return T`마지막 명령: 종료 코드 알 수 없음${sec}`;
  }

  function updateStatus() {
    const tab = activeSid && tabs.get(activeSid);
    const badge = $('marks-status');
    showEnv($('env-badge'), tab ? connUI(tab.connId) : {});
    if (!tab) {
      $('conn-status').textContent = T('연결 안 됨');
      $('btn-disconnect').disabled = true;
      $('btn-disconnect').textContent = T('연결 끊기');
      badge.hidden = true;
      $('cmd-status').textContent = '';
      $('btn-apply-marks').hidden = true;
      $('telnet-badge').hidden = true;
      for (const id of ['sync-badge', 'log-badge', 'btn-tunnels', 'btn-reconnect']) $(id).hidden = true;
      $('btn-tools').disabled = true;
      updateActivityView(null);
      updateAnalysisView(null);
      updateAI(null);
      return;
    }
    $('conn-status').textContent = tab.closed ? T`연결 끊김: ${tab.label}` : T`연결됨: ${tab.label}`;
    $('conn-status').title = $('conn-status').textContent;
    // 이미 끊긴 탭은 같은 버튼으로 닫을 수 있게 한다.
    $('btn-disconnect').disabled = false;
    $('btn-disconnect').textContent = tab.closed ? T('탭 닫기') : T('연결 끊기');
    $('btn-reconnect').hidden = !tab.closed;
    $('btn-tools').disabled = false;

    const si = info(tab.sid);
    $('sync-badge').hidden = !syncOn;
    $('sync-badge').textContent = syncOn ? T`동시 입력: ${shownTabs().length}칸` : '';
    $('log-badge').hidden = !si.log;
    $('log-badge').title = si.log || '';
    const tn = si.tunnels || [];
    $('btn-tunnels').hidden = tab.closed || !tn.length;
    $('btn-tunnels').textContent = tn.some((t) => t.error) ? T`터널 ${tn.filter((t) => t.on).length}/${tn.length} (오류)` : T`터널 ${tn.filter((t) => t.on).length}/${tn.length}`;
    const mt = !tab.closed && MARK_TEXT[si.marks];
    badge.hidden = !mt;
    // 안쪽 셸(sudo su 등)의 프롬프트로 보인다: 바깥 셸에만 감지가 켜져 있다
    const inner = !tab.closed && si.marks === 'active' && !!si.innerShell && si.control === 'USER';
    if (inner) { badge.textContent = INNER_TEXT[0]; badge.title = INNER_TEXT[1]; badge.dataset.state = 'skipped'; }
    else if (mt) { badge.textContent = mt[0]; badge.title = mt[1]; badge.dataset.state = si.marks; }
    const ct = tab.closed ? '' : cmdText(si.cmd);
    $('cmd-status').textContent = ct;
    $('cmd-status').classList.toggle('failed', !!(si.cmd && !si.cmd.running &&
      !(si.cmd.status === 'done' && si.cmd.exitCode === 0)));
    $('btn-apply-marks').hidden = tab.closed || !(inner || si.marks === 'unavailable' || si.marks === 'skipped');
    $('telnet-badge').hidden = tab.protocol !== 'telnet';
    updateActivityView(tab);
    updateAnalysisView(tab);
    updateAI(tab);
  }

  $('btn-apply-marks').addEventListener('click', async () => {
    const sid = activeSid;
    const tab = sid && tabs.get(sid);
    if (!tab || tab.closed || !apiReady) return;
    $('btn-apply-marks').disabled = true;
    try {
      const res = await api().apply_shell_marks(sid);
      if (!res.ok) notify(res.error, 'error');
    } finally {
      $('btn-apply-marks').disabled = false;
      tab.term.focus();
    }
  });

  // [연결 끊기]는 탭의 ×와 같이 연결을 끊고 탭도 닫는다. 이미 끊긴 탭에서는 [탭 닫기]가 된다.
  $('btn-disconnect').addEventListener('click', () => {
    if (activeSid) requestCloseTab(activeSid);
  });

  $('btn-reconnect').addEventListener('click', () => { const t = tabs.get(activeSid); if (t) reconnectTab(t); });

  new ResizeObserver(() => fitActive()).observe($('terminals'));

  // ================= 순서 보장 전송 큐 =================
  const inputQueue = [];   // {sid, kind, data}
  let inputBusy = false;

  function enqueueInput(sid, kind, data) {
    const tab = tabs.get(sid);
    if (!tab || tab.closed || !data) return;
    const last = inputQueue[inputQueue.length - 1];
    if (last && last.kind === kind && last.sid === sid) last.data += data;
    else inputQueue.push({ kind, data, sid });
    pumpInput();
  }

  function pumpInput() {
    if (inputBusy || !apiReady || inputQueue.length === 0) return;
    const item = inputQueue.shift();
    inputBusy = true;
    const call = item.kind === 'binary'
      ? api().send_binary(item.sid, item.data)
      : api().send_input(item.sid, item.data, item.kind === 'paste');
    Promise.resolve(call).catch(() => {}).finally(() => { inputBusy = false; pumpInput(); });
  }

  const ackPending = new Map();
  let ackBusy = false;
  function addAck(s, n) {
    ackPending.set(s, (ackPending.get(s) || 0) + n);
    pumpAck();
  }
  function pumpAck() {
    if (ackBusy || !apiReady || ackPending.size === 0) return;
    const [s, n] = ackPending.entries().next().value;
    ackPending.delete(s);
    ackBusy = true;
    Promise.resolve(api().ack(s, n)).catch(() => {})
      .finally(() => { ackBusy = false; pumpAck(); });
  }

  // ================= 코어 → 화면 =================
  function b64ToBytes(b64) {
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }

  // 접속 응답보다 출력이 먼저 올 수 있어, 탭이 생기기 전 출력은 잠시 모아 둔다.
  const earlyOutput = new Map();

  function onOutput(s, b64) {
    const bytes = b64ToBytes(b64);
    const tab = tabs.get(s);
    if (!tab) {
      if (connectingCount > 0) {
        const list = earlyOutput.get(s) || [];
        list.push(bytes);
        earlyOutput.set(s, list);
      } else {
        addAck(s, bytes.length);
      }
      return;
    }
    tab.term.write(bytes, () => addAck(s, bytes.length));
  }

  function flushEarly(tab) {
    const list = earlyOutput.get(tab.sid);
    earlyOutput.delete(tab.sid);
    for (const bytes of list || []) tab.term.write(bytes, () => addAck(tab.sid, bytes.length));
  }

  // 접속이 모두 끝났는데 탭이 없는 세션의 출력은 버리고 ack만 보낸다.
  function dropOrphanOutput() {
    if (connectingCount > 0) return;
    for (const s of [...sinfo.keys()]) if (!tabs.has(s)) sinfo.delete(s);
    for (const [s, list] of earlyOutput) {
      if (tabs.has(s)) continue;
      for (const bytes of list) addAck(s, bytes.length);
      earlyOutput.delete(s);
    }
  }

  function onEvent(b64) {
    let ev;
    try { ev = JSON.parse(new TextDecoder().decode(b64ToBytes(b64))); } catch (_) { return; }
    if (ev.type === 'hostKeyConfirm') showHostKeyConfirm(ev);
    else if (ev.type === 'authPrompt') askAuth(ev);
    else if (['log', 'cwd', 'tunnels'].includes(ev.type)) { if (typeof ev.sid === 'string') onSessionEvent(ev); }
    else if (ev.type === 'confirmExit') confirmExit(Array.isArray(ev.files) ? ev.files.map(String) : []);
    else if (ev.type === 'compareClose') closeCompare().then((ok) => { if (ok && ev.exit) api().exit_app(); });
    else if (ev.type === 'editExit') feClose().then(async (ok) => { if (ok && (await closeCompare())) api().exit_app(); });
    else if (ev.type === 'osDrop') fvDropped(ev);
    else if (ev.type === 'closed') markClosed(ev.sid, ev.reason);
    else if (ev.type === 'marks') {
      if (typeof ev.sid !== 'string' || !(ev.state in MARK_TEXT)) return;
      info(ev.sid).marks = ev.state;
      if (ev.sid === activeSid) updateStatus();
    } else if (ev.type === 'innershell') {
      if (typeof ev.sid !== 'string') return;
      info(ev.sid).innerShell = !!ev.on;
      if (ev.sid === activeSid) updateStatus();
    } else if (ev.type === 'command') {
      if (typeof ev.sid !== 'string') return;
      info(ev.sid).cmd = ev.phase === 'start'
        ? { running: true }
        : { running: false, status: ev.status,
            exitCode: Number.isInteger(ev.exitCode) ? ev.exitCode : null,
            durationMs: Number(ev.durationMs) || 0 };
      if (ev.sid === activeSid) updateStatus();
    } else if (ev.type === 'control') {
      if (typeof ev.sid !== 'string' || !(ev.state in CONTROL_TEXT)) return;
      const si = info(ev.sid);
      si.control = ev.state;
      si.origin = typeof ev.origin === 'string' ? ev.origin : '';
      if (ev.state !== 'AWAITING_APPROVAL') si.proposal = null;
      if (ev.state !== 'AWAITING_ANSWER') si.question = null;
      if (ev.state !== 'AI_RUNNING' && ev.state !== 'AWAITING_APPROVAL') si.inputWait = null;
      syncGuard();
      if (ev.state === 'USER') setTimeout(() => fvPump(ev.sid), 0);
      if (ev.state === 'AWAITING_APPROVAL' && si.origin !== 'user') callUser(ev.sid, 'approval', () => si.control === 'AWAITING_APPROVAL');
      if (ev.state === 'AWAITING_ANSWER') callUser(ev.sid, 'question', () => si.control === 'AWAITING_ANSWER');
      updateTabState(ev.sid);
      if (ev.sid === activeSid) updateStatus();
    } else if (ev.type === 'inputwait') {
      // AI가 실행한 명령이 입력을 기다린다: 이때 터미널에 답해도 AI 작업은 이어진다
      if (typeof ev.sid !== 'string') return;
      info(ev.sid).inputWait = ev.on ? { secret: !!ev.secret } : null;
      if (ev.on) callUser(ev.sid, 'input', () => !!info(ev.sid).inputWait && info(ev.sid).control === 'AI_RUNNING');
      updateTabState(ev.sid);
      if (ev.sid === activeSid) updateStatus();
    } else if (ev.type === 'aimode') {
      if (typeof ev.sid !== 'string') return;
      info(ev.sid).auto = !!ev.auto;
      updateTabState(ev.sid);
      if (ev.sid === activeSid) updateStatus();
    } else if (ev.type === 'mask') {
      if (typeof ev.sid !== 'string') return;
      info(ev.sid).mask = !!ev.on;
      if (ev.sid === activeSid) updateStatus();
    } else if (ev.type === 'ai') {
      if (typeof ev.sid === 'string') onAIEvent(ev);
    }
  }

  // 창을 닫으려는데 AI가 만들거나 고친 뒤 올리지 않은 파일이 있다. 앱을 끝내면 지워지므로 먼저 묻는다.
  async function confirmExit(files) {
    const shown = files.slice(0, 15);
    const ok = await confirmDialog({
      title: T`올리지 않은 파일 ${files.length}개가 지워집니다`,
      lead: T('AI가 만들거나 고쳤지만 서버에 올리지 않은 임시 파일입니다. 필요하면 취소하고 다른 곳에 복사해 두세요.'),
      body: [...shown, ...(files.length > shown.length ? [T`… 외 ${files.length - shown.length}개`] : [])],
      yes: T('지우고 끝내기'), key: 'D', danger: true,
    });
    if (ok && (await feClose()) && (await closeCompare())) api().exit_app();
  }

  // ================= 접속 목록 =================
  let connections = [];

  // 접속 오류·경고는 접속 목록 아래에 보인다. 목록이 접혀 있으면 펴서 놓치지 않게 한다.
  function setSidebarError(msg) {
    $('sidebar-error').textContent = msg || '';
    if (msg && $('sidebar').hidden) setLeft(true);
  }

  async function refreshList() {
    if (!apiReady) return;
    const res = await api().list_connections();
    if (!res.ok) { setSidebarError(res.error); return; }
    connections = res.items;
    renderList();
    for (const t of tabs.values()) applyTermPrefs(t);
    fitActive();
    updateStatus();
  }

  function openConnIds() {
    const ids = new Set();
    for (const t of tabs.values()) if (!t.closed && t.connId !== undefined) ids.add(t.connId);
    return ids;
  }

  const ICON_EDIT = 'M4 20l1-4L16 5l3 3L8 19zM13.5 7.5l3 3';
  const ICON_UPLOAD = 'M12 16V4M7 9l5-5 5 5M4 20h16';
  const ICON_DOWNLOAD = 'M12 4v12M7 11l5 5 5-5M4 20h16';
  const ICON_DELETE = 'M4 7h16M9 7V4h6v3M6.5 7l1 13h9l1-13M10 11v5.5M14 11v5.5';

  // 아이콘 버튼에 넣는 선 그림. 뜻은 버튼의 title과 aria-label 글자로도 알린다.
  function lineIcon(d) {
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', d);
    svg.appendChild(path);
    return svg;
  }

  const findConn = typeAhead();
  const encodingName = (v) => { const o = [...$('f-encoding').options].find((x) => x.value === v); return o ? o.textContent : v; };
  const protoNote = (c) => (c.protocol === 'telnet' ? T(' · 암호화 안 됨') : '');
  // 목록에서 옮겨 다니는 키(폴더 줄과 접속 줄이 함께 쓴다). 처리했으면 true.
  function listKeys(e, li) {
    const ul = $('conn-list');
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const sib = e.key === 'ArrowDown' ? li.nextElementSibling : li.previousElementSibling;
      if (sib) sib.focus();
      else if (e.key === 'ArrowUp') $('conn-find').focus();
    } else if (e.key === 'Home' || e.key === 'End') (e.key === 'Home' ? ul.firstElementChild : ul.lastElementChild).focus();
    else {
      const all = [...ul.children];
      const i = findConn(e, all.map((x) => x.querySelector('.conn-name').textContent), all.indexOf(li));
      if (i === null) return false;
      if (i >= 0) all[i].focus();
    }
    e.preventDefault();
    return true;
  }
  function toggleGroup(name) {
    const shut = prefs.groupsClosed.includes(name);
    setPref('groupsClosed', shut ? prefs.groupsClosed.filter((x) => x !== name) : [...prefs.groupsClosed, name].slice(-500));
    renderList();
  }
  function groupItem(r) {
    const li = el('li', 'conn-group');
    li.tabIndex = 0;
    li.dataset.group = r.group;
    li.setAttribute('role', 'button');
    li.setAttribute('aria-expanded', String(!r.closed));
    li.append(el('span', 'conn-name', r.group), el('span', 'n', `(${r.count})`));
    li.addEventListener('click', () => toggleGroup(r.group));
    const menu = (x, y) => showMenu(x, y, [
      { label: r.closed ? T('펼치기') : T('접기'), key: 'Enter', mn: 'O', run: () => toggleGroup(r.group) },
      { label: T('폴더 이름 바꾸기…'), key: 'F2', mn: 'N', run: () => renameGroup(r.group) },
      { label: T('이 폴더에 새 접속…'), mn: 'A', run: () => { openEditor(null); $('f-group').value = r.group; } },
    ]);
    li.addEventListener('contextmenu', (e) => { e.preventDefault(); li.focus(); menu(e.clientX, e.clientY); });
    li.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ' || e.key === (r.closed ? 'ArrowRight' : 'ArrowLeft')) { e.preventDefault(); toggleGroup(r.group); }
      else if (e.key === 'F2') { e.preventDefault(); renameGroup(r.group); }
      else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) { e.preventDefault(); const b = li.getBoundingClientRect(); menu(b.left + 20, b.bottom); }
      else listKeys(e, li);
    });
    return li;
  }
  async function renameGroup(name) {
    await fvAskName({ title: T('폴더 이름 바꾸기'), where: name, value: name, yes: T('바꾸기'), key: 'C' }, (to) => api().rename_group(name, to));
    refreshList();
  }
  async function moveToGroup(c) {
    const names = [...new Set(connections.map((x) => x.group).filter((g) => g && g !== c.group))].sort((a, b) => a.localeCompare(b));
    const put = async (g) => { const r = await api().set_conn_group(c.id, g); if (!r.ok) setSidebarError(r.error); refreshList(); };
    const items = names.map((g) => ({ label: g, run: () => put(g) }));
    if (c.group) items.push({ label: T('폴더에서 빼기'), run: () => put('') });
    if (items.length) items.push({ sep: true });
    items.push({ label: T('새 폴더…'), run: () => fvAskName({ title: T('새 폴더'), where: c.name, value: '', yes: T('옮기기'), key: 'M' },
      async (g) => { const r = await api().set_conn_group(c.id, g); if (r.ok) refreshList(); return r; }) });
    const li = [...$('conn-list').children].find((x) => x.dataset.connId === String(c.id));
    const b = (li || $('conn-list')).getBoundingClientRect();
    showMenu(b.left + 20, b.bottom, items);
  }

  // ---- 찾기와 빠른 접속 ----
  // 주소로 적은 것이 분명하면(user@host) 저장하지 않고 바로 접속하고, 아니면 찾은 접속으로 간다.
  function quickConn() {
    const q = TM.parseQuick($('conn-find').value, prefs.newUser, prefs.newPort);
    if (!q) return null;
    const host = q.host.includes(':') ? `[${q.host}]` : q.host;
    const label = `${q.protocol === 'telnet' ? 'telnet://' : ''}${q.username ? `${q.username}@` : ''}${host}${q.port === (q.protocol === 'telnet' ? 23 : 22) ? '' : `:${q.port}`}`;
    return { sure: q.sure, conn: { id: null, name: label, label, protocol: q.protocol,
      quick: { protocol: q.protocol, host: q.host, port: q.port, username: q.username, auth: 'password', encoding: prefs.newEncoding } } };
  }
  function connectQuick() {
    const q = quickConn();
    if (!q) return;
    if (q.conn.protocol === 'ssh' && !q.conn.quick.username) { setSidebarError(T('사용자 이름을 함께 적으세요. 예: root@web-01')); return; }
    $('conn-find').value = '';
    renderList();
    connectTo(q.conn, {});
  }
  $('conn-find').addEventListener('input', () => renderList());
  $('conn-find').addEventListener('keydown', (e) => {
    if (e.isComposing) return;
    const first = $('conn-list').querySelector('.conn-item');
    if (e.key === 'Enter') {
      e.preventDefault();
      const q = quickConn();
      if (q && (q.sure || !first)) connectQuick();
      else if (first && $('conn-find').value.trim()) first.focus();
    } else if (e.key === 'ArrowDown' && $('conn-list').firstElementChild) { e.preventDefault(); $('conn-list').firstElementChild.focus(); }
    else if (e.key === 'Escape' && $('conn-find').value) { e.preventDefault(); e.stopPropagation(); $('conn-find').value = ''; renderList(); }
  });
  $('conn-quick').addEventListener('click', connectQuick);
  $('btn-conn-more').addEventListener('click', () => {
    const r = $('btn-conn-more').getBoundingClientRect();
    showMenu(r.left, r.bottom + 2, [
      { label: T('접속 가져오기…'), mn: 'I', run: openImport },
      { label: T('접속 내보내기…'), mn: 'E', disabled: !connections.length, run: exportConns },
    ]);
  });
  async function exportConns() {
    const r = await api().export_connections();
    if (r.ok) notify(T`접속 ${r.count}개를 저장했습니다(비밀번호와 키 내용은 넣지 않음): ${r.path}`);
    else if (!r.cancelled) notify(r.error, 'error');
  }

  function renderList() {
    const ul = $('conn-list');
    const at = document.activeElement && ul.contains(document.activeElement) ? document.activeElement.dataset : {};
    const focusedId = at.connId;
    ul.replaceChildren();
    $('conn-empty').hidden = connections.length > 0;
    const query = $('conn-find').value;
    const rows = TM.connRows(connections, prefs.groupsClosed, query);
    const quick = query.trim() ? quickConn() : null;
    $('conn-quick').hidden = !(quick && (quick.sure || !rows.length));
    $('conn-quick').textContent = quick ? T`바로 접속: ${quick.conn.label}` : '';
    $('conn-none').hidden = !(connections.length && !rows.length && $('conn-quick').hidden);
    $('conn-groups').replaceChildren(...[...new Set(connections.map((x) => x.group).filter(Boolean))].map((g) => { const o = el('option'); o.value = g; return o; }));
    const open = openConnIds();
    for (const row of rows) {
      if (!row.conn) {
        const g = groupItem(row);
        ul.appendChild(g);
        if (at.group === row.group) g.focus();
        continue;
      }
      const c = row.conn;
      const li = document.createElement('li');
      li.className = `conn-item${c.group ? ' in-group' : ''}`;
      li.tabIndex = 0;
      li.dataset.connId = String(c.id);
      li.setAttribute('role', 'button');
      if (open.has(c.id)) li.classList.add('open');
      if (connectingIds.has(c.id)) li.classList.add('busy');
      const via = c.jump ? T` · ${(connections.find((x) => x.id === c.jump) || {}).name || '?'} 경유` : '';
      li.title = T`${c.label + via} — 두 번 누르거나 Enter로 접속${open.has(c.id) ? T(' (열려 있음: 새 탭으로 하나 더 엽니다)') : ''}`;
      const text = document.createElement('span');
      text.className = 'conn-text';
      const name = document.createElement('span');
      name.className = 'conn-name';
      name.textContent = c.name;
      if (c.ui && c.ui.envLabel) {
        const tag = el('span');
        showEnv(tag, c.ui);
        name.appendChild(tag);
      }
      const label = document.createElement('span');
      label.className = 'conn-label';
      label.textContent = connectingIds.has(c.id) ? T('접속 중…')
        : c.label + protoNote(c) + (c.encoding === 'utf-8' ? '' : ` · ${encodingName(c.encoding)}`) + via;
      text.append(name, label);
      const edit = document.createElement('button');
      edit.type = 'button';
      edit.tabIndex = -1;
      edit.title = T('수정 (F2)');
      edit.appendChild(lineIcon(ICON_EDIT));
      edit.setAttribute('aria-label', T`${c.name} 수정`);
      const del = document.createElement('button');
      del.type = 'button';
      del.tabIndex = -1;
      del.title = T('삭제 (Delete)');
      del.appendChild(lineIcon(ICON_DELETE));
      del.setAttribute('aria-label', T`${c.name} 삭제`);
      li.append(text, edit, del);
      // 한 번 누르면 고르기만 하고, 두 번 누르거나 Enter로 접속한다(실수로 접속하지 않게).
      li.addEventListener('dblclick', (e) => { if (edit.contains(e.target) || del.contains(e.target)) return; connectTo(c, {}); });
      li.addEventListener('keydown', (e) => {
        if (e.target !== li) return;
        if (e.key === 'Enter') { e.preventDefault(); connectTo(c, {}); }
        else if (e.key === 'Delete') { e.preventDefault(); deleteConnection(c); }
        else if (e.key === 'F2') { e.preventDefault(); openEditor(c); }
        else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
          e.preventDefault();
          const r = li.getBoundingClientRect();
          showConnMenu(c, r.left + 20, r.bottom);
        } else listKeys(e, li);
      });
      li.addEventListener('contextmenu', (e) => { e.preventDefault(); li.focus(); showConnMenu(c, e.clientX, e.clientY); });
      edit.addEventListener('click', (e) => { e.stopPropagation(); openEditor(c); });
      del.addEventListener('click', (e) => { e.stopPropagation(); deleteConnection(c); });
      ul.appendChild(li);
      if (focusedId === String(c.id)) li.focus();
    }
  }

  function showConnMenu(c, x, y) {
    showMenu(x, y, [
      { label: T('접속'), key: 'Enter', mn: 'C', run: () => connectTo(c, {}) },
      { label: T('수정'), key: 'F2', mn: 'E', run: () => openEditor(c) },
      { label: T('복제해서 새 접속 만들기…'), mn: 'P', run: () => openEditor(c, true) },
      { label: T('폴더로 옮기기…'), mn: 'F', run: () => moveToGroup(c) },
      { label: T('작업 지침 편집'), mn: 'G', run: () => openAISettings('guide', { connId: c.id, name: c.name }) },
      { sep: true },
      { label: T('삭제'), key: 'Delete', mn: 'D', danger: true, run: () => deleteConnection(c) },
    ]);
  }

  async function deleteConnection(c) {
    const ok = await confirmDialog({
      title: T('접속을 삭제할까요?'),
      body: [`'${c.name}' (${c.label})`, T('저장된 비밀번호와 키 암호도 Windows 자격 증명 관리자에서 함께 지웁니다.'),
        T('열려 있는 탭은 그대로 유지됩니다.')],
      yes: T('삭제'), key: 'D', danger: true,
    });
    if (!ok) return;
    const res = await api().delete_connection(c.id);
    if (!res.ok) { setSidebarError(res.error); return; }
    setSidebarError('');
    refreshList();
  }

  $('btn-add').addEventListener('click', () => openEditor(null));

  // ================= 접속 =================
  let connectingCount = 0;
  const connectingIds = new Set();

  function currentSize() {
    const tab = activeSid && tabs.get(activeSid);
    return tab ? { cols: tab.term.cols, rows: tab.term.rows } : { cols: 100, rows: 30 };
  }

  // c: 접속 목록의 항목, 또는 저장하지 않는 접속({id: null, quick: {...}})
  // secretOpts: 입력한 비밀 {password?, passphrase?, remember?, hops?: {접속 번호: 비밀}}
  // again: 같은 탭에서 다시 접속할 때 그 탭
  async function connectTo(c, secretOpts, again) {
    const key = c.id ?? c;
    if (!apiReady || connectingIds.has(key)) return;
    connectingIds.add(key);
    if (again) again.reconnecting = true;
    connectingCount++;
    renderList();
    setSidebarError('');
    $('conn-status').textContent = T`접속 중: ${c.label}…`;
    let res;
    try {
      const size = again ? { cols: again.term.cols, rows: again.term.rows } : currentSize();
      res = await api().connect(c.id, { ...secretOpts, ...(c.quick ? { quick: c.quick } : {}), ...size });
    } catch (_) {
      res = { ok: false, error: T('접속 중 오류가 발생했습니다.') };
    } finally {
      connectingIds.delete(key);
      connectingCount--;
      if (again) again.reconnecting = false;
    }
    // 입력받은 비밀은 바로 버린다. 거쳐 가는 서버의 비밀을 더 물을 때만 그때까지 쥐고 있는다.
    if (!res.needSecret) dropSecrets(secretOpts);
    if (res.ok) {
      const old = again && tabs.get(again.sid) === again && again.closed;
      const tab = old ? rebindTab(again, res) : openTab(res, c);
      tab.remote = { user: res.user, host: res.host, port: res.port };
      flushEarly(tab);
      if (old) feLook();
      if (prefs.sidebarAutoHide && !old) setLeft(false);   // 접속하면 접속 목록을 접는다(왼쪽 탭으로 다시 열 수 있음)
      dropOrphanOutput();
      if (res.warning) notify(res.warning, 'warn');
      if (res.telnetWarning) notify(res.telnetWarning, 'warn', 12000);
      refreshList();
      return;
    }
    renderList();
    dropOrphanOutput();
    updateStatus();
    if (res.needSecret) { showSecretPrompt(c, res, secretOpts || {}, again); return; }
    if (res.cancelled) { focusTerm(); return; }
    setSidebarError(res.error || T('접속하지 못했습니다.'));
    if (res.hostKeyChanged) showHostKeyChanged(res.hostKeyChanged);
  }

  // ================= 비밀번호 입력 대화상자 =================
  let secretTarget = null;
  function dropSecrets(opts) {
    if (!opts) return;
    for (const o of [opts, ...Object.values(opts.hops || {})]) { o.password = ''; o.passphrase = ''; }
  }

  // res: {needSecret, error?, storedSecretFailed?, secretFor?: {id, name}}. secretFor가 있으면 거쳐 가는 서버의 비밀이다.
  function showSecretPrompt(c, res, opts, again) {
    const kind = res.needSecret;
    const hop = res.secretFor && res.secretFor.id !== c.id ? res.secretFor : null;
    const storedFailed = res.storedSecretFailed;
    const error = res.error;
    secretTarget = { c, kind, hop, opts, again };
    $('secret-title').textContent = kind === 'password' ? T('비밀번호 입력') : T('키 암호 입력');
    $('secret-target').textContent = hop ? T`${hop.name} (점프 호스트 → ${c.name})` : `${c.name} (${c.label})`;
    $('secret-remember-row').hidden = !hop && !c.id;   // 저장하지 않는 접속은 비밀번호도 저장하지 않는다
    $('secret-reason').textContent = storedFailed
      ? T`저장된 ${kind === 'password' ? T('비밀번호') : T('키 암호')}로 인증하지 못했습니다. 다시 입력하세요.`
      : (error || '');
    $('secret-value').value = '';
    $('secret-remember').checked = !!storedFailed;
    $('modal-secret').hidden = false;
    $('secret-value').focus();
  }

  function closeSecretPrompt() {
    if (secretTarget && !secretTarget.sent) dropSecrets(secretTarget.opts);
    resetPasswordViews();
    $('secret-value').value = '';
    $('modal-secret').hidden = true;
    secretTarget = null;
  }

  $('secret-form').addEventListener('submit', (e) => {
    e.preventDefault();
    if (!secretTarget) return;
    const { c, kind, hop, opts, again } = secretTarget;
    const typed = { [kind]: $('secret-value').value, remember: $('secret-remember').checked };
    if (hop) opts.hops = { ...opts.hops, [hop.id]: typed };
    else Object.assign(opts, typed);
    secretTarget.sent = true;
    closeSecretPrompt();
    connectTo(c, opts, again);
  });
  $('secret-cancel').addEventListener('click', closeSecretPrompt);

  // ================= 접속 추가·수정 대화상자 =================
  const editForm = $('edit-form');
  let editing = null;   // 수정 중인 항목(새 항목이면 null)

  function currentAuth() { return editForm.querySelector('input[name="auth"]:checked').value; }
  function currentProtocol() { return editForm.querySelector('input[name="protocol"]:checked').value; }
  // 텔넷: 로그인은 터미널에서 직접 하므로 인증 칸을 숨기고 사용자 이름은 선택으로 둔다.
  function syncProtocolFields(changed) {
    const telnet = currentProtocol() === 'telnet';
    const serial = currentProtocol() === 'serial';
    $('auth-block').hidden = telnet || serial;
    $('telnet-warn').hidden = !telnet;
    $('serial-block').hidden = $('user-row').hidden = false;
    $(serial ? 'user-row' : 'serial-block').hidden = true;
    $('f-host-label').textContent = serial ? T('시리얼 포트 (예: COM3)') : T('호스트');
    if (serial) {
      $('f-host').setAttribute('list', 'serial-ports');
      api().list_serial_ports().then((r) => {
        $('serial-ports').replaceChildren(...r.items.map((p) => { const o = el('option'); o.value = p; return o; }));
        if (r.items.length === 1 && currentProtocol() === 'serial' && !$('f-host').value) $('f-host').value = r.items[0];
      }).catch(() => {});
    } else $('f-host').removeAttribute('list');
    $('f-port').disabled = serial;
    $('f-user').required = !telnet && !serial;
    $('f-user-label').textContent = telnet ? T('사용자 (선택, 표시용)') : T('사용자');
    $('f-user').placeholder = telnet ? T('로그인은 접속 후 터미널에서') : '';
    if (changed) {
      const port = $('f-port').value.trim();
      if (telnet && ['', '22', String(prefs.newPort)].includes(port)) $('f-port').value = 23;
      if (!telnet && !serial && (port === '' || port === '23')) $('f-port').value = prefs.newPort;
    }
  }
  editForm.querySelectorAll('input[name="protocol"]').forEach((r) => r.addEventListener('change', () => syncProtocolFields(true)));
  function syncAuthFields() {
    const key = currentAuth() === 'key';
    $('auth-key').hidden = !key;
    $('auth-password').hidden = currentAuth() !== 'password';
    $('auth-agent').hidden = currentAuth() !== 'agent';
    $('f-password').disabled = !$('f-save-password').checked;
    $('f-passphrase').disabled = !$('f-save-passphrase').checked;
    if ($('f-password').disabled) $('f-password').value = '';
    if ($('f-passphrase').disabled) $('f-passphrase').value = '';
  }
  editForm.querySelectorAll('input[name="auth"]').forEach((r) => r.addEventListener('change', syncAuthFields));
  $('f-save-password').addEventListener('change', syncAuthFields);
  $('f-save-passphrase').addEventListener('change', syncAuthFields);

  // copy: c의 내용을 채운 새 접속을 만든다(비밀번호는 복사하지 않는다)
  let editTunnels = null;   // 복제할 때 함께 저장할 터널. 수정할 때는 보내지 않아 그대로 둔다
  function openEditor(c, copy) {
    editing = copy ? null : c;
    editTunnels = copy ? c.tunnels || [] : null;
    $('edit-title').textContent = editing ? T('접속 수정') : T('새 접속');
    $('f-name').value = !c ? '' : copy && c.id ? [...T`${c.name} 복사`].slice(0, 100).join('') : c.name;
    $('f-group').value = (c && c.group) || '';
    const s = (c && c.serial) || { baud: 9600, data: 8, parity: 'none', stop: 1, flow: 'none' };
    for (const k of ['baud', 'data', 'parity', 'stop', 'flow']) $(`f-${k}`).value = String(s[k]);
    const none = el('option', null, T('없음 (바로 접속)'));
    none.value = '';
    $('f-jump').replaceChildren(none, ...connections.filter((x) => x.protocol === 'ssh' && !(editing && x.id === editing.id)).map((x) => {
      const o = el('option', null, `${x.name} (${x.label})`);
      o.value = String(x.id);
      return o;
    }));
    $('f-jump').value = c && c.jump ? String(c.jump) : '';
    $('f-host').value = c ? c.host : '';
    $('f-user').value = c ? c.username : prefs.newUser;
    $('f-port').value = c && c.port ? c.port : prefs.newPort;
    editForm.querySelector(`input[name="protocol"][value="${(c && c.protocol) || 'ssh'}"]`).checked = true;
    $('f-aggregate-only').checked = !!(c && c.aggregate_only);
    editForm.querySelector(`input[name="auth"][value="${c && c.agent ? 'agent' : c && c.auth === 'key' ? 'key' : 'password'}"]`).checked = true;
    $('f-keypath').value = c && c.key_path ? c.key_path : '';
    $('f-encoding').value = c ? c.encoding : prefs.newEncoding;
    $('f-shell-marks').checked = c ? c.shell_integration !== false : true;
    $('f-ai-enabled').checked = c ? c.ai_enabled !== false : true;
    $('f-guide-path').value = c && c.guide_path ? c.guide_path : '';
    const ui = (c && c.ui) || {};
    $('f-env-label').value = ui.envLabel || '';
    $('f-env-color').value = ui.envColor || '';
    fillSchemes($('f-scheme'), prefs.schemes, T('앱 설정을 따름'));
    $('f-scheme').value = ui.scheme && P.findScheme(ui.scheme, prefs.schemes).id === ui.scheme ? ui.scheme : '';
    $('f-term-font').value = ui.termFont || '';
    $('f-term-font-ko').value = ui.termFontKo || '';
    $('f-term-size').value = ui.fontSize || '';
    loadFonts();
    $('f-save-password').checked = !!(editing && c.hasPassword);
    $('f-save-passphrase').checked = !!(editing && c.hasPassphrase);
    $('f-password').value = '';
    $('f-passphrase').value = '';
    $('f-password').placeholder = editing && c.hasPassword ? T('저장됨 (바꾸려면 새로 입력)') : '';
    $('f-passphrase').placeholder = editing && c.hasPassphrase ? T('저장됨 (바꾸려면 새로 입력)') : '';
    $('edit-error').textContent = '';
    syncAuthFields();
    syncProtocolFields(false);
    updateAdvSummary();
    // 기본값과 다른 고급 설정이 있으면 펼쳐서 보여 준다
    $('edit-advanced').open = !!(c && (c.encoding !== 'utf-8' || c.shell_integration === false
      || Object.keys(ui).length || c.ai_enabled === false || c.guide_path || c.aggregate_only));
    $('modal-edit').hidden = false;
    $('f-host').focus();
  }

  // 접힌 고급 설정의 현재 값을 제목 옆에 짧게 보인다
  function updateAdvSummary() {
    const parts = [encodingName($('f-encoding').value),
      $('f-ai-enabled').checked ? T('AI 사용') : T('AI 끔'),
      $('f-shell-marks').checked ? T('완료 감지 켬') : T('완료 감지 끔')];
    if ($('f-guide-path').value.trim()) parts.push(T('지침 연결됨'));
    if ($('f-aggregate-only').checked) parts.push(T('집계만 AI에'));
    if ($('f-env-label').value.trim()) parts.push(T`이름표: ${$('f-env-label').value.trim()}`);
    $('edit-adv-summary').textContent = `(${parts.join(' · ')})`;
  }
  ['f-encoding', 'f-ai-enabled', 'f-shell-marks', 'f-guide-path', 'f-aggregate-only', 'f-env-label'].forEach((id) => {
    $(id).addEventListener('change', updateAdvSummary);
    $(id).addEventListener('input', updateAdvSummary);
  });

  function closeEditor() {
    resetPasswordViews();
    $('f-password').value = '';
    $('f-passphrase').value = '';
    $('modal-edit').hidden = true;
    editing = null;
  }

  async function saveEditor(thenConnect) {
    if (!apiReady) return;
    if (!editForm.reportValidity()) return;
    const data = {
      id: editing ? editing.id : null,
      name: $('f-name').value,
      host: $('f-host').value,
      port: $('f-port').value,
      username: currentProtocol() === 'serial' ? '' : $('f-user').value,
      protocol: currentProtocol(),
      auth: currentProtocol() !== 'ssh' ? 'password' : currentAuth(),
      group: $('f-group').value,
      jump: $('f-jump').value ? Number($('f-jump').value) : null,
      serial: Object.fromEntries(['baud', 'data', 'parity', 'stop', 'flow'].map((k) => [k, $(`f-${k}`).value])),
      ...(editTunnels ? { tunnels: editTunnels } : {}),
      aggregateOnly: $('f-aggregate-only').checked,
      keyPath: $('f-keypath').value,
      encoding: $('f-encoding').value,
      shellIntegration: $('f-shell-marks').checked,
      aiEnabled: $('f-ai-enabled').checked,
      guidePath: $('f-guide-path').value,
      // 텔넷과 시리얼은 비밀번호를 저장하지 않는다
      savePassword: currentProtocol() === 'ssh' && $('f-save-password').checked,
      password: currentProtocol() === 'ssh' ? $('f-password').value : '',
      savePassphrase: currentProtocol() === 'ssh' && $('f-save-passphrase').checked,
      passphrase: currentProtocol() === 'ssh' ? $('f-passphrase').value : '',
    };
    const res = await api().save_connection(data);
    data.password = data.passphrase = '';
    if (!res.ok) { $('edit-error').textContent = res.error; return; }
    const ui = {
      envLabel: $('f-env-label').value.trim(), envColor: $('f-env-color').value, scheme: $('f-scheme').value,
      termFont: $('f-term-font').value.trim(), termFontKo: $('f-term-font-ko').value.trim(),
      fontSize: $('f-term-size').value ? Number($('f-term-size').value) : null,
    };
    const shown = await Promise.resolve(api().save_conn_ui(res.item.id, ui)).catch(() => null);
    closeEditor();
    if (res.warning) notify(res.warning, 'warn');
    if (!shown || !shown.ok) notify(T`접속 정보는 저장했지만 화면 설정은 저장하지 못했습니다. ${(shown && shown.error) || ''}`, 'error');
    await refreshList();
    if (thenConnect) {
      const item = connections.find((x) => x.id === res.item.id) || res.item;
      connectTo(item, {});
    }
  }

  editForm.addEventListener('submit', (e) => { e.preventDefault(); saveEditor(false); });
  $('edit-save-connect').addEventListener('click', () => saveEditor(true));
  $('edit-cancel').addEventListener('click', closeEditor);
  $('btn-pick-guide').addEventListener('click', async () => {
    if (!apiReady) return;
    const path = await api().pick_guide_file();
    if (path) { $('f-guide-path').value = path; updateAdvSummary(); }
  });
  $('btn-pick-key').addEventListener('click', async () => {
    if (!apiReady) return;
    const path = await api().pick_key_file();
    if (path) $('f-keypath').value = path;
  });

  // ================= 호스트 키 대화상자 =================
  let hkRequest = null;
  function showHostKeyConfirm(ev) {
    hkRequest = ev.requestId;
    $('hk-host').textContent = `${ev.host}:${ev.port}`;
    $('hk-alg').textContent = ev.algorithm;
    $('hk-fp').textContent = ev.fingerprint;
    $('modal-hostkey').hidden = false;
    $('hk-reject').focus();
  }
  function answerHostKey(accept) {
    if (!hkRequest) return;
    const id = hkRequest;
    hkRequest = null;
    $('modal-hostkey').hidden = true;
    api().answer_host_key(id, accept);
  }
  $('hk-accept').addEventListener('click', () => answerHostKey(true));
  $('hk-reject').addEventListener('click', () => answerHostKey(false));

  let hkChanged = null;
  function showHostKeyChanged(info) {
    hkChanged = info;
    $('hkc-host').textContent = `${info.host}:${info.port}`;
    $('hkc-known').textContent = (info.known || []).join('\n');
    $('hkc-new').textContent = `${info.algorithm} ${info.fingerprint}`.trim();
    $('hkc-path').textContent = info.storePath;
    $('modal-hostkey-changed').hidden = false;
    $('hkc-close').focus();
  }
  $('hkc-close').addEventListener('click', () => { $('modal-hostkey-changed').hidden = true; });
  // 지우기만 하고 접속하지는 않는다. 다시 접속하면 처음 접속할 때처럼 새 지문을 보여 주고 확인받는다.
  $('hkc-forget').addEventListener('click', async () => {
    const { host, port, fingerprint } = hkChanged;
    const ok = await confirmDialog({
      title: T('저장된 호스트 키를 지울까요?'), lead: T('서버 관리자에게 키가 바뀐 이유와 새 지문을 확인했을 때만 지우세요. 확인하지 않고 지우면 가짜 서버에 비밀번호를 보낼 수 있습니다.'),
      body: [{ text: `${host}:${port}`, strong: true }, T`지금 서버가 보낸 지문: ${fingerprint}`], yes: T('지우기'), key: 'D', danger: true,
    });
    if (!ok) return;
    const r = await api().forget_host_key(host, port);
    $('modal-hostkey-changed').hidden = true;
    notify(r.ok ? T('저장된 키를 지웠습니다. 다시 접속하면 새 지문을 확인합니다.') : r.error || T('저장된 키를 지우지 못했습니다.'), r.ok ? 'info' : 'error');
  });

  // ================= 서버의 추가 인증 질문 (일회용 코드 등) =================
  // 문구는 서버가 보낸 것이므로 textContent로만 넣는다. 답은 기록하지 않는다.
  const authQueue = [];
  function askAuth(ev) {
    authQueue.push(ev);
    if (authQueue.length === 1) showAuth();
  }
  function showAuth() {
    const ev = authQueue[0];
    if (!ev) return;
    $('auth-server').textContent = String(ev.server || '');
    $('auth-text').textContent = [ev.name, ev.instructions].filter((s) => typeof s === 'string' && s.trim()).join('\n');
    const inputs = ev.prompts.map((p) => {
      const input = el('input');
      input.type = p.echo ? 'text' : 'password';
      input.spellcheck = false;
      const label = el('label', null, p.text || T('답'));
      label.appendChild(input);
      return label;
    });
    $('auth-fields').replaceChildren(...inputs);
    $('modal-auth').hidden = false;
    const first = $('auth-fields').querySelector('input');
    if (first) first.focus(); else $('auth-form').querySelector('[type="submit"]').focus();
  }
  function answerAuth(ok) {
    const ev = authQueue.shift();
    if (!ev) return;
    const fields = [...$('auth-fields').querySelectorAll('input')];
    api().answer_auth(ev.requestId, ok ? fields.map((x) => x.value) : null);
    for (const x of fields) x.value = '';
    $('auth-fields').replaceChildren();
    $('modal-auth').hidden = true;
    showAuth();
  }
  $('auth-form').addEventListener('submit', (e) => { e.preventDefault(); answerAuth(true); });
  $('auth-cancel').addEventListener('click', () => answerAuth(false));

  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    if (!$('modal-confirm').hidden) closeConfirm(false);
    else if (!$('modal-hostkey').hidden) answerHostKey(false);
    else if (!$('modal-hostkey-changed').hidden) $('modal-hostkey-changed').hidden = true;
    else if (!$('modal-auth').hidden) answerAuth(false);
    else if (!$('modal-secret').hidden) closeSecretPrompt();
    else if (!$('modal-consent').hidden) closeConsent(false);
    else if (!$('modal-fvname').hidden) closeNamePrompt(null);
    else if (!$('modal-fvperm').hidden) closePerm();
    else if (!$('modal-viewer').hidden) closeViewer();
    else if (!$('modal-image').hidden) closeImageView();
    else if (!$('modal-ai-settings').hidden) leaveAISettings();
    else if (!$('modal-ui-settings').hidden) closeUISettings();
    else if (!$('modal-audit').hidden) $('modal-audit').hidden = true;
    else if (!$('modal-edit').hidden) closeEditor();
    else if (!$('modal-tunnels').hidden) closeTunnels();
    else if (!$('modal-snippets').hidden) leaveSnippets();
    else if (!$('modal-import').hidden) closeImport();
    else if (!$('modal-fvedit').hidden) feClose();
    else if (!$('find-bar').hidden && $('find-bar').contains(document.activeElement)) closeFind(true);
    else if (escStopsAI(e)) { /* 처리함 */ }
    else return;
    e.preventDefault();
  });
  // 터미널 밖(AI 창 등)에 초점이 있을 때 Esc: 승인 대기면 거부, AI 작업 중이면 AI 멈추기.
  // 터미널 안의 Esc는 control.py가 처리한다(승인 대기면 거부, 그 밖에는 제어권 회수 후 서버로 보냄).
  function escStopsAI(e) {
    if (e.defaultPrevented || e.isComposing) return false;
    if (e.target instanceof Element && e.target.closest('.term-pane')) return false;
    const tab = activeSid && tabs.get(activeSid);
    if (!tab || tab.closed) return false;
    const si = info(activeSid);
    if (si.control === 'AWAITING_APPROVAL' && si.proposal) { propReject(); return true; }
    if (si.busy || si.control !== 'USER') { aiInterrupt(activeSid); return true; }
    return false;
  }

  // ================= AI (4·5단계) =================
  // AI와 서버에서 온 문자열은 모두 textContent로 넣는다.
  const CONTROL_TEXT = {
    USER: [T('제어: 사용자'), 'user', T('지금은 사용자가 입력합니다.')],
    AI_THINKING: [T('제어: AI 생각 중'), 'ai', T('AI가 다음 행동을 정하고 있습니다. 아무 키나 누르거나 [AI 멈추기]로 제어권을 되찾습니다.')],
    AWAITING_APPROVAL: [T('제어: 승인 대기'), 'awaiting', T('AI 제안을 실행하려면 Enter 또는 [실행], 거부하려면 Esc 또는 [거부]를 누르세요.')],
    AWAITING_ANSWER: [T('제어: 답 대기'), 'awaiting', T('AI가 작업에 필요한 정보를 묻고 있습니다. AI 창의 질문 창에 답하면 이어서 진행합니다. 터미널에서 키를 누르면 AI 작업을 멈추고 제어권을 되찾습니다.')],
    AI_RUNNING: [T('제어: AI 명령 실행 중'), 'running', T('승인한 명령이 실행 중입니다. 키를 누르거나 [AI 멈추기]를 누르면 AI의 다음 행동을 막지만 명령은 계속 돕니다. 명령까지 멈추려면 [중지 (Ctrl+C)]를 누르세요.')],
    AI_TRANSFERRING: [T('제어: AI 파일 전송 중'), 'running', T('승인한 파일 전송이 진행 중입니다. 터미널에서 키를 누르면 제어권만 돌아오고 전송은 계속합니다. 그만두려면 SFTP 탭의 [전송 멈추기]를 누르세요.')],
  };
  const RISK_TEXT = { low: T('위험도(AI 주장): 낮음'), medium: T('위험도(AI 주장): 보통'), high: T('위험도(AI 주장): 높음') };

  let aiSettings = null;
  let aiLink = { state: '', text: '' };   // AI 제공사 연결 상태(AI 탭 아이콘 표시용, updateAIIcon 참고)
  let pendingConsent = null;   // {sid, goal, provider}
  let guardTimer = null;

  function logEl(sid) {
    const si = info(sid);
    if (!si.logEl) {
      const el = document.createElement('div');
      el.className = 'ai-log';
      el.hidden = sid !== activeSid;
      $('ai-logs').appendChild(el);
      si.logEl = el;
    }
    return si.logEl;
  }

  // ---- AI 대화 표시 ----
  // 사용자 요청은 오른쪽 말풍선, AI 답변은 왼쪽(마크다운 일부를 서식으로), 명령 제안·승인·결과는 카드 하나로 묶는다.
  // AI 문자열은 HTML로 해석하지 않는다: 요소를 직접 만들고 글자는 textContent로만 넣는다.
  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined && text !== null) e.textContent = text;
    return e;
  }

  // 파일:줄 참조. 누르면 그 파일의 원문을 연다(사용자 화면 전용).
  const LINE_REF_RE = /^([\w.\-/\\가-힣]+\.[A-Za-z0-9]+):(\d{1,9})$/;
  function lineRef(file, line, text) {
    const b = el('button', 'line-ref', text || `${file}:${line}`);
    b.type = 'button';
    b.dataset.file = file;
    b.dataset.line = String(line);
    b.title = T`원문 보기: ${file} ${line}번째 줄`;
    return b;
  }
  // 인라인: `코드`, **굵게**(안의 `코드` 포함), 파일:줄
  function mdInline(parent, text) {
    const re = /(`[^`\n]+`)|(\*\*[^\n]+?\*\*)|((?<![\w/])[\w.\-/가-힣]+\.[A-Za-z][A-Za-z0-9]{0,7}:\d{1,9}\b)/g;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) parent.appendChild(document.createTextNode(text.slice(last, m.index)));
      if (m[1]) {
        const inner = m[1].slice(1, -1);
        const ref = inner.match(LINE_REF_RE);
        parent.appendChild(ref ? lineRef(ref[1], Number(ref[2]), inner) : el('code', 'md-code', inner));
      } else if (m[3]) {
        const ref = m[3].match(LINE_REF_RE);
        parent.appendChild(ref ? lineRef(ref[1], Number(ref[2]), m[3]) : document.createTextNode(m[3]));
      } else {
        const b = el('strong');
        mdInline(b, m[2].slice(2, -2));
        parent.appendChild(b);
      }
      last = re.lastIndex;
    }
    if (last < text.length) parent.appendChild(document.createTextNode(text.slice(last)));
  }

  // 블록: 문단, 제목(#), 글머리 목록(- *), 번호 목록(1.), 코드 블록(```), 표(| a | b |)
  function renderMarkdown(text) {
    const frag = document.createDocumentFragment();
    const lines = String(text).replace(/\r\n?/g, '\n').split('\n');
    let para = null;
    let list = null;
    const endBlocks = () => { para = null; list = null; };
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (/^\s*```/.test(line)) {
        endBlocks();
        const buf = [];
        for (i++; i < lines.length && !/^\s*```/.test(lines[i]); i++) buf.push(lines[i]);
        frag.appendChild(el('pre', 'md-pre', buf.join('\n')));
        continue;
      }
      if (/^\s*\|.*\|\s*$/.test(line)) {
        endBlocks();
        const rows = [];
        for (; i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i]); i++) rows.push(lines[i]);
        i--;
        const table = el('table', 'md-table');
        rows.filter((r) => !/^\s*\|[\s:|-]+\|\s*$/.test(r)).forEach((r, ri) => {
          const tr = el('tr');
          r.trim().slice(1, -1).split('|').forEach((c) => {
            const cell = el(ri === 0 ? 'th' : 'td');
            mdInline(cell, c.trim());
            tr.appendChild(cell);
          });
          table.appendChild(tr);
        });
        frag.appendChild(table);
        continue;
      }
      if (!line.trim()) { endBlocks(); continue; }
      let mm = line.match(/^\s*#{1,4}\s+(.*)$/);
      if (mm) { endBlocks(); const h = el('div', 'md-h'); mdInline(h, mm[1]); frag.appendChild(h); continue; }
      mm = line.match(/^\s*(?:[-*•])\s+(.*)$/) || line.match(/^\s*(\d+)[.)]\s+(.*)$/);
      if (mm) {
        const ordered = mm.length === 3;
        const tag = ordered ? 'ol' : 'ul';
        if (!list || list.tagName.toLowerCase() !== tag) {
          para = null;
          list = el(tag, 'md-list');
          if (ordered) list.start = Number(mm[1]) || 1;
          frag.appendChild(list);
        }
        const li = el('li');
        mdInline(li, ordered ? mm[2] : mm[1]);
        list.appendChild(li);
        continue;
      }
      if (list && /^\s{2,}\S/.test(line)) {   // 목록 항목의 이어지는 줄
        const li = list.lastElementChild;
        li.appendChild(document.createTextNode(' '));
        mdInline(li, line.trim());
        continue;
      }
      list = null;
      if (!para) { para = el('p', 'md-p'); frag.appendChild(para); } else para.appendChild(el('br'));
      mdInline(para, line);
    }
    return frag;
  }

  function appendRow(sid, node, follow = true) {
    const log = logEl(sid);
    const turn = info(sid).turn;
    if (turn) turn.cur = null;   // 다음 진행 과정은 이 항목 아래에 새로 이어진다
    log.insertBefore(node, logThinking(log));
    while (log.childElementCount > 500) log.firstElementChild.remove();
    if (follow && sid === activeSid) { const box = $('ai-logs'); box.scrollTop = box.scrollHeight; }
    return node;
  }
  function logThinking(log) {
    let t = log.querySelector(':scope > .chat-thinking');
    if (!t) {
      t = el('div', 'chat-thinking', T('생각 중'));
      t.hidden = true;
      log.appendChild(t);
    }
    return t;
  }

  // images: 요청에 붙인 이미지의 미리보기(코어가 검사한 data:image 주소)
  function addUser(sid, text, images) {
    const row = el('div', 'chat-row user');
    const urls = (Array.isArray(images) ? images : []).filter(isImageUrl);
    if (urls.length) {
      const box = el('div', 'bubble-images');
      urls.forEach((u, i) => {
        const b = el('button');
        b.type = 'button';
        b.title = T('크게 보기');
        b.setAttribute('aria-label', T`붙인 이미지 ${i + 1} 크게 보기`);
        const img = el('img');
        img.alt = '';
        img.src = u;
        b.appendChild(img);
        b.addEventListener('click', () => openImageView(fullImages.get(u) || u, T`붙인 이미지 ${i + 1} / ${urls.length}${fullImages.has(u) ? '' : T(' (채팅 기록에는 작은 미리보기만 남습니다)')}`));
        box.appendChild(b);
      });
      row.appendChild(box);
    }
    const bubble = userBubble(text);
    row.appendChild(bubble);
    appendRow(sid, row);
    bubbleFit(bubble);
    if (sid === activeSid) { const box = $('ai-logs'); box.scrollTop = box.scrollHeight; }   // 버튼이 나타나 늘어난 만큼
  }
  // 긴 요청은 앞의 몇 줄만 보이고(style.css의 .bubble-text), 말풍선이나 [전체 보기]를 누르면 모두 보인다.
  // 잘리는지는 창 너비와 글자 크기에 따라 달라지고 AI 창이 닫혀 있으면 잴 수 없으므로, 크기가 바뀔 때마다 다시 본다.
  const bubbleObserver = new ResizeObserver((list) => { for (const r of list) bubbleFit(r.target.parentElement); });
  function bubbleFit(bubble) {
    if (!bubble || bubble.classList.contains('open')) return;
    const [body, more] = bubble.children;
    if (!body.clientHeight) return;
    const cut = body.scrollHeight > body.clientHeight + 1;
    more.hidden = !cut;
    bubble.classList.toggle('cut', cut);
  }
  function userBubble(text) {
    const bubble = el('div', 'bubble');
    const body = el('div', 'bubble-text', text);
    const more = el('button', 'bubble-more', T('전체 보기'));
    more.type = 'button';
    more.hidden = true;
    more.setAttribute('aria-expanded', 'false');
    const open = (on) => {
      bubble.classList.toggle('open', on);
      more.textContent = on ? T('접기') : T('전체 보기');
      more.setAttribute('aria-expanded', String(on));
      if (!on) { bubbleFit(bubble); bubble.scrollIntoView({ block: 'nearest' }); }
    };
    more.addEventListener('click', (e) => { e.stopPropagation(); open(!bubble.classList.contains('open')); });
    // 펼친 뒤에는 글자를 고르기 쉽게 [접기]로만 접는다. 끌어서 글자를 고른 것은 누른 것으로 보지 않는다.
    bubble.addEventListener('click', () => {
      if (bubble.classList.contains('cut') && !bubble.classList.contains('open') && getSelection().isCollapsed) open(true);
    });
    bubble.append(body, more);
    bubbleObserver.observe(body);
    return bubble;
  }
  function addAssistant(sid, text) {
    const row = el('div', 'chat-row ai');
    const body = el('div', 'ai-text');
    body.appendChild(renderMarkdown(text));
    row.appendChild(body);
    appendRow(sid, row);
  }
  // ---- 진행 과정 ----
  // 앱이 실행한 과정(화면 읽기, 명령 승인·결과, 분석, 전송 단계)을 대화 사이사이에 일어난 순서대로 보인다.
  // 질문·카드·답변 사이에 이어진 줄은 한 묶음이다. 작업 중에는 줄을 그대로 보이고, 끝나면 두 줄 이상인
  // 묶음만 접는다(사용자가 직접 펴고 접었으면 그대로 둔다).
  const TURN_MAX_STEPS = 500;
  // 대화에 카드나 말풍선으로 바로 보이는 일은 같은 내용을 줄로 또 넣지 않는다([실행 과정]에는 모두 남는다)
  // 분석은 [분석 탭에서 보기] 줄이 따로 있어 실패 이유만 넣는다.
  const SHOWN_IN_CHAT = new Set(['user', 'busy', 'question', 'answer', 'proposal', 'filechange', 'notice', 'error']);
  function startTurn(sid) {
    endTurn(sid);
    info(sid).turn = { groups: [], cur: null };
    return info(sid).turn;
  }
  function addStepGroup(sid, turn) {
    const det = el('details', 'turn-progress running single');
    det.open = true;
    const sum = el('summary');
    const icon = el('span', 'tp-icon');
    icon.setAttribute('aria-hidden', 'true');
    const count = el('span', 'tp-count');
    const now = el('span', 'tp-now');
    sum.append(icon, el('span', 'tp-label', T('진행 과정')), count, now);
    const list = el('ol', 'tp-list');
    det.append(sum, list);
    const group = { det, count, now, list, n: 0, manual: false };
    sum.addEventListener('click', () => { group.manual = true; });
    appendRow(sid, det, false);
    turn.groups.push(group);
    turn.cur = group;
    return group;
  }
  function addTurnStep(sid, text, cls, time) {
    const turn = info(sid).turn || startTurn(sid);
    const box = $('ai-logs');
    // 위쪽을 읽는 중이면 화면을 끌어내리지 않는다
    const follow = sid === activeSid && box.scrollTop + box.clientHeight >= box.scrollHeight - 80;
    const g = turn.cur || addStepGroup(sid, turn);
    const li = el('li', cls || '');
    if (time) li.appendChild(el('span', 't', time));
    li.appendChild(el('span', 'x', text));
    g.list.appendChild(li);
    while (g.list.childElementCount > TURN_MAX_STEPS) g.list.firstElementChild.remove();
    g.n += 1;
    g.det.classList.toggle('single', g.n < 2);
    g.count.textContent = String(g.n);
    g.now.textContent = text.trim();
    if (cls === 'fail') g.det.classList.add('has-fail');
    g.list.scrollTop = g.list.scrollHeight;
    if (follow) box.scrollTop = box.scrollHeight;
  }
  function endTurn(sid) {
    const si = info(sid);
    if (!si.turn) return;
    for (const g of si.turn.groups) {
      g.det.classList.remove('running');
      if (g.n > 1 && !g.manual && !prefs.progressOpen) g.det.open = false;
    }
    si.turn = null;
  }
  function addNote(sid, cls, label, text) {
    const row = el('div', `chat-note ${cls}`);
    row.appendChild(el('span', 'note-label', label));
    row.appendChild(document.createTextNode(text));
    appendRow(sid, row);
  }

  // 명령 카드: 제안 → 승인/거부 → 실행 중 → 종료 코드
  const PENDING_CMD = T('승인 대기 중 · 터미널에서 Enter 실행 / Esc 거부');
  const PENDING_INPUT = T('승인 대기 중 · 터미널에서 Enter 보내기 / Esc 거부 / 다른 글자를 치면 직접 답하기');
  const pendingText = (p) => (p.direction ? PENDING_XFER : p.secret ? T('승인 대기 중 · 아래에서 보낼 방법을 고르세요') : p.input ? PENDING_INPUT : PENDING_CMD);
  const inputText = (s) => (s === '' ? T('(Enter만 보냄)') : s === ' ' ? T('(Space 키)') : s);
  const PENDING_XFER = T('승인 대기 중 · [전송] 버튼으로 승인 / Esc 거부 (Enter는 쓰지 않음)');
  function addCard(sid, p) {
    const si = info(sid);
    const xfer = !!p.direction;
    const card = el('div', 'cmd-card pending');
    const head = el('div', 'cmd-head');
    head.appendChild(el('span', 'cmd-title', xfer ? `${p.origin === 'user' ? (p.direction === 'download' ? T('사용자 다운로드') : T('사용자 업로드')) : T('파일 전송 제안')} #${p.id}` : T`${p.input ? T('입력') : T('명령')} 제안 #${p.id}`));
    if (!xfer && p.risk in RISK_TEXT) head.appendChild(el('span', `risk ${p.risk}`, { low: T('낮음'), medium: T('보통'), high: T('높음') }[p.risk]));
    card.appendChild(head);
    let bar = null;
    if (xfer) {
      const d = p.detail || {};
      const dl = el('dl', 'xfer-detail');
      for (const [k, v] of [[T('방향'), d.directionText], [T('원본'), d.source], [T('대상'), d.target], [T('크기'), d.sizeText]]) {
        if (!v) continue;
        dl.appendChild(el('dt', null, k));
        dl.appendChild(el('dd', null, String(v)));
      }
      card.appendChild(dl);
      bar = el('div', 'xfer-progress');
      bar.appendChild(el('span'));
      bar.hidden = true;
    } else {
      if (p.input && p.prompt) card.appendChild(el('div', 'cmd-reason', T`프로그램의 질문: ${p.prompt}`));
      card.appendChild(el('pre', 'cmd-code', p.input ? inputText(p.command) : p.command));
    }
    if (p.reason) card.appendChild(el('div', 'cmd-reason', p.reason));
    if (bar) card.appendChild(bar);
    const status = el('div', 'cmd-status', pendingText(p));
    card.appendChild(status);
    appendRow(sid, card);
    si.cards = si.cards || new Map();
    si.cards.set(p.id, { card, status, auto: false, xfer, bar, input: !!p.input });
    if (!p.input) si.lastCard = si.cards.get(p.id);   // 명령의 결과는 입력 카드가 아니라 명령 카드에 보인다
  }
  function setCard(c, state, text) {
    if (!c) return;
    c.card.className = `cmd-card ${state}${c.xfer ? ' transfer' : ''}`;
    c.status.textContent = text;
    if (c.bar && state !== 'running') c.bar.hidden = true;
  }
  function setProgress(c, done, total) {
    if (!c || !c.bar) return;
    c.bar.hidden = false;
    const known = Number.isFinite(total) && total > 0;
    c.bar.classList.toggle('indeterminate', !known);
    c.bar.firstElementChild.style.width = known ? `${Math.min(100, (done / total) * 100).toFixed(1)}%` : '';
    c.status.textContent = known
      ? T`전송 중… ${fmtSize(done)} / ${fmtSize(total)} (${Math.floor((done / total) * 100)}%)`
      : T`전송 중… ${fmtSize(done)}`;
  }
  function fmtSize(n) {
    n = Number(n) || 0;
    if (n < 1024) return `${n} B`;
    const u = ['KB', 'MB', 'GB', 'TB'];
    let i = -1;
    do { n /= 1024; i++; } while (n >= 1024 && i < u.length - 1);
    return `${n.toFixed(n < 10 ? 1 : 0)} ${u[i]}`;
  }
  // 자동 승인 여부는 화면 문구가 아니라 카드 상태 값으로 기억한다.
  function markAuto(c, on) {
    if (!c) return;
    c.auto = !!on;
    c.card.dataset.auto = on ? '1' : '';
  }

  // replay: 채팅 기록에서 불러온 이벤트를 대화 창에 다시 그릴 때. 화면 표시만 하고 승인 상자, 실행 기록,
  // 파일 탭, 분석 탭, 상태는 건드리지 않는다(지난 일이므로).
  function onAIEvent(ev, replay = false) {
    const sid = ev.sid;
    const si = info(sid);
    const t = (v) => (typeof v === 'string' ? v : '');
    if (!replay) {
      try { activityFromEvent(sid, ev); } catch (_) { /* 표시 실패가 처리를 막지 않게 */ }
      try { fvOnEvent(sid, ev); } catch (_) { /* 전송 목록 표시 실패가 처리를 막지 않게 */ }
      try { fvTrackAI(sid, ev); } catch (_) { /* 전송 목록 표시 실패가 처리를 막지 않게 */ }
      // [분석]으로 붙인 서버 파일 받기는 AI 작업을 위한 것이므로 그 요청의 진행 과정에도 넣는다.
      // 받는 일은 요청 말풍선보다 먼저 일어나므로 모아 두었다가 작업이 시작되면(user) 넣는다.
      if (ev.ref === 'analyze') {
        try {
          si.preSteps = si.preSteps || [];
          for (const [text, cls] of activityLines(sid, ev)) si.preSteps.push([text, cls, nowText()]);
        } catch (_) { /* 표시 실패가 처리를 막지 않게 */ }
      }
    }
    // AI 작업의 과정을 대화에 일어난 순서대로 넣는다.
    if (!isUserActivity(ev) && !SHOWN_IN_CHAT.has(ev.kind) && (ev.kind !== 'analysis' || ev.error)) {
      try {
        for (const [text, cls] of activityLines(sid, ev)) addTurnStep(sid, text, cls, replay ? '' : nowText());
      } catch (_) { /* 표시 실패가 처리를 막지 않게 */ }
    }
    // 사용자가 파일 탭에서 한 전송(ref 있음)은 AI 대화 카드에 넣지 않는다(파일 탭 목록과 실행 과정에 보임)
    if (ev.ref === 'analyze' && sid === activeSid && (ev.kind === 'userTransfer' || ev.kind === 'transfer')) {
      // [분석]으로 붙인 서버 파일을 받는 중: 붙인 파일 옆에 진행률을 보인다
      const note = $('ai-files').querySelector('.hint');
      const pct = Number(ev.total) > 0 ? ` ${Math.min(100, Math.floor(((Number(ev.done) || 0) / Number(ev.total)) * 100))}%` : '';
      if (note) note.textContent = T`서버 파일을 받는 중…${pct}`;
    }
    if (ev.ref !== undefined && ev.ref !== null) { if (sid === activeSid) updateStatus(); return; }
    switch (ev.kind) {
      case 'user': {
        si.analysisTask = false;
        addUser(sid, t(ev.text), ev.images);
        startTurn(sid);
        const pre = replay ? [] : (si.preSteps || []);
        si.preSteps = null;
        for (const [text, cls, time] of pre) addTurnStep(sid, text, cls, time);
        break;
      }
      case 'assistant':
        addAssistant(sid, t(ev.text));
        // 이번 작업에서 분석을 했으면 AI의 해석을 분석 탭에도 차례로 남긴다
        if (si.analysisTask && !replay) addInterpretation(sid, t(ev.text));
        break;
      case 'tool':
        if (ev.name === 'input_wait' && si.lastCard) {
          setCard(si.lastCard, 'running', !replay && si.inputWait ? T('입력을 기다리는 중 · 터미널에 답하면 이어집니다') : T('실행 중…'));
        }
        // 도구 호출은 진행 과정 줄로 보인다. 결과 기다리기는 명령 카드에도 표시한다.
        if (ev.name === 'wait_result' && si.lastCard) {
          setCard(si.lastCard, 'running', si.lastCard.auto ? T('자동 승인 · 실행 중…') : T('실행 중…'));
        }
        break;
      case 'trim': break;   // 진행 과정 줄로 보인다
      case 'link':          // AI 제공사 응답 성공/실패 → AI 탭 아이콘 색
        if (!replay) {
          aiLink = { state: ev.ok ? 'ok' : 'fail', text: ev.ok ? '' : t(ev.text) };
          updateAIIcon(activeSid && tabs.get(activeSid));
        }
        break;
      case 'proposal': {
        const p = {
          id: Number(ev.id), command: t(ev.command), reason: t(ev.reason), risk: t(ev.risk),
          warnings: Array.isArray(ev.warnings) ? ev.warnings.map(t) : [], conn: t(ev.conn),
          readyAt: Date.now() + Math.max(0, Number(ev.guardMs) || 0),
          direction: ev.direction === 'upload' || ev.direction === 'download' ? ev.direction : '',
          detail: ev.detail && typeof ev.detail === 'object' ? ev.detail : null,
          origin: ev.origin === 'user' ? 'user' : 'ai',
          input: ev.input === true, key: ev.key === true, prompt: t(ev.prompt),
          secret: ev.secret && typeof ev.secret === 'object' ? { fill: ev.secret.fill === true, given: t(ev.secret.given) } : null,
        };
        if (p.secret) p.command = p.command.replace('{password}', '********');
        if (!replay) {
          // Auto 모드로 바로 실행되는 제안은 승인 상자를 띄우지 않는다(카드에 '자동 승인'으로 표시)
          si.proposal = ev.auto === true ? null : p;
          // 승인할 제안이 오면 분석 탭에서 터미널 화면으로 돌아온다(제안 상자가 보이게)
          if (ev.auto !== true && si.view === 'analysis') si.view = 'terminal';
        }
        const existing = si.cards && si.cards.get(p.id);
        if (!existing) addCard(sid, p);
        if (ev.auto === true) {
          markAuto(si.cards.get(p.id), true);
          setCard(si.cards.get(p.id), 'running', T('자동 승인 · 실행 중…'));
        }
        else if (existing) setCard(existing, 'pending', pendingText(p));
        break;
      }
      case 'decision': {
        const id = Number(ev.id);
        if (!replay && si.proposal && si.proposal.id === id) si.proposal = null;
        const c = si.cards && si.cards.get(id);
        // 파일 탭을 보는 중에 AI 명령이 실행되면 터미널 화면으로 돌아와 진행을 보인다(파일 전송은 파일 탭에 그대로 둔다).
        // 포커스는 옮기지 않는다: 다른 곳에 치던 글자가 터미널로 들어가 제어권 회수로 처리되지 않게.
        if (!replay && si.view === 'files' && c && !c.xfer
            && (ev.decision === 'approved' || ev.decision === 'auto_approved')) si.view = 'terminal';
        if (c && c.input && ev.decision === 'approved') setCard(c, 'ok', T('승인함 · 프로그램에 보냄'));
        else if (c && c.input && ev.decision === 'auto_approved') { markAuto(c, true); setCard(c, 'ok', T('자동 승인 · 프로그램에 보냄')); }
        else if (ev.decision === 'withdrawn') setCard(c, 'rejected', T('보내지 않음 · 직접 답했거나 프로그램이 더 기다리지 않음'));
        else if (ev.decision === 'approved') setCard(c, 'running', c && c.xfer ? T('승인함 · 전송 준비 중…') : T('승인함 · 실행 중…'));
        else if (ev.decision === 'auto_approved') { markAuto(c, true); setCard(c, 'running', T('자동 승인 · 실행 중…')); }
        else if (ev.decision === 'rejected') setCard(c, 'rejected', T('거부함 · 보내지 않음'));
        else setCard(c, 'rejected', T('취소됨 · 사용자가 제어권을 되찾음'));
        break;
      }
      case 'result': {
        const code = Number.isInteger(ev.exitCode) ? ev.exitCode : null;
        const c = si.lastCard;
        const autoTag = c && c.auto ? T(' · 자동 승인') : '';
        if (ev.status === 'done' && code !== null) {
          setCard(c, code === 0 ? 'ok' : 'fail', (code === 0 ? T('✓ 완료 · 종료 코드 0') : T`✗ 실패 · 종료 코드 ${code}`) + autoTag);
        } else if (ev.status === 'estimated') {
          setCard(c, 'unknown', T('끝난 것으로 추정 · 종료 코드 알 수 없음'));
        } else if (ev.status === 'not_run') {
          setCard(c, 'fail', T('✗ 실행되지 않음 · 셸이 명령을 받아들이지 않음') + autoTag);
        } else if (ev.status === 'pager') {
          setCard(c, 'unknown', T('페이저(--More-- 등) 화면에서 멈춤 · 사용자에게 넘김'));
        } else if (ev.timedOut === true) {
          setCard(c, 'unknown', T('시간 초과로 중지 · 완료 여부 확인 안 됨'));
        } else {
          setCard(c, 'unknown', T('? 완료 여부를 판단하지 못함'));
        }
        break;
      }
      case 'question': {
        if (!replay) si.askedAtEnd = !Number.isInteger(ev.id);
        const row = el('div', 'chat-row ai');
        const q = el('div', 'ai-question');
        // id가 있으면 답을 기다리는 질문이다. 없으면(명령 실행 중의 질문, 예전 채팅) 다음 요청으로 답한다.
        const id = Number.isInteger(ev.id) ? ev.id : 0;
        const label = el('div', 'note-label', id ? T('AI 질문 · 아래 질문 창에 답하세요') : T('AI 질문 · 아래 입력란에 답하세요'));
        q.appendChild(label);
        si.askLabel = id ? label : null;
        const options = questionOptions(ev);
        // 나타난 직후에는 다른 곳에 치던 Enter나 숫자로 잘못 고르지 않도록 잠시 막는다(readyAt)
        if (id && !replay) si.question = { id, text: t(ev.text), conn: t(ev.conn), options, draft: '', sel: 0, typing: !options.length, readyAt: Date.now() + 500 };
        q.appendChild(renderMarkdown(t(ev.text)));
        if (options.length) {
          const ol = el('ol');
          for (const o of options) ol.appendChild(el('li', null, o));
          q.appendChild(ol);
        }
        row.appendChild(q);
        appendRow(sid, row);
        break;
      }
      case 'answer': {
        if (!replay && si.question && si.question.id === ev.id) si.question = null;
        const ok = typeof ev.text === 'string';
        if (si.askLabel) si.askLabel.textContent = ok ? T('AI 질문 · 답함') : T('AI 질문 · 답하지 않음');
        si.askLabel = null;
        if (ok) addUser(sid, ev.text);
        break;
      }
      case 'transfer': {
        const c = si.cards && si.cards.get(Number(ev.id));
        setProgress(c, Number(ev.done) || 0, ev.total === null || ev.total === undefined ? NaN : Number(ev.total));
        break;
      }
      case 'transferResult': {
        const c = si.cards && si.cards.get(Number(ev.id));
        const st = t(ev.status);
        const text = t(ev.text);
        if (st === 'done') setCard(c, 'ok', `✓ ${text}`);
        else if (st === 'needs_sudo') setCard(c, 'unknown', T`권한 부족 · ${text}`);
        else if (st === 'cancelled') setCard(c, 'rejected', T`취소됨 · ${text}`);
        else setCard(c, 'fail', `✗ ${text}`);
        break;
      }
      case 'transferStep': {
        const c = si.cards && si.cards.get(Number(ev.id));
        if (c && c.xfer) c.status.textContent = t(ev.text).trim();
        break;
      }
      case 'filechange': addFileChange(sid, ev); break;
      case 'analysis': addAnalysis(sid, ev, replay); break;
      case 'notice': addNote(sid, 'notice', T('알림'), t(ev.text)); break;
      case 'error': addNote(sid, 'error', T('오류'), t(ev.text)); break;
      case 'busy':
        if (replay) return;
        si.busy = !!ev.on;
        // 질문하고 끝낸 작업(번호 없는 질문)이면 '끝남'이 아니라 '답을 기다림'으로 알린다
        if (si.busy) si.askedAtEnd = false;
        else callUser(sid, si.askedAtEnd ? 'question' : 'done', () => !si.busy);
        if (!si.busy) { si.proposal = null; si.question = null; endTurn(sid); }
        break;
      case 'browse': case 'userTransfer': return;
      default: return;
    }
    if (replay) return;
    noteAIActivity(ev.kind, sid);
    if (sid === activeSid) updateStatus();
  }

  // AI 탭 아이콘: AI 제공사 연결 상태를 색과 글자(툴팁·aria-label)로 함께 알린다.
  //  off   회색   설정이 없거나(API 키 없음) 이 접속에서 AI 사용이 꺼짐
  //  ready 기본색 설정은 됐고 아직 요청하지 않음
  //  ok    초록   마지막 AI 요청에 제공사가 응답함
  //  fail  빨강   마지막 AI 요청이 실패함(키 오류, 네트워크, 시간 초과 등)
  // 연결 상태는 제공사 단위(모든 탭 공통)이고, 설정을 저장하면 다시 '아직 요청하지 않음'으로 돌린다.
  function aiIconState(tab) {
    const p = aiSettings && aiSettings.providers.find((x) => x.id === aiSettings.provider);
    if (!p) return ['off', T('AI 설정 정보가 없습니다. [AI 설정]에서 제공사와 키를 저장하세요.')];
    if (p.needsKey && !p.hasKey) return ['off', T`${p.label} API 키가 없습니다. [AI 설정]에서 저장하세요.`];
    if (!p.needsKey && !p.baseUrl) return ['off', T`${p.label} 주소가 없습니다. [AI 설정]에서 저장하세요.`];
    if (tab && !tab.aiEnabled) return ['off', T('이 접속은 AI 사용이 꺼져 있습니다(접속 수정에서 켤 수 있음).')];
    const who = `${p.label}${p.model ? ` · ${p.model}` : ''}`;
    if (aiLink.state === 'ok') return ['ok', T`AI 연결됨: ${who}`];
    if (aiLink.state === 'fail') return ['fail', T`AI 연결 실패: ${who}${aiLink.text ? ` — ${aiLink.text}` : ''}`];
    return ['ready', T`AI 준비됨(아직 요청하지 않음): ${who}`];
  }
  function updateAIIcon(tab) {
    const [st, text] = aiIconState(tab);
    const btn = $('right-tab');
    btn.dataset.ai = st;
    btn.title = T`AI 창 (열기/닫기) · ${text}`;
    btn.setAttribute('aria-label', T`AI 창 · ${text}`);
  }

  // 지금 누가 제어하는지: [글자, 모양, 설명]. 상태 표시줄과 나눠 놓은 칸의 머리글이 함께 쓴다.
  function controlText(tab) {
    const si = tab ? info(tab.sid) : null;
    const live = !!(tab && !tab.closed);
    const state = live ? si.control : 'USER';
    let ct = CONTROL_TEXT[state] || CONTROL_TEXT.USER;
    const userXfer = live && si.origin === 'user';
    if (live && state === 'AI_RUNNING' && si.inputWait) {
      ct = [si.inputWait.secret ? T('제어: 비밀 입력 대기') : T('제어: 입력 대기'), 'awaiting',
        T('실행 중인 명령이 입력을 기다립니다. 터미널에 직접 답하면 AI가 작업을 이어 갑니다. Esc, Ctrl+C 또는 [AI 멈추기]는 제어권을 되찾습니다.')];
    }
    if (userXfer && state === 'AI_TRANSFERRING' && si.deleting) ct = [T('제어: 서버 파일 삭제 중'), 'running', T('확인한 서버 파일을 지우는 중입니다. 터미널에서 키를 누르면 남은 파일은 지우지 않습니다.')];
    else if (userXfer && state === 'AI_TRANSFERRING') ct = [T('제어: 파일 전송 중'), 'running', T('AI 요청에 붙인 서버 파일을 받거나 서버 파일을 바꾸는 중입니다. 터미널에서 키를 누르면 남은 작업을 멈춥니다.')];
    else if (userXfer && state === 'AWAITING_APPROVAL') ct = [T('제어: 전송 확인 대기'), 'awaiting', T('전송을 시작하려면 [전송], 그만두려면 Esc 또는 [거부]를 누르세요.')];
    return ct;
  }

  function updateAI(tab) {
    updateAIIcon(tab);
    const si = tab ? info(tab.sid) : null;
    const live = !!(tab && !tab.closed);
    // 제어 상태 배지
    const state = live ? si.control : 'USER';
    const userXfer = live && si.origin === 'user';
    const ct = controlText(tab);
    const badge = $('control-badge');
    badge.textContent = ct[0];
    badge.title = ct[2];
    badge.className = `badge ${ct[1]}`;
    // 대화 기록: 현재 탭 것만 보인다.
    for (const [s, x] of sinfo) if (x.logEl) x.logEl.hidden = !tab || s !== tab.sid;
    $('ai-empty').hidden = !!(tab && si.logEl && si.logEl.childElementCount);
    $('ai-error').textContent = (si && si.aiError) || '';
    // 터미널 테두리·라벨: AI가 제어 중임을 글자와 색으로 함께 알린다(승인 대기는 제안 상자가 대신 보인다)
    const termBox = $('terminals');
    termBox.dataset.ctl = ct[1];
    const lbl = $('term-ctl-label');
    lbl.hidden = !(live && (state === 'AI_THINKING' || state === 'AI_RUNNING' || state === 'AI_TRANSFERRING'));
    if (!lbl.hidden) {
      lbl.textContent = ct[0].slice(T('제어: ').length) + (state === 'AI_RUNNING' && si.inputWait ? T(' · 여기에 답하면 AI가 이어 갑니다') : '');
      lbl.className = ct[1];
    }
    const ready = live && tab.aiEnabled;
    $('ai-goal').disabled = !ready || si.busy;
    renderAIImages();
    // 요청 버튼은 AI 작업 중(또는 사용자 전송·삭제 중)에는 중지 버튼으로 바뀐다.
    // 중지는 서버에 아무것도 보내지 않고 제어권만 되찾는다(이미 실행 중인 명령은 계속 돈다 → [중지 (Ctrl+C)]).
    const stopMode = live && (si.busy || si.control !== 'USER');
    const send = $('ai-send');
    send.classList.toggle('stop', stopMode);
    send.disabled = stopMode ? false : (!ready || si.busy);
    const sendLabel = !stopMode ? T('요청')
      : userXfer ? (si.deleting ? T('삭제 멈추기') : T('전송 멈추기')) : T('AI 멈추기');
    send.setAttribute('aria-label', sendLabel);
    send.title = !stopMode ? T('요청 (Enter)')
      : userXfer ? T`${sendLabel} (Esc) · 남은 작업을 멈추고 제어권을 되찾습니다`
        : T('AI 멈추기 (Esc) · AI의 다음 행동을 막고 제어권을 되찾습니다. 서버에는 아무것도 보내지 않으며, 이미 실행 중인 명령은 계속 돕니다(멈추려면 [중지 (Ctrl+C)])');
    $('ai-goal').placeholder = !tab ? T('탭을 먼저 여세요.')
      : !tab.aiEnabled ? T('이 접속은 AI 사용이 꺼져 있습니다(접속 수정에서 켤 수 있음).')
        : si.busy ? T('AI 작업 중입니다. Esc나 오른쪽 중지 버튼으로 멈추고, 터미널에서 키를 누르면 제어권을 되찾습니다.')
          : T('예: 디스크 사용량이 높은 원인 찾기 (Enter 요청, Shift+Enter 줄바꿈)');
    $('ai-busy').hidden = !(live && si.busy);
    if (si && si.logEl) {
      // AI가 다음 행동을 정하는 동안만 '생각 중' 표시
      logThinking(si.logEl).hidden = !(live && si.busy && si.control === 'AI_THINKING');
    }
    $('ai-mask').disabled = !live;
    const auto = !!(live && si.auto);
    const mode = $('ai-mode');
    mode.disabled = !live;
    mode.querySelector('option[value="auto"]').disabled = !live || !tab.aiEnabled;
    const modeVal = auto ? 'auto' : 'manual';
    if (mode.value !== modeVal) mode.value = modeVal;
    mode.classList.toggle('auto', auto);
    mode.title = mode.selectedOptions[0].title;
    $('auto-badge').hidden = !auto;
    $('ai-mask').checked = !!(si && si.mask);
    // 채팅 바꾸기(새 채팅, 이전 채팅 불러오기)는 연결된 탭에서 AI 작업이 없을 때만
    const chatOk = live && !si.busy && si.control === 'USER';
    $('btn-chat-new').disabled = !chatOk;
    $('btn-chat-history').disabled = !live;
    if (!live && !$('chat-history').hidden) closeChatHistory();
    // [중지 (Ctrl+C)]는 AI가 승인받은 명령을 실행 중일 때만 쓴다. 다른 때 Ctrl+C를 보내면 사용자의 입력을 끊을 수 있다.
    $('btn-stop').hidden = !(live && si.control === 'AI_RUNNING');
    // 제안 바
    const p = live && si.control === 'AWAITING_APPROVAL' ? si.proposal : null;
    showProposal(p);
    showQuestion(live && si.control === 'AWAITING_ANSWER' ? si.question : null);
    $('ai-form').hidden = !$('proposal').hidden || !$('question').hidden;
  }

  // ---- AI 질문 창: 승인 창과 같은 자리에 뜨고, 답하면 AI가 같은 작업을 이어 간다 ----
  // 선택지가 있으면 번호로 골라 바로 답하고, 마지막 '직접 입력'을 고르면 입력란을 연다.
  let shownQuestion = null;
  function questionOptions(ev) {
    return Array.isArray(ev.options) ? ev.options.filter((o) => typeof o === 'string') : [];
  }
  function qRender() {
    const q = shownQuestion;
    [...$('q-opts').children].forEach((o, i) => {
      o.classList.toggle('sel', i === q.sel);
      o.setAttribute('aria-selected', i === q.sel ? 'true' : 'false');
    });
    $('q-answer').hidden = $('q-send').hidden = !q.typing;
  }
  function qChoose(i) {
    const q = shownQuestion;
    if (!q || i < 0 || i > q.options.length) return;
    q.sel = i;
    const wait = Date.now() < q.readyAt;
    if (!wait) q.typing = i === q.options.length;
    qRender();
    $('q-msg').textContent = wait ? T('방금 나타난 질문입니다. 잠시 뒤에 고르세요.') : '';
    if (wait) return;
    if (q.typing) $('q-answer').focus();
    else sendAnswer(q.options[i]);
  }
  function showQuestion(q) {
    if (q === shownQuestion) return;
    shownQuestion = q;
    $('question').hidden = !q;
    if (!q) return;
    $('q-conn').textContent = q.conn;
    $('q-text').replaceChildren(renderMarkdown(q.text));
    $('q-text').scrollTop = 0;
    const choices = q.options.length ? [...q.options, T('직접 입력')] : [];
    $('q-title').textContent = choices.length ? T('AI 질문 · 선택 필요') : T('AI 질문 · 입력 필요');
    $('q-opts').hidden = !choices.length;
    $('q-opts').replaceChildren(...choices.map((text, i) => {
      const o = el('div', 'ask-opt');
      o.setAttribute('role', 'option');
      o.append(el('span', 'k', String(i + 1)), el('span', 't', text));
      return o;
    }));
    $('q-opts').scrollTop = 0;
    qRender();
    $('q-answer').value = q.draft;   // 다른 탭에 다녀와도 쓰던 답을 남긴다
    $('q-msg').textContent = '';
    $('q-send').disabled = false;
    // 답을 터미널에 잘못 치면 서버로 가므로, 초점이 터미널이나 AI 창에 있었으면 답 입력란으로 옮긴다.
    // 다른 입력란이나 떠 있는 창에서 치던 글자는 빼앗지 않는다.
    const at = document.activeElement;
    const free = !at || at === document.body || at.closest('.term-pane, #ai-panel');
    if (!rightOpen()) setRight(true);
    if (free && !document.querySelector('.modal:not([hidden])')) $(q.typing ? 'q-answer' : 'q-opts').focus();
    const logs = $('ai-logs');
    logs.scrollTop = logs.scrollHeight;
  }
  $('q-answer').addEventListener('input', () => { if (shownQuestion) shownQuestion.draft = $('q-answer').value; });
  $('q-answer').addEventListener('keydown', (e) => {
    // 한글 조합 중의 Enter는 글자 확정이므로 보내지 않는다.
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      if (!e.repeat) $('question').requestSubmit();
    }
  });
  $('q-opts').addEventListener('click', (e) => qChoose([...$('q-opts').children].indexOf(e.target.closest('.ask-opt'))));
  $('q-opts').addEventListener('keydown', (e) => {
    const q = shownQuestion;
    if (!q || e.isComposing || e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const n = q.options.length + 1;
      q.sel = (q.sel + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
      qRender();
      $('q-opts').children[q.sel].scrollIntoView({ block: 'nearest' });
    } else if (/^[1-9]$/.test(e.key) || e.key === 'Enter') {
      e.preventDefault();
      if (!e.repeat) qChoose(e.key === 'Enter' ? q.sel : Number(e.key) - 1);
    }
  });
  $('question').addEventListener('submit', (e) => {
    e.preventDefault();
    if (!shownQuestion || !shownQuestion.typing) return;
    const text = $('q-answer').value.trim();
    if (!text) { $('q-msg').textContent = T('답을 입력하세요.'); return; }
    sendAnswer(text);
  });
  async function sendAnswer(text) {
    const sid = activeSid;
    const q = shownQuestion;
    if (!sid || !q || !apiReady || $('q-send').disabled) return;
    $('q-send').disabled = true;
    const res = await Promise.resolve(api().ai_answer(sid, q.id, text)).catch(() => ({ ok: false }));
    if (res.ok) {
      // 이어서 오는 제안을 터미널에서 바로 Enter/Esc로 고를 수 있게 한다.
      // 그새 다음 질문이 떴으면 답 입력란에 그대로 둔다(다음 답이 터미널로 들어가지 않게).
      if (sid === activeSid && (!shownQuestion || shownQuestion === q)) focusTerm();
    } else if (q === shownQuestion) {
      $('q-send').disabled = false;
      $('q-msg').textContent = res.error || T('답을 보내지 못했습니다.');
    }
  }
  $('q-stop').addEventListener('click', () => aiInterrupt(activeSid));

  let shownProposalId = null;
  // ---- AI 제안 승인 창: VS Code의 Claude 승인 창처럼 번호 선택지(1 예 / 2 예, 묻지 않기 / 3 아니요) ----
  let propSel = 0;   // 고른 선택지 위치(보이는 것 중)
  function propOptions() {
    return [...document.querySelectorAll('#prop-opts .ask-opt')].filter((o) => !o.hidden);
  }
  function propRenderSel() {
    const opts = propOptions();
    propSel = Math.max(0, Math.min(opts.length - 1, propSel));
    opts.forEach((o, i) => { o.classList.toggle('sel', i === propSel); o.setAttribute('aria-selected', i === propSel ? 'true' : 'false'); });
  }
  function showProposal(p) {
    const box = $('proposal');
    if (!p) {
      box.hidden = true;
      shownProposalId = null;
      $('prop-password').value = '';
      $('prop-given-text').textContent = '';
      clearTimeout(guardTimer);
      return;
    }
    if (shownProposalId === p.id && !box.hidden) return;
    shownProposalId = p.id;
    const xfer = !!p.direction;
    box.classList.toggle('transfer', xfer);
    $('prop-tag').textContent = p.input ? T('프로그램에 입력 · 아직 보내지 않음') : !xfer ? T('명령 실행 · 아직 보내지 않음')
      : p.direction === 'download' ? T('파일 다운로드 · 아직 시작하지 않음') : T('파일 업로드 · 아직 시작하지 않음');
    $('prop-conn').textContent = p.conn;
    showEnv($('prop-env'), connUI((tabs.get(activeSid) || {}).connId));
    $('prop-command').textContent = p.input ? inputText(p.command) : p.command;   // 잘라서 표시하지 않는다
    $('prop-command').hidden = xfer;
    const dl = $('prop-detail');
    dl.replaceChildren();
    dl.hidden = !xfer;
    const d = p.detail || {};
    if (xfer) {
      for (const [k, v] of [[T('방향'), d.directionText], [T('원본'), d.source], [T('대상'), d.target], [T('크기'), d.sizeText],
        [T('덮어쓰기'), d.overwrite], ['SHA-256', d.sha256]]) {
        if (v === undefined || v === null || v === '') continue;
        dl.appendChild(el('dt', null, k));
        dl.appendChild(el('dd', null, String(v)));   // 전체 경로를 자르지 않는다
      }
    }
    const diff = xfer && typeof d.diff === 'string' ? d.diff : '';
    $('prop-diff').hidden = !diff;
    $('prop-diff').open = !!(diff && d.diffOk);
    $('prop-diff-text').replaceChildren();
    if (diff) renderDiff($('prop-diff-text'), diff);
    $('prop-reason').textContent = [p.input && p.prompt ? T`프로그램의 질문: ${p.prompt}` : '', p.reason ? T`이유: ${p.reason}` : ''].filter(Boolean).join('\n');
    const risk = $('prop-risk');
    risk.textContent = RISK_TEXT[p.risk] || T`위험도(AI 주장): ${p.risk}`;
    risk.className = `risk ${p.risk in RISK_TEXT ? p.risk : ''}`;
    const ul = $('prop-warnings');
    ul.replaceChildren();
    for (const w of p.warnings) ul.appendChild(el('li', null, xfer ? T`주의: ${w}` : T`앱 경고: ${w}`));
    // 선택지: 파일 전송·경고 명령·위험도 높음에는 '묻지 않기'를 두지 않는다(그런 것은 Auto에서도 묻는다)
    const tab = activeSid && tabs.get(activeSid);
    const canAuto = !xfer && !p.input && !p.warnings.length && p.risk !== 'high' && !!(tab && tab.aiEnabled) && !info(activeSid).auto;
    $('prop-q').textContent = p.input ? T('실행 중인 프로그램에 이 입력을 보낼까요?') : xfer ? T('AI가 제안한 파일 전송을 시작할까요?') : T('AI가 제안한 이 명령을 실행할까요?');
    $('prop-yes-text').textContent = p.key ? T('예, 이 키만 보내기 (Enter 없음)') : p.input ? T('예, 보내기 (끝에 Enter)') : xfer ? T('예, 전송하기') : T('예, 실행하기');
    $('prop-opt-auto').hidden = !canAuto;
    // 비밀번호가 든 줄: 보낼 방법을 사용자가 고른다. 터미널의 Enter로는 보내지 않는다
    const sec = p.secret;
    $('prop-opt-yes').hidden = !!sec;
    $('prop-opt-fill').hidden = !(sec && sec.fill);
    $('prop-opt-given').hidden = !(sec && sec.given);
    $('prop-opt-self').hidden = !sec;
    $('prop-given-text').textContent = sec && sec.given ? T`AI가 적은 값 그대로 보내기: ${sec.given}` : '';
    $('prop-password').value = '';
    $('prop-pw-row').hidden = true;
    if (sec) $('prop-q').textContent = T('비밀번호가 필요한 줄입니다. 어떻게 보낼까요?');
    propOptions().forEach((o, i) => { o.querySelector('.k').textContent = String(i + 1); });
    $('prop-no-row').hidden = true;
    $('prop-reject-reason').value = '';
    $('prop-msg').textContent = '';
    $('prop-hint').textContent = sec
      ? T('고르거나 누르세요(이 창을 누르면 숫자 키와 ↑↓도 됩니다). 여기에 입력한 비밀번호는 AI에 보내지 않고 저장하지도 않지만, 터미널 화면에는 보일 수 있습니다. 터미널의 Enter로는 보내지 않습니다.')
      : xfer
      ? T('1~2 키나 ↑↓·Enter로 고르거나 누르세요(이 창을 누른 뒤). 파일 전송은 터미널의 Enter로는 승인하지 않습니다. Esc는 거부입니다.')
      : T`터미널에서 Enter = 1, Esc = ${canAuto ? 3 : 2}. 이 창을 누르면 숫자 키와 ↑↓로 고를 수 있습니다. ${p.input
        ? T('터미널에 다른 글자를 치면 이 제안을 거두고 직접 답한 것으로 보며, AI는 작업을 이어 갑니다.')
        : T('다른 키를 누르면 제어권을 되찾고 그 키는 서버로 갑니다.')}`;
    propSel = 0;
    propRenderSel();
    box.hidden = false;
    if (!rightOpen()) setRight(true);
    $('prop-body').scrollTop = 0;
    // 제안이 나타난 직후에는 실수로 승인하지 않도록 '예'를 잠시 막는다.
    const wait = p.readyAt - Date.now();
    $('prop-opt-yes').classList.toggle('locked', wait > 0);
    $('prop-opt-auto').classList.toggle('locked', wait > 0);
    clearTimeout(guardTimer);
    if (wait > 0) guardTimer = setTimeout(() => { $('prop-opt-yes').classList.remove('locked'); $('prop-opt-auto').classList.remove('locked'); }, wait);
    const logs = $('ai-logs');
    logs.scrollTop = logs.scrollHeight;
  }

  function fitActive() {
    for (const tab of shownTabs()) { try { tab.fit.fit(); } catch (_) { /* 숨김 상태 */ } }
  }

  function focusTerm() {
    const tab = activeSid && tabs.get(activeSid);
    if (tab) tab.term.focus();
  }

  async function propApprove() {
    const sid = activeSid;
    const p = sid && info(sid).proposal;
    if (!p || !apiReady) return false;
    if ($('prop-opt-yes').classList.contains('locked')) { $('prop-msg').textContent = T('방금 나타난 제안입니다. 잠시 뒤에 고르세요.'); return false; }
    const res = await api().ai_approve(sid, p.id);
    if (!res.ok) { $('prop-msg').textContent = res.error || T('승인하지 못했습니다.'); return false; }
    focusTerm();
    return true;
  }
  // 비밀번호가 든 줄을 고른 방법으로 보낸다(self는 제안만 거두고 터미널로 초점을 옮긴다)
  async function propSecret(how) {
    const sid = activeSid;
    const p = sid && info(sid).proposal;
    if (!p || !apiReady) return;
    const res = await api().ai_secret(sid, p.id, how, how === 'fill' ? $('prop-password').value : '');
    if (!res.ok) { $('prop-msg').textContent = res.error || T('보내지 못했습니다.'); return; }
    $('prop-password').value = '';
    focusTerm();
  }
  async function propReject() {
    const sid = activeSid;
    const p = sid && info(sid).proposal;
    if (!p || !apiReady) return;
    const res = await api().ai_reject(sid, p.id, $('prop-reject-reason').value);
    if (!res.ok) $('prop-msg').textContent = res.error || T('거부하지 못했습니다.');
    focusTerm();
  }
  async function propChoose(opt) {
    if (!opt || opt.hidden) return;
    const kind = opt.dataset.opt;
    if (kind === 'yes') { await propApprove(); return; }
    if (kind === 'given' || kind === 'self') { await propSecret(kind); return; }
    if (kind === 'fill') {
      // 처음 고르면 비밀번호 칸을 연다. 칸의 Enter나 다시 고르면 보낸다
      if ($('prop-pw-row').hidden) { $('prop-pw-row').hidden = false; $('prop-password').focus(); return; }
      await propSecret('fill');
      return;
    }
    if (kind === 'auto') {
      if (opt.classList.contains('locked')) { $('prop-msg').textContent = T('방금 나타난 제안입니다. 잠시 뒤에 고르세요.'); return; }
      const id = shownProposalId;
      await setAutoMode(true);                    // 위험 안내와 확인을 거친다
      const si = activeSid && info(activeSid);
      if (si && si.auto && si.proposal && si.proposal.id === id) await propApprove();
      return;
    }
    // 아니요: 처음 고르면 이유 입력칸을 연다. 입력칸의 Enter나 다시 고르면 거부한다.
    if ($('prop-no-row').hidden) {
      $('prop-no-row').hidden = false;
      $('prop-reject-reason').focus();
      return;
    }
    await propReject();
  }
  $('prop-opts').addEventListener('click', (e) => {
    const opt = e.target.closest('.ask-opt');
    if (!opt) return;
    propSel = propOptions().indexOf(opt);
    propRenderSel();
    propChoose(opt);
  });
  $('prop-opts').addEventListener('mousemove', (e) => {
    const opt = e.target.closest('.ask-opt');
    if (!opt) return;
    const i = propOptions().indexOf(opt);
    if (i >= 0 && i !== propSel) { propSel = i; propRenderSel(); }
  });
  $('proposal').addEventListener('keydown', (e) => {
    if (e.isComposing) return;
    const inReason = e.target === $('prop-reject-reason');
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); propReject(); return; }
    if (e.target === $('prop-password')) {
      if (e.key === 'Enter' && !e.repeat) { e.preventDefault(); propSecret('fill'); }
      return;
    }
    if (inReason) {
      // 이유 입력란의 Enter는 거부로 처리한다(승인으로 쓰지 않는다)
      if (e.key === 'Enter') { e.preventDefault(); propReject(); }
      return;
    }
    const opts = propOptions();
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      propSel = (propSel + (e.key === 'ArrowDown' ? 1 : opts.length - 1)) % opts.length;
      propRenderSel();
    } else if (/^[1-9]$/.test(e.key)) {
      const opt = opts[Number(e.key) - 1];
      if (opt) { e.preventDefault(); propSel = Number(e.key) - 1; propRenderSel(); propChoose(opt); }
    } else if (e.key === 'Enter' && !e.repeat) {
      e.preventDefault();
      propChoose(opts[propSel]);
    }
  });

  $('btn-stop').addEventListener('click', async () => {
    const sid = activeSid;
    if (!sid || !apiReady) return;
    const res = await api().ai_stop(sid);
    if (!res.ok) notify(res.error, 'error');
    focusTerm();
  });

  // AI 멈추기: 요청 버튼(중지 모드)과 터미널 밖에서 누른 Esc가 쓴다. 서버에는 아무것도 보내지 않는다.
  async function aiInterrupt(sid) {
    if (!sid || !apiReady) return;
    const res = await api().ai_interrupt(sid);
    if (!res.ok) setAIError(sid, res.error);
    focusTerm();
  }

  // '다시 안 보기'를 고르면 자동 승인을 켤 때 위험 안내 창을 띄우지 않는다(AI 설정에서 되돌릴 수 있음).
  let autoNoticeOff = false;
  async function saveAutoNotice(off) {
    if (off === autoNoticeOff) return;
    const res = await Promise.resolve(api().save_ui_prefs({ autoNoticeOff: off ? 1 : 0 })).catch(() => null);
    if (res && res.ok) autoNoticeOff = off;
    else notify(T('위험 안내 창 설정을 저장하지 못했습니다.'), 'error');
  }

  async function setAutoMode(on) {
    const sid = activeSid;
    if (!sid || !apiReady || info(sid).auto === on) return;
    if (on && !autoNoticeOff) {
      const tab = tabs.get(sid);
      const ok = await confirmDialog({
        title: T('자동 승인(Auto)을 켤까요?'),
        lead: T`접속: ${tab ? tab.name : ''}`,
        body: [
          { text: T('앱 경고가 없는 명령(예: ls, df, mkdir, mv)과 정해진 sudo 조회(예: sudo docker ps, sudo systemctl status)는 묻지 않고 바로 실행합니다.'), strong: true },
          T('그 밖에 rm, sudo, systemctl restart, 파일 덮어쓰기 등 경고가 붙는 명령과 AI가 위험도 높음으로 밝힌 명령, 파일 전송은 계속 묻습니다.'),
          T('nc, telnet 등으로 접속한 동안 AI가 보내는 줄(메일 발송 포함)도 묻지 않고 보냅니다. 비밀번호가 든 줄, 메일·파일 삭제, (y/N) 같은 질문의 답은 계속 묻습니다.'),
          { text: T('경고 검사는 완벽하지 않습니다. 서버 출력 속 문장에 속은 AI가 경고 없는 명령을 실행할 수 있습니다.'), strong: true },
          T('실행 중에도 아무 키나 누르면 AI의 다음 행동을 막고, 기록에는 \'자동 승인\'으로 남습니다.'),
          tab && tab.connId
            ? T('이 접속에 저장되어, 직접 승인으로 바꿀 때까지 새 채팅, 다시 접속, 앱을 다시 켠 뒤에도 유지됩니다.')
            : T('저장하지 않은 접속이라 이 탭에만 적용되며, 다시 접속하면 직접 승인으로 돌아갑니다.'),
        ],
        yes: T('위험을 알고 켜기'), key: 'T', danger: true, again: true,
      });
      if (!ok) return;   // 취소하면 '다시 안 보기'도 저장하지 않는다
      if ($('confirm-again').checked) await saveAutoNotice(true);
    }
    const res = await api().ai_set_auto(sid, on);
    if (res.ok) {
      info(sid).auto = !!res.auto;
      if (res.saved === false) notify(T('승인 방식을 저장하지 못했습니다. 다음에 접속하면 이전 방식으로 시작할 수 있습니다.'), 'warn');
    }
    else setAIError(sid, res.error || T('모드를 바꾸지 못했습니다.'));
    updateStatus();
  }
  $('ai-mode').addEventListener('change', () => {
    const on = $('ai-mode').value === 'auto';
    updateStatus();   // 확인을 받아 실제로 바뀔 때까지는 지금 모드를 그대로 보인다
    setAutoMode(on);
  });

  $('ai-mask').addEventListener('change', async () => {
    const sid = activeSid;
    if (!sid || !apiReady) return;
    const want = $('ai-mask').checked;
    const res = await api().ai_mask(sid, want);
    if (res.ok) info(sid).mask = !!res.on;
    else setAIError(sid, res.error);
    updateStatus();
  });

  // ---- 채팅: 새 채팅, 채팅 기록 (VS Code의 Claude Code 기록처럼 제목 목록에서 골라 이어 하기) ----
  // 대화 창만 비우고 다시 그린다. 승인 상자, 실행 과정, 분석 탭은 그대로 둔다.
  function clearChat(sid) {
    const si = info(sid);
    if (si.logEl) si.logEl.replaceChildren();
    si.cards = new Map();
    si.lastCard = null;
    si.turn = null;
    si.analysisTask = false;
    setAIError(sid, '');
  }
  function replayChat(sid, events) {
    const si = info(sid);
    for (const ev of events) {
      if (!ev || typeof ev !== 'object') continue;
      try { onAIEvent({ ...ev, sid }, true); } catch (_) { /* 한 항목을 못 그려도 나머지는 보인다 */ }
    }
    endTurn(sid);
    // 끝맺지 못한 채 저장된 카드(앱 종료 등)는 지난 일로 표시한다. 다시 승인하거나 실행할 수 없다.
    for (const c of si.cards.values()) {
      if (/\b(pending|running)\b/.test(c.card.className)) setCard(c, 'rejected', T('이전 채팅 기록 · 결과가 남지 않음'));
    }
    if (si.askLabel) si.askLabel.textContent = T('AI 질문 · 답하지 않음');
    si.askLabel = null;
    // 불러온 카드는 지난 기록이다. 새 제안과 번호가 겹쳐도 섞이지 않도록 목록에서 뺀다.
    si.cards = new Map();
    si.lastCard = null;
    si.analysisTask = false;
  }

  async function newChat() {
    const sid = activeSid;
    if (!sid || !apiReady || $('btn-chat-new').disabled) return;
    closeChatHistory();
    const res = await api().ai_chat_new(sid);
    if (!res.ok) { setAIError(sid, res.error); return; }
    clearChat(sid);
    info(sid).chatId = null;
    updateStatus();
    $('ai-goal').focus();
  }

  let chatItems = [];
  let chatMore = false;      // 보이는 것 말고 채팅이 더 있음
  let chatSeq = 0;           // 늦게 온 찾기 결과를 버리기 위한 번호
  let chatTimer = 0;
  let chatLoading = false;   // 찾는 중에는 예전 목록을 Enter로 열지 않는다
  function closeChatHistory() {
    clearTimeout(chatTimer);
    chatSeq++;
    chatLoading = false;
    $('chat-history').hidden = true;
    $('btn-chat-history').setAttribute('aria-expanded', 'false');
  }
  // DB 시각(UTC ISO)을 '오늘/어제/이번 주/이전'으로 묶는다
  function chatGroup(iso) {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return T('이전');
    const start = new Date(); start.setHours(0, 0, 0, 0);
    const day = 86400000;
    if (d >= start) return T('오늘');
    if (d >= start - day) return T('어제');
    if (d >= start - 6 * day) return T('최근 7일');
    return T('이전');
  }
  function renderChatHistory() {
    const q = $('chat-history-q').value.trim();
    const list = $('chat-history-list');
    list.replaceChildren();
    const cur = info(activeSid).chatId;
    let group = '';
    let n = 0;
    for (const c of chatItems) {
      const g = chatGroup(c.updated);
      if (g !== group) { group = g; const gl = el('li', 'group', g); gl.setAttribute('role', 'presentation'); list.appendChild(gl); }
      const li = el('li');
      li.appendChild(el('span', 'title', c.title));
      const del = el('button', 'del', '✕');
      del.type = 'button';
      del.tabIndex = -1;
      del.title = T('이 채팅 삭제 (Del)');
      del.setAttribute('aria-label', T`채팅 삭제: ${c.title}`);
      li.appendChild(del);
      li.setAttribute('role', 'option');
      li.tabIndex = -1;
      li.dataset.id = String(c.id);
      li.title = T`${c.title}\n마지막 대화: ${fmtTime(c.updated)}`;
      li.setAttribute('aria-selected', c.id === cur ? 'true' : 'false');
      list.appendChild(li);
      n++;
    }
    $('chat-history-empty').hidden = n > 0;
    $('chat-history-empty').textContent = q ? T('찾는 채팅이 없습니다.') : T('이 접속에서 나눈 채팅이 없습니다.');
    $('chat-history-more').hidden = !chatMore;
    $('chat-history-more').textContent = T`최근 ${n}개만 보입니다. 이전 채팅은 제목으로 찾으세요. 접속마다 ${prefs.chatKeep}개까지 저장하고 넘으면 오래된 것부터 지웁니다.`;
  }
  function chatHistoryError(msg) {
    $('chat-history-error').textContent = msg || '';
    $('chat-history-error').hidden = !msg;
  }
  // 목록을 다시 읽는다. 찾는 글자가 있으면 이 접속의 전체 채팅에서 찾는다(코어가 DB에서 찾음).
  async function loadChatHistory(sid) {
    clearTimeout(chatTimer);
    const seq = ++chatSeq;
    chatLoading = true;
    let res;
    try { res = await api().ai_chat_list(sid, $('chat-history-q').value.trim()); }
    catch (_) { res = { ok: false, error: T('채팅 기록을 읽지 못했습니다.') }; }
    if (seq !== chatSeq || sid !== activeSid) return null;
    chatLoading = false;
    if (res.ok) {
      chatItems = Array.isArray(res.chats) ? res.chats : [];
      chatMore = !!res.more;
      if (res.current !== undefined) info(sid).chatId = res.current || null;
      renderChatHistory();
    }
    return res;
  }
  async function openChatHistory() {
    const sid = activeSid;
    if (!sid || !apiReady) return;
    $('chat-history-q').value = '';
    chatHistoryError('');
    const res = await loadChatHistory(sid);
    if (!res) return;
    if (!res.ok) { setAIError(sid, res.error); return; }
    $('chat-history').hidden = false;
    $('btn-chat-history').setAttribute('aria-expanded', 'true');
    $('chat-history-q').focus();
  }
  async function pickChat(id) {
    const sid = activeSid;
    if (!sid || !apiReady) return;
    const si = info(sid);
    if (si.busy || si.control !== 'USER') { setAIError(sid, T('AI 작업이 끝난 뒤 채팅을 바꿀 수 있습니다. 먼저 [AI 멈추기]를 누르세요.')); return; }
    closeChatHistory();
    if (id === si.chatId) { $('ai-goal').focus(); return; }
    const res = await api().ai_chat_open(sid, id);
    if (!res.ok) { setAIError(sid, res.error); return; }
    clearChat(sid);
    si.chatId = res.id;
    replayChat(sid, Array.isArray(res.events) ? res.events : []);
    updateStatus();
    $('ai-goal').focus();
  }

  async function deleteChat(id) {
    const sid = activeSid;
    const c = chatItems.find((x) => x.id === id);
    if (!sid || !apiReady || !c) return;
    chatHistoryError('');
    const ok = await confirmDialog({
      title: T('채팅 삭제'), lead: T('이 채팅을 기록에서 지울까요? 되돌릴 수 없습니다.'),
      body: [{ text: c.title, strong: true }, T`마지막 대화: ${fmtTime(c.updated)}`,
        ...(id === info(sid).chatId ? [T('지금 열어 둔 채팅입니다. 지우면 새 채팅으로 시작합니다.')] : []),
        T('명령과 파일 전송의 감사 기록은 지워지지 않습니다.')],
      yes: T('삭제'), key: 'D', danger: true,
    });
    if (sid !== activeSid || !sinfo.has(sid)) return;
    if (ok) {
      let res;
      try { res = await api().ai_chat_delete(sid, id); }
      catch (_) { res = { ok: false, error: T('채팅을 지우지 못했습니다.') }; }
      if (res.ok && res.current && sinfo.has(sid)) {
        clearChat(sid);
        info(sid).chatId = null;
        updateStatus();
      }
      if (sid !== activeSid) return;
      if (!res.ok) chatHistoryError(res.error);
      else {
        const r = await loadChatHistory(sid);
        if (r && !r.ok) chatHistoryError(r.error);
      }
    }
    if (!$('chat-history').hidden) $('chat-history-q').focus();
  }

  $('btn-chat-new').addEventListener('click', newChat);
  $('btn-chat-history').addEventListener('click', () => {
    if ($('chat-history').hidden) openChatHistory(); else closeChatHistory();
  });
  $('chat-history-q').addEventListener('input', () => {
    const sid = activeSid;
    clearTimeout(chatTimer);
    chatSeq++;
    chatLoading = true;
    chatHistoryError('');
    chatTimer = setTimeout(async () => {
      const res = await loadChatHistory(sid);
      if (res && !res.ok) chatHistoryError(res.error);
    }, 150);
  });
  $('chat-history-list').addEventListener('click', (e) => {
    const li = e.target.closest('li[role="option"]');
    if (!li) return;
    if (e.target.closest('.del')) deleteChat(Number(li.dataset.id)); else pickChat(Number(li.dataset.id));
  });
  // 키보드: 위/아래로 고르고 Enter로 열기, Esc로 닫기(터미널의 Esc 처리와 섞이지 않게 여기서 멈춘다)
  $('chat-history').addEventListener('keydown', (e) => {
    const opts = [...$('chat-history-list').querySelectorAll('li[role="option"]')];
    const i = opts.indexOf(document.activeElement);
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeChatHistory(); $('btn-chat-history').focus(); }
    else if (e.key === 'ArrowDown' && opts.length) { e.preventDefault(); opts[Math.min(opts.length - 1, i + 1)].focus(); }
    else if (e.key === 'ArrowUp' && opts.length) { e.preventDefault(); if (i <= 0) $('chat-history-q').focus(); else opts[i - 1].focus(); }
    else if (e.key === 'Delete' && i >= 0) { e.preventDefault(); deleteChat(Number(opts[i].dataset.id)); }
    else if (e.key === 'Enter' && !e.isComposing && !e.target.closest('.del')) {
      const li = i >= 0 ? opts[i] : (opts.length === 1 && !chatLoading ? opts[0] : null);
      if (li) { e.preventDefault(); pickChat(Number(li.dataset.id)); }
    }
  });
  document.addEventListener('mousedown', (e) => {
    if ($('chat-history').hidden || !$('modal-confirm').hidden) return;   // 삭제 확인 창을 누를 때는 닫지 않는다
    if (!$('chat-history').contains(e.target) && !$('btn-chat-history').contains(e.target)) closeChatHistory();
  });

  // ---- 작업 요청 ----
  // AI 오류는 탭마다 따로 둔다(다른 탭으로 바꾸면 그 탭의 오류만 보인다).
  function setAIError(sid, msg) {
    if (sid && sinfo.has(sid)) info(sid).aiError = msg || '';
    if (!sid || sid === activeSid) $('ai-error').textContent = msg || '';
  }

  // files: 요청에 쓸 파일과 폴더 [{side, path, dir, analyze}]
  let aiStarting = false;   // 붙인 서버 파일을 받는 동안 같은 요청을 두 번 보내지 않게
  async function startAI(sid, goal, files, images = aiImagesPayload(sid), applied = false) {
    if (aiStarting) { setAIError(sid, T('앞서 보낸 요청의 파일을 받는 중입니다. 끝난 뒤 다시 보내세요.')); return; }
    aiStarting = true;
    setAIError(sid, '');
    info(sid).preSteps = null;
    let res;
    if (images === null) { aiStarting = false; setAIError(sid, T('이미지를 준비하는 중입니다. 잠시 뒤 다시 보내세요.')); return; }
    try { res = await api().ai_start(sid, goal, files, images); }
    catch (_) { res = { ok: false }; }
    finally { aiStarting = false; }
    // 작업을 시작하지 못했으면 모아 둔 받기 과정은 버린다(상태 표시줄의 [실행 과정]에는 남아 있음)
    if (!res.ok) info(sid).preSteps = null;
    if (res.ok) {
      if (res.chatId) info(sid).chatId = res.chatId;
      delete info(sid).pins;
      sentImages(sid, images);
      updateAIFiles();
      if (sid !== activeSid) return;   // 파일을 받는 동안 다른 탭으로 옮겼으면 그 탭의 입력은 건드리지 않는다
      $('ai-goal').value = '';
      focusTerm();   // 제안이 오면 터미널에서 바로 Enter/Esc를 쓸 수 있게
      return;
    }
    updateAIFiles();
    if (res.needConsent) { showConsent(sid, goal, files, images, res); return; }
    // 안쪽 셸(sudo su 등): 물어보고 완료 감지를 적용한 뒤 같은 요청을 이어서 보낸다(한 번만)
    if (res.needShell && !applied && sid === activeSid) {
      if (await applyInnerShell(sid, String(res.needShell))) startAI(sid, goal, files, images, true);
      return;
    }
    setAIError(sid, res.error || T('AI 작업을 시작하지 못했습니다.'));
    if (res.needSettings) openAISettings();
  }

  async function applyInnerShell(sid, prompt) {
    const ok = await confirmDialog({
      title: T('이 셸에 완료 감지를 적용할까요?'),
      lead: T('sudo su, bash, ssh 등으로 연 안쪽 셸로 보입니다. AI가 명령의 끝을 알 수 있게 설정 한 줄을 입력한 뒤 요청을 시작합니다.'),
      body: [T`접속: ${tabs.get(sid).label}`, { text: T`지금 프롬프트: ${prompt}`, strong: true },
        T('이 셸에만 적용하며 서버 파일은 바꾸지 않습니다.'),
        T('셸이 아닌 프로그램의 프롬프트이면 [취소]를 누르세요.')],
      yes: T('적용하고 시작'), key: 'A',
    });
    if (!sinfo.has(sid) || !tabs.has(sid)) return false;
    if (!ok) { setAIError(sid, T('완료 감지를 적용하지 않아 AI 작업을 시작하지 않았습니다.')); return false; }
    let r;
    try { r = await api().apply_shell_marks(sid, true); }
    catch (_) { r = { ok: false }; }
    if (!sinfo.has(sid) || !tabs.has(sid)) return false;
    if (!r.ok) setAIError(sid, r.error || T('AI 작업을 시작하지 못했습니다.'));
    return r.ok;
  }

  $('ai-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const sid = activeSid;
    if (sid && $('ai-send').classList.contains('stop')) { aiInterrupt(sid); return; }
    const goal = $('ai-goal').value.trim();
    if (!sid || !goal || !apiReady || $('ai-send').disabled) return;
    startAI(sid, goal, aiFiles().map(({ side, path, dir, analyze }) => ({ side, path, dir: !!dir, analyze: !!analyze })));
  });
  $('ai-goal').addEventListener('keydown', (e) => {
    // 한글 조합 중의 Enter는 글자 확정이므로 요청으로 보지 않는다.
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      $('ai-form').requestSubmit();
    }
  });

  // ---- 붙여넣은 이미지 (요청당 5개까지. 사용자 요청으로 추가) ----
  // 원본은 요청과 함께 AI에 보내고(코어는 대화 맥락의 메모리에만 둔다), 작은 미리보기는 요청 말풍선과
  // 채팅 기록에 쓴다. 이미지 속 글자는 가릴 수 없다(README에 안내). 탭마다 따로 둔다.
  const AI_MAX_IMAGES = 5;
  const IMG_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
  const IMG_MAX_BYTES = 3750000;    // core/src/ai/images.rs의 MAX_IMAGE_BYTES와 같게
  const IMG_MAX_EDGE = 1568;        // 긴 변이 이보다 크면 줄여 보낸다(AI가 읽는 크기. 요청도 작아진다)
  const THUMB_EDGE = 240;
  const THUMB_MAX_BYTES = 60000;    // images.rs의 MAX_THUMB_BYTES(64KB)보다 조금 작게
  const fullImages = new Map();     // 미리보기 주소 → 원본 주소(이 실행 동안만. 말풍선에서 크게 보기)
  function isImageUrl(u) { return typeof u === 'string' && /^data:image\/(png|jpeg|gif|webp);base64,[A-Za-z0-9+/=]+$/.test(u); }
  function aiImages(sid) {
    if (!sid || !sinfo.has(sid)) return [];
    const si = info(sid);
    return si.images || (si.images = []);
  }
  // 보낼 값. 아직 준비 중인 이미지가 있으면 null
  function aiImagesPayload(sid) {
    const list = aiImages(sid);
    if (list.some((x) => !x.data)) return null;
    return list.map((x) => ({ type: x.type, data: x.data, thumb: { type: x.thumbType, data: x.thumbData } }));
  }
  // 보낸 이미지만 뺀다(요청을 시작하는 동안 새로 붙인 이미지는 남긴다)
  function sentImages(sid, sent) {
    const data = new Set((Array.isArray(sent) ? sent : []).map((x) => x.data));
    const list = aiImages(sid);
    for (const x of list.filter((y) => data.has(y.data))) {
      fullImages.set(`data:${x.thumbType};base64,${x.thumbData}`, x.url);
      if (fullImages.size > 50) fullImages.delete(fullImages.keys().next().value);
    }
    info(sid).images = list.filter((y) => !data.has(y.data));
    renderAIImages();
  }
  function renderAIImages() {
    const sid = activeSid;
    const list = aiImages(sid);
    const box = $('ai-images');
    box.hidden = !list.length;
    const nodes = list.map((x, i) => {
      const b = el('div', x.data ? 'ai-image' : 'ai-image busy');
      b.tabIndex = 0;
      b.setAttribute('role', 'button');
      b.title = x.data ? T`${x.name} · ${x.w}×${x.h} · ${fmtSize(x.bytes)}${x.resized ? T(' (줄여서 보냄)') : ''}\n눌러서 크게 보기` : T('이미지를 준비하는 중…');
      b.setAttribute('aria-label', T`붙여넣은 이미지 ${i + 1}${x.data ? '' : T(' (준비 중)')}`);
      if (x.thumbData) { const img = el('img'); img.alt = ''; img.src = `data:${x.thumbType};base64,${x.thumbData}`; b.appendChild(img); }
      const open = () => { if (x.data) openImageView(x.url, `${x.name} · ${x.w}×${x.h} · ${fmtSize(x.bytes)}${x.resized ? T(' (줄여서 보냄)') : ''}`); };
      b.addEventListener('click', (e) => { if (!e.target.closest('.ai-image-x')) open(); });
      b.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); open(); }
        else if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); removeAIImage(sid, x); $('ai-goal').focus(); }
      });
      const del = el('button', 'ai-image-x', '✕');
      del.type = 'button';
      del.title = T('이 이미지 빼기');
      del.setAttribute('aria-label', T`이미지 ${i + 1} 빼기`);
      del.addEventListener('click', () => { removeAIImage(sid, x); $('ai-goal').focus(); });
      b.appendChild(del);
      return b;
    });
    $('ai-images-list').replaceChildren(...nodes);
  }
  function removeAIImage(sid, x) {
    const list = aiImages(sid);
    const i = list.indexOf(x);
    if (i >= 0) list.splice(i, 1);
    renderAIImages();
  }
  function blobToBase64(blob) {
    return new Promise((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(String(r.result).replace(/^data:[^,]*,/, ''));
      r.onerror = () => reject(r.error);
      r.readAsDataURL(blob);
    });
  }
  function canvasBlob(bmp, w, h, type, quality) {
    const c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    const g = c.getContext('2d');
    if (type === 'image/jpeg') { g.fillStyle = '#fff'; g.fillRect(0, 0, w, h); }   // 투명한 부분이 검게 되지 않게
    g.imageSmoothingQuality = 'high';
    g.drawImage(bmp, 0, 0, w, h);
    return new Promise((resolve) => c.toBlob(resolve, type, quality));
  }
  function fitSize(w, h, edge) {
    const k = Math.min(1, edge / Math.max(w, h));
    return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))];
  }
  // 붙여넣은 파일 하나를 보낼 수 있는 이미지와 미리보기로 바꾼다. 너무 크면 줄인다.
  async function prepareImage(file) {
    const bmp = await createImageBitmap(file);
    try {
      const w = bmp.width;
      const h = bmp.height;
      let blob = file;
      let type = file.type;
      let resized = false;
      if (!IMG_TYPES.includes(type) || file.size > IMG_MAX_BYTES || Math.max(w, h) > IMG_MAX_EDGE) {
        const [nw, nh] = fitSize(w, h, IMG_MAX_EDGE);
        resized = true;
        type = 'image/png';
        blob = await canvasBlob(bmp, nw, nh, type);
        // 사진처럼 PNG로는 너무 큰 이미지는 JPEG로
        for (const q of [0.9, 0.8, 0.65]) {
          if (blob && blob.size <= IMG_MAX_BYTES) break;
          type = 'image/jpeg';
          blob = await canvasBlob(bmp, nw, nh, type, q);
        }
        if (!blob || blob.size > IMG_MAX_BYTES) throw new Error('too large');
      }
      let thumb = null;
      for (const [edge, q] of [[THUMB_EDGE, 0.8], [160, 0.7], [96, 0.6]]) {
        const [tw, th] = fitSize(w, h, edge);
        thumb = await canvasBlob(bmp, tw, th, 'image/jpeg', q);
        if (thumb && thumb.size <= THUMB_MAX_BYTES) break;
      }
      if (!thumb || thumb.size > THUMB_MAX_BYTES) throw new Error('thumb');
      const data = await blobToBase64(blob);
      const [rw, rh] = resized ? fitSize(w, h, IMG_MAX_EDGE) : [w, h];
      return { type, data, url: `data:${type};base64,${data}`, bytes: blob.size, w: rw, h: rh, resized,
        thumbType: 'image/jpeg', thumbData: await blobToBase64(thumb) };
    } finally { bmp.close(); }
  }
  async function addAIImages(sid, files) {
    const list = aiImages(sid);
    const room = AI_MAX_IMAGES - list.length;
    if (room <= 0) { setAIError(sid, T`이미지는 요청당 ${AI_MAX_IMAGES}개까지 붙일 수 있습니다.`); return; }
    if (files.length > room) setAIError(sid, T`이미지는 요청당 ${AI_MAX_IMAGES}개까지 붙일 수 있어 ${files.length - room}개는 넣지 않았습니다.`);
    else setAIError(sid, '');
    const items = files.slice(0, room).map((f) => ({ name: f.name && f.name !== 'image.png' ? f.name : T('붙여넣은 이미지'), file: f }));
    list.push(...items);
    renderAIImages();
    for (const x of items) {
      try { Object.assign(x, await prepareImage(x.file)); }
      catch (_) {
        removeAIImage(sid, x);
        setAIError(sid, T('이미지를 읽지 못했습니다. PNG, JPEG, GIF, WebP 이미지를 붙여 주세요.'));
        continue;
      }
      delete x.file;
      if (sid === activeSid) renderAIImages();
    }
  }
  $('ai-goal').addEventListener('paste', (e) => {
    const sid = activeSid;
    const dt = e.clipboardData;
    if (!sid || !dt || $('ai-goal').disabled) return;
    const files = [...dt.items].filter((it) => it.kind === 'file' && it.type.startsWith('image/')).map((it) => it.getAsFile()).filter(Boolean);
    if (!files.length) return;
    // 글자도 함께 있으면 글자는 평소처럼 붙여넣는다(웹 페이지에서 이미지와 글을 함께 복사한 경우)
    if (!dt.getData('text/plain')) e.preventDefault();
    addAIImages(sid, files);
  });

  // ---- 이미지 크게 보기 ----
  function openImageView(url, infoText) {
    if (!isImageUrl(url)) return;
    $('image-view').src = url;
    $('image-info').textContent = infoText || '';
    $('modal-image').hidden = false;
    $('image-close').focus();
  }
  function closeImageView() {
    $('modal-image').hidden = true;
    $('image-view').removeAttribute('src');
  }
  $('image-close').addEventListener('click', closeImageView);

  // ---- 동의 ----
  function showConsent(sid, goal, files, images, res) {
    pendingConsent = { sid, goal, files, images, provider: res.needConsent };
    $('consent-provider').textContent = res.label || res.needConsent;
    $('consent-url').textContent = res.baseUrl ? T`전송 주소: ${res.baseUrl}` : '';
    $('consent-redact').textContent = res.redactNotice || '';
    $('modal-consent').hidden = false;
    $('consent-no').focus();
  }
  async function closeConsent(agree) {
    const pc = pendingConsent;
    pendingConsent = null;
    $('modal-consent').hidden = true;
    if (!pc) return;
    if (!agree) { setAIError(pc.sid, T('동의하지 않아 AI 작업을 시작하지 않았습니다.')); return; }
    const res = await api().ai_consent(pc.provider);
    if (!res.ok) { setAIError(pc.sid, res.error); return; }
    loadAISettings();
    if (tabs.has(pc.sid)) startAI(pc.sid, pc.goal, pc.files, pc.images);
  }
  $('consent-yes').addEventListener('click', () => closeConsent(true));
  $('consent-no').addEventListener('click', () => closeConsent(false));

  // ---- AI 설정 ----
  async function loadAISettings() {
    if (!apiReady) return null;
    const res = await api().get_ai_settings();
    if (!res.ok) return null;
    aiSettings = res.settings;
    updateAIIcon(activeSid && tabs.get(activeSid));
    return aiSettings;
  }

  // 제공사를 바꿔 가며 고칠 때 입력한 값을 잃지 않도록 제공사별로 들고 있는다.
  let aisDraft = null;
  function aisProvider() { return aisDraft.providers.find((x) => x.id === $('ais-provider').value); }
  function aisStore() {
    const p = aisDraft && aisDraft.current && aisDraft.providers.find((x) => x.id === aisDraft.current);
    if (!p) return;
    p.model = $('ais-model').value;
    p.baseUrl = $('ais-url').value;
    if ((p.efforts || []).length) p.effort = $('ais-effort').value;
    p.keyDraft = $('ais-key').value;
    p.clearKey = $('ais-clear-key').checked;
  }
  // 모델 콤보 상자: 입력란이 실제 값이고, ▾ 목록에서 고르면 입력란에 넣는다.
  // 목록은 제공사별 최신 모델 몇 가지(core/src/ai/provider.rs의 suggested_models). 목록에 없는 이름도 그대로 입력할 수 있다.
  let comboItems = [];
  let comboActive = -1;
  function comboOpen() { return !$('ais-model-menu').hidden; }
  function comboRender(filter) {
    const menu = $('ais-model-menu');
    const all = aisDraft ? (aisProvider().suggested || []) : [];
    const f = (filter || '').trim().toLowerCase();
    comboItems = f ? all.filter((x) => x.toLowerCase().includes(f)) : all.slice();
    menu.replaceChildren();
    comboItems.forEach((id, i) => {
      const li = document.createElement('li');
      li.setAttribute('role', 'option');
      li.id = `ais-model-opt-${i}`;
      li.textContent = id;
      if (id === $('ais-model').value) li.classList.add('current');
      // mousedown에서 막아야 입력란 초점이 유지된다
      li.addEventListener('mousedown', (e) => { e.preventDefault(); comboPick(i); });
      menu.appendChild(li);
    });
    comboActive = -1;
    return comboItems.length > 0;
  }
  function comboShow(filter) {
    const ok = comboRender(filter);
    $('ais-model-menu').hidden = !ok;
    $('ais-model').setAttribute('aria-expanded', ok ? 'true' : 'false');
  }
  function comboHide() {
    $('ais-model-menu').hidden = true;
    $('ais-model').setAttribute('aria-expanded', 'false');
    $('ais-model').removeAttribute('aria-activedescendant');
    comboActive = -1;
  }
  function comboMove(d) {
    if (!comboItems.length) return;
    comboActive = (comboActive + d + comboItems.length) % comboItems.length;
    [...$('ais-model-menu').children].forEach((li, i) => li.classList.toggle('active', i === comboActive));
    const li = $('ais-model-menu').children[comboActive];
    li.scrollIntoView({ block: 'nearest' });
    $('ais-model').setAttribute('aria-activedescendant', li.id);
  }
  function comboPick(i) {
    $('ais-model').value = comboItems[i];
    comboHide();
    $('ais-model').focus();
  }
  function aisModelHint(p) {
    $('ais-model-hint').textContent = p.id === 'anthropic' ? T('기본값: claude-opus-5-5')
      : p.id === 'ollama' ? T('먼저 ollama pull <모델>로 받아 두세요. 설치한 다른 모델 이름도 입력할 수 있습니다.')
        : p.id === 'exaone' ? T('LG 약관은 비상업적 이용만 허용합니다. API 키는 발급 후 30일이 지나면 만료되고, 이미지는 읽지 못합니다. 학습 동의 여부는 EXAONE 플랫폼에서 확인하세요.')
          : p.id === 'upstage' ? T('이미지는 읽지 못합니다. 이름이 -contributor로 끝나는 모델은 보낸 내용을 1년 동안 저장하고 학습에 쓰므로 쓰지 마세요.')
            : p.id === 'magnitude' ? T('Magnitude 앱에서 모델을 먼저 받은 뒤 모델 ID를 그대로 입력하세요(표시 이름은 안 됩니다). ID는 웹 브라우저에서 서버 주소 뒤에 /models를 붙여 열면 보입니다. API 키는 다른 PC의 Magnitude에 접속할 때만 필요합니다.')
              : '';
  }

  function aisShow() {
    const p = aisProvider();
    aisDraft.current = p.id;
    $('ais-model').value = p.model || '';
    comboHide();
    aisModelHint(p);
    $('ais-model').placeholder = p.id === 'anthropic' ? T('예: claude-opus-5-5')
      : p.id === 'openai' ? T('사용할 OpenAI 모델 이름') : p.id === 'gemini' ? T('사용할 Gemini 모델 이름')
        : p.id === 'exaone' ? 'k-exaone' : p.id === 'upstage' ? 'solar-pro-4'
          : p.id === 'magnitude' ? T('Magnitude의 모델 ID') : T('Ollama에 설치한 모델 이름');
    const efforts = p.efforts || [];
    const effortNames = { none: T('끔 (빠름)'), low: T('낮음'), medium: T('보통'), high: T('높음'), max: T('최대 (느림)') };
    $('ais-effort-wrap').hidden = !efforts.length;
    $('ais-effort').replaceChildren(...Object.keys(effortNames).filter((x) => efforts.includes(x))
      .map((x) => new Option(x === efforts[0] ? T`${effortNames[x]} (기본)` : effortNames[x], x)));
    if (efforts.length) $('ais-effort').value = p.effort;
    $('ais-url-wrap').hidden = !['openai', 'exaone', 'upstage', 'ollama', 'magnitude'].includes(p.id);
    $('ais-url').value = p.baseUrl || '';
    $('ais-url').placeholder = p.id === 'ollama' ? 'http://localhost:11434/v1' : p.id === 'magnitude' ? 'http://127.0.0.1:10100/inference/v1'
      : p.id === 'exaone' ? 'https://api.exaone.ai/v1' : p.id === 'upstage' ? 'https://api.upstage.ai/v1' : T('비우면 기본 주소');
    $('ais-key-wrap').hidden = !p.needsKey && !p.keyOptional;
    $('ais-key').value = p.keyDraft || '';
    $('ais-key').placeholder = p.hasKey ? T('저장됨 (바꾸려면 새로 입력)') : T('앱에만 입력하세요. 채팅 등에 붙여넣지 마세요.');
    $('ais-clear-key').checked = !!p.clearKey;
    $('ais-clear-key').disabled = !p.hasKey;
    $('ais-key-state').textContent = p.hasKey ? T('✓ 저장된 키 있음') : T('저장된 키 없음');
    $('ais-key-state').classList.toggle('saved', !!p.hasKey);
  }

  // tabName: 처음 보일 탭. guideFor: 지침을 편집할 접속(없으면 지금 탭의 접속)
  async function openAISettings(tabName = 'general', guideFor = null) {
    const st = await loadAISettings();
    if (!st) { notify(T('AI 설정을 읽지 못했습니다.'), 'error'); return; }
    fillAISettings(st);
    setLoaded = { general: true };
    guideConn = null;
    const tab = activeSid && tabs.get(activeSid);
    guideTarget = guideFor || (tab && tab.connId ? { connId: tab.connId, name: tab.name } : null);
    $('modal-ai-settings').hidden = false;
    showSetTab(tabName);
    if (tabName === 'general') $('ais-provider').focus();
    else $(`ais-tab-${tabName}`).focus();
  }
  function fillAISettings(st) {
    aisDraft = { current: null, providers: st.providers.map((x) => ({ ...x })) };
    const sel = $('ais-provider');
    sel.replaceChildren();
    for (const p of aisDraft.providers) {
      const o = document.createElement('option');
      o.value = p.id;
      o.textContent = p.label;
      sel.appendChild(o);
    }
    sel.value = st.provider;
    aisShow();
    $('ais-max-commands').value = st.limits.maxCommands;
    $('ais-max-output').value = st.limits.maxOutputChars;
    $('ais-timeout').value = st.limits.requestTimeout;
    $('ais-budget').value = st.limits.contextBudget;
    if (st.files) {
      $('ais-dl-limit').value = st.files.downloadLimitMb;
      $('ais-analysis-timeout').value = st.files.analysisTimeout;
    }
    $('ais-auto-notice').checked = !autoNoticeOff;
    $('ais-notice').textContent = T('API 키는 Windows 자격 증명 관리자에만 저장하고 DB나 파일에는 남기지 않습니다. ') +
      T('제공사를 바꾸면 처음 사용할 때 다시 동의를 받습니다. ') + (st.redactNotice || '');
    $('ais-error').textContent = '';
    markSaved('ai-settings-form');
  }

  // ---- AI 설정의 탭(일반 / 작업 지침 / 스킬). 지침과 스킬은 탭을 처음 열 때 읽는다 ----
  const SET_PANELS = { general: 'ai-settings-form', guide: 'ais-panel-guide', skills: 'ais-panel-skills' };
  const SET_FORMS = { general: 'ai-settings-form', guide: 'guide-form', skills: 'skill-form' };
  const setTabs = [...document.querySelectorAll('#modal-ai-settings .set-tabs [role="tab"]')];
  let setLoaded = {};
  const savedForms = {};    // 폼별로 마지막에 읽거나 저장한 값(저장하지 않은 내용이 있는지 비교)
  function formState(id) {
    return JSON.stringify([...$(id).querySelectorAll('input, select, textarea')].map((x) => (x.type === 'checkbox' ? x.checked : x.value)));
  }
  function markSaved(id) { savedForms[id] = formState(id); }
  function unsavedTabs() {
    return setTabs.filter((t) => {
      const id = SET_FORMS[t.dataset.tab];
      return id in savedForms && savedForms[id] !== formState(id);
    }).map((t) => t.textContent);
  }
  function showSetTab(name) {
    for (const t of setTabs) {
      const on = t.dataset.tab === name;
      t.setAttribute('aria-selected', on ? 'true' : 'false');
      t.tabIndex = on ? 0 : -1;
      $(SET_PANELS[t.dataset.tab]).hidden = !on;
    }
    if (setLoaded[name]) return;
    setLoaded[name] = true;
    if (name === 'guide') loadGuide();
    else if (name === 'skills') openSkills();
  }
  setTabs.forEach((t, i) => {
    t.addEventListener('click', () => showSetTab(t.dataset.tab));
    t.addEventListener('keydown', (e) => {
      const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
      if (!step) return;
      e.preventDefault();
      const next = setTabs[(i + step + setTabs.length) % setTabs.length];
      showSetTab(next.dataset.tab);
      next.focus();
    });
  });
  // 한 탭을 저장한 뒤: 다른 탭에 저장하지 않은 내용이 있으면 창을 닫지 않고 알린다.
  function closeIfAllSaved(label) {
    const rest = unsavedTabs();
    if (!rest.length) { closeAISettings(); return; }
    notify(T`${label} 저장했습니다. 아직 저장하지 않은 탭: ${rest.join(', ')}`);
  }
  // [취소]/[닫기]/X/Esc: 저장하지 않은 내용이 있으면 버릴지 묻는다.
  async function leaveAISettings() {
    const rest = unsavedTabs();
    if (rest.length && !await confirmDialog({ title: T('저장하지 않고 닫을까요?'), lead: T('저장하지 않은 내용이 사라집니다.'),
      body: rest, yes: T('저장하지 않고 닫기'), key: 'N', danger: true })) return;
    closeAISettings();
  }
  function closeAISettings() {
    if (aisDraft) for (const p of aisDraft.providers) p.keyDraft = '';
    aisDraft = null;
    resetPasswordViews();
    $('ais-key').value = '';
    guideConn = null;
    for (const id of Object.keys(savedForms)) delete savedForms[id];
    $('modal-ai-settings').hidden = true;
  }
  $('ais-provider').addEventListener('change', () => { aisStore(); aisShow(); });
  $('ais-model-toggle').addEventListener('mousedown', (e) => {
    e.preventDefault();   // 입력란 초점 유지
    if (comboOpen()) comboHide(); else comboShow('');
    $('ais-model').focus();
  });
  $('ais-model').addEventListener('input', () => comboShow($('ais-model').value));
  $('ais-model').addEventListener('blur', () => comboHide());
  $('ais-model').addEventListener('keydown', (e) => {
    if (e.isComposing) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      if (!comboOpen()) comboShow('');
      comboMove(e.key === 'ArrowDown' ? 1 : -1);
      e.preventDefault();
    } else if (e.key === 'Enter' && comboOpen()) {
      // 목록이 열려 있으면 Enter는 고르기(설정 저장 아님)
      e.preventDefault();
      if (comboActive >= 0) comboPick(comboActive); else comboHide();
    } else if (e.key === 'Escape' && comboOpen()) {
      // 목록만 닫고 설정 창은 닫지 않는다
      e.preventDefault();
      e.stopPropagation();
      comboHide();
    }
  });
  $('ai-settings-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    if (!aisDraft) return;
    aisStore();
    const p = aisProvider();
    const data = {
      provider: p.id, model: p.model, baseUrl: p.baseUrl, effort: p.effort,
      apiKey: p.needsKey || p.keyOptional ? (p.keyDraft || '') : '', clearKey: !!p.clearKey,
      limits: {
        maxCommands: $('ais-max-commands').value, maxOutputChars: $('ais-max-output').value,
        requestTimeout: $('ais-timeout').value, contextBudget: $('ais-budget').value,
      },
      files: {
        downloadLimitMb: $('ais-dl-limit').value, analysisTimeout: $('ais-analysis-timeout').value,
      },
    };
    const res = await api().save_ai_settings(data);
    data.apiKey = '';
    if (!res.ok) { $('ais-error').textContent = res.error; return; }
    await saveAutoNotice(!$('ais-auto-notice').checked);
    aiSettings = res.settings;
    for (const x of aisDraft ? aisDraft.providers : []) x.keyDraft = '';
    fillAISettings(aiSettings);   // 입력한 키를 지우고 저장된 값으로 다시 채운다
    closeIfAllSaved(T('AI 설정을'));
    aiLink = { state: '', text: '' };   // 제공사·키가 바뀌었을 수 있으므로 다음 요청 결과로 다시 판단
    updateAIIcon(activeSid && tabs.get(activeSid));
    if (res.warning) notify(res.warning, 'warn');
  });
  $('ais-cancel').addEventListener('click', leaveAISettings);
  $('btn-ai-settings').addEventListener('click', () => openAISettings());

  // ---- 감사 기록 ----
  const DECISION_LABEL = { pending: T('대기'), approved: T('승인'), auto_approved: T('자동 승인'), rejected: T('거부'), interrupted: T('끼어듦'), cancelled: T('취소'), user: T('사용자 직접(승인 없음)') };
  // 명령의 결과. 끝을 확인하지 못한 것은 완료로 보이지 않는다.
  const AUDIT_STATUS = { done: T('완료'), estimated: T('완료(추정)'), not_run: T('실행되지 않음'), unknown: T('확인 못 함'), pager: T('페이저에서 멈춤') };
  const AUDIT_RISK = { low: T('낮음'), medium: T('보통'), high: T('높음') };
  let auditItems = [];
  let transferItems = [];
  const auditOpen = new Set();   // 펼친 행. 거르거나 다시 읽어도 유지한다
  // DB의 시각은 UTC(ISO 8601)이므로 이 PC의 현지 시각으로 바꿔 보인다.
  function fmtTime(iso) {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return String(iso || '');
    return P.formatDate(d, prefs.dateFormat, true);
  }
  function fillSelect(sel, values, labelOf) {
    const cur = sel.value;
    sel.replaceChildren();
    const all = document.createElement('option');
    all.value = '';
    all.textContent = T('전체');
    sel.appendChild(all);
    for (const v of values) {
      const o = document.createElement('option');
      o.value = v;
      o.textContent = labelOf ? labelOf(v) : v;
      sel.appendChild(o);
    }
    sel.value = values.includes(cur) ? cur : '';
  }
  const XFER_DIR = { upload: T('업로드'), download: T('다운로드'), delete_remote: T('서버 파일 삭제'), delete_local: T('내 PC 파일 삭제(휴지통)'),
    mkdir_remote: T('서버 새 폴더'), mkfile_remote: T('서버 새 파일'), rename_remote: T('서버 이름 바꾸기'), chmod_remote: T('서버 권한 바꾸기'),
    mkdir_local: T('내 PC 새 폴더'), mkfile_local: T('내 PC 새 파일'), rename_local: T('내 PC 이름 바꾸기'), edit_local: T('내 PC 파일 편집') };
  const XFER_RESULT = { done: T('완료'), skipped: T('건너뜀'), aborted: T('중단'), failed: T('실패'), cancelled: T('취소'), needs_sudo: T('권한 필요'), not_sent: T('보내지 않음') };
  function auditResult(r) {
    if (r.status) {
      const label = AUDIT_STATUS[r.status] || r.status;
      return r.exit_code === null || r.exit_code === undefined ? label : `${label} (${r.exit_code})`;
    }
    if (r.sent_command !== null) return T('결과 기록 없음');
    return r.decision === 'pending' ? '' : T('보내지 않음');
  }
  // 표 하나를 그린다. cells: [글, 클래스, 툴팁, 앞에 붙일 표시], detail: [이름, 값, 클래스](값이 없으면 뺀다)
  function auditRows(table, kind, items, cellsOf, detailOf) {
    const tbody = table.querySelector('tbody');
    tbody.replaceChildren();
    for (const r of items) {
      const key = `${kind}:${r.id}`;
      const tr = el('tr', 'audit-row');
      tr.tabIndex = tbody.firstChild ? -1 : 0;
      const cells = cellsOf(r);
      for (const [text, cls, title, mark] of cells) {
        const td = el('td', cls, text);
        td.title = title || text || '';
        if (mark) td.prepend(el('span', 'audit-diff', mark));
        tr.appendChild(td);
      }
      let more = null;
      const show = (on) => {
        tr.setAttribute('aria-expanded', on ? 'true' : 'false');
        if (more) more.remove();
        more = null;
        if (!on) { auditOpen.delete(key); return; }
        auditOpen.add(key);
        const dl = el('dl');
        for (const [name, value, cls] of detailOf(r)) if (value) dl.append(el('dt', '', name), el('dd', cls, value));
        const td = el('td');
        td.colSpan = cells.length;
        td.appendChild(dl);
        more = el('tr', 'audit-detail');
        more.appendChild(td);
        tr.after(more);
      };
      tr.addEventListener('click', () => { focusAuditRow(tr); show(!more); });
      tr.addEventListener('keydown', (e) => {
        if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
        const list = [...tbody.querySelectorAll('.audit-row')];
        const at = list.indexOf(tr);
        const to = { ArrowUp: at - 1, ArrowDown: at + 1, Home: 0, End: list.length - 1 }[e.key];
        if (to !== undefined) { if (list[to]) focusAuditRow(list[to]); }
        else if (e.key === 'Enter' || e.key === ' ') { if (!e.repeat) show(!more); }
        else if (e.key === 'ArrowRight') { if (!more) show(true); }
        else if (e.key === 'ArrowLeft') { if (more) show(false); }
        else return;
        e.preventDefault();
      });
      tbody.appendChild(tr);
      show(auditOpen.has(key));
    }
  }
  function focusAuditRow(tr) {
    for (const x of tr.parentNode.querySelectorAll('.audit-row[tabindex="0"]')) x.tabIndex = -1;
    tr.tabIndex = 0;
    tr.focus();
  }
  function renderAudit() {
    const conn = $('audit-conn').value;
    const dec = $('audit-decision').value;
    const q = $('audit-q').value.trim().toLowerCase();
    const pick = (items, keys) => items.filter((r) => (!conn || r.conn_name === conn) && (!dec || r.decision === dec)
      && (!q || keys.some((k) => String(r[k] || '').toLowerCase().includes(q))));
    const cmds = pick(auditItems, ['command', 'reason', 'sent_command']);
    const xfers = pick(transferItems, ['local_path', 'remote_path', 'reason', 'backup_path', 'sha256', 'detail']);
    const when = (r) => [fmtTime(r.ts), 'ts', `UTC: ${r.ts}`];
    const decision = (r) => DECISION_LABEL[r.decision] || r.decision;
    auditRows($('audit-table'), 'cmd', cmds,
      (r) => [when(r), [r.conn_name], [decision(r)],
        [r.command, 'cmd', '', P.auditSent(r.command, r.sent_command) === 'diff' ? T('[제안과 다르게 전송]') : ''], [auditResult(r)]],
      (r) => {
        const sent = { same: T('제안과 같음'), none: r.decision === 'approved' || r.decision === 'auto_approved' ? T('전송 기록 없음') : T('보내지 않음') }[P.auditSent(r.command, r.sent_command)];
        return [[T('접속'), r.conn_name], [T('제안 명령'), r.command, 'cmd'],
          [T('실제 전송'), sent || r.sent_command || T('(빈 글자)'), sent ? '' : 'cmd'],
          [T('이유'), r.reason], [T('위험도(AI 주장)'), AUDIT_RISK[r.risk] || r.risk], [T('결과'), auditResult(r)]];
      });
    auditRows($('transfer-table'), 'xfer', xfers,
      (r) => {
        const path = r.remote_path || r.local_path || '';
        return [when(r), [r.conn_name], [XFER_DIR[r.direction] || r.direction], [P.pathName(path, !!r.remote_path), 'cmd', path],
          [r.size === null ? '' : fmtSize(r.size), 'num'], [decision(r)], [XFER_RESULT[r.result] || r.result]];
      },
      (r) => [[T('접속'), r.conn_name], [T('방향'), XFER_DIR[r.direction] || r.direction],
        [T('내 PC 경로'), r.local_path, 'cmd'], [T('서버 경로'), r.remote_path, 'cmd'],
        [T('이유'), r.reason], [T('결정'), decision(r)], [T('크기'), r.size === null ? '' : T`${fmtSize(r.size)} (${num(r.size)} 바이트)`],
        ['SHA-256', r.sha256, 'cmd'], [T('백업'), r.backup_path, 'cmd'], [T('내용'), r.detail]]);
    auditTabs[0].querySelector('span').textContent = `(${cmds.length})`;
    auditTabs[1].querySelector('span').textContent = `(${xfers.length})`;
    const [all, shown] = $('audit-panel-xfer').hidden ? [auditItems, cmds] : [transferItems, xfers];
    if (all.length) $('audit-count').textContent = T`${all.length}건 중 ${shown.length}건 표시 · 시각은 이 PC 기준 · 행을 누르면 전체 내용을 봅니다`;
    else $('audit-count').textContent = all === auditItems ? T('기록이 없습니다.') : T('파일 전송 기록이 없습니다.');
  }
  const auditTabs = [$('audit-tab-cmd'), $('audit-tab-xfer')];
  function showAuditTab(t) {
    for (const x of auditTabs) {
      x.setAttribute('aria-selected', x === t ? 'true' : 'false');
      x.tabIndex = x === t ? 0 : -1;
      $(x.getAttribute('aria-controls')).hidden = x !== t;
    }
    renderAudit();
  }
  auditTabs.forEach((t, i) => {
    t.addEventListener('click', () => showAuditTab(t));
    t.addEventListener('keydown', (e) => {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
      e.preventDefault();
      showAuditTab(auditTabs[1 - i]);
      auditTabs[1 - i].focus();
    });
  });
  async function loadAudit() {
    const res = await api().list_audit();
    auditItems = res.ok ? res.items : [];
    transferItems = res.ok ? res.transfers : [];
    $('audit-error').textContent = res.ok ? '' : res.error;
    const both = [...auditItems, ...transferItems];
    fillSelect($('audit-conn'), [...new Set(both.map((r) => r.conn_name).filter(Boolean))].sort());
    fillSelect($('audit-decision'), [...new Set(both.map((r) => r.decision).filter(Boolean))],
      (v) => DECISION_LABEL[v] || v);
    renderAudit();
  }
  $('btn-audit').addEventListener('click', async () => {
    if (!apiReady) return;
    auditOpen.clear();
    await loadAudit();
    showAuditTab(auditTabs[0]);
    $('modal-audit').hidden = false;
    $('audit-q').focus();
  });
  $('audit-refresh').addEventListener('click', () => { if (apiReady) loadAudit(); });
  $('audit-conn').addEventListener('change', renderAudit);
  $('audit-decision').addEventListener('change', renderAudit);
  $('audit-q').addEventListener('input', renderAudit);
  $('audit-close').addEventListener('click', () => { $('modal-audit').hidden = true; });

  // ---- 작업 지침 ----
  let guideConn = null;     // 편집 중인 지침의 접속(읽은 뒤에만 채운다)
  let guideTarget = null;   // 설정 창을 열 때 정한 접속 {connId, name}
  async function loadGuide() {
    const none = (text) => {
      $('guide-form').hidden = true;
      $('guide-empty').textContent = text;
      $('guide-empty').hidden = false;
    };
    if (!guideTarget) { none(T('작업 지침은 접속마다 따로 둡니다. 저장된 접속의 탭을 연 뒤 다시 열거나, 접속 목록에서 오른쪽 클릭 > [작업 지침 편집]을 고르세요.')); return; }
    none(T('지침을 읽는 중…'));
    const { connId, name } = guideTarget;
    const mine = setLoaded;     // 읽는 동안 창을 닫았다 다시 열었으면 늦게 온 결과를 버린다
    const res = await api().read_guide(connId);
    if (mine !== setLoaded || $('modal-ai-settings').hidden) return;
    if (!res.ok) { none(res.error); return; }
    guideConn = connId;
    $('guide-conn').textContent = name;
    $('guide-path').textContent = res.path || T('(아직 없음: 저장하면 앱 데이터 폴더에 만들고 이 접속에 연결합니다)');
    $('guide-text').value = res.text || '';
    $('guide-error').textContent = '';
    $('guide-empty').hidden = true;
    $('guide-form').hidden = false;
    markSaved('guide-form');
  }
  $('guide-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    if (!guideConn) return;
    const res = await api().save_guide(guideConn, $('guide-text').value);
    if (!res.ok) { $('guide-error').textContent = res.error; return; }
    $('guide-error').textContent = '';
    markSaved('guide-form');
    closeIfAllSaved(T('작업 지침을'));
    refreshList();
  });
  $('guide-cancel').addEventListener('click', leaveAISettings);

  // ---- 스킬: 사용자가 등록하는 작업 절차서(여러 개). AI는 만들거나 고칠 수 없다 ----
  let skills = [];          // [{id, name, description, body, enabled}]
  let skillSel = null;      // 편집 중인 스킬 번호(null이면 새 스킬)
  let skillMax = 100;
  async function loadSkills() {
    if (!apiReady) return;
    const res = await api().ai_skill_list();
    if (res.ok) { skills = res.items || []; skillMax = res.max || skillMax; }
  }
  function renderSkillList() {
    const ul = $('skill-list');
    ul.replaceChildren();
    for (const s of skills) {
      const li = el('li');
      li.tabIndex = 0;
      li.dataset.id = s.id;
      li.setAttribute('aria-selected', s.id === skillSel ? 'true' : 'false');
      li.classList.toggle('off', !s.enabled);
      const cb = el('input');
      cb.type = 'checkbox';
      cb.checked = !!s.enabled;
      cb.title = T('사용 (끄면 AI에게 알리지 않고 /이름 으로도 쓸 수 없습니다)');
      cb.setAttribute('aria-label', T`${s.name} 사용`);
      cb.addEventListener('click', (e) => e.stopPropagation());
      cb.addEventListener('change', async () => {
        const res = await api().ai_skill_set_enabled(s.id, cb.checked);
        if (!res.ok) { $('skill-error').textContent = res.error; cb.checked = !cb.checked; return; }
        skills = res.items;
        if (s.id === skillSel) {
          const clean = savedForms['skill-form'] === formState('skill-form');
          $('skill-enabled').checked = cb.checked;
          if (clean) markSaved('skill-form');
        }
        renderSkillList();
      });
      const txt = el('span', 'sk-text');
      txt.appendChild(el('span', 'sk-name', `/${s.name}`));
      txt.appendChild(el('span', 'sk-desc', s.description));
      li.appendChild(cb);
      li.appendChild(txt);
      if (!s.enabled) li.appendChild(el('span', 'sk-off', T('꺼짐')));
      li.addEventListener('click', () => editSkill(s.id));
      li.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); editSkill(s.id); } });
      ul.appendChild(li);
    }
    if (!skills.length) ul.appendChild(el('li', 'hint', T('등록한 스킬이 없습니다. [새 스킬]을 누르세요.')));
    $('skill-count').textContent = T`${skills.length} / ${skillMax}개`;
  }
  function fillSkillForm(s) {
    $('skill-name').value = s ? s.name : '';
    $('skill-desc').value = s ? s.description : '';
    $('skill-body').value = s ? s.body : '';
    $('skill-enabled').checked = s ? s.enabled !== false : true;
    $('skill-error').textContent = '';
  }
  function editSkill(id, focus = true) {
    const s = skills.find((x) => x.id === id) || null;
    skillSel = s ? s.id : null;
    fillSkillForm(s);
    $('skill-delete').hidden = !s;
    markSaved('skill-form');
    renderSkillList();
    if (focus) $('skill-name').focus();
  }
  async function openSkills() {
    const mine = setLoaded;
    await loadSkills();
    if (mine !== setLoaded || $('modal-ai-settings').hidden) return;
    editSkill(skills.length ? (skills.find((x) => x.id === skillSel) || skills[0]).id : null, false);
  }
  $('skills-close').addEventListener('click', leaveAISettings);
  $('skill-new').addEventListener('click', () => editSkill(null));
  $('skill-import').addEventListener('click', async () => {
    if (!apiReady) return;
    const res = await api().ai_skill_import();
    if (!res.ok) { if (!res.cancelled) $('skill-error').textContent = res.error; return; }
    // 가져온 내용은 새 스킬로 편집 화면에 채우기만 한다. 사용자가 확인하고 [저장]을 눌러야 등록된다.
    skillSel = null;
    fillSkillForm({ name: res.name || '', description: res.description || '', body: res.body || '', enabled: true });
    $('skill-delete').hidden = true;
    renderSkillList();
    $('skill-error').textContent = T('파일 내용을 불러왔습니다. 확인한 뒤 [저장]을 누르세요.');
  });
  $('skill-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const res = await api().ai_skill_save({
      id: skillSel, name: $('skill-name').value.trim().toLowerCase(), description: $('skill-desc').value,
      body: $('skill-body').value, enabled: $('skill-enabled').checked,
    });
    if (!res.ok) { $('skill-error').textContent = res.error; return; }
    skills = res.items;
    skillSel = res.id;
    const saved = skills.find((x) => x.id === res.id);
    if (saved) $('skill-name').value = saved.name;   // 소문자로 바뀐 이름을 보여 준다
    $('skill-delete').hidden = false;
    markSaved('skill-form');
    renderSkillList();
    $('skill-error').textContent = '';
    notify(T('스킬을 저장했습니다. 다음 요청부터 적용됩니다.'));
  });
  $('skill-delete').addEventListener('click', async () => {
    const s = skills.find((x) => x.id === skillSel);
    if (!s) return;
    const ok = await confirmDialog({ title: T('스킬 삭제'), lead: T('이 스킬을 지울까요? 되돌릴 수 없습니다.'),
      body: [{ text: `/${s.name}`, strong: true }, s.description], yes: T('삭제'), key: 'D', danger: true });
    if (!ok) return;
    const res = await api().ai_skill_delete(s.id);
    if (!res.ok) { $('skill-error').textContent = res.error; return; }
    skills = res.items;
    editSkill(skills.length ? skills[0].id : null);
  });

  // 요청란의 / 스킬 고르기: 요청이 /로 시작하고 아직 공백이 없을 때 켜 둔 스킬 목록을 보인다
  let skillMenuSel = 0;
  let skillMenuItems = [];
  function skillQuery() {
    const v = $('ai-goal').value;
    const m = /^\/([a-z0-9-]*)$/.exec(v);
    return m ? m[1] : null;
  }
  function closeSkillMenu() { $('skill-menu').hidden = true; skillMenuItems = []; }
  function renderSkillMenu() {
    const q = skillQuery();
    if (q === null || $('ai-goal').disabled) { closeSkillMenu(); return; }
    skillMenuItems = skills.filter((s) => s.enabled && s.name.startsWith(q));
    const ul = $('skill-menu');
    ul.replaceChildren();
    if (!skillMenuItems.length) {
      ul.appendChild(el('li', 'empty', skills.some((s) => s.enabled)
        ? T('맞는 스킬이 없습니다.') : T('켜 둔 스킬이 없습니다. AI 설정의 [스킬] 탭에서 등록하세요.')));
    }
    skillMenuSel = Math.max(0, Math.min(skillMenuItems.length - 1, skillMenuSel));
    skillMenuItems.forEach((s, i) => {
      const li = el('li');
      li.setAttribute('role', 'option');
      li.setAttribute('aria-selected', i === skillMenuSel ? 'true' : 'false');
      li.classList.toggle('sel', i === skillMenuSel);
      li.appendChild(el('span', 'sk-name', `/${s.name}`));
      li.appendChild(el('span', 'sk-desc', s.description));
      li.addEventListener('mousedown', (e) => { e.preventDefault(); pickSkillMenu(i); });
      ul.appendChild(li);
    });
    ul.hidden = false;
  }
  function pickSkillMenu(i) {
    const s = skillMenuItems[i];
    if (!s) return;
    $('ai-goal').value = `/${s.name} `;
    closeSkillMenu();
    $('ai-goal').focus();
  }
  $('ai-goal').addEventListener('input', () => {
    if ($('ai-goal').value === '/') { skillMenuSel = 0; loadSkills().then(renderSkillMenu); return; }
    renderSkillMenu();
  });
  $('ai-goal').addEventListener('blur', closeSkillMenu);
  // 요청란 keydown보다 먼저 받아, 메뉴가 열려 있을 때의 Enter/Tab/화살표/Esc를 메뉴에 쓴다
  $('ai-goal').addEventListener('keydown', (e) => {
    if ($('skill-menu').hidden || e.isComposing) return;
    const n = skillMenuItems.length;
    if (e.key === 'ArrowDown' && n) { skillMenuSel = (skillMenuSel + 1) % n; renderSkillMenu(); }
    else if (e.key === 'ArrowUp' && n) { skillMenuSel = (skillMenuSel - 1 + n) % n; renderSkillMenu(); }
    else if ((e.key === 'Enter' || e.key === 'Tab') && n && !e.shiftKey) pickSkillMenu(skillMenuSel);
    else if (e.key === 'Escape') closeSkillMenu();
    else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);


  // ================= 6~8단계: 파일 변경, 분석 탭, 원문 보기 =================
  // 모든 값은 서버에서 받은 파일이나 AI에서 온 것이므로 textContent로만 넣는다.

  // diff 텍스트(문자열 또는 줄 목록)를 색으로 구분해 넣는다
  function renderDiff(pre, diff) {
    const lines = Array.isArray(diff) ? diff : String(diff).split('\n');
    for (const line of lines) {
      const s = String(line);
      const cls = s.startsWith('@@') ? 'hunk' : (s.startsWith('+') && !s.startsWith('+++')) ? 'add'
        : (s.startsWith('-') && !s.startsWith('---')) ? 'del' : '';
      pre.appendChild(el('span', cls, s + '\n'));
    }
  }

  // write_file / edit_file: 임시 폴더 파일의 변경 내용을 대화에 보인다(승인 불필요, 서버로 보내지 않음)
  function addFileChange(sid, ev) {
    const t = (v) => (typeof v === 'string' ? v : '');
    const card = el('div', 'file-card');
    const det = el('details');
    const sum = el('summary', null, `${ev.created ? T('새 파일') : T('파일 수정')}: ${t(ev.path)}`);
    det.appendChild(sum);
    const pre = el('pre', 'an-diff');
    renderDiff(pre, t(ev.diff) || (ev.tooLarge ? T('(변경 내용이 커서 채팅 기록에는 남기지 않았습니다)') : T('(변경 내용 없음)')));
    det.appendChild(pre);
    det.open = true;
    card.appendChild(det);
    card.appendChild(el('div', 'hint', T`${ev.copied ? T('내 PC의 원본은 그대로 두고 사본을 고쳤습니다. ') : ''}내 PC의 임시 파일만 바뀌었습니다. 서버에 올리려면 따로 전송 승인을 받고, 올리지 않으면 앱을 끝낼 때 지워집니다.`));
    appendRow(sid, card);
  }

  const AN_TOOL = { file_info: T('파일 정보'), search_file: T('검색'), summarize_log: T('로그 집계'), query_table: T('SQL 조회'), compare_files: T('파일 비교') };
  const nowText = () => { const d = new Date(); const z = (n) => String(n).padStart(2, '0'); return `${z(d.getHours())}:${z(d.getMinutes())}:${z(d.getSeconds())}`; };

  function anLog(sid) {
    const si = info(sid);
    if (!si.anEl) {
      si.anEl = el('div', 'an-log');
      si.anEl.hidden = sid !== activeSid;
      $('analysis-logs').appendChild(si.anEl);
    }
    return si.anEl;
  }
  function anAppend(sid, node) {
    const si = info(sid);
    const log = anLog(sid);
    log.appendChild(node);
    while (log.childElementCount > 200) log.firstElementChild.remove();
    if (si.view !== 'analysis' || sid !== activeSid) si.anUnseen = (si.anUnseen || 0) + 1;
    if (sid === activeSid) {
      const box = $('analysis-logs');
      if (si.view === 'analysis') box.scrollTop = box.scrollHeight;
      updateAnalysisView(tabs.get(sid));
    }
  }
  function anTable(headers, rows, numCols) {
    const wrap = el('div', 'an-scroll');
    const table = el('table', 'an-table');
    const tr = el('tr');
    for (const h of headers) tr.appendChild(el('th', null, h));
    table.appendChild(tr);
    for (const r of rows) {
      const row = el('tr');
      r.forEach((v, i) => {
        const td = el('td', numCols && numCols.includes(i) ? 'num' : 'txt');
        if (v instanceof Node) td.appendChild(v); else td.textContent = v === null || v === undefined ? '' : String(v);
        row.appendChild(td);
      });
      table.appendChild(row);
    }
    wrap.appendChild(table);
    return wrap;
  }
  function anNote(body, text, warn) { if (text) body.appendChild(el('p', `an-note${warn ? ' warn' : ''}`, text)); }
  const num = (v) => (typeof v === 'number' ? v.toLocaleString('en-US') : (v ?? ''));

  function renderFileInfo(body, r) {
    body.appendChild(anTable([T('항목'), T('값')], [
      [T('파일'), r.file], [T('크기'), T`${fmtSize(r.size)} (${num(r.size)} 바이트)`], [T('형식'), r.kind || ''],
      [T('줄 수'), r.lines === null || r.lines === undefined ? T('알 수 없음') : num(r.lines)], [T('인코딩'), r.encoding || ''],
    ]));
    if (Array.isArray(r.head) && r.head.length) {
      body.appendChild(el('div', 'note-label', T('앞부분')));
      body.appendChild(anTable([T('줄'), T('내용')], r.head.map((h) => [lineRef(r.file, h.line, String(h.line)), h.text]), [0]));
    }
  }
  function renderSearch(body, r) {
    anNote(body, T`전체 ${num(r.lines)}줄 중 ${num(r.totalMatches)}건 일치${r.truncated ? T` · 앞의 ${num(r.shown)}건만 표시` : ''} · 인코딩 ${r.encoding || ''}`);
    const box = el('div', 'an-scroll');
    for (const m of r.matches || []) {
      for (const b of m.before || []) {
        const d = el('div', 'an-match ctx'); d.appendChild(lineRef(r.file, b.line, String(b.line))); d.appendChild(document.createTextNode(`  ${b.text}`)); box.appendChild(d);
      }
      const d = el('div', 'an-match hit'); d.appendChild(lineRef(r.file, m.line, String(m.line))); d.appendChild(document.createTextNode(`: ${m.text}`)); box.appendChild(d);
      for (const a of m.after || []) {
        const x = el('div', 'an-match ctx'); x.appendChild(lineRef(r.file, a.line, String(a.line))); x.appendChild(document.createTextNode(`  ${a.text}`)); box.appendChild(x);
      }
    }
    body.appendChild(box);
  }
  function renderSummary(body, r) {
    const range = r.range || {};
    anNote(body, T`${num(r.lines)}줄 · 시각을 읽은 줄 ${num(r.events)} · 기간 ${range.first || '?'} ~ ${range.last || '?'} · 단위 ${({ minute: T('분'), hour: T('시간'), day: T('일') })[r.bucket] || r.bucket}`);
    for (const f of r.timeFormats || []) anNote(body, T`시각 형식(추측): ${f.format} — ${num(f.lines)}줄`, /추측|없음/.test(f.format));
    if (r.unparsedLines) anNote(body, T`시각을 읽지 못한 줄: ${num(r.unparsedLines)}. ${r.unparsedNote || ''}`, true);
    if (r.filteredOut) anNote(body, T`기간 밖이라 뺀 줄: ${num(r.filteredOut)}`);
    const lv = Object.entries(r.levels || {});
    if (lv.length) body.appendChild(anTable([T('수준'), T('건수')], lv.map(([k, v]) => [k, num(v)]), [1]));
    if (r.httpStatus) body.appendChild(anTable([T('HTTP 상태'), T('건수')], Object.entries(r.httpStatus).map(([k, v]) => [k, num(v)]), [1]));
    if (r.peakErrors && r.peakErrors.errors) anNote(body, T`오류가 가장 많은 구간: ${r.peakErrors.bucket} — 오류 ${num(r.peakErrors.errors)}건 (구간 평균 ${r.avgErrorsPerBucket})`, true);
    anNote(body, r.seriesNote, true);
    const series = Array.isArray(r.series) ? r.series : [];
    if (series.length) {
      const max = Math.max(1, ...series.map((x) => x.total || 0));
      const maxE = Math.max(1, ...series.map((x) => x.errors || 0));
      body.appendChild(anTable([T('구간'), T('전체'), '', T('오류'), '', T('경고')], series.map((x) => {
        const b1 = el('span', 'an-bar'); b1.style.width = `${Math.round((x.total / max) * 120)}px`;
        const b2 = el('span', 'an-bar err'); b2.style.width = `${Math.round((x.errors / maxE) * 80)}px`;
        return [x.bucket, num(x.total), b1, num(x.errors), b2, num(x.warnings)];
      }), [1, 3, 5]));
    }
    const msgTable = (title, list) => {
      if (!Array.isArray(list) || !list.length) return;
      body.appendChild(el('div', 'note-label', title));
      body.appendChild(anTable([T('건수'), T('수준'), T('메시지(묶음)'), T('처음'), T('마지막')], list.map((m) => [
        num(m.count), m.level, m.message, lineRef(r.file, m.firstLine, String(m.firstLine)), lineRef(r.file, m.lastLine, String(m.lastLine)),
      ]), [0]));
    };
    msgTable(T('오류 메시지 상위'), r.topErrorMessages);
    msgTable(T('반복 메시지 상위'), r.topMessages);
    anNote(body, r.messageNote);
  }
  function renderQuery(body, r) {
    anNote(body, T`표 t: ${num(r.tableRows)}행 · 열 ${(r.tableColumns || []).map((c) => `${c.name}(${c.type})`).join(', ')}`);
    const cols = Array.isArray(r.columns) ? r.columns : [];
    const li = cols.indexOf('_line');
    const rows = (r.rows || []).map((row) => row.map((v, i) => (i === li && Number.isInteger(v) && v > 0 ? lineRef(r.file, v, String(v)) : v)));
    const numCols = cols.map((_, i) => i).filter((i) => (r.rows || []).every((row) => typeof row[i] === 'number' || row[i] === null));
    body.appendChild(anTable(cols, rows, numCols));
    anNote(body, T`${num(r.shown)}행 표시${r.truncated ? T(' · 더 있음(잘림)') : ''}`);
    if (r.maskedCells) anNote(body, T`집계 결과만 보내기: 긴 글자 ${num(r.maskedCells)}칸을 가렸습니다.`, true);
    anNote(body, r.lineNote);
  }
  function renderCompare(body, r) {
    anNote(body, r.same ? T('두 파일의 내용이 같습니다.')
      : T`${r.fileA} (${num(r.linesA)}줄) → ${r.fileB} (${num(r.linesB)}줄) · 추가 ${num(r.added)} · 삭제 ${num(r.removed)}${r.truncated ? T(' · 일부만 표시') : ''}`);
    if (!r.same) {
      const pre = el('pre', 'an-diff');
      renderDiff(pre, r.diff || []);
      const box = el('div', 'an-scroll');
      box.appendChild(pre);
      body.appendChild(box);
    }
    anNote(body, r.note);
  }

  function addAnalysis(sid, ev, replay = false) {
    const si = info(sid);
    if (!replay) si.analysisTask = true;
    const tool = typeof ev.tool === 'string' ? ev.tool : '';
    const params = ev.params && typeof ev.params === 'object' ? ev.params : {};
    const entry = el('article', `an-entry${ev.error ? ' error' : ''}`);
    const head = el('header');
    head.appendChild(el('span', 'an-tool', AN_TOOL[tool] || tool));
    head.appendChild(el('span', 'mono', String(params.file || '') + (params.fileB ? ` ↔ ${params.fileB}` : '')));
    if (ev.aggregateOnly) head.appendChild(el('span', 'hint', T('집계 결과만 AI에 보냄')));
    head.appendChild(el('span', 'an-time', nowText()));
    entry.appendChild(head);
    const body = el('div', 'an-body');
    // 실행한 조건(검색어, SQL 등)을 그대로 보인다
    const PL = { pattern: T('검색어'), regex: T('정규식'), ignoreCase: T('대소문자 무시'), context: T('앞뒤 줄'), bucket: T('단위'), since: T('시작'), until: T('끝'), sql: 'SQL' };
    const dl = el('dl', 'an-params');
    for (const [k, label] of Object.entries(PL)) {
      if (!(k in params) || params[k] === '' || params[k] === null) continue;
      const v = typeof params[k] === 'boolean' ? (params[k] ? T('예') : T('아니오')) : String(params[k]);
      dl.appendChild(el('dt', null, label));
      dl.appendChild(el('dd', null, v));
    }
    if (dl.childElementCount) body.appendChild(dl);
    const r = ev.result && typeof ev.result === 'object' ? ev.result : null;
    if (ev.error) anNote(body, T`실패: ${String(ev.error)}`, true);
    else if (!r) anNote(body, ev.tooLarge ? T('결과가 커서 화면에는 표시하지 않았습니다(AI에는 길이 상한까지 보냄).') : T('결과 없음'), true);
    else {
      try {
        if (tool === 'file_info') renderFileInfo(body, r);
        else if (tool === 'search_file') renderSearch(body, r);
        else if (tool === 'summarize_log') renderSummary(body, r);
        else if (tool === 'query_table') renderQuery(body, r);
        else if (tool === 'compare_files') renderCompare(body, r);
      } catch (_) {
        anNote(body, T('결과를 표시하지 못했습니다.'), true);
      }
    }
    entry.appendChild(body);
    if (replay) {
      // 채팅 기록에서 불러온 분석은 분석 탭에 다시 넣지 않고, 대화 안에서 펼쳐 볼 수 있게 한다
      const det = el('details', 'chat-step chat-replay-analysis');
      det.appendChild(el('summary', null, T`${AN_TOOL[tool] || tool}: ${params.file || ''}${ev.error ? T(' — 실패') : ''} (이전 분석 결과 펼치기)`));
      det.appendChild(entry);
      appendRow(sid, det);
      return;
    }
    anAppend(sid, entry);
    // 대화에는 한 줄만 남기고, 누르면 분석 탭으로 간다
    const step = el('div', 'chat-step link', T`${AN_TOOL[tool] || tool}: ${params.file || ''}${ev.error ? T(' — 실패') : ''} (분석 탭에서 보기)`);
    step.tabIndex = 0;
    const go = () => { if (sid === activeSid) setView('analysis'); };
    step.addEventListener('click', go);
    step.addEventListener('keydown', (e) => { if (e.key === 'Enter') go(); });
    appendRow(sid, step);
  }

  function addInterpretation(sid, text) {
    const entry = el('article', 'an-entry interpret');
    const head = el('header');
    head.appendChild(el('span', 'an-tool', T('AI 해석')));
    head.appendChild(el('span', 'hint', T('AI의 판단입니다. 근거 줄을 눌러 원문과 맞는지 확인하세요.')));
    head.appendChild(el('span', 'an-time', nowText()));
    entry.appendChild(head);
    const body = el('div', 'an-body ai-text');
    body.appendChild(renderMarkdown(text));
    entry.appendChild(body);
    anAppend(sid, entry);
  }

  // 보기 전환: 터미널 / 파일 / 분석 (탭마다 따로 기억)
  function setView(v) {
    const tab = activeSid && tabs.get(activeSid);
    if (!tab) return;
    const si = info(tab.sid);
    if (v === 'analysis' && !hasAnalysis(si)) { notify(T('이 분석 결과는 화면에서 지웠습니다.')); return; }
    si.view = v === 'analysis' || v === 'files' ? v : 'terminal';
    if (si.view === 'analysis') si.anUnseen = 0;
    updateAnalysisView(tab);
    if (si.view === 'terminal') { fitActive(); tab.term.focus(); }
    else if (si.view === 'files') fvOpen(tab);
    else { const box = $('analysis-logs'); box.scrollTop = box.scrollHeight; }
  }
  // [분석] 보기 버튼은 이 탭에 분석 결과가 있을 때만 보인다
  const hasAnalysis = (si) => !!(si && si.anEl && si.anEl.childElementCount);
  function updateAnalysisView(tab) {
    $('view-switch').hidden = !tab;
    const si = tab ? info(tab.sid) : null;
    const on = !!(si && si.view === 'analysis');
    $('analysis-view').hidden = !on;
    const files = !!(si && si.view === 'files');
    $('view-term').setAttribute('aria-pressed', on || files ? 'false' : 'true');
    $('view-analysis').setAttribute('aria-pressed', on ? 'true' : 'false');
    $('view-files').setAttribute('aria-pressed', files ? 'true' : 'false');
    updateFilesView(tab);
    for (const [s, x] of sinfo) if (x.anEl) x.anEl.hidden = !tab || s !== tab.sid;
    $('view-analysis').hidden = !hasAnalysis(si);
    $('analysis-count').textContent = si && si.anUnseen ? String(si.anUnseen) : '';
  }
  $('view-term').addEventListener('click', () => setView('terminal'));
  $('view-analysis').addEventListener('click', () => setView('analysis'));
  $('view-files').addEventListener('click', () => setView('files'));
  $('analysis-clear').addEventListener('click', () => {
    const si = activeSid && info(activeSid);
    if (!si) return;
    if (si.anEl) si.anEl.replaceChildren();
    si.anUnseen = 0;
    setView('terminal');   // 빈 분석 화면을 남기지 않는다
  });

  // ---- 원문 보기: 파일:줄을 누르면 그 파일의 원문 주변을 연다(AI에는 보내지 않음) ----
  let viewer = null;   // {sid, path, line}
  async function openViewer(sid, path, line) {
    if (!apiReady || !sid) return;
    const res = await api().view_file(sid, path, line);
    viewer = { sid, path, line };
    dropCode();
    $('viewer-title').textContent = T('원문 보기');
    $('viewer-nav').hidden = false;
    $('viewer-error').textContent = res.ok ? '' : (res.error || T('원문을 읽지 못했습니다.'));
    $('viewer-path').textContent = res.ok ? res.path : path;
    $('viewer-enc').textContent = res.ok && res.encoding ? `· ${res.encoding}` : '';
    $('viewer-line').value = line;
    const body = $('viewer-body');
    body.replaceChildren();
    let target = null;
    for (const r of (res.ok && res.rows) || []) {
      const row = el('div', `viewer-row${r.line === res.target ? ' target' : ''}`);
      row.appendChild(el('span', 'ln', String(r.line)));
      row.appendChild(el('span', null, r.text));
      body.appendChild(row);
      if (r.line === res.target) target = row;
    }
    if (res.ok && !(res.rows || []).length) $('viewer-error').textContent = T('그 줄은 파일에 없습니다.');
    $('modal-viewer').hidden = false;
    if (target) target.scrollIntoView({ block: 'center' });
    body.focus();
  }
  function closeViewer() { viewer = null; dropCode(); $('modal-viewer').hidden = true; }
  // 파일 탭의 보기는 editor.js로 그린다(글자 색, 찾기). 원문 보기는 파일의 가운데만 잘라 보이므로 색을 입히지 않는다.
  let codeView = null;   // {view, kind}
  function dropCode() {
    if (codeView) codeView.view.destroy();
    codeView = null;
    $('viewer-code').hidden = true;
    $('viewer-body').hidden = false;
    $('viewer-color-label').hidden = true;
    $('viewer-find').hidden = true;
  }
  // CodeMirror가 처리한 키(찾기 칸을 닫는 Esc 등)로 보기 창까지 닫지 않는다.
  $('viewer-code').addEventListener('keydown', (e) => { if (e.defaultPrevented) e.stopPropagation(); });
  $('modal-viewer').addEventListener('keydown', (e) => {
    if (codeView && e.ctrlKey && !e.altKey && !e.shiftKey && e.code === 'KeyF') { e.preventDefault(); codeView.view.find(); }
  });
  $('viewer-find').addEventListener('click', () => { if (codeView) codeView.view.find(); });
  $('viewer-color').addEventListener('change', () => {
    setPref('viewColor', $('viewer-color').checked ? 1 : 0);
    if (codeView) codeView.view.setKind(prefs.viewColor ? codeView.kind : '');
  });
  $('viewer-close').addEventListener('click', closeViewer);
  function showViewWrap() {
    $('viewer-wrap').checked = !!prefs.viewWrap;
    $('viewer-body').classList.toggle('nowrap', !prefs.viewWrap);
    if (codeView) codeView.view.setWrap(!!prefs.viewWrap);
  }
  $('viewer-wrap').addEventListener('change', () => { setPref('viewWrap', $('viewer-wrap').checked ? 1 : 0); showViewWrap(); });
  $('viewer-up').addEventListener('click', () => { if (viewer) openViewer(viewer.sid, viewer.path, Math.max(1, viewer.line - 40)); });
  $('viewer-down').addEventListener('click', () => { if (viewer) openViewer(viewer.sid, viewer.path, viewer.line + 40); });
  $('viewer-go').addEventListener('click', () => {
    const n = parseInt($('viewer-line').value, 10);
    if (viewer && n > 0) openViewer(viewer.sid, viewer.path, n);
  });
  $('viewer-line').addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); $('viewer-go').click(); } });
  // AI 창과 분석 탭의 파일:줄 링크
  document.addEventListener('click', (e) => {
    const b = e.target.closest && e.target.closest('button.line-ref');
    if (!b) return;
    e.preventDefault();
    openViewer(activeSid, b.dataset.file, Number(b.dataset.line));
  });

  // ================= 실행 과정: 앱이 실행하는 모든 과정을 보여 준다 =================
  // 서버로 보낸 명령과 결과, 화면 읽기, 로컬 파일 읽기·쓰기, 분석, 파일 전송의 각 단계.
  // 터미널 출력에 섞어 쓰지 않고(셸의 줄 편집 위치가 어긋남), 터미널 위에 겹쳐 띄운다.
  const ACT_MAX = 1000;
  const ACT_HIDE_MS = 10000;
  let actHideTimer = null;
  let actPinned = false;
  let actDrawTimer = null;
  let actOpenedSid = null;

  // 창은 저절로 띄우지 않는다. 닫혀 있으면 [실행 과정] 버튼에 새 기록 표시만 한다.
  function addActivity(sid, text, cls) {
    const si = info(sid);
    si.act = si.act || [];
    si.act.push({ t: nowText(), text: String(text), cls: cls || '' });
    if (si.act.length > ACT_MAX) si.act.splice(0, si.act.length - ACT_MAX);
    if (sid !== activeSid) return;
    if ($('activity').hidden) { $('btn-activity').classList.add('has-new'); return; }
    // 폴더째 지우면 줄이 한꺼번에 수천 개 온다. 짧게 모아서 한 번만 그린다.
    if (!actDrawTimer) {
      actDrawTimer = setTimeout(() => {
        actDrawTimer = null;
        if (sid === activeSid && !$('activity').hidden) renderActivity(si, false);   // 그새 닫았으면 다시 열지 않는다
      }, 50);
    }
  }
  function actRunning(si) {
    return !!(si && (si.busy || si.control === 'AI_RUNNING' || si.control === 'AI_TRANSFERRING' || si.control === 'AI_THINKING'));
  }
  function renderActivity(si, fresh) {
    const box = $('activity');
    const list = $('act-list');
    const atEnd = list.scrollTop + list.clientHeight >= list.scrollHeight - 4;
    list.replaceChildren();
    for (const a of (si && si.act) || []) {
      const li = el('li', a.cls);
      li.appendChild(el('span', 't', a.t));
      li.appendChild(el('span', null, a.text));
      list.appendChild(li);
    }
    const last = si && si.act && si.act[si.act.length - 1];
    $('act-now').textContent = last ? last.text : '';
    if (fresh) {
      box.hidden = false;
      actOpenedSid = activeSid;
      $('btn-activity').classList.remove('has-new');
    }
    if (fresh || atEnd) list.scrollTop = list.scrollHeight;
    clearTimeout(actHideTimer);
    // 진행 중인 동안은 열어 두고, 끝나면 잠시 뒤 닫는다(고정하면 닫지 않음). 기록은 [실행 과정]으로 다시 본다.
    if (!box.hidden && !actPinned) {
      actHideTimer = setTimeout(function hide() {
        const cur = activeSid && info(activeSid);
        if (actPinned) return;
        if (actRunning(cur) || box.matches(':hover')) { actHideTimer = setTimeout(hide, 2000); return; }
        box.hidden = true;
      }, ACT_HIDE_MS);
    }
  }
  function setActProgress(done, total) {
    const bar = $('act-progress');
    const known = Number.isFinite(total) && total > 0;
    bar.hidden = false;
    bar.classList.toggle('indeterminate', !known);
    bar.firstElementChild.style.width = known ? `${Math.min(100, (done / total) * 100).toFixed(1)}%` : '';
    bar.title = known ? `${fmtSize(done)} / ${fmtSize(total)}` : fmtSize(done);
  }
  function updateActivityView(tab) {
    $('btn-activity').disabled = !tab;
    if (!tab) { $('activity').hidden = true; return; }
    if (actOpenedSid !== tab.sid) { $('activity').hidden = true; $('act-progress').hidden = true; }
  }
  $('btn-activity').addEventListener('click', () => {
    const si = activeSid && info(activeSid);
    if (!si) return;
    if (!$('activity').hidden && actOpenedSid === activeSid) { $('activity').hidden = true; return; }
    if (!si.act || !si.act.length) si.act = [{ t: nowText(), text: T('아직 앱이 실행한 과정이 없습니다.'), cls: 'sub' }];
    renderActivity(si, true);
  });
  $('act-close').addEventListener('click', () => { $('activity').hidden = true; actPinned = false; $('act-pin').setAttribute('aria-pressed', 'false'); focusTerm(); });
  $('act-pin').addEventListener('click', () => {
    actPinned = !actPinned;
    $('act-pin').setAttribute('aria-pressed', actPinned ? 'true' : 'false');
    if (!actPinned) renderActivity(activeSid && info(activeSid), false);
    else clearTimeout(actHideTimer);
  });

  // 사용자가 파일 탭에서 직접 한 일(AI 대화와 무관). 이런 이벤트는 실행 기록에만 남기고 AI 대화에는 넣지 않는다.
  const USER_ACT_KINDS = new Set(['browse', 'userTransfer', 'userDelete', 'deleteStep', 'deleteResult', 'fileOp']);
  function isUserActivity(ev) {
    return (ev.ref !== undefined && ev.ref !== null) || USER_ACT_KINDS.has(ev.kind);
  }

  // AI·전송 이벤트를 실행 과정 줄 [글, 종류] 목록으로 바꾼다. 화면에 그리는 일은 하지 않는다.
  function activityLines(sid, ev) {
    const t = (v) => (typeof v === 'string' ? v : '');
    const si = info(sid);
    switch (ev.kind) {
      case 'user': return [[T`AI 작업 시작: ${t(ev.text)}`, 'group']];
      case 'tool': return [[`AI: ${t(ev.text)}`, 'sub']];
      case 'question': return [[T`AI 질문${Number.isInteger(ev.id) ? T(' (답을 기다림)') : ''}: ${[t(ev.text), ...questionOptions(ev).map((o, i) => `${i + 1}. ${o}`)].join(' / ')}`, 'sub']];
      case 'answer': return [typeof ev.text === 'string' ? [T('질문에 답함 → AI에 전달(터미널로는 보내지 않음)'), 'sent'] : [T('질문에 답하지 않음'), 'warn']];
      case 'trim': return [[T`대화가 길어 오래된 명령 출력 ${Number(ev.count) || 0}개를 줄였습니다(AI에도 알림).`, 'warn']];
      case 'proposal':
        if (ev.direction) {
          return [
            [`${ev.origin === 'user' ? (ev.direction === 'download' ? T('사용자 다운로드') : T('사용자 업로드')) : T('AI 파일 전송 제안')} #${ev.id}: ${t(ev.command)}`, 'group'],
            [T('   승인 화면에서 [전송]을 누르기 전에는 서버에 아무것도 하지 않습니다'), 'sub'],
          ];
        }
        if (ev.input === true) {
          return [[ev.auto === true ? T`입력 제안 #${ev.id}: ${inputText(t(ev.command))} (자동 승인)`
            : T`입력 제안 #${ev.id}: ${inputText(t(ev.command))} (승인 대기, 아직 보내지 않음)`, 'group']];
        }
        return [[T`명령 제안 #${ev.id}: ${t(ev.command)}${ev.auto === true ? T(' (자동 승인)') : T(' (승인 대기, 아직 보내지 않음)')}`, 'group']];
      case 'decision': {
        const c = si.cards && si.cards.get(Number(ev.id));
        const xfer = c && c.xfer;
        if (ev.decision === 'approved') return [[xfer ? T`#${ev.id} 전송 승인 → 시작` : T`#${ev.id} 승인 → 서버로 보냄`, 'sent']];
        if (ev.decision === 'auto_approved') return [[T`#${ev.id} 자동 승인 → 서버로 보냄`, 'sent']];
        if (ev.decision === 'withdrawn') return [[T`#${ev.id} 입력 제안을 거둠 · 보내지 않음`, 'warn']];
        if (ev.decision === 'rejected') return [[T`#${ev.id} 거부 · 보내지 않음`, 'warn']];
        return [[T`#${ev.id} 취소 · 사용자가 제어권을 되찾음`, 'warn']];
      }
      case 'result': {
        const code = Number.isInteger(ev.exitCode) ? ev.exitCode : null;
        if (ev.status === 'done' && code !== null) return [[T`명령 끝: 종료 코드 ${code}`, code === 0 ? 'ok' : 'fail']];
        if (ev.status === 'estimated') return [[T('명령 끝(추정): 종료 코드 알 수 없음'), 'warn']];
        if (ev.status === 'not_run') return [[T('명령이 실행되지 않음: 셸이 오류를 내고 프롬프트로 돌아옴'), 'fail']];
        if (ev.status === 'pager') return [[T('페이저(--More-- 등)에서 멈춤: 사용자에게 넘김'), 'warn']];
        if (ev.timedOut === true) return [[T('시간 초과로 AI 작업을 중지함: 명령이 끝났는지 확인하지 못함'), 'warn']];
        return [[T('명령이 끝났는지 판단하지 못함'), 'warn']];
      }
      case 'transferStep': return [[t(ev.text), 'sub']];
      case 'transferResult': {
        const st = t(ev.status);
        const what = ev.ref === 'analyze' ? T('분석용 받기 결과') : T('전송 결과');
        return [[`${what}${st === 'done' ? T(' (성공)') : st === 'cancelled' ? T(' (취소)') : st === 'needs_sudo' ? T(' (권한 부족)') : T(' (실패)')}: ${t(ev.text)}`, st === 'done' ? 'ok' : st === 'needs_sudo' || st === 'cancelled' ? 'warn' : 'fail']];
      }
      case 'filechange': return [[T`임시 파일 ${ev.created ? T('새로 만듦') : T('수정')}: ${t(ev.path)} (서버로는 보내지 않음)`, 'sub']];
      case 'analysis': return [[T`분석 ${ev.error ? T('실패') : T('끝')}: ${AN_TOOL[ev.tool] || t(ev.tool)} ${(ev.params && ev.params.file) || ''}${ev.error ? ` — ${t(ev.error)}` : ''}`, ev.error ? 'fail' : 'ok']];
      case 'notice': return [[t(ev.text), 'warn']];
      case 'browse': return [[t(ev.text), ev.ok === false ? 'fail' : 'sub']];
      case 'fileOp':
      case 'userDelete': return [[t(ev.text), 'group']];
      case 'deleteStep': return [[`   ${t(ev.text)}`, 'sub']];
      case 'deleteResult': return [[t(ev.text), ev.ok === false ? 'warn' : 'ok']];
      case 'userTransfer':
        if (ev.ref === 'analyze') return [[T`AI 분석용 서버 파일 받기 #${ev.id} 시작(요청에 붙인 파일): ${t(ev.text)}`, 'group']];
        return [[T`사용자 ${ev.direction === 'download' ? T('다운로드') : T('업로드')} #${ev.id} 시작${ev.overwrite ? T(' (같은 이름 파일 덮어쓰기)') : ''}: ${t(ev.text)}`, 'group']];
      case 'error': return [[T`오류: ${t(ev.text)}`, 'fail']];
      case 'busy': return ev.on ? [] : [[T('AI 작업 끝'), 'group']];
      default: return [];
    }
  }

  // 실행 기록에 남긴다. 창은 사용자가 상태 표시줄의 [실행 과정]을 눌렀을 때만 열린다.
  function activityFromEvent(sid, ev) {
    for (const [text, cls] of activityLines(sid, ev)) addActivity(sid, text, cls);
    if (ev.kind === 'transfer' && sid === activeSid && !$('activity').hidden) {
      setActProgress(Number(ev.done) || 0, ev.total === null || ev.total === undefined ? NaN : Number(ev.total));
    }
    if (ev.kind === 'transferResult' && sid === activeSid) $('act-progress').hidden = true;
  }

  // ================= 파일 탭 (두 칸 탐색기) =================
  // 왼쪽 내 PC, 오른쪽 서버(같은 SSH 연결의 SFTP로 목록만 읽음), 아래 전송 목록.
  // 더블클릭·끌어다 놓기·[올리기]/[받기]는 대기열에 넣고 승인 없이 하나씩 전송한다. 같은 이름이 있을 때만 묻는다.
  // 오른쪽 클릭 메뉴의 새 폴더·이름 바꾸기·권한 등도 사용자가 직접 하는 일이라 승인을 묻지 않는다.
  // 서버에서 온 이름은 textContent로만 넣는다. 목록은 AI에 보내지 않는다(고른 파일의 경로만 요청과 함께 보낸다).
  const FV_ACTIVE = ['prep', 'ask', 'running'];
  let fvSeq = 0;
  let fvShownSid = null;   // 파일 탭을 지금 보여 주고 있는 세션
  let fvLocalHist = null;  // 내 PC 칸에서 최근에 연 폴더(최근 것이 앞, 최대 10개). 모든 탭이 함께 쓴다.

  function fvState(sid) {
    const si = info(sid);
    if (!si.fv) {
      si.fv = {
        local: { path: null, parent: null, entries: [], sel: new Set(), anchor: -1, cur: -1, loaded: false, error: '' },
        remote: { path: '', entries: [], sel: new Set(), anchor: -1, cur: -1, loaded: false, error: '' },
        items: [], qtab: 'wait', paused: false, starting: false, current: null, policy: null, asking: null,
      };
    }
    return si.fv;
  }
  const fvPane = (side) => document.querySelector(`#files-view .fv-pane[data-side="${side}"]`);
  const fvTab = () => { const t = activeSid && tabs.get(activeSid); return t && info(t.sid).view === 'files' ? t : null; };

  function fvJoinLocal(dir, name) { return /[\\/]$/.test(dir) ? dir + name : `${dir}\\${name}`; }
  function fvJoinRemote(dir, name) { return dir === '/' ? `/${name}` : `${dir}/${name}`; }
  function fvDirname(p) { const i = p.lastIndexOf('/'); return i <= 0 ? '/' : p.slice(0, i); }
  function fvTime(sec) {
    if (!sec) return '';
    return P.formatDate(new Date(sec * 1000), prefs.dateFormat, false);
  }
  function fvMode(m) {
    if (typeof m !== 'number') return '';
    const t = (m & 0o170000) === 0o040000 ? 'd' : (m & 0o170000) === 0o120000 ? 'l' : '-';
    let s = t;
    for (const sh of [6, 3, 0]) {
      const v = (m >> sh) & 7;
      s += (v & 4 ? 'r' : '-') + (v & 2 ? 'w' : '-') + (v & 1 ? 'x' : '-');
    }
    return s;
  }

  // ---- 고른 파일을 AI 요청에 쓰기 ----
  // [분석]으로 붙인 파일(pins)은 보내거나 뺄 때까지 어느 탭에서나 남는다. 서버 파일이면 전송할 때 앱이 받는다.
  // 붙인 파일이 없으면 파일 탭이 보일 때만 양쪽 칸에서 고른 파일과 폴더를 쓰고, 서버 것은 경로만 알린다.
  // 폴더는 안에 든 파일을 코어가 훑어 붙인다. 폴더 링크는 따라가지 않으므로 뺀다.
  const AI_FILES_SHOWN = 20;
  function aiFiles() {
    const pins = activeSid && tabs.has(activeSid) && info(activeSid).pins;
    if (pins && pins.length) return pins;
    const tab = fvTab();
    return tab ? fvPicked(tab) : [];
  }
  function fvForAI(e) { return !e.bad && !(e.dir && e.link); }
  function fvPicked(tab) {
    const out = [];
    for (const side of ['local', 'remote']) {
      const st = fvState(tab.sid)[side];
      for (const e of st.entries) {
        if (!fvForAI(e) || !st.sel.has(e.name)) continue;
        out.push({ side, dir: !!e.dir, name: e.name + (e.dir ? '/' : ''), key: e.name, size: Number(e.size) || 0, path: side === 'local' ? fvJoinLocal(st.path, e.name) : fvJoinRemote(st.path, e.name) });
      }
    }
    return out;
  }
  // [분석]을 누른 칸(side)에서 고른 파일만 붙인다. 반대쪽 칸에서 고른 파일은 넣지 않는다.
  function fvAnalyze(tab, side) {
    const files = fvPicked(tab).filter((f) => f.side === side);
    if (!files.length) return;
    if (files.length > AI_FILES_SHOWN) { notify(T`한 번에 ${AI_FILES_SHOWN}개까지 분석할 수 있습니다.`, 'warn'); return; }
    info(tab.sid).pins = files.map((f) => ({ ...f, analyze: true }));
    aiPinsOpen = false;
    // 양쪽 목록의 선택은 푼다: 남겨 두면 보낸 뒤의 다음 요청에 그 파일이 붙는다
    for (const s of ['local', 'remote']) { fvState(tab.sid)[s].sel.clear(); fvUpdateSel(tab, s); }
    setRight(true);
    updateAIFiles();
    const goal = $('ai-goal');
    if (!goal.value.trim()) goal.value = T`선택한 ${!files.some((f) => f.dir) ? T('파일을') : files.every((f) => f.dir) ? T('폴더를') : T('파일과 폴더를')} 분석해 주세요.`;   // 쓰던 글은 그대로 둔다
    goal.focus();
  }
  let aiPinsOpen = false;   // 붙인 파일 목록을 펼쳤는가
  function updateAIPins(sid, pins) {
    const box = $('ai-files');
    const drop = (rest) => { info(sid).pins = rest; updateAIFiles(); };
    const small = (text, title, run) => {
      const b = el('button', null, text);
      b.type = 'button';
      b.title = title;
      b.setAttribute('aria-label', title);
      b.addEventListener('click', run);
      return b;
    };
    const head = el('span', 'ai-file');
    const sum = small(pins[0].name + (pins.length > 1 ? T` 외 ${pins.length - 1}개` : ''), T('분석할 파일 목록 펼치기/접기'),
      () => { aiPinsOpen = !aiPinsOpen; updateAIFiles(); });
    sum.className = 'n sum';
    sum.setAttribute('aria-expanded', String(aiPinsOpen));
    head.append(sum, small('✕', T('붙인 파일 모두 빼기 (파일은 지우지 않음)'), () => drop([])));
    const nodes = [head];
    const remote = pins.filter((f) => f.side === 'remote');
    if (remote.length) {
      const files = remote.filter((f) => !f.dir);
      const what = [];
      if (files.length) what.push(T`서버 파일 ${files.length}개(${fmtSize(files.reduce((a, f) => a + f.size, 0))})`);
      if (files.length < remote.length) what.push(T`서버 폴더 ${remote.length - files.length}개 안의 파일`);
      nodes.push(el('span', 'hint', NT_I18N.LANG === 'ko' ? T`${what.join(', ')}을 받아 분석`.replace(')을', ')를') : T`${what.join(', ')}을 받아 분석`));
    }
    if (aiPinsOpen) {
      for (const f of pins) {
        const row = el('span', 'ai-file full');
        row.append(el('span', 'n', `${f.side === 'local' ? T('내 PC') : T('서버')}: ${f.path}`),
          small('✕', T`${f.name} 빼기 (파일은 지우지 않음)`, () => drop(pins.filter((x) => x !== f))));
        nodes.push(row);
      }
    }
    box.replaceChildren(...nodes);
  }
  function updateAIFiles() {
    const files = aiFiles();
    $('ai-files').classList.toggle('pins', !!(files.length && files[0].analyze));
    if (files.length && files[0].analyze) { updateAIPins(activeSid, files); return; }
    const nodes = files.slice(0, AI_FILES_SHOWN).map((f) => {
      const chip = el('span', 'ai-file');
      chip.title = `${f.side === 'local' ? T('내 PC') : T('서버')}: ${f.path}`;
      chip.appendChild(el('span', 'n', f.name));
      const x = el('button', null, '✕');
      x.type = 'button';
      x.title = T('선택 해제 (파일은 지우지 않음)');
      x.setAttribute('aria-label', T`${f.name} 선택 해제`);
      x.addEventListener('click', () => {
        const tab = fvTab();
        if (!tab) return;
        fvState(tab.sid)[f.side].sel.delete(f.key);
        fvUpdateSel(tab, f.side);
      });
      chip.appendChild(x);
      return chip;
    });
    if (files.length > AI_FILES_SHOWN) nodes.push(el('span', null, T`외 ${files.length - AI_FILES_SHOWN}개`));
    $('ai-files').replaceChildren(...nodes);
  }

  function updateFilesView(tab) {
    const si = tab ? info(tab.sid) : null;
    const on = !!(si && si.view === 'files');
    $('files-view').hidden = !on;
    $('terminals').classList.toggle('files-on', on);
    $('view-files').hidden = !!(tab && !tab.transfer);
    if (tab && !tab.transfer && si.view === 'files') si.view = 'terminal';
    const q = tab ? fvState(tab.sid) : null;
    const waiting = q ? q.items.filter((x) => x.status === 'wait' || FV_ACTIVE.includes(x.status)).length : 0;
    $('files-count').textContent = waiting ? String(waiting) : '';
    // 두 칸 목록은 탭을 처음 보일 때와 폴더를 읽었을 때만 다시 그린다. 그 밖에는 전송 목록만.
    if (on && fvShownSid !== tab.sid) { fvRenderAll(tab); fvShowAsk(tab.sid); }
    else if (on) fvRenderQueue(tab);
    if (!on) $('fv-ask').hidden = true;
    fvShownSid = on ? tab.sid : null;
    updateAIFiles();
  }

  async function fvOpen(tab) {
    const q = fvState(tab.sid);
    fvRenderAll(tab);
    if (!q.local.loaded && !q.local.loading) fvOpenLocal(tab.sid);
    if (!q.remote.loaded) fvLoad(tab.sid, 'remote', q.remote.path);
    fvPane('local').querySelector('.fv-list').focus();
  }

  // 내 PC 칸은 마지막으로 연 폴더에서 시작한다(모든 탭, 앱을 다시 켠 뒤에도). 기록이 없으면 홈 폴더.
  // 그 폴더를 열 수 없으면(뺀 USB 등) 홈 폴더를 열되, 다음에 다시 시도하도록 기록은 바꾸지 않는다.
  async function fvOpenLocal(sid) {
    const st = fvState(sid).local;
    st.loading = true;
    await fvLoadLocalHist();
    const last = (fvLocalHist || [])[0];
    if (last) {
      await fvLoad(sid, 'local', last);
      if (st.loaded || !tabs.has(sid)) return;
      notify(T`마지막에 연 폴더를 열 수 없어 홈 폴더를 엽니다: ${last}`, 'info');
    }
    await fvLoad(sid, 'local', null, !!last);
  }

  async function fvLoad(sid, side, path, noRemember) {
    const tab = tabs.get(sid);
    if (!tab || !apiReady) return;
    const q = fvState(sid);
    const st = q[side];
    st.loading = true;
    st.error = '';
    if (sid === activeSid) fvRenderPane(tab, side);
    let res;
    try {
      res = side === 'local' ? await api().local_list(path) : await api().remote_list(sid, path || '');
    } catch (_) {
      res = { ok: false, error: T('목록을 읽지 못했습니다.') };
    }
    st.loading = false;
    if (res && res.ok) {
      if (side === 'local' && res.path && !noRemember) fvRememberLocal(res.path);
      if (side === 'remote' && res.path) fvRememberRemote(tab, res.path);
      st.path = res.path;
      st.parent = res.parent;
      st.entries = Array.isArray(res.entries) ? res.entries : [];
      st.truncated = !!res.truncated;
      st.sel = new Set();
      st.anchor = st.cur = -1;
      st.loaded = true;
    } else {
      st.error = (res && res.error) || T('목록을 읽지 못했습니다.');
      if (side === 'remote' && tab.closed) st.error = T('연결이 끊겨 서버 목록을 읽을 수 없습니다.');
    }
    if (sid === activeSid) fvRenderPane(tab, side);
  }

  function fvRows(side, st) {
    const order = side === 'local' ? prefs.sortLocal : prefs.sortRemote;
    const key = `${order}|${prefs.fvHidden}`;
    // 같은 목록이면 다시 정렬하지 않는다(고르기·끌기마다 불린다)
    if (st.rows && st.rowsOf === st.entries && st.rowsKey === key) return st.rows;
    // 맨 위에 상위 폴더(..) 줄을 둔다(내 PC 드라이브 목록과 서버의 / 에서는 없음)
    const rows = [];
    const hasUp = side === 'local' ? st.path !== '' && st.path !== null : st.path && st.path !== '/';
    if (hasUp) rows.push({ up: true, name: '..', dir: true });
    const list = P.sortEntries(st.entries, order, !!prefs.fvHidden);
    rows.push(...list);
    // 보이지 않게 된 파일이 골라진 채로 남으면 안 된다(전송·삭제·AI 요청에 쓰이므로)
    const names = new Set(list.map((e) => e.name));
    for (const n of [...st.sel]) if (!names.has(n)) st.sel.delete(n);
    st.anchor = st.cur = -1;
    st.rows = rows; st.rowsOf = st.entries; st.rowsKey = key;
    return rows;
  }

  function fvRenderAll(tab) {
    fvRenderPane(tab, 'local');
    fvRenderPane(tab, 'remote');
    fvRenderQueue(tab);
  }

  function fvRenderPane(tab, side) {
    const q = fvState(tab.sid);
    const st = q[side];
    const pane = fvPane(side);
    fvRenderCrumbs(tab, side);
    const list = pane.querySelector('.fv-list');
    list.replaceChildren();
    const rows = fvRows(side, st);
    const [sortKey, sortDir] = (side === 'local' ? prefs.sortLocal : prefs.sortRemote).split(':');
    for (const th of pane.querySelectorAll('th[data-sort]')) {
      if (th.dataset.sort === sortKey) th.setAttribute('aria-sort', sortDir === 'asc' ? 'ascending' : 'descending');
      else th.removeAttribute('aria-sort');
    }
    rows.forEach((e, i) => {
      const tr = el('tr', e.dir ? 'dir' : 'file');
      tr.dataset.i = String(i);
      if (!e.up) tr.draggable = true;
      if (e.bad) { tr.classList.add('bad'); tr.title = T('이름을 UTF-8로 해석하지 못해 전송할 수 없습니다.'); }
      if (st.sel.has(e.name) && !e.up) tr.classList.add('sel');
      if (e.up && st.cur === i) tr.classList.add('at');
      const name = el('td', 'name');
      name.appendChild(el('span', `ico ${e.up ? 'up' : e.dir ? 'dir' : 'file'}`));
      name.appendChild(el('span', null, e.name + (e.link ? ' →' : '')));
      tr.appendChild(name);
      tr.appendChild(el('td', 'num', e.dir || e.size === null || e.size === undefined ? ''
        : prefs.fvBytes ? Number(e.size).toLocaleString('en-US') : fmtSize(e.size)));
      tr.appendChild(el('td', 'time', fvTime(e.mtime)));
      if (side === 'remote') {
        tr.appendChild(el('td', 'mode', fvMode(e.mode)));
        const owner = el('td', 'owner', P.ownerText(e));
        owner.title = owner.textContent;
        tr.appendChild(owner);
      }
      list.appendChild(tr);
    });
    fvRenderFoot(tab, side);
  }

  // 선택만 바뀌면 줄을 다시 만들지 않는다(더블클릭·Ctrl+클릭이 끊기지 않게)
  function fvUpdateSel(tab, side) {
    const st = fvState(tab.sid)[side];
    const rows = fvRows(side, st);
    for (const tr of fvPane(side).querySelectorAll('.fv-list tr')) {
      const e = rows[Number(tr.dataset.i)];
      tr.classList.toggle('sel', !!(e && !e.up && st.sel.has(e.name)));
      tr.classList.toggle('at', !!(e && e.up && st.cur === Number(tr.dataset.i)));   // '..'는 고를 수 없으므로 자리만 보인다
    }
    fvRenderFoot(tab, side);
  }

  function fvRenderFoot(tab, side) {
    const st = fvState(tab.sid)[side];
    const pane = fvPane(side);
    const foot = pane.querySelector('.fv-foot');
    foot.classList.toggle('error', !!st.error);
    if (st.loading) foot.textContent = T('불러오는 중…');
    else if (st.error) foot.textContent = st.error;
    else {
      const shown = fvRows(side, st).filter((e) => !e.up);
      const files = shown.filter((e) => !e.dir);
      const dirs = shown.length - files.length;
      const gone = st.entries.length - shown.length;
      const total = files.reduce((a, e) => a + (Number(e.size) || 0), 0);
      const sel = st.sel.size ? T` · ${st.sel.size}개 선택` : '';
      foot.textContent = T`${files.length}개 파일 / ${dirs}개 폴더 · 합계 ${fmtSize(total)}${sel}${gone ? T` · 숨김 ${gone}개` : ''}${st.truncated ? T(' · 항목이 많아 일부만 표시') : ''}`;
    }
    const live = !tab.closed;
    if (side === 'remote') {
      const cwd = info(tab.sid).cwd;
      $('fv-cwd').hidden = !live || !cwd || cwd === st.path;
      $('fv-cwd').title = T`터미널의 현재 폴더로 이동: ${cwd || ''}`;
    }
    pane.querySelector('.fv-send').disabled = !live || !st.sel.size;
    $('fv-compare').disabled = !fvCanCompare(tab);
    pane.querySelector('.fv-analyze').hidden = !live || !tab.aiEnabled || !st.entries.some((e) => fvForAI(e) && st.sel.has(e.name));
    if (side === 'remote') {
      pane.querySelector('.fv-path').disabled = pane.querySelector('.fv-hist').disabled = !live;
      pane.querySelector('.fv-addr').classList.toggle('disabled', !live);
      for (const b of pane.querySelectorAll('.fv-crumbs button')) b.disabled = !live;
      if (!live && !pane.querySelector('.fv-path').hidden) fvEndEdit(side);
    }
    updateAIFiles();
  }

  // ---- 경로 칸 (Windows 탐색기처럼) ----
  // 평소에는 폴더 조각을 보인다. 조각을 누르면 그 폴더로, 뒤의 ›를 누르면 그 폴더 안의 폴더 목록을 펼친다.
  // 빈 곳을 누르거나 Ctrl+L이면 글자 입력으로 바뀌고 Enter로 이동, Esc나 다른 곳을 누르면 취소한다.
  // 칸이 좁으면 앞쪽 조각을 «로 접는다. 서버 쪽 › 목록도 파일 목록처럼 SFTP로 읽기만 한다.
  function fvRenderCrumbs(tab, side) {
    const pane = fvPane(side);
    const nav = pane.querySelector('.fv-crumbs');
    const off = side === 'remote' && tab.closed;
    const list = P.crumbs(side, fvState(tab.sid)[side].path);
    const btn = (cls, text, title, run) => {
      const b = el('button', cls, text);
      b.type = 'button';
      b.title = title;
      b.disabled = off;
      b.addEventListener('click', (e) => { e.stopPropagation(); run(b); });
      return b;
    };
    const go = (path) => { const t = fvTab(); if (t && t.sid === tab.sid) { fvLoad(t.sid, side, path); fvFocusList(side); } };
    nav.replaceChildren();
    list.forEach((c, i) => {
      const next = list[i + 1];
      const b = btn(i === list.length - 1 ? 'cur' : null, c.label, c.path || T('드라이브 목록'), () => go(c.path));
      const s = btn('sep', '›', T`${c.label} 안의 폴더`, (a) => fvCrumbMenu(tab.sid, side, c.path, next && next.path, a));
      s.setAttribute('aria-haspopup', 'menu');
      s.setAttribute('aria-label', T`${c.label} 안의 폴더 목록`);
      if (i === list.length - 1) b.setAttribute('aria-current', 'location');
      nav.append(b, s);
    });
    nav._fit = { list, more: btn('sep more', '«', T('앞쪽 폴더'), (a) => {
      const r = a.getBoundingClientRect();
      const hidden = nav._fit.hidden || [];
      showMenu(r.left, r.bottom + 2, hidden.slice().reverse().map((c) => ({ label: c.label, run: () => go(c.path) })));
    }) };
    fvFitCrumbs(nav);
  }
  function fvFitCrumbs(nav) {
    const fit = nav._fit;
    if (!fit) return;
    fit.more.remove();
    const kids = [...nav.children];
    for (const k of kids) k.hidden = false;
    fit.hidden = [];
    if (nav.clientWidth === 0 || nav.scrollWidth <= nav.clientWidth) return;
    nav.prepend(fit.more);
    // 마지막 조각(현재 폴더)은 늘 남긴다
    for (let i = 0; i + 2 < kids.length && nav.scrollWidth > nav.clientWidth; i += 2) {
      kids[i].hidden = kids[i + 1].hidden = true;
      fit.hidden.push(fit.list[i / 2]);
    }
  }
  const fvCrumbObserver = new ResizeObserver((list) => { for (const r of list) fvFitCrumbs(r.target); });
  for (const n of document.querySelectorAll('#files-view .fv-crumbs')) fvCrumbObserver.observe(n);

  async function fvCrumbMenu(sid, side, dir, next, anchor) {
    const tab = fvTab();
    if (!tab || tab.sid !== sid || (side === 'remote' && tab.closed) || !apiReady) return;
    let res;
    try {
      res = side === 'local' ? await api().local_list(dir) : await api().remote_list(sid, dir);
    } catch (_) { res = null; }
    const t = fvTab();
    if (!t || t.sid !== sid || !anchor.isConnected) return;
    const r = anchor.getBoundingClientRect();
    if (!res || !res.ok) {
      showMenu(r.left, r.bottom + 2, [{ label: (res && res.error) || T('폴더 목록을 읽지 못했습니다.'), disabled: true, run: () => {} }]);
      return;
    }
    const base = res.path;
    const dirs = P.sortEntries(Array.isArray(res.entries) ? res.entries : [], 'name:asc', !!prefs.fvHidden).filter((e) => e.dir && !e.bad);
    const MAX = 500;
    const items = dirs.slice(0, MAX).map((e) => {
      const p = side === 'local' ? (base === '' ? e.name : fvJoinLocal(base, e.name)) : fvJoinRemote(base, e.name);
      return { label: e.name + (e.link ? ' →' : ''), key: p === next ? T('현재') : '', run: () => {
        const x = fvTab();
        if (x && x.sid === sid) fvLoad(sid, side, p);
        fvFocusList(side);
      } };
    });
    if (dirs.length > MAX || res.truncated) items.push({ label: T`폴더가 많아 ${Math.min(dirs.length, MAX)}개만 보입니다`, disabled: true, run: () => {} });
    if (!items.length) items.push({ label: T('안에 폴더가 없습니다'), disabled: true, run: () => {} });
    showMenu(r.left, r.bottom + 2, items);
  }

  function fvEditPath(side) {
    const tab = fvTab();
    if (!tab || (side === 'remote' && tab.closed)) return;
    const pane = fvPane(side);
    const input = pane.querySelector('.fv-path');
    input.value = fvState(tab.sid)[side].path || '';
    pane.querySelector('.fv-crumbs').hidden = true;
    input.hidden = false;
    input.focus();
    input.select();
  }
  function fvEndEdit(side) {
    const pane = fvPane(side);
    const input = pane.querySelector('.fv-path');
    if (input.hidden) return;
    input.hidden = true;
    const nav = pane.querySelector('.fv-crumbs');
    nav.hidden = false;
    fvFitCrumbs(nav);
  }

  function fvSelect(side, i, ev) {
    const tab = fvTab();
    if (!tab) return;
    const st = fvState(tab.sid)[side];
    const rows = fvRows(side, st);
    const e = rows[i];
    if (!e) return;
    st.cur = i;   // 키보드로 옮길 때의 지금 줄. anchor는 Shift로 늘릴 때의 시작 줄
    if (ev && ev.shiftKey && st.anchor >= 0) {
      const [a, b] = [Math.min(st.anchor, i), Math.max(st.anchor, i)];
      st.sel = new Set(rows.slice(a, b + 1).filter((r) => !r.up).map((r) => r.name));
    } else if (ev && (ev.ctrlKey || ev.metaKey) && !e.up) {
      if (st.sel.has(e.name)) st.sel.delete(e.name); else st.sel.add(e.name);
      st.anchor = i;
    } else {
      st.sel = new Set(e.up ? [] : [e.name]);
      st.anchor = i;
    }
    fvUpdateSel(tab, side);
  }

  function fvActivate(side, i) {
    const tab = fvTab();
    if (!tab) return;
    const st = fvState(tab.sid)[side];
    const e = fvRows(side, st)[i];
    if (!e) return;
    if (e.up) { fvGoUp(side); return; }
    if (e.dir) {
      const next = side === 'local' ? (st.path === '' ? e.name : fvJoinLocal(st.path, e.name)) : fvJoinRemote(st.path, e.name);
      fvLoad(tab.sid, side, next);
      return;
    }
    fvEnqueue(tab, side, [e.name]);
  }

  // ---- 최근 폴더: 내 PC는 모든 탭이 함께, 서버는 접속마다 따로 ----
  async function fvLoadLocalHist() {
    if (fvLocalHist !== null || !apiReady) return;
    try {
      const r = await api().get_local_history();
      fvLocalHist = r && Array.isArray(r.items) ? r.items.map(String) : [];
    } catch (_) { fvLocalHist = []; }
  }
  async function fvRememberLocal(path) {
    try {
      const r = await api().add_local_history(path);
      if (r && Array.isArray(r.items)) fvLocalHist = r.items.map(String);
    } catch (_) { /* 기록을 못 남겨도 목록 열기에는 영향 없음 */ }
  }
  // 저장하지 않은 접속(빠른 접속)의 목록은 저장하지 않고 탭이 열려 있는 동안만 기억한다.
  async function fvRememberRemote(tab, path) {
    const st = fvState(tab.sid).remote;
    st.hist = [path, ...(st.hist || []).filter((p) => p !== path)].slice(0, 10);
    if (!tab.connId) return;
    try { await api().add_remote_history(tab.connId, path); } catch (_) { /* 기록을 못 남겨도 목록 열기에는 영향 없음 */ }
  }
  async function fvRemoteHist(tab) {
    if (tab.connId) {
      try {
        const r = await api().get_remote_history(tab.connId);
        if (r && r.ok && Array.isArray(r.items)) return r.items.map(String);
      } catch (_) { /* 아래의 탭 기록을 쓴다 */ }
    }
    return fvState(tab.sid).remote.hist || [];
  }
  async function fvShowHist(side) {
    const tab = fvTab();
    if (!tab || (side === 'remote' && tab.closed)) return;
    if (side === 'local') await fvLoadLocalHist();
    const paths = side === 'local' ? fvLocalHist || [] : await fvRemoteHist(tab);
    if (fvTab() !== tab) return;   // 읽는 사이 다른 탭으로 옮겼으면 다른 서버의 목록을 띄우지 않는다
    const box = fvPane(side).querySelector('.fv-addr');
    const cur = fvState(tab.sid)[side].path;
    const items = paths.map((p) => ({
      label: p, key: p === cur ? T('현재') : '', run: () => { if (fvTab() === tab) { fvLoad(tab.sid, side, p); fvFocusList(side); } },
    }));
    if (!items.length) items.push({ label: T('최근에 연 폴더가 없습니다'), disabled: true, run: () => {} });
    const r = box.getBoundingClientRect();
    showMenu(r.left, r.bottom + 2, items);
  }
  function fvFocusList(side) { const l = fvPane(side).querySelector('.fv-list'); if (l) l.focus(); }

  function fvGoUp(side) {
    const tab = fvTab();
    if (!tab) return;
    const st = fvState(tab.sid)[side];
    if (side === 'local') { if (st.path) fvLoad(tab.sid, 'local', st.parent || ''); }
    else if (st.path && st.path !== '/') fvLoad(tab.sid, 'remote', fvDirname(st.path));
  }

  // ---- Windows 탐색기에서 끌어다 놓기: 서버 칸에만(업로드) ----
  // 화면은 놓은 파일의 경로를 알 수 없으므로 창 쪽(app/src/os_drop.rs)에 넘기고 osDrop 이벤트로 경로를 받는다.
  const osDrops = new Map();   // 번호 → {sid, dir}
  let osDropSeq = 0;
  function fvOsFiles(e, side) {
    const tab = fvTab();
    return side === 'remote' && !!tab && !tab.closed && fvState(tab.sid).remote.loaded && [...e.dataTransfer.types].includes('Files');
  }
  function fvSendDrop(tab, dir, files) {
    const id = ++osDropSeq;
    osDrops.set(id, { sid: tab.sid, dir });
    try { window.chrome.webview.postMessageWithAdditionalObjects(`osDrop:${id}`, files); } catch (_) {
      osDrops.delete(id);
      notify(T('끌어다 놓은 파일을 읽지 못했습니다.'), 'error');
    }
  }
  function fvDropped(ev) {
    const d = osDrops.get(ev.id);
    osDrops.delete(ev.id);
    const tab = d && tabs.get(d.sid);
    if (!tab) return;
    const items = Array.isArray(ev.items) ? ev.items : [];
    if (ev.failed || !items.length) notify(T('끌어다 놓은 것 중 일부를 읽지 못했습니다(드라이브 전체는 올릴 수 없음).'), 'error');
    if (items.length) fvEnqueue(tab, 'local', [], d.dir, false, items);
  }
  // 그 밖의 곳에는 놓을 수 없음을 보인다
  for (const type of ['dragover', 'drop']) {
    document.addEventListener(type, (e) => {
      if (e.defaultPrevented || !e.dataTransfer || ![...e.dataTransfer.types].includes('Files')) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = 'none';
    });
  }

  // 고른 항목을 대기열에 넣는다. from: 'local'이면 업로드, 'remote'면 다운로드.
  // 폴더는 안을 끝까지 훑어 '폴더 만들기'와 파일을 하나씩 넣는다(링크는 건너뜀).
  // hold이면 넣기만 하고 [대기열 시작]을 누를 때까지 보내지 않는다.
  function fvLocalDirname(p) { return p.slice(0, p.lastIndexOf('\\')); }
  // dropped: 탐색기에서 놓은 항목({path, name, size, dir, link}). 있으면 names와 내 PC 칸의 폴더를 쓰지 않는다.
  async function fvEnqueue(tab, from, names, targetDir, hold, dropped) {
    if (tab.closed) { notify(T('연결이 끊겨 전송할 수 없습니다.'), 'error'); return; }
    const sid = tab.sid;
    const q = fvState(sid);
    const st = q[from];
    const other = q[from === 'local' ? 'remote' : 'local'];
    const dest = targetDir || other.path;
    if (from === 'local' && !other.loaded) { notify(T('서버 목록을 먼저 여세요.'), 'error'); return; }
    if (from === 'local' && !dropped && !st.path) { notify(T('드라이브 전체는 올릴 수 없습니다.'), 'error'); return; }
    if (from === 'remote' && !dest) { notify(T('왼쪽에서 받을 폴더를 먼저 여세요(드라이브 목록에는 받을 수 없음).'), 'error'); return; }
    const picked = dropped || st.entries.filter((e) => names.includes(e.name));
    const base = st.path;
    const at = (e) => (dropped ? e.path : fvJoinLocal(base, e.name));
    const items = [];
    let skippedLinks = 0;
    let skippedBad = 0;
    let unread = [];
    const dirs = [];
    const add = (x) => items.push({ id: ++fvSeq, dir: from === 'local' ? 'upload' : 'download', size: null, status: 'wait', msg: T('대기 중'), hold: !!hold, ...x });
    for (const e of picked) {
      if (e.bad) skippedBad++;
      else if (e.dir && e.link) skippedLinks++;
      else if (e.dir) dirs.push(from === 'local' ? at(e) : fvJoinRemote(base, e.name));
      else if (from === 'local') add({ size: e.size, local: at(e), remote: fvJoinRemote(dest, e.name) });
      else add({ size: e.size, remote: fvJoinRemote(base, e.name), localDir: dest, local: fvJoinLocal(dest, e.name) });
    }
    if (dirs.length) {
      const t = await fvTree(tab, from, dirs);
      if (tabs.get(sid) !== tab || tab.closed) return;
      if (!t.ok) notify(T`폴더를 넣지 못했습니다. ${t.error}`, 'error');
      else {
        const put = (x, extra) => {
          if (from === 'local') add({ ...extra, local: x.path, remote: fvJoinRemote(dest, x.rel) });
          else { const local = fvJoinLocal(dest, x.rel); add({ ...extra, remote: x.path, local, localDir: fvLocalDirname(local) }); }
        };
        for (const d of t.dirs) put(d, { mkdir: true });
        for (const f of t.files) { if (f.kind === 'file') put(f, { size: f.size, tree: true }); else skippedLinks++; }
        skippedBad += t.bad;
        unread = t.unread;
      }
    }
    if (skippedLinks) notify(T`링크나 특수 파일 ${skippedLinks}개는 넣지 않았습니다.`, 'info');
    if (skippedBad) notify(T`이름을 해석하지 못한 항목 ${skippedBad}개는 넣지 않았습니다.`, 'error');
    if (unread.length) notify(T`읽지 못한 폴더 ${unread.length}개의 안은 빠졌습니다: ${unread[0]}${unread.length > 1 ? T(' 등') : ''}`, 'error');
    if (!items.length) return;
    // '남은 파일에도 같은 선택 적용'은 그때 대기열에 있던 파일까지만. 새로 넣으면 다시 묻는다.
    if (!fvPending(q)) q.policy = null;
    q.items = q.items.concat(items);
    q.qtab = 'wait';
    if (sid === activeSid) updateFilesView(tab);
    fvPump(sid);
  }
  // 보내는 중이거나 곧 보낼 것이 있는가(넣기만 한 항목은 빼고)
  function fvPending(q) { return !!(q.current || q.asking || q.items.some((x) => x.status === 'wait' && !x.hold)); }

  // 전송 목록의 탭: 전송이 시작되면 [대기], 끝나면(어떤 이유로든) 결과에 따라 [전송 성공]/[전송 실패]를 보인다.
  // 대기열에 이어서 보낼 파일이 남아 있으면 그것까지 끝난 뒤에 바꾼다(파일마다 탭이 깜빡이지 않게).
  // 이어서 보내는 동안 하나라도 실패·취소되면 [전송 실패]를 보인다.
  function fvBegan(q) { q.qtab = 'wait'; }
  function fvFinished(sid, item) {
    item.at = item.at || Date.now();    // 전송 목록의 '시간' 열: 끝난 시각
    if (item.onEnd) item.onEnd();       // 비교 창이 끝나기를 기다린다
    const q = fvState(sid);
    if (item.status === 'fail' || item.status === 'cancel') q.runFail = true;
    const more = q.current || q.starting || q.asking || q.items.some((x) => x.ext && FV_ACTIVE.includes(x.status))
      || (!q.paused && q.items.some((x) => x.status === 'wait' && !x.hold));
    if (more) return;
    q.qtab = q.runFail ? 'fail' : 'done';
    q.runFail = false;
  }

  // 폴더 안을 끝까지 훑는다(읽기만). {ok, dirs, files, bad, unread} 또는 {ok: false, error}
  async function fvTree(tab, side, dirs, exclude) {   // exclude: 뺄 이름(비교할 때만)
    const q = fvState(tab.sid);
    q.scanning = (q.scanning || 0) + 1;
    fvRefreshQueue(tab.sid);
    let r;
    try { r = await api().user_tree(tab.sid, side, dirs, exclude || ''); } catch (_) { r = null; }
    q.scanning--;
    fvRefreshQueue(tab.sid);
    return r && typeof r === 'object' && 'ok' in r ? r : { ok: false, error: T('폴더 안을 읽지 못했습니다.') };
  }

  // 대기열의 다음 파일을 바로 전송한다(승인 없음). 같은 이름의 파일이 있을 때만 묻는다.
  // 한 번에 하나씩. 제어권과 관계없이 AI 작업 중에도 보내고, 터미널에 키를 쳐도 멈추지 않는다.
  async function fvPump(sid) {
    const tab = tabs.get(sid);
    const si = info(sid);
    if (!si.fv) return;
    const q = si.fv;
    if (!tab || tab.closed) { fvClosed(sid); return; }
    if (q.current || q.paused || q.starting || q.asking) return;
    const item = q.items.find((x) => x.status === 'wait' && !x.hold);
    if (!item) return;
    if (item.mkdir) { await fvStartDir(sid, item); return; }
    await fvStart(sid, item, false);
  }

  // 폴더 단위 전송: 받는 쪽 폴더를 먼저 만든다(이미 있으면 그대로 씀). 못 만들면 그 안의 파일은 보내지 않는다.
  async function fvStartDir(sid, item) {
    const q = info(sid).fv;
    const up = item.dir === 'upload';
    q.starting = true;
    q.current = item;
    item.status = 'prep';
    item.msg = T('폴더 만드는 중…');
    fvBegan(q);
    fvRefreshQueue(sid);
    const path = up ? item.remote : item.local;
    let res;
    try {
      res = await api().user_file_op(sid, up ? 'remote' : 'local', { op: 'mkdir', path, existOk: true });
    } catch (_) { res = null; }
    q.starting = false;
    if (q.current === item) q.current = null;
    if (item.status !== 'prep') return;   // 그사이 연결이 끊겼다
    if (res && res.ok) {
      item.status = 'done';
      item.msg = T('폴더 준비됨');
      const side = up ? 'remote' : 'local';
      if (q[side].path === (up ? fvDirname(path) : item.localDir)) fvLoad(sid, side, q[side].path);
    } else if (res && res.busy) {
      item.status = 'wait';
      item.msg = T('다른 작업이 끝나기를 기다림');
      fvRefreshQueue(sid);
      return;
    } else {
      item.status = 'fail';
      item.msg = (res && res.error) || T('폴더를 만들지 못했습니다.');
      const inside = path + (up ? '/' : '\\');
      for (const x of q.items) {
        if (x.status === 'wait' && x.dir === item.dir && (up ? x.remote : x.local).startsWith(inside)) {
          x.status = 'fail';
          x.at = Date.now();
          x.msg = T('대상 폴더를 만들지 못해 보내지 않음');
        }
      }
    }
    fvFinished(sid, item);
    fvRefreshQueue(sid);
    setTimeout(() => fvPump(sid), 0);
  }

  async function fvStart(sid, item, overwrite) {
    const si = info(sid);
    const q = si.fv;
    q.starting = true;
    q.current = item;           // 결과 이벤트가 응답보다 먼저 올 수 있으므로 미리 표시한다
    item.ref = `fv${item.id}`;
    item.status = 'prep';
    fvBegan(q);
    item.msg = overwrite ? T('덮어쓰기 시작…') : T('시작하는 중…');
    fvRefreshQueue(sid);
    let res;
    try {
      res = item.dir === 'upload' ? await api().user_upload(sid, item.local, item.remote, overwrite, item.ref)
        : await api().user_download(sid, item.remote, item.localDir, overwrite, item.ref);
    } catch (_) {
      res = { ok: false, error: T('전송을 시작하지 못했습니다.') };
    }
    q.starting = false;
    if (res && res.ok) {
      item.pid = Number(res.id);
      if (item.status === 'prep') { item.status = 'running'; item.msg = T('전송 중…'); }
      fvRefreshQueue(sid);
      // 작은 파일은 응답보다 결과 이벤트가 먼저 와서 이미 끝났을 수 있다. 그때 fvPump는 starting 때문에
      // 아무것도 하지 않았으므로, 여기서 다음 파일을 시도하지 않으면 대기열이 멈춘다.
      // 같은 이유로 fvFinished도 전송 목록의 탭을 바꾸지 못했으므로 다시 판단한다.
      if (q.current !== item) {
        fvFinished(sid, item);
        fvRefreshQueue(sid);
        setTimeout(() => fvPump(sid), 0);
      }
      return;
    }
    if (q.current === item) q.current = null;
    if (res && res.conflict) {
      // 같은 이름이 있다: '남은 파일에도 적용'을 골랐으면 그대로, 아니면 묻는다
      if (q.policy === 'overwrite') { fvStart(sid, item, true); return; }
      if (q.policy === 'skip') { fvSkip(sid, item); return; }
      item.status = 'ask';
      item.msg = T('같은 이름의 파일이 있어 어떻게 할지 묻는 중');
      q.asking = { item, conflict: res.conflict };
      fvRefreshQueue(sid);
      fvShowAsk(sid);
      return;
    }
    if (res && res.busy) {
      item.status = 'wait';
      item.msg = T('다른 작업이 끝나기를 기다림');
      fvRefreshQueue(sid);
      return;
    }
    item.status = 'fail';
    item.msg = (res && res.error) || T('전송을 시작하지 못했습니다.');
    fvFinished(sid, item);
    fvRefreshQueue(sid);
    setTimeout(() => fvPump(sid), 0);
  }

  // 고른 파일과 폴더 지우기(Del 키, 메뉴). 확인 창에서 [삭제]를 눌러야 시작한다.
  // 내 PC는 휴지통으로 보내고, 서버는 같은 SSH 연결의 SFTP로 지운다(되돌릴 수 없음).
  // 서버 폴더는 먼저 안을 훑어 확인 창에 보이고, 확인한 그 목록만 지운다.
  let fvDeleting = false;
  async function fvRunDelete(sid, side, paths, dirPaths) {
    const si = info(sid);
    const remote = side === 'remote';
    fvDeleting = true;
    if (remote) { si.deleting = true; updateTabState(sid); if (sid === activeSid) updateStatus(); }
    try {
      return remote ? await api().user_delete_remote(sid, paths, dirPaths) : await api().user_delete_local(sid, paths, dirPaths);
    } catch (_) {
      return { ok: false, error: T('삭제하지 못했습니다.') };
    } finally {
      fvDeleting = false;
      si.deleting = false;
      updateTabState(sid);
      if (sid === activeSid) updateStatus();
    }
  }
  const FV_DELETE_SHOWN = 300;
  async function fvDelete(tab, side) {
    if (fvDeleting) return;
    const sid = tab.sid;
    const q = fvState(sid);
    const st = q[side];
    const remote = side === 'remote';
    if (!remote && !st.path) { notify(T('드라이브는 지울 수 없습니다.'), 'error'); return; }
    const picked = st.entries.filter((x) => st.sel.has(x.name));
    if (!picked.length) return;
    const bad = picked.filter((x) => x.bad).length;
    const dirLinks = remote ? 0 : picked.filter((x) => x.dir && x.link).length;
    const dirs = picked.filter((x) => x.dir && !x.link && !x.bad);
    const files = picked.filter((x) => !x.bad && (remote ? !x.dir || x.link : !x.dir));
    if (!files.length && !dirs.length) {
      notify(dirLinks ? T('내 PC의 폴더 링크는 지울 수 없습니다.') : T('이름을 해석하지 못한 항목은 지울 수 없습니다.'), 'error');
      return;
    }
    const si = info(sid);
    if (remote && tab.closed) { notify(T('연결이 끊겨 서버 파일을 지울 수 없습니다.'), 'error'); return; }
    if (remote && (q.current || q.starting || si.control !== 'USER' || si.busy)) {
      notify(T('전송이나 AI 작업이 끝난 뒤 지울 수 있습니다.'), 'error');
      return;
    }
    const dir = st.path;
    const join = (x) => (remote ? fvJoinRemote(dir, x.name) : fvJoinLocal(dir, x.name));
    let paths = files.map(join);
    let dirPaths = dirs.map(join);
    const shown = paths.concat(dirPaths.map((p) => T`${p} (폴더)`));
    let total = files.reduce((a, x) => a + (x.link ? 0 : Number(x.size) || 0), 0);
    let counts = T`${files.length}개 파일`;
    let links = remote && files.some((x) => x.link);
    let uncounted = '';
    if (dirs.length) {
      fvDeleting = true;
      const t = await fvTree(tab, side, dirPaths);
      fvDeleting = false;
      if (tabs.get(sid) !== tab || sid !== activeSid) return;
      const blocked = !t.ok ? t.error
        : t.unread.length ? T`읽을 수 없는 폴더가 있습니다: ${t.unread[0]}`
        : t.bad ? T`폴더 안에 이름을 해석하지 못한 항목이 ${t.bad}개 있습니다.` : '';
      if (blocked && remote) { notify(T`폴더를 지울 수 없습니다. ${blocked}`, 'error'); return; }
      uncounted = blocked;
      if (t.ok) {
        total += t.files.reduce((a, f) => a + (Number(f.size) || 0), 0);
        counts = T`${files.length + t.files.length}개 파일 · ${t.dirs.length}개 폴더(안에 든 것 포함)`;
        const top = new Set(dirPaths);
        shown.push(...t.dirs.filter((d) => !top.has(d.path)).map((d) => T`${d.path} (폴더)`), ...t.files.map((f) => f.path));
        if (remote) {
          links = links || t.files.some((f) => f.kind === 'link');
          paths = paths.concat(t.files.map((f) => f.path));
          dirPaths = t.dirs.map((d) => d.path);
        }
      } else counts = T`${files.length}개 파일 · ${dirs.length}개 폴더`;
    }
    const n = paths.length + dirPaths.length;
    const body = [];
    body.push({ text: remote ? T`접속: ${tab.label}` : T('위치: 내 PC') });
    body.push({ text: T`${counts} · 합계 ${fmtSize(total)}` });
    if (uncounted) body.push({ text: T`폴더 안을 모두 세지 못했습니다: ${uncounted}`, strong: true });
    if (remote) body.push({ text: T('서버에서 지운 파일은 되돌릴 수 없습니다(백업하지 않음).'), strong: true });
    else body.push({ text: T('Windows 휴지통으로 보냅니다. 휴지통을 쓸 수 없는 위치이면 Windows가 영구 삭제 여부를 따로 묻습니다.') });
    if (dirs.length) body.push({ text: T('폴더는 숨김 파일까지 안에 든 것을 모두 지웁니다.'), strong: true });
    if (dirLinks) body.push({ text: T`폴더 링크 ${dirLinks}개는 지우지 않습니다.`, strong: true });
    if (bad) body.push({ text: T`이름을 해석하지 못한 항목 ${bad}개는 지우지 않습니다.`, strong: true });
    if (links) body.push({ text: T('심볼릭 링크는 링크만 지우고 가리키는 대상은 그대로 둡니다.') });
    body.push(...shown.slice(0, FV_DELETE_SHOWN));
    if (shown.length > FV_DELETE_SHOWN) body.push({ text: T`… 외 ${shown.length - FV_DELETE_SHOWN}개`, strong: true });
    const what = dirs.length ? T('항목', 'n') : T('파일', 'n');
    const ok = await confirmDialog({
      title: remote ? T`서버 ${what} 삭제` : T`내 PC ${what} 삭제`,
      lead: remote ? T`서버에서 다음 ${what} ${n}개를 지울까요?` : T`다음 ${what} ${n}개를 휴지통으로 보낼까요?`,
      body,
      yes: remote ? T`${n}개 삭제` : T`${n}개 휴지통으로`, key: remote ? 'D' : 'R',
      danger: true,
    });
    const list = fvPane(side).querySelector('.fv-list');
    if (!ok) { if (list) list.focus(); return; }
    const res = await fvRunDelete(sid, side, paths, dirPaths);
    if (res && res.ok) {
      let msg = res.text;
      const firstFail = (res.results || []).find((r) => r.status === 'failed');
      if (firstFail) msg += ` · ${firstFail.path}: ${firstFail.message}`;
      notify(msg, res.failed || res.cancelled ? 'error' : 'info');
    } else {
      notify((res && res.error) || T('삭제하지 못했습니다.'), 'error');
    }
    if (st.path === dir) fvLoad(sid, side, dir);
    if (list && sid === activeSid) list.focus();
  }

  function fvSkip(sid, item) {
    item.status = 'cancel';
    item.msg = T('건너뜀 · 같은 이름의 파일이 있어 보내지 않음');
    fvFinished(sid, item);
    fvRefreshQueue(sid);
    setTimeout(() => fvPump(sid), 0);
  }

  // 같은 이름 파일 묻기 창
  function fvShowAsk(sid) {
    const box = $('fv-ask');
    const q = sid && info(sid).fv;
    const a = q && q.asking;
    if (!a || sid !== activeSid || info(sid).view !== 'files') { box.hidden = true; return; }
    const c = a.conflict || {};
    const up = a.item.dir === 'upload';
    const dl = $('fv-ask-detail');
    dl.replaceChildren();
    const rows = [[T('방향'), up ? T('올리기 (내 PC → 서버)') : T('받기 (서버 → 내 PC)')],
      [T('대상'), String(c.target || (up ? a.item.remote : a.item.local))],
      [T('기존 파일'), c.link ? T('심볼릭 링크(덮어쓰기를 골라도 멈추고 알립니다)') : (c.size === null || c.size === undefined ? T('크기 알 수 없음') : fmtSize(c.size))],
      [T('새 파일'), a.item.size === null || a.item.size === undefined ? T('크기 알 수 없음') : fmtSize(a.item.size)],
      [T('덮어쓰면'), up ? T('서버의 기존 파일을 바꿉니다(백업하지 않음). 내려받은 뒤 서버 파일이 바뀌었으면 멈춥니다.') : T('내 PC의 기존 파일을 바꿉니다(백업하지 않음).')]];
    for (const [k, v] of rows) { dl.appendChild(el('dt', null, k)); dl.appendChild(el('dd', null, v)); }
    $('fv-ask-all').checked = false;
    const remaining = q.items.filter((x) => x.status === 'wait').length;
    $('fv-ask-all').parentElement.hidden = remaining === 0;
    fvAskSel = 0;
    fvAskRender();
    box.hidden = false;
    $('fv-ask-opts').focus();
  }
  let fvAskSel = 0;
  function fvAskRender() {
    [...document.querySelectorAll('#fv-ask-opts .ask-opt')].forEach((o, i) => {
      o.classList.toggle('sel', i === fvAskSel);
      o.setAttribute('aria-selected', i === fvAskSel ? 'true' : 'false');
    });
  }
  function fvAnswer(choice) {
    const tab = fvTab() || (activeSid && tabs.get(activeSid));
    if (!tab) return;
    const sid = tab.sid;
    const q = fvState(sid);
    const a = q.asking;
    if (!a) return;
    q.asking = null;
    $('fv-ask').hidden = true;
    if ($('fv-ask-all').checked) q.policy = choice;
    if (choice === 'overwrite') fvStart(sid, a.item, true);
    else fvSkip(sid, a.item);
    const list = fvPane(a.item.dir === 'upload' ? 'local' : 'remote').querySelector('.fv-list');
    if (list) list.focus();
  }
  $('fv-ask-opts').addEventListener('click', (e) => {
    const opt = e.target.closest('.ask-opt');
    if (opt) fvAnswer(opt.dataset.opt);
  });
  $('fv-ask').addEventListener('keydown', (e) => {
    if (e.isComposing || e.target === $('fv-ask-all')) { if (e.key !== 'Escape') return; }
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); fvAnswer('skip'); }
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); fvAskSel = 1 - fvAskSel; fvAskRender(); }
    else if (e.key === '1' || e.key === '2') { e.preventDefault(); fvAnswer(e.key === '1' ? 'overwrite' : 'skip'); }
    else if (e.key === 'Enter') { e.preventDefault(); fvAnswer(fvAskSel === 0 ? 'overwrite' : 'skip'); }
  });

  function fvOnEvent(sid, ev) {
    const si = info(sid);
    const q = si.fv;
    if (!q || !ev.ref) return;
    // 편집 창의 저장은 대기열의 차례를 기다리지 않으므로 지금 보내는 항목(q.current)과 따로 찾는다
    const item = q.current && q.current.ref === ev.ref ? q.current
      : q.items.find((x) => x.ext === 'edit' && x.ref === ev.ref && FV_ACTIVE.includes(x.status));
    if (!item) return;
    const t = (v) => (typeof v === 'string' ? v : '');
    if (ev.kind === 'userTransfer') {
      item.pid = Number(ev.id);
      item.status = 'running';
      item.msg = T('전송 중…');
    } else if (ev.kind === 'transferStep') {
      if (item.status === 'prep') item.status = 'running';
      item.msg = t(ev.text).trim();
    } else if (ev.kind === 'transfer') {
      item.done = Number(ev.done) || 0;
      item.total = ev.total === null || ev.total === undefined ? null : Number(ev.total);
    } else if (ev.kind === 'transferResult') {
      const st = t(ev.status);
      item.status = st === 'done' ? 'done' : st === 'cancelled' ? 'cancel' : 'fail';
      item.msg = t(ev.text);
      if (st === 'cancelled') q.paused = true;       // 사용자가 멈췄으면 대기열도 멈춘다
      if (st === 'needs_sudo' && item.tree) {
        // 폴더째 올리는데 쓸 권한이 없으면 나머지도 /tmp에 쌓이므로 멈추고 알린다
        q.paused = true;
        notify(T('서버 폴더에 쓸 권한이 없어 대기열을 멈췄습니다. 나머지를 보내지 않으려면 [목록 비우기]를 누르세요.'), 'error');
      }
      if (q.current === item) q.current = null;
      fvFinished(sid, item);
      // 받은 쪽 목록을 새로 읽는다
      if (st === 'done' || st === 'needs_sudo') {
        if (item.dir === 'upload' && q.remote.path === fvDirname(item.remote)) fvLoad(sid, 'remote', q.remote.path);
        if (item.dir === 'download' && q.local.path === item.localDir) fvLoad(sid, 'local', q.local.path);
      }
    } else return;
    fvRefreshQueue(sid);
    // 제어권 반환(control) 이벤트가 결과보다 먼저 올 수 있으므로, 끝난 뒤에도 다음 파일을 시도한다
    if (!q.current) setTimeout(() => fvPump(sid), 0);
  }

  // AI가 승인받아 한 전송(upload_file, download_file)과 [분석]으로 붙인 서버 파일 받기도 전송 목록에 보인다.
  // 사용자 대기열과 따로 움직이며(차례를 기다리지 않고 [다시]로 다시 보내지 않음) 진행률과 성공/실패만 보인다.
  function fvTrackAI(sid, ev) {
    const analyze = ev.ref === 'analyze';
    if (ev.ref !== undefined && ev.ref !== null && !analyze) return;   // 사용자 대기열은 fvOnEvent가 맡는다
    const si = info(sid);
    const t = (v) => (typeof v === 'string' ? v : '');
    const id = Number(ev.id);
    if (!analyze && ev.kind === 'proposal') {
      if (ev.direction && ev.origin !== 'user') (si.fvProps = si.fvProps || new Map()).set(id, ev);
      return;
    }
    const q = fvState(sid);
    if (!analyze && ev.kind === 'busy' && !ev.on) {
      // 제어권을 되찾아 작업이 끝나도 승인한 전송은 이어지고, 끝나면 결과 이벤트가 온다
      if (si.fvProps) si.fvProps.clear();
      return;
    }
    if (!analyze && ev.kind === 'decision') {
      const p = si.fvProps && si.fvProps.get(id);
      if (!p) return;
      si.fvProps.delete(id);
      if (ev.decision !== 'approved' && ev.decision !== 'auto_approved') return;
      fvAddExt(sid, 'ai', id, p.direction, p.detail || {});
      return;
    }
    if (analyze && ev.kind === 'userTransfer') {
      fvAddExt(sid, 'analyze', id, 'download', ev.detail || {});
      return;
    }
    const item = q.items.find((x) => x.ext === (analyze ? 'analyze' : 'ai') && x.pid === id && FV_ACTIVE.includes(x.status));
    if (!item) return;
    if (ev.kind === 'transferStep') {
      item.msg = t(ev.text).trim();
    } else if (ev.kind === 'transfer') {
      item.done = Number(ev.done) || 0;
      item.total = ev.total === null || ev.total === undefined ? null : Number(ev.total);
      if ((item.size === null || item.size === undefined) && item.total) item.size = item.total;
    } else if (ev.kind === 'transferResult') {
      const st = t(ev.status);
      item.status = st === 'done' ? 'done' : st === 'cancelled' ? 'cancel' : 'fail';
      item.msg = st === 'needs_sudo' ? T`권한 부족 · ${t(ev.text)}` : t(ev.text);
      fvFinished(sid, item);
      setTimeout(() => fvPump(sid), 0);   // 같은 파일을 보내려고 기다리던 항목이 있을 수 있다
      // 내 PC나 서버의 지금 연 폴더에 받은/올린 파일이 있으면 목록을 새로 읽는다
      if (st === 'done' || st === 'needs_sudo') {
        if (item.dir === 'upload' && q.remote.loaded && q.remote.path === fvDirname(item.remote)) fvLoad(sid, 'remote', q.remote.path);
        if (item.dir === 'download' && q.local.path && q.local.path === fvLocalDirname(item.local)) fvLoad(sid, 'local', q.local.path);
      }
    } else return;
    fvRefreshQueue(sid);
  }
  function fvAddExt(sid, who, pid, dir, d) {
    const q = fvState(sid);
    const up = dir === 'upload';
    const s = (v) => (v === null || v === undefined ? '' : String(v));
    const item = {
      id: ++fvSeq, ext: who, pid, dir, status: 'running', msg: T('전송 시작…'), done: 0, total: null,
      local: s(up ? d.source : d.target), remote: s(up ? d.target : d.source),
      size: typeof d.size === 'number' ? d.size : null,
    };
    q.items.push(item);
    fvBegan(q);
    fvRefreshQueue(sid);
  }

  function fvClosed(sid) {
    const q = info(sid).fv;
    if (!q) return;
    let lost = false;
    for (const x of q.items) {
      if (x.status === 'wait' || FV_ACTIVE.includes(x.status)) { x.status = 'fail'; x.at = Date.now(); x.msg = T('연결이 끊겨 전송하지 못함'); lost = true; if (x.onEnd) x.onEnd(); }
    }
    if (lost) { q.qtab = 'fail'; q.runFail = false; }
    q.current = null;
    q.starting = false;
    q.asking = null;
    if (sid === activeSid) $('fv-ask').hidden = true;
    fvRefreshQueue(sid);
  }

  // 업로드나 다운로드가 진행 중인가
  function fvSending(sid) {
    const si = sinfo.get(sid);
    return !!(si && si.fv && si.fv.items.some((x) => x.status === 'running'));
  }

  function fvRefreshQueue(sid) {
    const tab = tabs.get(sid);
    if (!tab) return;
    updateTabState(sid);
    if (sid !== activeSid) return;
    updateFilesView(tab);
  }

  const FV_QUEUE_SHOWN = 300;   // 폴더째 넣으면 수천 개가 되므로 앞부분만 그린다
  const FV_STATUS = { wait: T('대기'), prep: T('시작'), ask: T('묻는 중'), running: T('전송 중'), done: T('성공'), fail: T('실패'), cancel: T('취소') };
  function fvRenderQueue(tab) {
    const q = fvState(tab.sid);
    const groups = {
      wait: q.items.filter((x) => x.status === 'wait' || FV_ACTIVE.includes(x.status)),
      fail: q.items.filter((x) => x.status === 'fail' || x.status === 'cancel'),
      done: q.items.filter((x) => x.status === 'done'),
    };
    for (const b of document.querySelectorAll('#files-view .fv-qbar [data-q]')) {
      const k = b.dataset.q;
      b.setAttribute('aria-selected', k === q.qtab ? 'true' : 'false');
      b.querySelector('span').textContent = groups[k].length ? `(${groups[k].length})` : '';
    }
    const body = $('fv-queue-list');
    body.replaceChildren();
    const ended = q.qtab !== 'wait';      // '시간'(끝난 시각) 열은 성공/실패에서만 보인다
    $('fv-queue-time').hidden = !ended;
    const rows = groups[q.qtab] || [];
    for (const x of rows.slice(0, FV_QUEUE_SHOWN)) {
      const tr = el('tr', `q-${x.status}`);
      tr.appendChild(el('td', 'path', x.local));
      const dirn = el('td', 'dirn', `${x.dir === 'upload' ? T('→ 올리기') : T('← 받기')}${x.mkdir ? T(' (폴더)') : ''}${x.ext === 'ai' ? ' (AI)' : x.ext === 'analyze' ? T(' (분석)') : x.ext === 'view' ? T(' (보기)') : x.ext === 'compare' ? T(' (비교)') : x.ext === 'edit' ? T(' (편집)') : ''}`);
      if (x.ext) dirn.title = { ai: T('AI가 제안하고 사용자가 승인한 전송'), analyze: T('AI 분석 요청에 붙인 서버 파일을 임시 폴더로 받음'), view: T('[다운받아서 보기]로 앱 안에서 읽음(파일로 저장하지 않음)'),
        compare: x.dir === 'upload' ? T('비교 창에서 고른 줄을 서버 파일에 저장') : T('[비교]로 앱 안에서 읽음(파일로 저장하지 않음)'),
        edit: x.dir === 'upload' ? T('편집 창에서 고친 내용을 서버 파일에 저장') : T('[다운받아서 편집]으로 앱 안에서 읽음(파일로 저장하지 않음)') }[x.ext] || '';
      tr.appendChild(dirn);
      tr.appendChild(el('td', 'path', x.remote));
      tr.appendChild(el('td', 'num', x.size === null || x.size === undefined ? '' : fmtSize(x.size)));
      if (ended) {
        const time = el('td', 'time', x.at ? P.formatDate(new Date(x.at), prefs.dateFormat, true) : '');
        time.title = time.textContent;
        tr.appendChild(time);
      }
      const st = el('td', 'status');
      st.appendChild(el('b', null, FV_STATUS[x.status] || x.status));
      if (x.status === 'running' && x.total) {
        const pct = Math.min(100, Math.floor((x.done / x.total) * 100));
        st.appendChild(el('span', 'pct', ` ${pct}%`));
      }
      st.appendChild(el('span', 'msg', ` ${x.msg || ''}`));
      st.title = x.msg || '';
      tr.appendChild(st);
      const act = el('td', 'act');
      if (x.status === 'wait') {
        const rm = el('button', null, '×');
        rm.type = 'button';
        rm.title = T('대기열에서 빼기');
        rm.addEventListener('click', () => { q.items = q.items.filter((y) => y !== x); updateFilesView(tab); });
        act.appendChild(rm);
      } else if ((x.status === 'fail' || x.status === 'cancel') && !x.ext) {
        const again = el('button', null, T('다시'));
        again.type = 'button';
        again.title = T('대기열에 다시 넣기');
        again.addEventListener('click', () => { x.status = 'wait'; x.msg = T('대기 중'); x.at = null; x.pid = null; x.hold = false; q.paused = false; updateFilesView(tab); fvPump(tab.sid); });
        act.appendChild(again);
      }
      tr.appendChild(act);
      body.appendChild(tr);
    }
    if (rows.length > FV_QUEUE_SHOWN) {
      const tr = el('tr', 'more');
      const td = el('td', null, T`외 ${rows.length - FV_QUEUE_SHOWN}개`);
      td.colSpan = ended ? 7 : 6;
      tr.appendChild(td);
      body.appendChild(tr);
    }
    $('fv-queue-empty').hidden = rows.length > 0;
    $('fv-stop').hidden = tab.closed || !fvSending(tab.sid);
    const held = q.items.filter((x) => x.status === 'wait' && x.hold).length;
    $('fv-pause').textContent = q.paused ? T('대기열 계속') : held && !fvPending(q) ? T('대기열 시작') : T('대기열 멈춤');
    $('fv-qstate').textContent = tab.closed ? T('연결 끊김')
      : q.paused ? T('대기열을 멈췄습니다. [대기열 계속]을 누르면 다음 파일부터 이어서 전송합니다.')
      : q.scanning ? T('폴더 안을 훑는 중…')
      : q.asking ? T('같은 이름의 파일이 있습니다. 위쪽 창에서 덮어쓰기 또는 건너뛰기를 고르세요.')
      : held && !fvPending(q) ? T`${held}개를 넣어 두었습니다. [대기열 시작]을 누르면 전송합니다.` : '';
  }

  // ---- 오른쪽 클릭 메뉴 ----
  // 사용자가 직접 하는 일이라 승인을 묻지 않는다(지울 때만 실수를 막으려고 확인한다). AI는 이 기능을 쓸 수 없다.
  function fvShowMenu(tab, side, x, y) {
    const remote = side === 'remote';
    const st = fvState(tab.sid)[side];
    const picked = st.entries.filter((e) => st.sel.has(e.name));
    const one = picked.length === 1 ? picked[0] : null;
    const some = picked.length > 0;
    const live = remote ? !tab.closed && st.loaded : !!st.path;   // 내 PC의 드라이브 목록에서는 바꿀 수 없다
    const names = picked.map((e) => e.name);
    const path = one && (remote ? fvJoinRemote(st.path, one.name) : fvJoinLocal(st.path, one.name));
    const send = (hold) => fvEnqueue(tab, side, names, null, hold);
    const noSend = !some || tab.closed || !live;
    const noView = !(one && !one.dir && !one.bad) || !live;
    const items = [
      { label: remote ? T('다운로드') : T('업로드'), mn: remote ? 'O' : 'U', disabled: noSend, run: () => send(false) },
      { label: T('대기열에 추가'), mn: 'Q', disabled: noSend, run: () => send(true) },
      { label: T('폴더 들어가기'), mn: 'E', key: 'Enter', disabled: !(one && one.dir) || (remote && !live),
        run: () => { fvActivate(side, fvRows(side, st).findIndex((r) => !r.up && r.name === one.name)); fvFocusList(side); } },
      { label: T('내용 보기'), mn: 'V', disabled: noView, ...(remote ? { sub: [
        { label: T('서버에서 보기 (less)'), mn: 'S', run: () => fvTypeOpen(tab, path, false) },
        { label: T('다운받아서 보기'), mn: 'D', run: () => openFileViewer(tab.sid, side, path) },
      ] } : { run: () => openFileViewer(tab.sid, side, path) }) },
      { label: T('내용 편집'), mn: 'T', disabled: noView, ...(remote ? { sub: [
        { label: T('서버에서 편집 (vi)'), mn: 'S', run: () => fvTypeOpen(tab, path, true) },
        { label: T('다운받아서 편집'), mn: 'D', run: () => feOpen(tab, side, path) },
      ] } : { run: () => feOpen(tab, side, path) }) },
      { label: T('내 PC와 서버 비교…'), mn: 'C', disabled: !fvCanCompare(tab), run: () => cmpStart(tab) },
      { sep: true },
      { label: T('폴더 만들기…'), mn: 'F', disabled: !live, run: () => fvCreate(tab, side, 'mkdir') },
      { label: T('새 파일 만들기…'), mn: 'N', disabled: !live, run: () => fvCreate(tab, side, 'mkfile') },
      { label: T('새로 고침'), mn: 'R', key: 'F5', disabled: remote && tab.closed, run: () => { fvLoad(tab.sid, side, st.path); fvFocusList(side); } },
      { sep: true },
      { label: remote ? T('삭제…') : T('삭제(휴지통)…'), mn: 'D', key: 'Del', danger: true, disabled: !some || !live, run: () => fvDelete(tab, side) },
      { label: T('이름 바꾸기…'), mn: 'M', key: 'F2', disabled: !one || one.bad || !live, run: () => fvRename(tab, side) },
      { label: remote ? T('클립보드로 URL 복사') : T('클립보드로 경로 복사'), mn: 'L', disabled: !some || !live, run: () => fvCopyPaths(tab, side, names) },
    ];
    if (remote) items.push({ label: T('파일 권한…'), mn: 'P', disabled: !some || !live || picked.some((e) => e.bad), run: () => fvChmod(tab) });
    showMenu(x, y, items);
  }

  async function fvFileOp(sid, side, op) {
    let r;
    try { r = await api().user_file_op(sid, side, op); } catch (_) { r = null; }
    return r && typeof r === 'object' ? r : { ok: false, error: T('작업하지 못했습니다.') };
  }
  // 목록을 새로 읽고 name을 골라 둔다(그사이 다른 폴더로 옮겼으면 그대로 둔다)
  async function fvReload(sid, side, dir, name) {
    const tab = tabs.get(sid);
    const st = tab && fvState(sid)[side];
    if (!st || st.path !== dir) return;
    await fvLoad(sid, side, dir);
    if (sid !== activeSid || st.path !== dir) return;
    const i = name ? fvRows(side, st).findIndex((r) => !r.up && r.name === name) : -1;
    if (i >= 0) {
      fvSelect(side, i, null);
      const tr = fvPane(side).querySelector(`.fv-list tr[data-i="${i}"]`);
      if (tr) tr.scrollIntoView({ block: 'nearest' });
    }
    if (!topModal()) fvFocusList(side);
  }

  // 이름 입력 창. 실패하면 이유를 보이고 다시 입력받는다. run(name)은 {ok, error}를 돌려준다.
  let nameResolve = null;
  function closeNamePrompt(value) {
    $('modal-fvname').hidden = true;
    const r = nameResolve;
    nameResolve = null;
    if (r) r(value);
  }
  $('fvname-cancel').addEventListener('click', () => closeNamePrompt(null));
  $('fvname-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const v = $('fvname-value').value;
    if (!v.trim()) { $('fvname-error').textContent = T('이름을 입력하세요.'); return; }
    closeNamePrompt(v);
  });
  async function fvAskName({ title, where, value, yes, key, stem }, run) {
    if (nameResolve) closeNamePrompt(null);
    let error = '';
    for (let first = true; ; first = false) {
      $('fvname-title').textContent = title;
      $('fvname-where').textContent = where;
      setKeyButton($('fvname-ok'), yes, key);
      $('fvname-error').textContent = error;
      const input = $('fvname-value');
      input.value = value;
      $('modal-fvname').hidden = false;
      input.focus();
      const dot = value.lastIndexOf('.');
      if (first && stem && dot > 0) input.setSelectionRange(0, dot); else input.select();
      const name = await new Promise((resolve) => { nameResolve = resolve; });
      if (name === null) return null;
      const r = await run(name);
      if (r.ok) return name;
      error = r.error || T('작업하지 못했습니다.');
      value = name;
    }
  }

  async function fvCreate(tab, side, op) {
    const sid = tab.sid;
    const dir = fvState(sid)[side].path;
    const join = (n) => (side === 'remote' ? fvJoinRemote(dir, n) : fvJoinLocal(dir, n));
    const name = await fvAskName({
      title: op === 'mkdir' ? T('폴더 만들기') : T('새 파일 만들기'), where: `${side === 'remote' ? tab.label : T('내 PC')} ${dir}`, value: '', yes: T('만들기'), key: 'C',
    }, (n) => {
      // 경로를 넣으면 다른 폴더에 만들어지므로 이름 하나만 받는다
      if (n.includes('/') || (side === 'local' && n.includes('\\'))) return { ok: false, error: T('이름에 경로를 쓸 수 없습니다.') };
      return fvFileOp(sid, side, { op, path: join(n) });
    });
    if (name === null) { fvFocusList(side); return; }
    fvReload(sid, side, dir, name);
  }

  async function fvRename(tab, side) {
    const sid = tab.sid;
    const st = fvState(sid)[side];
    if (st.sel.size !== 1 || !st.path || (side === 'remote' && tab.closed)) return;
    const e = st.entries.find((x) => st.sel.has(x.name));
    if (!e || e.bad) return;
    const dir = st.path;
    const path = side === 'remote' ? fvJoinRemote(dir, e.name) : fvJoinLocal(dir, e.name);
    const name = await fvAskName({ title: T('이름 바꾸기'), where: path, value: e.name, yes: T('바꾸기'), key: 'R', stem: !e.dir },
      (n) => (n === e.name ? { ok: true } : fvFileOp(sid, side, { op: 'rename', path, name: n })));
    if (name === null || name === e.name) { fvFocusList(side); return; }
    fvReload(sid, side, dir, name);
  }

  async function fvCopyPaths(tab, side, names) {
    const dir = fvState(tab.sid)[side].path;
    const r = tab.remote || {};
    const lines = names.map((n) => (side === 'remote'
      ? P.sftpUrl(String(r.user || ''), String(r.host || ''), r.port || 22, fvJoinRemote(dir, n)) : fvJoinLocal(dir, n)));
    const ok = await navigator.clipboard.writeText(lines.join('\n')).then(() => true, () => false);
    notify(ok ? T`${lines.length}개를 복사했습니다.` : T('복사하지 못했습니다.'), ok ? 'info' : 'error');
    fvFocusList(side);
  }

  // ---- 서버 파일 권한 ----
  const PERM_WHO = [T('소유자'), T('그룹'), T('다른 사용자')];
  const PERM_WHAT = [T('읽기'), T('쓰기'), T('실행')];
  let permTarget = null;   // {sid, dir, paths}
  PERM_WHO.forEach((who, i) => {
    const tr = el('tr');
    tr.appendChild(el('th', null, who));
    PERM_WHAT.forEach((what, j) => {
      const box = el('input');
      box.type = 'checkbox';
      box.dataset.bit = String(1 << (8 - i * 3 - j));
      box.setAttribute('aria-label', `${who} ${what}`);
      const td = el('td');
      td.appendChild(box);
      tr.appendChild(td);
    });
    $('fvperm-bits').appendChild(tr);
  });
  const permBoxes = () => [...$('fvperm-bits').querySelectorAll('input')];
  function permShowBits(mode) { for (const b of permBoxes()) b.checked = !!(mode & Number(b.dataset.bit)); }
  function permText(mode) { return mode.toString(8).padStart(3, '0'); }
  $('fvperm-bits').addEventListener('change', () => {
    const special = (P.parseMode($('fvperm-value').value.trim()) || 0) & 0o7000;   // setuid 등은 그대로 둔다
    $('fvperm-value').value = permText(permBoxes().reduce((a, b) => a | (b.checked ? Number(b.dataset.bit) : 0), special));
    $('fvperm-error').textContent = '';
  });
  $('fvperm-value').addEventListener('input', () => {
    const m = P.parseMode($('fvperm-value').value.trim());
    if (m !== null) { permShowBits(m); $('fvperm-error').textContent = ''; }
  });
  function fvChmod(tab) {
    const st = fvState(tab.sid).remote;
    const picked = st.entries.filter((e) => st.sel.has(e.name));
    if (!picked.length) return;
    const modes = new Set(picked.map((e) => (Number(e.mode) || 0) & 0o7777));
    const mode = (Number(picked[0].mode) || 0) & 0o7777;
    permTarget = { sid: tab.sid, dir: st.path, paths: picked.map((e) => fvJoinRemote(st.path, e.name)) };
    $('fvperm-what').textContent = `${tab.label}\n${picked.length === 1 ? permTarget.paths[0]
      : T`${st.path} 의 ${picked.length}개 항목${modes.size > 1 ? T('\n지금 권한이 서로 다릅니다. 모두 아래 값으로 바꿉니다.') : ''}`}`;
    $('fvperm-value').value = permText(mode);
    permShowBits(mode);
    $('fvperm-error').textContent = '';
    $('modal-fvperm').hidden = false;
    $('fvperm-value').focus();
    $('fvperm-value').select();
  }
  function closePerm() { permTarget = null; $('modal-fvperm').hidden = true; fvFocusList('remote'); }
  $('fvperm-cancel').addEventListener('click', closePerm);
  $('fvperm-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const t = permTarget;
    const mode = P.parseMode($('fvperm-value').value.trim());
    if (!t) return;
    if (mode === null) { $('fvperm-error').textContent = T('권한은 644나 0755처럼 8진수 3~4자리로 쓰세요.'); return; }
    closePerm();
    const r = await fvFileOp(t.sid, 'remote', { op: 'chmod', paths: t.paths, mode });
    if (!r.ok) notify(r.error, 'error');
    fvReload(t.sid, 'remote', t.dir, t.paths.length === 1 ? t.paths[0].slice(t.paths[0].lastIndexOf('/') + 1) : null);
  });

  // ---- 서버에서 보기(less), 서버에서 편집(vi): 터미널 프롬프트에 명령을 넣어 준다. Enter는 사용자가 누른다 ----
  async function fvTypeOpen(tab, path, edit) {
    let r;
    try { r = await (edit ? api().user_vi(tab.sid, path) : api().user_less(tab.sid, path)); } catch (_) { r = null; }
    if (!r || !r.ok) { notify((r && r.error) || T('터미널에 입력하지 못했습니다.'), 'error'); return; }
    if (tab.sid === activeSid) setView('terminal');
  }

  // ---- 텍스트 보기: 읽기 전용. 저장하거나 다른 프로그램으로 열지 않고 AI에도 보내지 않는다 ----
  // 텍스트 파일의 앞부분을 읽는다(파일로 저장하지 않음)
  async function fvReadView(sid, side, path) {
    let r;
    try { r = await api().user_view(sid, side, path); } catch (_) { r = null; }
    // 서버 파일을 받아 보는 것도 다운로드이므로 파일 탭 전송 목록의 성공/실패에 남긴다(감사 기록은 코어가 남김)
    if (side === 'remote') {
      const ok = !!(r && r.ok);
      const q = fvState(sid);
      q.items.push({
        id: ++fvSeq, ext: 'view', dir: 'download', status: ok ? 'done' : 'fail', done: 0, total: null,
        local: T('(앱 안에서 보기 · 저장하지 않음)'), remote: String(path),
        size: ok && typeof r.size === 'number' ? r.size : null,
        msg: ok ? (r.truncated ? T('보기용으로 읽음 · 파일이 커서 앞부분만') : T('보기용으로 읽음')) : ((r && r.error) || T('파일을 읽지 못했습니다.')),
      });
      fvFinished(sid, q.items[q.items.length - 1]);
      fvRefreshQueue(sid);
    }
    return r;
  }
  async function openFileViewer(sid, side, path) {
    const r = await fvReadView(sid, side, path);
    if (!r || !r.ok) { notify((r && r.error) || T('파일을 읽지 못했습니다.'), 'error'); return; }
    viewer = null;
    $('viewer-title').textContent = side === 'remote' ? T('서버 파일 보기 (읽기 전용)') : T('내 PC 파일 보기 (읽기 전용)');
    $('viewer-nav').hidden = true;
    $('viewer-path').textContent = r.path;
    $('viewer-enc').textContent = `· ${fmtSize(r.size)}`;
    $('viewer-error').textContent = r.truncated ? T('파일이 커서 앞부분만 보입니다.') : r.rows.length ? '' : T('빈 파일입니다.');
    dropCode();
    $('viewer-body').replaceChildren();
    $('viewer-body').hidden = true;
    $('viewer-code').hidden = false;
    $('viewer-find').hidden = false;
    $('modal-viewer').hidden = false;
    // 모르는 형식이나 아주 긴 줄이 있는 파일은 색 없이 보이고, 고를 수 없게 한다.
    const long = NT_EDITOR.tooLong(r.rows);
    const kind = long ? '' : NT_EDITOR.kindOf(r.path, r.rows);
    $('viewer-color-label').hidden = false;
    $('viewer-color').checked = !!prefs.viewColor;
    $('viewer-color').disabled = !kind;
    $('viewer-color-label').title = kind ? '' : long ? T('한 줄이 너무 길어 색을 입히지 않습니다.') : T('색을 입힐 수 있는 형식이 아닙니다.');
    codeView = { kind, view: NT_EDITOR.create($('viewer-code'), {
      rows: r.rows, kind: prefs.viewColor ? kind : '', wrap: !!prefs.viewWrap, label: r.path,
    }) };
    codeView.view.focus();
  }

  // ---- 편집: 텍스트 파일 하나를 앱 안에서 고친다. AI에 보내지 않고 AI 작업과 함께 할 수 있다 ----
  // 내 PC 파일은 바로 저장하고, 서버 파일은 SFTP로 저장하며 전송 목록에 (편집)으로 남긴다. 연 뒤에 다른 곳에서 바뀐 파일은
  // 코어가 덮어쓰지 않는다. 저장하지 못하면 고친 내용을 창에 그대로 둔다. 한 번에 한 파일만 연다.
  let fe = null;          // {tab, side, path, enc, sha, size, kind, view, saving, dirty}
  let feOpening = false;
  const FE_ENC = { 'utf-8': 'UTF-8', 'utf-8-bom': 'UTF-8 BOM', 'euc-kr': 'EUC-KR' };
  async function feRead(tab, side, path) {
    let r;
    try { r = await api().user_edit_open(tab.sid, side, path); } catch (_) { r = null; }
    r = r && typeof r === 'object' ? r : { ok: false, error: T('파일을 읽지 못했습니다.') };
    if (r.read && tabs.has(tab.sid)) {   // 서버 파일의 내용을 받았으면 전송 목록에도 남긴다(감사 기록은 코어가 남김)
      const q = fvState(tab.sid);
      const item = { id: ++fvSeq, ext: 'edit', dir: 'download', status: r.ok ? 'done' : 'fail', done: 0, total: null,
        local: T('(편집용으로 읽음 · 저장하지 않음)'), remote: path, size: r.ok ? r.size : null, msg: r.ok ? T('편집용으로 읽음') : r.error };
      q.items.push(item);
      fvFinished(tab.sid, item);
      fvRefreshQueue(tab.sid);
    }
    return r;
  }
  async function feOpen(tab, side, path) {
    if (fe || feOpening) return;
    feOpening = true;
    const r = await feRead(tab, side, path);
    feOpening = false;
    if (!r.ok) { notify(r.error, 'error'); return; }
    fe = { tab, side, path, saving: false, dirty: false };
    $('modal-fvedit').hidden = false;
    feShow(r);
  }
  // 읽은 내용으로 편집기를 새로 만든다
  function feShow(r) {
    if (fe.view) fe.view.destroy();
    const rows = r.text.split('\n');
    const long = NT_EDITOR.tooLong(rows);
    const format = NT_EDITOR.kindOf(fe.path, rows);
    Object.assign(fe, { enc: r.enc, sha: r.sha, size: r.size, kind: long ? '' : format });
    $('fe-code').replaceChildren();
    fe.view = NT_EDITOR.edit($('fe-code'), {
      text: r.text, kind: prefs.viewColor ? fe.kind : '', format, wrap: !!prefs.viewWrap, label: fe.path, onChange: feMark,
    });
    $('fe-path').textContent = fe.path;
    $('fe-wrap').checked = !!prefs.viewWrap;
    $('fe-color').checked = !!prefs.viewColor;
    $('fe-color').disabled = !fe.kind;
    $('fe-color').parentElement.title = fe.kind ? '' : long ? T('한 줄이 너무 길어 색을 입히지 않습니다.') : T('색을 입힐 수 있는 형식이 아닙니다.');
    $('fe-error').textContent = '';
    $('fe-status').textContent = '';
    feMark();
    feLook();
  }
  // 저장하지 않은 내용이 있는지 표시하고, 앱을 끝낼 때 물을 수 있게 코어에도 알린다
  function feMark() {
    const dirty = fe.view.dirty();
    if (dirty !== fe.dirty) { fe.dirty = dirty; api().edit_unsaved(dirty); }
    const title = fe.side === 'remote' ? T`서버 파일 편집 — ${fe.tab.name}` : T('내 PC 파일 편집');
    const text = dirty ? T`● ${title} (저장하지 않음)` : title;
    if ($('fe-title').textContent !== text) $('fe-title').textContent = text;
    $('fe-save').disabled = !dirty || fe.saving;
  }
  // 파일 정보와 연결 상태. 연결이 끊겨도 고친 내용은 남고, 이 창에서 다시 접속해 저장할 수 있다
  function feLook() {
    if (!fe) return;
    const eol = fe.view.eol === 'mixed' ? T('줄바꿈 섞임(고치지 않은 줄은 그대로 둠)') : fe.view.eol;
    $('fe-info').textContent = `· ${FE_ENC[fe.enc] || fe.enc} · ${eol} · ${fmtSize(fe.size)}`;
    const lost = fe.side === 'remote' && fe.tab.closed;
    if (lost && !fe.lost) $('fe-error').textContent = T('연결이 끊겼습니다. 고친 내용은 그대로 있습니다. [다시 접속]한 뒤 저장하세요.');
    if (!lost && fe.lost) $('fe-error').textContent = '';
    fe.lost = lost;
    $('fe-reconnect').hidden = !lost;
    if (!topModal() || topModal() === $('modal-fvedit')) fe.view.focus();
  }

  async function feSave() {
    const f = fe;
    if (!f || f.saving || !f.view.dirty()) return;
    const { sid } = f.tab;
    const remote = f.side === 'remote';
    if (remote && f.tab.closed) { $('fe-error').textContent = T('연결이 끊겨 저장할 수 없습니다. [다시 접속]한 뒤 저장하세요.'); return; }
    const snap = f.view.snapshot();
    f.saving = true;
    $('fe-error').textContent = '';
    $('fe-status').textContent = T('저장하는 중…');
    feMark();
    let item = null;
    if (remote) {
      const q = fvState(sid);
      item = { id: ++fvSeq, ext: 'edit', dir: 'upload', status: 'prep', msg: T('시작하는 중…'), done: 0, total: null,
        local: T('(편집 창에서 고친 내용)'), remote: f.path, size: null };
      item.ref = `fv${item.id}`;
      q.items.push(item);
      fvBegan(q);
      fvRefreshQueue(sid);
    }
    let r;
    try { r = await api().user_edit_save(sid, { side: f.side, path: f.path, sha: f.sha, enc: f.enc }, snap.text, item && item.ref); } catch (_) { r = null; }
    f.saving = false;
    const ok = !!(r && r.ok);
    const why = ok ? r.note || '' : (r && r.error) || T('저장하지 못했습니다.');
    if (item && tabs.has(sid)) {
      if (ok) item.size = r.size;
      if (FV_ACTIVE.includes(item.status)) {   // 결과 이벤트가 오지 않았으면(시작하지 못함) 여기서 끝낸다
        item.status = ok ? 'done' : 'fail';
        item.msg = why || T('저장했습니다.');
        fvFinished(sid, item);
      }
      fvRefreshQueue(sid);
    }
    if (ok && !remote && tabs.has(sid)) {
      const cut = f.path.lastIndexOf('\\') + 1;
      const dir = fvState(sid).local.path;
      if (dir && fvJoinLocal(dir, f.path.slice(cut)) === f.path) fvReload(sid, 'local', dir, f.path.slice(cut));
    }
    if (fe !== f) {   // 저장하는 동안 창을 닫았다
      notify(ok ? why || T`저장했습니다: ${f.path}` : `${f.path}: ${why}`, !ok ? 'error' : why ? 'warn' : 'info');
      return;
    }
    if (ok) {
      f.sha = r.sha;
      f.size = r.size;
      f.view.saved(snap);
    }
    $('fe-error').textContent = why;
    $('fe-status').textContent = ok ? T`${nowText()} 저장했습니다.` : '';
    feMark();
    feLook();
  }

  // 고친 내용을 버려도 되는지. 바뀐 것이 없으면 묻지 않는다
  async function feLeave() {
    const f = fe;
    if (!f.view.dirty()) return true;
    const ok = await confirmDialog({ title: T('저장하지 않은 내용이 있습니다'), lead: f.path,
      body: [f.saving ? T('저장하는 중입니다. 지금 닫으면 저장 결과는 알림과 전송 목록에서 확인하세요. 그 뒤에 고친 내용은 사라집니다.') : T('고친 내용을 버릴까요?')],
      yes: f.saving ? T('닫기') : T('버리기'), key: f.saving ? 'C' : 'D', danger: true });
    if (!ok && fe === f) f.view.focus();
    return ok && fe === f;
  }
  async function feClose() {
    if (!fe) return true;
    if (!(await feLeave())) return false;
    fe.view.destroy();
    if (fe.dirty) api().edit_unsaved(false);
    fe = null;
    $('fe-code').replaceChildren();
    $('modal-fvedit').hidden = true;
    return true;
  }
  async function feReload() {
    if (!fe || fe.saving || !(await feLeave())) return;
    const f = fe;
    const r = await feRead(f.tab, f.side, f.path);
    if (fe !== f || f.saving) return;
    if (!r.ok) { $('fe-error').textContent = r.error; return; }
    feShow(r);
    $('fe-status').textContent = T('다시 읽었습니다.');
  }
  function feMenu(x, y) {
    const v = fe.view;
    const box = $('fe-code').querySelector('.cm-content');
    const run = (cmd) => () => { v.focus(); document.execCommand(cmd); };
    showMenu(x, y, [
      { label: T('실행 취소'), key: 'Ctrl+Z', mn: 'U', disabled: !v.canUndo(), run: v.undo },
      { label: T('다시 실행'), key: 'Ctrl+Y', mn: 'R', disabled: !v.canRedo(), run: v.redo },
      { sep: true },
      { label: T('잘라내기'), key: 'Ctrl+X', mn: 'T', disabled: !v.picked(), run: run('cut') },
      { label: T('복사'), key: 'Ctrl+C', mn: 'C', disabled: !v.picked(), run: run('copy') },
      { label: T('붙여넣기'), key: 'Ctrl+V', mn: 'P', run: () => pasteInto(box) },
      { sep: true },
      { label: T('모두 선택'), key: 'Ctrl+A', mn: 'A', run: v.selectAll },
    ]);
  }
  $('fe-save').addEventListener('click', feSave);
  $('fe-close').addEventListener('click', feClose);
  $('fe-reload').addEventListener('click', feReload);
  $('fe-reconnect').addEventListener('click', () => { if (fe) reconnectTab(fe.tab); });
  $('fe-find').addEventListener('click', () => { if (fe) fe.view.find(); });
  $('fe-wrap').addEventListener('change', () => { setPref('viewWrap', $('fe-wrap').checked ? 1 : 0); fe.view.setWrap(!!prefs.viewWrap); });
  $('fe-color').addEventListener('change', () => { setPref('viewColor', $('fe-color').checked ? 1 : 0); fe.view.setKind(prefs.viewColor ? fe.kind : ''); });
  // 편집기가 처리한 키(찾기 칸을 닫는 Esc 등)로 창까지 닫지 않는다
  $('fe-code').addEventListener('keydown', (e) => { if (e.defaultPrevented) e.stopPropagation(); });
  // 한글 입력 상태에서도 되도록 자판의 자리(code)로 본다
  $('modal-fvedit').addEventListener('keydown', (e) => {
    if (!fe || !e.ctrlKey || e.altKey || e.shiftKey) return;
    if (e.code === 'KeyS') { e.preventDefault(); if (!e.repeat) feSave(); }
    else if (e.code === 'KeyF') { e.preventDefault(); fe.view.find(); }
  }, true);

  // ---- 비교: 내 PC(왼쪽, 기준)와 서버(오른쪽)의 파일·폴더를 비교하고, 고른 줄만 서버 파일에 저장한다 ----
  // 저절로 합치지 않는다. →나 ⇒는 표시만 하고, [저장]을 눌러야 SFTP로 서버에 기록한다(내 PC 파일은 바꾸지 않는다).
  // 새 윈도우(compare.html)에 그린다. 그 창에는 스크립트도 코어를 부를 권한도 없고, 모든 동작은 여기서 한다.
  // 한쪽에만 있는 파일은 버튼을 눌렀을 때만 올리거나 받거나(덮어쓰지 않음) 확인받고 지운다.
  // 사용자가 직접 하는 일이라 승인을 묻지 않으며, 내용을 AI에 보내지 않는다. 계산은 compare.js가 한다.
  const CMP = NT_COMPARE;
  const CMP_BATCH = 20;                       // 이만큼씩 나눠 비교해 언제든 멈출 수 있게 한다
  const CMP_BATCH_BYTES = 4 * 1024 * 1024;
  const CMP_FILES_SHOWN = 2000;
  const CMP_CHUNK = 100;                      // 줄은 이만큼씩 묶어 보이는 곳만 그린다
  const CMP_ROW_PX = 20;
  const CMP_STATUS = { wait: T('대기'), same: T('같음'), format: T('같음 (형식만 다름)'), ignored: T('같음 (무시한 차이만 있음)'), quick: T('같음 (크기·시각만 확인)'),
    diff: T('다름'), local: T('내 PC에만 있음'), remote: T('서버에만 있음'), error: T('비교 못 함'), skip: T('확인 안 함'), gone: T('삭제함') };
  // {sid, picks, rows, cur, running, stop, saving, note, dirs, opts, closed}
  // row: {name, local, remote, size, ls, rs, lt, rt(양쪽 크기와 수정 시각), dir, status, msg, info, doc, view, sync}
  let cmp = null;
  let cmpWin = null;
  let cv = null;    // 그려 둔 줄 {doc, key, rev, vis, pos, chunks}
  const openWindow = window.open.bind(window);   // 아래에서 window.open을 막기 전의 것. Rust는 compare.html만 허용한다
  const w$ = (id) => cmpWin.document.getElementById(id);
  const cmpDirty = (row) => (row && row.doc ? row.doc.applied.size : 0);
  const cmpAllDirty = (c) => c.rows.reduce((a, r) => a + (c.saving === 'save' && r === c.rows[c.cur] ? 0 : cmpDirty(r)), 0);

  function fvComparePicks(tab) {
    const pick = (side) => {
      const st = fvState(tab.sid)[side];
      return st.entries.filter((e) => fvForAI(e) && st.sel.has(e.name)).map((e) => ({
        name: e.name, dir: !!e.dir, size: Number(e.size) || 0, mtime: e.mtime || null,
        path: side === 'local' ? fvJoinLocal(st.path, e.name) : fvJoinRemote(st.path, e.name),
      }));
    };
    return fvState(tab.sid).local.path ? [pick('local'), pick('remote')] : [[], []];
  }
  function fvCanCompare(tab) { return !tab.closed && fvComparePicks(tab).every((x) => x.length); }

  // 하나씩 골랐으면 이름이 달라도 그 둘을, 여러 개면 이름이 같은 것끼리 비교한다.
  async function cmpStart(tab) {
    if (!fvCanCompare(tab)) return;
    const [a, b] = fvComparePicks(tab);
    const one = a.length === 1 && b.length === 1;
    if (one && a[0].dir !== b[0].dir) { notify(T('파일은 파일끼리, 폴더는 폴더끼리 비교할 수 있습니다.'), 'warn'); return; }
    if (!(await cmpReady())) return;
    if (!tabs.has(tab.sid)) return;
    const st = fvState(tab.sid);
    const picks = { a, b, one, base: { local: st.local.path, remote: st.remote.path } };
    const where = (list, side) => (list.length === 1 ? list[0].path : T`${st[side].path} 의 ${list.length}개`);
    w$('cmp-where').textContent = `${T('내 PC')}: ${where(a, 'local')}  ↔  ${tab.label}: ${where(b, 'remote')}`;
    cmpWin.document.title = `${T('비교')}: ${a.length === 1 ? a[0].name : T`${a.length}개`} — ${tab.label}`;
    w$('cmp-show').value = prefs.cmpAllFiles ? 'all' : 'changed';
    w$('cmp-name').value = '';
    w$('cmp-main').classList.toggle('single', one && !a[0].dir);
    cmpSay('');
    compareWindow('show');
    w$('cmp-list').focus();
    await cmpScan(tab, picks, null);
  }
  const cmpOpts = () => ({ ws: prefs.cmpWs, case: !!prefs.cmpCase, blank: !!prefs.cmpBlank, skip: prefs.cmpSkip });

  // 고른 것을 훑어 목록을 만들고 비교한다. old: 다시 비교할 때의 예전 비교(보던 파일과 접은 폴더를 이어 받음)
  async function cmpScan(tab, picks, old) {
    const { a, b, one, base } = picks;
    const c = { sid: tab.sid, picks, rows: [], cur: -1, running: true, stop: false, saving: false, note: '', scanning: true,
      opts: cmpOpts(), closed: old ? old.closed : new Set(),
      dirs: { local: new Map(one ? [] : [['', base.local]]), remote: new Map(one ? [] : [['', base.remote]]) } };
    const last = old && old.rows[old.cur] ? old.rows[old.cur].name : null;
    cmp = c;
    cmpRender();
    // 목록에서 직접 고른 파일은 다시 비교할 때 크기와 시각이 예전 것이므로 빠른 비교에 쓰지 않는다
    const direct = (x) => x && (old ? { path: x.path, stale: true } : x);
    const add = (name, l, r, extra) => c.rows.push({ name, local: l && l.path, remote: r && r.path, size: Math.max((l && l.size) || 0, (r && r.size) || 0),
      ls: l && !l.dir ? l.size : null, rs: r && !r.dir ? r.size : null, lt: l ? l.mtime : null, rt: r ? r.mtime : null, stale: !!((l && l.stale) || (r && r.stale)),
      status: l && r ? 'wait' : l ? 'local' : 'remote', msg: '', doc: null, ...extra });
    const pairs = one ? [[a[0], b[0]]] : a.map((x) => [x, b.find((y) => y.name === x.name && y.dir === x.dir)]);
    if (!one) for (const y of b) if (!a.some((x) => x.name === y.name && x.dir === y.dir)) pairs.push([undefined, y]);
    const none = { ok: true, dirs: [], files: [], unread: [], bad: 0, excluded: 0 };
    let [skipped, excluded] = [0, 0];
    for (const [l, r] of pairs) {
      const { name, dir } = l || r;
      if (!dir) { add(name, direct(l), direct(r)); continue; }
      const [lt, rt] = await Promise.all([l ? fvTree(tab, 'local', [l.path], prefs.cmpExclude) : none, r ? fvTree(tab, 'remote', [r.path], prefs.cmpExclude) : none]);
      if (cmp !== c) return;
      const bad = [lt, rt].find((t) => !t.ok);
      if (bad) { add(`${name}/`, l, r, { dir: true, status: 'error', msg: bad.error }); continue; }
      const full = (k) => (one ? k : k ? `${name}/${k}` : name);
      for (const [side, t] of [['local', lt], ['remote', rt]]) for (const d of t.dirs) c.dirs[side].set(full(CMP.key(d.rel)), d.path);
      const t = CMP.pairTrees(lt, rt);
      skipped += t.skipped;
      excluded += lt.excluded + rt.excluded;
      for (const x of t.rows) add(full(x.name), x.l, x.r, x.blocked ? { status: 'error', msg: T('한쪽이 링크이거나 읽지 못한 폴더 안이라 비교하지 못했습니다.') } : {});
      if (!t.rows.length && !(l && r)) add(`${name}/`, l, r, { dir: true });
    }
    c.note = [skipped && T`링크·특수 파일이나 이름을 다룰 수 없는 항목 ${skipped}개는 비교하지 않았습니다.`,
      excluded && T`제외 규칙으로 ${excluded}개를 뺐습니다.`].filter(Boolean).join(' ');
    c.scanning = false;
    await cmpRun(c);
    if (cmp !== c || c.cur >= 0) return;
    const same = last === null ? -1 : c.rows.findIndex((r) => r.name === last);
    const first = c.rows.findIndex((r) => r.status === 'diff');
    if (same >= 0 || first >= 0 || c.rows.length === 1) cmpShow(same >= 0 ? same : Math.max(first, 0));
  }

  async function cmpRun(c) {
    c.running = true;
    if (prefs.cmpQuick) for (const r of c.rows) if (r.status === 'wait') r.status = CMP.quick(r) || 'wait';
    const todo = c.rows.filter((r) => r.status === 'wait');
    const items = [];
    for (let i = 0; i < todo.length && cmp === c && !c.stop;) {
      cmpRender();
      const part = [];
      for (let bytes = 0; i < todo.length && part.length < CMP_BATCH && (!part.length || bytes + todo[i].size <= CMP_BATCH_BYTES); i++) {
        part.push(todo[i]);
        bytes += todo[i].size;
      }
      let r;
      try { r = await api().user_compare(c.sid, part.map((x) => [x.local, x.remote]), c.opts); } catch (_) { r = null; }
      part.forEach((row, k) => {
        const x = r && r.ok ? r.results[k] : { status: 'error', error: (r && r.error) || T('비교하지 못했습니다.') };
        row.status = x.status;
        row.msg = x.error || '';
        if (x.status !== 'error') { row.ls = x.localSize; row.rs = x.size; }
        if (x.read) items.push(cmpItem(row.remote, x.status !== 'error', x.size, x.error));
      });
      if (!r || !r.ok) { c.stop = true; if (cmp === c) cmpSay((r && r.error) || T('비교하지 못했습니다.')); }
    }
    cmpRecord(c.sid, items);
    for (const row of todo) if (row.status === 'wait') { row.status = 'skip'; row.msg = T('비교를 멈춰 확인하지 않았습니다.'); }
    c.running = false;
    if (cmp === c) cmpRender();
  }

  // 폴더를 다시 훑고 모두 다시 비교한다
  async function cmpAgain() {
    const c = cmp;
    if (!c || c.saving || c.scanning) return;
    const n = cmpAllDirty(c);
    if (n && !(await cmpAskDrop(n))) return;
    if (cmp !== c || c.saving) return;
    const tab = tabs.get(c.sid);
    if (!tab || tab.closed) { cmpSay(T('연결이 끊겨 진행할 수 없습니다. 다시 접속해 비교하세요.')); return; }
    c.stop = true;
    cmpSay('');
    await cmpScan(tab, c.picks, c);
  }
  // [비교 옵션]의 무시 규칙과 폴더 규칙을 확인해 저장하고 다시 비교한다
  async function cmpApplyOpts() {
    const c = cmp;
    if (!c || c.saving || c.scanning) return;
    const say = (text) => { w$('cmpo-error').textContent = text; };
    const next = { cmpWs: Number(w$('cmpo-ws').value), cmpCase: w$('cmpo-case').checked ? 1 : 0, cmpBlank: w$('cmpo-blank').checked ? 1 : 0,
      cmpSkip: w$('cmpo-skip').value.trim(), cmpExclude: w$('cmpo-exclude').value.trim(), cmpQuick: w$('cmpo-quick').checked ? 1 : 0 };
    say('');
    let r;
    try { r = await api().user_compare(c.sid, [], { skip: next.cmpSkip }); } catch (_) { r = null; }
    if (!r || !r.ok) { say((r && r.error) || T('비교 옵션을 확인하지 못했습니다.')); return; }
    const n = cmpAllDirty(c);
    if (n && !(await cmpAskDrop(n))) return;
    if (cmp !== c || c.saving) return;
    const rescan = next.cmpExclude !== prefs.cmpExclude || next.cmpQuick !== prefs.cmpQuick || c.running;
    for (const [k, v] of Object.entries(next)) if (prefs[k] !== v) setPref(k, v);
    for (const row of c.rows) row.doc = null;
    if (rescan) { await cmpAgain(); return; }
    // 무시 규칙은 다르거나 무시한 차이만 있던 파일의 결과만 바꾼다
    c.opts = cmpOpts();
    c.stop = false;
    for (const row of c.rows) if (row.local && row.remote && !row.dir && ['diff', 'ignored', 'skip'].includes(row.status)) { row.status = 'wait'; row.msg = ''; }
    await cmpRun(c);
    if (cmp === c && c.cur >= 0) cmpShow(c.cur);
  }

  // 서버 파일 내용을 받은 것이므로 전송 목록의 성공/실패에 남긴다(감사 기록은 코어가 남김)
  function cmpItem(remote, ok, size, msg) {
    return { id: ++fvSeq, ext: 'compare', dir: 'download', status: ok ? 'done' : 'fail', at: Date.now(), done: 0, total: null, local: T('(비교용으로 읽음 · 저장하지 않음)'),
      remote, size: ok && typeof size === 'number' ? size : null, msg: ok ? T('비교용으로 읽음') : msg || T('파일을 읽지 못했습니다.') };
  }
  function cmpRecord(sid, items) {
    if (!items.length || !tabs.has(sid)) return;
    const q = fvState(sid);
    q.items = q.items.concat(items);
    fvFinished(sid, items.find((x) => x.status === 'fail') || items[0]);
    fvRefreshQueue(sid);
  }

  const cmpItems = (c) => CMP.listItems(c.rows, { show: w$('cmp-show').value, text: w$('cmp-name').value, sort: prefs.cmpSort, tree: !!prefs.cmpTree, closed: c.closed });
  const cmpListed = (c) => cmpItems(c).filter((x) => !x.dir).map((x) => x.i);
  // 켜 둔 무시 규칙. 차이가 숨겨질 수 있으므로 늘 글자로 보인다
  function cmpRuleText(o) {
    const on = [o.ws === 1 && T('공백 개수'), o.ws === 2 && T('모든 공백'), o.case && T('대소문자'), o.blank && T('빈 줄'), o.skip && `/${o.skip}/`].filter(Boolean);
    return on.length ? T`무시하는 차이: ${on.join(', ')}` : '';
  }
  function cmpRender() {
    const c = cmp;
    if (!c) return;
    const n = (s) => c.rows.filter((r) => r.status === s).length;
    const parts = [T`다름 ${n('diff')}`, T`같음 ${n('same')}`];
    for (const [s, text] of [['format', T('형식만 다름')], ['ignored', T('무시한 차이만')], ['quick', T('크기·시각 같음')], ['local', T('내 PC에만')], ['remote', T('서버에만')], ['error', T('비교 못 함')], ['skip', T('확인 안 함')]]) {
      if (n(s)) parts.push(`${text} ${n(s)}`);
    }
    w$('cmp-count').textContent = c.scanning ? T('폴더 안을 훑는 중…')
      : `${c.running ? T`비교 중 ${c.rows.length - n('wait')} / ${c.rows.length} · ` : ''}${parts.join(' · ')}`;
    w$('cmp-stop').hidden = !c.running || c.scanning;
    w$('cmp-again').disabled = w$('cmpo-apply').disabled = !!(c.scanning || c.saving);
    w$('cmp-note').textContent = c.note;
    w$('cmp-rules').textContent = [cmpRuleText(c.opts), prefs.cmpQuick ? T('빠른 비교') : ''].filter(Boolean).join(' · ');
    const list = w$('cmp-list');
    const top = list.scrollTop;
    const shown = cmpItems(c);
    const files = shown.filter((x) => !x.dir).length;
    const meta = (cls, name, size, time) => {
      const m = el('span', `m ${cls}`);
      if (typeof size === 'number') m.append(el('span', 'who', name), el('span', null, fmtSize(size)), el('span', null, fvTime(time)));
      return m;
    };
    const nodes = shown.slice(0, CMP_FILES_SHOWN).map((x) => {
      const pad = `${8 + x.depth * 14}px`;
      if (x.dir) {
        const li = el('li', 'folder');
        const b = el('button', null, `${x.closed ? '▸' : '▾'} ${x.name}/ (${x.count})`);
        b.type = 'button';
        b.dataset.dir = x.dir;
        b.title = x.dir;
        b.setAttribute('aria-expanded', String(!x.closed));
        li.style.paddingLeft = pad;
        li.setAttribute('role', 'presentation');
        li.append(b);
        return li;
      }
      const { i } = x;
      const r = c.rows[i];
      const li = el('li', `st-${r.status}${i === c.cur ? ' sel' : ''}`);
      li.dataset.i = String(i);
      li.style.paddingLeft = pad;
      li.setAttribute('role', 'option');
      li.setAttribute('aria-selected', String(i === c.cur));
      li.title = r.msg ? `${r.name}\n${r.msg}` : r.name;
      const late = r.status === 'diff' ? { local: T(' · 내 PC가 최신'), remote: T(' · 서버가 최신') }[CMP.newer(r)] || '' : '';
      const s = el('span', 's', CMP_STATUS[r.status] + late + (cmpDirty(r) ? T` · 저장 안 됨 ${cmpDirty(r)}` : ''));
      if (late) s.title = T('수정 시각으로 본 것입니다. 두 컴퓨터의 시계가 다르면 맞지 않을 수 있습니다.');
      li.append(el('span', 'n', prefs.cmpTree ? r.name.split('/').pop() || r.name : r.name), s,
        meta('l', T('내 PC'), r.ls, r.lt), meta('r', T('서버'), r.rs, r.rt), ...cmpActs(c, r, true));
      return li;
    });
    if (shown.length > CMP_FILES_SHOWN) nodes.push(el('li', 'more', T`외 ${shown.length - CMP_FILES_SHOWN}개 (목록에서 ↓ 키로 이동)`));
    if (!files && !c.running) {
      nodes.push(el('li', 'more', !c.rows.length ? T('비교할 파일이 없습니다.')
        : w$('cmp-name').value.trim() || w$('cmp-show').value !== 'changed' ? T('조건에 맞는 파일이 없습니다.') : T('다른 파일이 없습니다.')));
    }
    list.replaceChildren(...nodes);
    list.scrollTop = top;
    cmpRenderFile(true);
  }

  async function cmpShow(i) {
    const c = cmp;
    if (!c || !c.rows[i]) return;
    c.cur = i;
    cmpRender();
    const li = w$('cmp-list').querySelector('li.sel');
    if (li) li.scrollIntoView({ block: 'nearest' });
    const row = c.rows[i];
    if (!row.doc) w$('cmp-body').scrollTop = 0;
    if (['diff', 'ignored', 'format'].includes(row.status) && !row.doc && !row.info && !row.loading) await cmpLoad(c, row);
  }
  async function cmpLoad(c, row) {
    row.loading = true;
    row.msg = '';
    cmpRender();
    let r;
    try { r = await api().user_compare_open(c.sid, row.local, row.remote, { ...c.opts, sync: row.sync || [] }); } catch (_) { r = null; }
    row.loading = false;
    if (r && r.read) cmpRecord(c.sid, [cmpItem(row.remote, r.ok, r.ok && r.remote.size, r.error)]);
    row.doc = null;
    row.info = '';
    if (r && r.ok) {
      row.status = r.status;
      row.ls = r.local.size;
      row.rs = r.remote.size;
      if (r.status === 'diff' || r.status === 'ignored') row.doc = cmpNewDoc(row, r);
      else if (r.status === 'format') row.info = cmpFormatInfo(r);
    } else row.msg = (r && r.error) || T('파일을 읽지 못했습니다.');
    if (cmp === c) { cmpRender(); if (row === c.rows[c.cur]) cmpFind(false); }
  }
  function cmpNewDoc(row, r) {
    const rows = CMP.markMoved(CMP.rowsFromOps(r.ops, r.local.lines, r.remote.lines), r.local.lines, r.remote.lines);
    const kind = (path, s) => ({ kind: NT_EDITOR.kindOf(path, s.lines), lines: s.lines });
    return { local: r.local, remote: r.remote, rows, sha: r.sha, locked: r.locked, applied: new Set(), sel: null, rev: 0, open: [], mark: null,
      diffs: rows.map((_, i) => i).filter((i) => CMP.isDiff(rows[i])), blocks: CMP.blocks(rows), ignored: rows.filter((x) => x.ig).length,
      wide: Math.max(0, ...[r.local, r.remote].map((s) => s.lines.reduce((m, l) => (l.length * 2 > m ? Math.max(m, CMP.columns(l)) : m), 0))),
      src: { l: kind(row.local, r.local), r: kind(row.remote, r.remote) }, toks: {}, find: null };
  }
  // 줄의 글자 색 구간. 처음 볼 때 한 번만 계산한다
  function cmpToks(doc, side) {
    if (!prefs.cmpColor) return null;
    if (doc.toks[side] === undefined) {
      try { doc.toks[side] = NT_EDITOR.paint(doc.src[side].kind, doc.src[side].lines); } catch (_) { doc.toks[side] = null; }
    }
    return doc.toks[side];
  }
  const CMP_ENC = { 'utf-8': 'UTF-8', 'utf-8-bom': 'UTF-8 (BOM)', 'euc-kr': 'EUC-KR' };
  const cmpLead = (s) => [CMP_ENC[s.enc] || s.enc, CMP.eolName(s.eols), fmtSize(s.size)].filter(Boolean).join(' · ');
  function cmpFormatInfo({ local: a, remote: b }) {
    const end = (s) => (s.eols.endsWith('0') ? T('없음') : T('있음'));
    return [[T('문자 인코딩'), CMP_ENC[a.enc], CMP_ENC[b.enc]], [T('줄바꿈'), CMP.eolName(a.eols) || T('없음'), CMP.eolName(b.eols) || T('없음')], [T('파일 끝 줄바꿈'), end(a), end(b)]]
      .filter(([, x, y]) => x !== y).map(([name, x, y]) => T`${name}: 내 PC ${x} ↔ 서버 ${y}`).join('\n');
  }

  const CMP_TIP = { '-': T('내 PC의 이 줄을 서버 파일에 추가 (표시만 하고 [저장]을 눌러야 기록)'), '~': T('서버의 이 줄을 내 PC 내용으로 바꾸기 (표시만 하고 [저장]을 눌러야 기록)'),
    '+': T('서버 파일에서 이 줄 삭제 (표시만 하고 [저장]을 눌러야 기록)') };
  function cmpRenderFile(keep) {
    const c = cmp;
    const row = c && c.rows[c.cur];
    const doc = row && row.doc;
    const n = cmpDirty(row);
    const body = w$('cmp-body');
    w$('cmp-file').textContent = row ? `${row.name} · ${CMP_STATUS[row.status]}` : '';
    w$('cmp-save').disabled = !n || c.saving;
    w$('cmp-save').textContent = c && c.saving === 'save' ? T('저장 중…') : n ? T`서버에 저장 (${n}줄)` : T('서버에 저장');
    w$('cmp-clear').hidden = !n;
    w$('cmp-clear').disabled = !!(c && c.saving);
    w$('cmp-reload').hidden = !(row && row.local && row.remote && !row.dir);
    w$('cmp-reload').disabled = !!(row && row.loading) || !!(c && (c.saving || c.running));
    w$('cmp-error').textContent = row && doc ? [row.msg, doc.locked].filter(Boolean).join(' ') : '';
    w$('cmp-doc-note').textContent = !doc ? '' : [doc.ignored ? T`≈ 무시한 차이 ${doc.ignored}줄은 고를 수 없고, 저장해도 서버 내용 그대로 둡니다.` : '',
      row.sync && row.sync.length ? T`⇔ 직접 맞춘 줄 ${row.sync.length}곳` : '',
      doc.pick ? T`맞출 줄: ${doc.pick.side === 'l' ? T('내 PC') : T('서버')} ${doc.pick.line + 1}행. 반대쪽 줄에서 오른쪽 클릭하세요.` : ''].filter(Boolean).join(' ');
    w$('cmp-left').textContent = T('내 PC (기준)') + (doc ? ` · ${cmpLead(doc.local)}` : '');
    w$('cmp-right').textContent = T('서버 (저장할 곳)') + (doc ? ` · ${cmpLead(doc.remote)}` : '');
    if (!doc) {
      cv = null;
      const text = !row ? (c && !c.running && c.rows.length ? T('왼쪽에서 파일을 고르세요.') : '')
        : row.loading ? T('불러오는 중…') : row.msg ? row.msg
        : row.status === 'same' ? T('두 파일의 내용이 같습니다.')
        : row.status === 'quick' ? T('크기와 수정 시각이 같아 내용은 확인하지 않았습니다. 다시 읽기를 누르면 내용을 비교합니다.')
        : row.status === 'format' ? `${T('내용은 같고 줄바꿈, BOM, 문자 인코딩만 다릅니다.')}\n${row.info || ''}`
        : row.status === 'local' ? T('서버에 없는 항목입니다.')
        : row.status === 'remote' ? T('내 PC에 없는 항목입니다.') : '';
      const box = el('div', 'cmp-empty', text);
      const acts = row && !row.loading ? cmpActs(c, row) : [];
      if (acts.length) {
        const b = el('button', null, T('내용 보기'));
        b.type = 'button';
        b.dataset.act = 'view';
        acts[0].prepend(b);
        box.append(...acts);
      }
      body.replaceChildren(box);
      if (row && row.view) {     // 앞부분(5,000줄)까지만 읽는다
        body.append(...row.view.rows.map((line, i) => {
          const d = el('div', 'viewer-row');
          d.append(el('span', 'ln', String(i + 1)), el('span', null, line));
          return d;
        }));
        if (row.view.truncated) body.append(el('div', 'cmp-empty', T('파일이 커서 앞부분만 보입니다.')));
      }
      cmpPaintMap();
      cmpPaintAt();
      cmpWide();
      return;
    }
    const key = [prefs.cmpAllLines, prefs.cmpContext, doc.open.length].join();
    if (cv && cv.doc === doc && cv.key === key) {
      if (cv.rev !== doc.rev) {
        for (const k of cv.chunks) if (k.filled) cmpFillChunk(k);
        cv.rev = doc.rev;
        cmpPaintMap();
      }
    } else {
      const from = keep && cv && cv.doc === doc ? cmpTopRow() : null;
      const vis = CMP.visibleRows(doc.rows, !prefs.cmpAllLines, prefs.cmpContext, doc.open);
      const pos = new Int32Array(doc.rows.length).fill(-1);
      vis.forEach((x, k) => { if (typeof x === 'number') pos[x] = k; });
      cv = { doc, key, rev: doc.rev, vis, pos, chunks: [] };
      for (let k = 0; k < vis.length; k += CMP_CHUNK) {
        const node = el('div', 'cmp-chunk');
        const end = Math.min(vis.length, k + CMP_CHUNK);
        node.style.height = `${(end - k) * CMP_ROW_PX}px`;
        cv.chunks.push({ node, from: k, end, filled: false });
      }
      body.replaceChildren(...cv.chunks.map((k) => k.node));
      body.scrollTop = 0;
      if (from) cmpScrollTo(from.i, from.dy);
      cmpPaintMap();
    }
    cmpFill();
    cmpWide();
    cmpPaintSel();
    cmpPaintAt();
  }

  // ---- 줄 그리기: 묶음마다 자리만 잡아 두고 화면 근처의 것만 채운다(큰 파일도 끝까지 볼 수 있게) ----
  function cmpFillChunk(k) {
    k.node.replaceChildren(...cv.vis.slice(k.from, k.end).map((x) => (typeof x === 'number' ? cmpLine(cv.doc, x) : cmpGapRow(x))));
    k.node.style.height = '';
    k.filled = true;
  }
  function cmpFill() {
    if (!cv || !cmpWin) return;
    const body = w$('cmp-body');
    for (let more = true; more;) {
      more = false;
      const [top, bottom] = [body.scrollTop - 400, body.scrollTop + body.clientHeight + 400];
      for (const k of cv.chunks) {
        const y = k.node.offsetTop;
        if (y > bottom) break;
        if (k.filled || y + k.node.offsetHeight < top) continue;
        cmpFillChunk(k);
        more = true;
      }
    }
  }
  const cmpNodeOf = (i) => {
    const p = cv ? cv.pos[i] : -1;
    const k = p >= 0 && cv.chunks[Math.floor(p / CMP_CHUNK)];
    return k && k.filled ? k.node.children[p - k.from] : null;
  };
  // 화면 맨 위에 보이는 줄과 어긋난 높이. 다시 그린 뒤 같은 자리로 돌아가는 데 쓴다
  function cmpTopRow() {
    const y = w$('cmp-body').getBoundingClientRect().top;
    for (const x of w$('cmp-body').querySelectorAll('.cmp-row')) {
      const r = x.getBoundingClientRect();
      if (r.bottom > y) return { i: Number(x.dataset.i), dy: r.top - y };
    }
    return null;
  }
  // 줄 i로 간다. 생략한 곳에 있으면 그곳을 펼친다. dy: 맨 위에서 떨어질 거리(없으면 가운데)
  function cmpScrollTo(i, dy) {
    if (!cv) return;
    if (cv.pos[i] < 0) {
      const gap = cv.vis.find((x) => typeof x !== 'number' && i >= x.at && i < x.at + x.gap);
      if (!gap || dy !== undefined) return;
      cv.doc.open.push([Math.max(gap.at, i - 10), Math.min(gap.at + gap.gap, i + 11)]);
      cmpRenderFile(true);
    }
    const k = cv.chunks[Math.floor(cv.pos[i] / CMP_CHUNK)];
    if (!k.filled) cmpFillChunk(k);
    const body = w$('cmp-body');
    const put = () => {
      const node = cmpNodeOf(i);
      if (dy === undefined) node.scrollIntoView({ block: 'center', inline: 'nearest' });
      else body.scrollTop += node.getBoundingClientRect().top - body.getBoundingClientRect().top - dy;
    };
    put();
    cmpFill();   // 위쪽 묶음을 채우면 높이가 달라질 수 있어 한 번 더 맞춘다
    put();
  }
  function cmpGapRow({ gap, at }) {
    const d = el('div', 'cmp-gap');
    const add = (text, tip, from, to) => {
      const b = el('button', null, text);
      b.type = 'button';
      b.dataset.open = `${from},${to}`;
      b.title = tip;
      d.append(b);
    };
    const more = gap > 40;
    if (more && at > 0) add('↓ 20', T('위쪽 20줄 더 보기'), at, at + 20);
    add(T`⋯ 같은 줄 ${gap}개 생략 (누르면 펼치기) ⋯`, T('이곳만 펼칩니다'), at, at + gap);
    if (more && at + gap < cv.doc.rows.length) add('↑ 20', T('아래쪽 20줄 더 보기'), at + gap - 20, at + gap);
    return d;
  }
  // 한쪽 칸에 보이는 글. 반영하기로 표시한 줄의 서버 칸에는 내 PC의 글이 보인다
  function cmpShown(doc, i, side) {
    const r = doc.rows[i];
    if (side === 'r' && doc.applied.has(i) && r.t !== '+') return doc.local.lines[r.a];
    const line = side === 'l' ? r.a : r.b;
    return line === undefined ? null : (side === 'l' ? doc.local : doc.remote).lines[line];
  }
  // 글에 색, 다른 곳, 찾은 곳을 입힌다. 글자 수는 원문과 같게 두어 끌어 고른 자리를 그대로 셀 수 있게 한다
  function cmpText(doc, i, side, marks) {
    const r = doc.rows[i];
    const text = cmpShown(doc, i, side) || '';
    const from = side === 'r' && doc.applied.has(i) && r.t !== '+' ? 'l' : side;
    const toks = cmpToks(doc, from);
    const f = doc.find;
    const hits = f && f.on.get(i) ? f.on.get(i).filter((h) => (h.side === side || (r.t === '=' && !r.ig)) && !doc.applied.has(i)) : [];
    const t = el('span', 't');
    const eol = (from === 'l' ? doc.local : doc.remote).eols[from === 'l' ? r.a : r.b];
    if (prefs.cmpSpace) t.classList.add(`eol${eol}`);
    for (const [a, b, cls] of CMP.pieces(text.length, [...((toks && toks[from === 'l' ? r.a : r.b]) || []), ...(marks || []).map(([x, y]) => [x, y, 'ch']),
      ...hits.map((h) => [h.from, h.to, h === f.hits[f.at] ? 'hit now' : 'hit'])])) {
      const s = text.slice(a, b);
      const box = cls ? el(/\bch\b/.test(cls) ? 'mark' : 'span', cls) : t;
      if (prefs.cmpSpace) {
        for (const part of s.match(/ +|\t|[^ \t]+/g) || []) box.append(part[0] === ' ' ? el('span', 'ws', '·'.repeat(part.length)) : part === '\t' ? el('span', 'tab', '\t') : part);
      } else box.append(s);
      if (box !== t) t.append(box);
    }
    return t;
  }
  function cmpLine(doc, i) {
    const r = doc.rows[i];
    const on = doc.applied.has(i);
    const diff = CMP.isDiff(r);
    const line = el('div', `cmp-row${r.ig ? ' ig' : ''}${doc.at === i ? ' cur' : ''}`);
    line.dataset.i = String(i);
    const act = el('div', 'act', r.ig ? '≈' : '');
    if (r.ig) act.title = T('무시하기로 한 차이');
    const blk = el('div', 'blk');
    if (diff && !doc.locked) {
      const b = el('button', on ? 'ab undo' : 'ab', on ? T('취소') : '→');
      b.type = 'button';
      b.title = on ? T('이 줄의 표시 지우기') : CMP_TIP[r.t];
      b.setAttribute('aria-label', b.title);
      act.appendChild(b);
      const block = (i && CMP.isDiff(doc.rows[i - 1])) ? null : doc.blocks.find((x) => x[0] === i);
      if (block && block[1] > i) blk.append(cmpManyButton(doc, cmpRange(block), 'bb', T('이어진 다른 줄')));
    }
    const m = diff && r.t === '~' && !on ? CMP.inlineDiff(doc.local.lines[r.a], doc.remote.lines[r.b]) : null;
    const cell = (side) => {
      const none = cmpShown(doc, i, side) === null;
      const cls = !diff ? (none ? ' none' : '') : side === 'l' ? (none ? ' none' : ' ref') : on ? (r.t === '+' ? ' drop' : ' put') : none ? ' none' : r.t === '+' ? ' only' : ' chg';
      const d = el('div', `c ${side}${cls}`);
      if (!none) d.append(cmpText(doc, i, side, m && m[side === 'l' ? 0 : 1]));
      return d;
    };
    const no = (n, moved, tip, side) => {
      const d = el('div', `ln ${side}n${side === 'r' && on ? ' pend' : ''}`, `${side === 'r' && on ? '✎' : ''}${r.pin ? '⇔' : moved !== undefined ? '⇅' : ''}${n === undefined ? '' : n + 1}`);
      d.title = [side === 'r' && on ? T('저장 전') : '', moved !== undefined ? tip : '', r.pin ? T('직접 맞춘 줄') : ''].filter(Boolean).join('\n');
      return d;
    };
    line.append(blk, no(r.a, r.ma, T`서버 ${(r.ma || 0) + 1}행으로 자리만 옮긴 줄`, 'l'), cell('l'), act, no(r.b, r.mb, T`내 PC ${(r.mb || 0) + 1}행에서 자리만 옮긴 줄`, 'r'), cell('r'));
    return line;
  }
  const cmpRange = ([a, b]) => Array.from({ length: b - a + 1 }, (_, k) => a + k);
  function cmpManyButton(doc, list, cls, what) {
    const on = list.every((i) => doc.applied.has(i));
    const b = el('button', cls, on ? '↩' : '⇒');
    b.type = 'button';
    b.dataset.many = `${list[0]},${list[list.length - 1]}`;
    b.title = on ? T`${what} ${list.length}개의 표시 지우기` : T`${what} ${list.length}개를 한 번에 반영 (표시만 하고 [저장]을 눌러야 기록)`;
    b.setAttribute('aria-label', b.title);
    return b;
  }

  // 다른 줄들의 표시를 켜거나(하나라도 안 켜져 있으면) 모두 끈다
  function cmpToggle(doc, list) {
    if (!list.length || doc.locked || cmp.saving) return;
    const on = list.every((i) => doc.applied.has(i));
    for (const i of list) if (on) doc.applied.delete(i); else doc.applied.add(i);
    doc.rev += 1;
    cmpRender();
  }
  const cmpBlockAt = (doc) => (doc.at === undefined ? -1 : doc.blocks.findIndex(([a, b]) => a <= doc.at && doc.at <= b));

  // 보고 있는 파일의 다른 행이나 묶음으로 이동한다. 지금 행(doc.at)은 테두리로 보인다
  function cmpPaintAt() {
    const doc = cmpDoc();
    const [list, blocks] = doc ? [doc.diffs, doc.blocks] : [[], []];
    const at = doc && doc.at !== undefined ? list.indexOf(doc.at) : -1;
    const bk = doc ? cmpBlockAt(doc) : -1;
    for (const x of w$('cmp-body').querySelectorAll('.cmp-row.cur')) x.classList.remove('cur');
    const node = doc && at >= 0 ? cmpNodeOf(doc.at) : null;
    if (node) node.classList.add('cur');
    w$('cmp-pos').textContent = list.length ? T`행 ${at < 0 ? '-' : at + 1} / ${list.length} · 묶음 ${bk < 0 ? '-' : bk + 1} / ${blocks.length}` : '';
    for (const id of ['cmp-prev', 'cmp-next', 'cmp-bprev', 'cmp-bnext']) w$(id).hidden = !doc;
    w$('cmp-prev').disabled = !list.length || at === 0;
    w$('cmp-next').disabled = !list.length || at === list.length - 1;
    w$('cmp-bprev').disabled = !list.length || at === 0;
    w$('cmp-bnext').disabled = !list.length || bk === blocks.length - 1;
    const box = w$('cmp-detail');
    box.hidden = !prefs.cmpDetail || at < 0;
    if (!box.hidden) {
      const r = doc.rows[doc.at];
      const m = r.t === '~' && !doc.applied.has(doc.at) ? CMP.inlineDiff(doc.local.lines[r.a], doc.remote.lines[r.b]) : null;
      box.replaceChildren(...['l', 'r'].flatMap((side) => {
        const none = cmpShown(doc, doc.at, side) === null;
        const text = el('div', none ? 'hint' : null, none ? T('(없음)') : null);
        if (!none) text.append(cmpText(doc, doc.at, side, m && m[side === 'l' ? 0 : 1]));
        return [el('div', 'who', side === 'l' ? T('내 PC') : T('서버')), text];
      }));
    } else box.replaceChildren();
  }
  function cmpGoTo(doc, i) {
    if (i === undefined) return;
    doc.at = i;
    cmpPaintAt();      // 아래의 자세히 보기 칸이 나타나 높이가 달라질 수 있으므로 먼저 한다
    cmpScrollTo(i);
    cmpPaintAt();
  }
  function cmpGo(d) {
    const doc = cmpDoc();
    if (!doc || !doc.diffs.length) return;
    const at = doc.diffs.indexOf(doc.at);
    cmpGoTo(doc, at >= 0 ? doc.diffs[at + d] : doc.diffs[d > 0 ? 0 : doc.diffs.length - 1]);
  }
  function cmpGoBlock(d) {
    const doc = cmpDoc();
    if (!doc || !doc.blocks.length) return;
    const at = cmpBlockAt(doc);
    const to = at < 0 ? doc.blocks[d > 0 ? 0 : doc.blocks.length - 1] : d < 0 && doc.at > doc.blocks[at][0] ? doc.blocks[at] : doc.blocks[at + d];
    if (to) cmpGoTo(doc, to[0]);
  }

  // 차이 위치 막대: 파일 전체에서 다른 곳과 지금 보는 곳
  function cmpPaintMap() {
    const map = w$('cmp-map');
    map.hidden = !cv;
    if (!cv) { map.replaceChildren(); return; }
    const { doc, vis } = cv;
    const kinds = vis.map((x) => (typeof x !== 'number' || !CMP.isDiff(doc.rows[x]) ? '' : doc.applied.has(x) ? 'on' : doc.rows[x].t));
    const name = { on: 'on', '~': 'chg', '-': 'ref', '+': 'only' };
    map.replaceChildren(...CMP.strip(kinds).map((s) => {
      const d = el('div', name[s.kind]);
      d.style.top = `${s.at * 100}%`;
      d.style.height = `max(2px, ${s.len * 100}%)`;
      return d;
    }), el('div', 'here'));
    cmpPaintHere();
  }
  function cmpPaintHere() {
    const [here, body] = [w$('cmp-map').querySelector('.here'), w$('cmp-body')];
    if (!here) return;
    here.style.top = `${(body.scrollTop / body.scrollHeight) * 100}%`;
    here.style.height = `${Math.min(1, body.clientHeight / body.scrollHeight) * 100}%`;
  }
  // 줄바꿈을 껐을 때 양쪽을 함께 옆으로 미는 막대. 머리글도 세로 스크롤 막대만큼 맞춘다
  function cmpWide() {
    const [body, bar] = [w$('cmp-body'), w$('cmp-hbar')];
    const doc = cv && cv.doc;
    body.classList.toggle('nowrap', !prefs.cmpWrap);
    w$('cmp-head').style.paddingRight = `${body.offsetWidth - body.clientWidth}px`;
    bar.hidden = !doc || !!prefs.cmpWrap;
    if (bar.hidden) { body.style.setProperty('--cmp-x', '0px'); return; }
    const cells = [...(body.querySelector('.cmp-row') || body).querySelectorAll('.c')].map((x) => x.clientWidth);
    const need = doc.wide * w$('cmp-probe').getBoundingClientRect().width / 20 + 30;
    bar.firstElementChild.style.width = `${bar.clientWidth + Math.max(0, need - (cells.length ? Math.min(...cells) : 0))}px`;
    body.style.setProperty('--cmp-x', `${-bar.scrollLeft}px`);
  }

  // ---- 찾기와 줄 번호로 이동 ----
  // go: 지금 자리에서 가까운 곳으로 옮길지
  function cmpFind(go) {
    const doc = cmpDoc();
    const text = w$('cmp-find').hidden ? '' : w$('cmp-find-text').value;
    if (!doc) { w$('cmp-find-count').textContent = ''; return; }
    if (text) {
      const hits = CMP.findAll(doc.rows, doc.local.lines, doc.remote.lines, text, w$('cmp-find-case').checked);
      const on = new Map();
      for (const h of hits) { if (!on.has(h.i)) on.set(h.i, []); on.get(h.i).push(h); }
      const top = cmpTopRow();
      doc.find = { hits, on, at: Math.max(0, hits.findIndex((h) => h.i >= (top ? top.i : 0))) };
    } else if (doc.find) doc.find = null; else { w$('cmp-find-count').textContent = ''; return; }
    if (go && doc.find && doc.find.hits.length) cmpFindShow(doc); else { doc.rev += 1; cmpRenderFile(true); cmpFindCount(doc); }
  }
  function cmpFindCount(doc) {
    const f = doc.find;
    w$('cmp-find-count').textContent = !f ? '' : f.hits.length ? `${f.at + 1} / ${f.hits.length}${f.hits.length >= 10000 ? '+' : ''}` : T('없음');
  }
  function cmpFindShow(doc) {
    const h = doc.find.hits[doc.find.at];
    doc.rev += 1;
    cmpScrollTo(h.i);
    cmpRenderFile(true);
    cmpScrollTo(h.i);
    cmpFindCount(doc);
    // 줄바꿈을 껐으면 찾은 글자가 보이게 옆으로도 민다
    const node = cmpNodeOf(h.i);
    const hit = node && node.querySelector('.hit.now');
    if (!hit || prefs.cmpWrap) return;
    const [a, b] = [hit.getBoundingClientRect(), hit.closest('.c').getBoundingClientRect()];
    if (a.left < b.left || a.right > b.right) w$('cmp-hbar').scrollLeft += a.left - b.left - b.width / 3;
  }
  function cmpFindGo(d) {
    const doc = cmpDoc();
    if (!doc || !doc.find || !doc.find.hits.length) return;
    const n = doc.find.hits.length;
    doc.find.at = (doc.find.at + d + n) % n;
    cmpFindShow(doc);
  }
  function cmpFindOpen(id) {
    w$('cmp-find').hidden = false;
    w$(id).focus();
    w$(id).select();
    cmpFind(false);
  }
  function cmpFindClose() {
    if (w$('cmp-find').hidden) return false;
    w$('cmp-find').hidden = true;
    cmpFind(false);
    w$('cmp-body').focus();
    return true;
  }
  function cmpGoLine() {
    const doc = cmpDoc();
    const side = w$('cmp-line-side').value;
    const n = Math.floor(Number(w$('cmp-line').value));
    if (!doc || !(n >= 1)) return;
    const lines = side === 'l' ? doc.local.lines.length : doc.remote.lines.length;
    const to = Math.min(n, lines) - 1;
    const i = doc.rows.findIndex((r) => (side === 'l' ? r.a : r.b) === to);
    if (i < 0) return;
    cmpScrollTo(i);
    const node = cmpNodeOf(i);
    if (node) { node.classList.remove('flash'); void node.offsetWidth; node.classList.add('flash'); }
  }

  // ---- 줄 맞추기: 양쪽에서 한 줄씩 골라 나란히 둔다 ----
  async function cmpSync(change) {
    const c = cmp;
    const row = c && c.rows[c.cur];
    if (!row || !row.doc || row.loading || c.saving || c.running) return;
    const next = change(row.sync || []);
    if (!next) { cmpSay(T('다른 맞춘 줄과 순서가 엇갈려 맞출 수 없습니다.')); return; }
    if (cmpDirty(row) && !(await cmpAskDrop(cmpDirty(row)))) return;
    if (cmp !== c || c.saving) return;
    row.sync = next;
    await cmpLoad(c, row);
  }
  function cmpRowMenu(e, i, side) {
    const doc = cmpDoc();
    const row = cmp.rows[cmp.cur];
    const r = doc.rows[i];
    const line = side === 'l' ? r.a : r.b;
    const p = doc.pick;
    const block = doc.blocks.find(([a, b]) => a <= i && i <= b);
    const picked = cmpPicked();
    cmpMenu(e.clientX, e.clientY, [
      { label: T('복사'), key: 'Ctrl+C', disabled: !picked, run: () => cmpCopy(picked) },
      { label: T('이 줄 복사'), disabled: cmpShown(doc, i, side) === null, run: () => cmpCopy(cmpShown(doc, i, side)) },
      { sep: true },
      { label: T('이어진 다른 줄 반영 표시 켜기/끄기'), key: 'Alt+→', disabled: !block || !!doc.locked, run: () => cmpToggle(doc, cmpRange(block)) },
      { sep: true },
      p && p.side !== side && line !== undefined
        ? { label: T`${p.side === 'l' ? T('내 PC') : T('서버')} ${p.line + 1}행과 나란히 맞추기`, run: () => { const [a, b] = side === 'r' ? [p.line, line] : [line, p.line]; doc.pick = null; cmpSync((s) => CMP.addSync(s, a, b)); } }
        : { label: T('맞출 줄로 고르기'), disabled: line === undefined, run: () => { doc.pick = { side, line }; cmpRenderFile(true); } },
      { label: T('줄 맞춤 모두 풀기'), disabled: !(row.sync && row.sync.length) && !p, run: () => { doc.pick = null; if (row.sync && row.sync.length) cmpSync(() => []); else cmpRenderFile(true); } },
    ]);
  }
  let cmpMenuBack = null;
  function cmpMenu(x, y, items) {
    const menu = w$('cmp-menu');
    cmpMenuBack = cmpWin.document.activeElement;
    menu.replaceChildren(...items.map((it) => {
      const li = el('li', it.sep ? 'sep' : null);
      li.setAttribute('role', it.sep ? 'separator' : 'menuitem');
      if (it.sep) return li;
      li.tabIndex = -1;
      li.append(el('span', null, it.label));
      if (it.key) li.append(el('span', 'key', it.key));
      if (it.disabled) li.setAttribute('aria-disabled', 'true');
      else li.addEventListener('click', () => { cmpMenuHide(true); it.run(); });
      return li;
    }));
    menu.hidden = false;
    const r = menu.getBoundingClientRect();
    menu.style.left = `${P.menuPos(x, r.width, cmpWin.innerWidth)}px`;
    menu.style.top = `${P.menuPos(y, r.height, cmpWin.innerHeight)}px`;
    const first = menu.querySelector('[role="menuitem"]:not([aria-disabled])');
    if (first) first.focus({ preventScroll: true });
  }
  function cmpMenuHide(back) {
    if (w$('cmp-menu').hidden) return false;
    w$('cmp-menu').hidden = true;
    if (back && cmpMenuBack && cmpMenuBack.isConnected) cmpMenuBack.focus({ preventScroll: true });
    return true;
  }
  function cmpCopy(text) {
    cmpWin.navigator.clipboard.writeText(text).catch(() => cmpSay(T('복사하지 못했습니다.')));
  }
  // 끌어 고른 글 가운데 처음 누른 쪽의 글만 원문 그대로 돌려준다(반대쪽 글, 줄 번호, 공백 표시 기호는 빼고)
  function cmpPicked() {
    const [body, s] = [w$('cmp-body'), cmpWin.getSelection()];
    if (!cv || !s.rangeCount || s.isCollapsed) return null;
    const range = s.getRangeAt(0);
    if (!body.contains(range.commonAncestorContainer)) return null;
    const side = body.classList.contains('pick-r') ? 'r' : 'l';
    const rows = [...body.querySelectorAll('.cmp-row')].filter((x) => range.intersectsNode(x));
    if (!rows.length) return null;
    const [first, last] = [rows[0], rows[rows.length - 1]];
    const offset = (row, node, at, none) => {
      const t = row.querySelector(`.c.${side} .t`);
      if (!t || !t.contains(node)) return none;
      const r = cmpWin.document.createRange();
      r.setStart(t, 0);
      r.setEnd(node, at);
      return r.toString().length;
    };
    const [i0, i1] = [Number(first.dataset.i), Number(last.dataset.i)];
    const out = [];
    for (let k = cv.pos[i0]; k <= cv.pos[i1]; k += 1) {
      const i = cv.vis[k];
      const text = typeof i === 'number' ? cmpShown(cv.doc, i, side) : null;
      if (text === null) continue;
      const from = i === i0 ? offset(first, range.startContainer, range.startOffset, 0) : 0;
      const to = i === i1 ? offset(last, range.endContainer, range.endOffset, i0 === i1 ? text.length : cmpEndsBefore(range, last, side) ? 0 : text.length) : text.length;
      if (i !== i1 || i0 === i1 || to > 0) out.push(text.slice(from, to)); else out.push('');
    }
    return out.join('\n');
  }
  // 고른 곳의 끝이 마지막 줄의 그 칸보다 앞인지(줄 번호나 앞쪽 칸에서 끝남)
  function cmpEndsBefore(range, row, side) {
    const cell = row.querySelector(`.c.${side}`);
    return range.comparePoint(cell, 0) > 0;
  }

  // 내 PC 쪽에서 여러 줄을 끌어 고르면 왼쪽에 ⇒가 나오고, 누르면 그 안의 다른 줄을 한 번에 표시한다.
  const cmpDoc = () => { const r = cmp && cmp.rows[cmp.cur]; return r && r.doc; };
  const cmpSelRows = (doc) => (doc.sel && !doc.locked ? doc.sel.filter((i) => CMP.isDiff(doc.rows[i])) : []);
  function cmpPaintSel() {
    const doc = cmpDoc();
    const body = w$('cmp-body');
    for (const b of body.querySelectorAll('.blk .sb')) b.remove();
    const sel = new Set((doc && doc.sel) || []);
    for (const x of body.querySelectorAll('.cmp-row')) x.classList.toggle('sel', sel.has(Number(x.dataset.i)));
    const list = doc ? cmpSelRows(doc) : [];
    const node = list.length ? cmpNodeOf(list[0]) : null;
    if (node) node.querySelector('.blk').prepend(cmpManyButton(doc, list, 'sb', T('고른 줄')));
  }
  function cmpReadSel() {
    const doc = cmpDoc();
    if (!doc || !cv) return;
    const s = cmpWin.getSelection();
    let sel = null;
    if (s.rangeCount && !s.isCollapsed) {
      const r = s.getRangeAt(0);
      const body = w$('cmp-body');
      if (body.classList.contains('pick-l') && body.contains(r.commonAncestorContainer)) {
        const hit = [...body.querySelectorAll('.cmp-row')].filter((x) => r.intersectsNode(x));
        // 다음 줄 맨 앞에서 끝나면 그 줄은 뺀다
        if (hit.length > 1 && r.endOffset === 0 && hit[hit.length - 1].contains(r.endContainer) && r.endContainer.textContent) hit.pop();
        if (hit.length > 1) {
          const [a, b] = [hit[0], hit[hit.length - 1]].map((x) => cv.pos[Number(x.dataset.i)]);
          sel = cv.vis.slice(a, b + 1).filter((x) => typeof x === 'number');
        }
      }
    }
    if (!sel && !doc.sel) return;
    doc.sel = sel;
    cmpPaintSel();
  }

  const cmpSay = (text) => { w$('cmp-msg').textContent = text; };
  function cmpBlocked(c) {
    const tab = tabs.get(c.sid);
    if (!tab || tab.closed) return T('연결이 끊겨 진행할 수 없습니다. 다시 접속해 비교하세요.');
    const q = fvState(c.sid);
    // 서버 파일 삭제는 제어권이 사용자에게 있을 때만 되며, 아니면 코어가 이유를 알려 준다
    return q.current || q.starting || q.asking || fvDeleting ? T('진행 중인 전송이나 삭제가 끝난 뒤 다시 누르세요.') : '';
  }
  // 전송 목록의 항목으로 두면 진행과 결과가 보이고, 그동안 대기열의 다음 파일이 시작되지 않는다
  function cmpBegin(c, what) {
    const q = fvState(c.sid);
    const item = { id: ++fvSeq, ext: 'compare', status: 'prep', msg: T('시작하는 중…'), done: 0, total: null, ...what };
    item.ref = `fv${item.id}`;
    q.items.push(item);
    q.current = item;
    fvBegan(q);
    fvRefreshQueue(c.sid);
    return item;
  }
  // 결과 이벤트가 오지 않았으면(시작하지 못함) 여기서 끝낸다
  function cmpEnd(c, item, r, failed) {
    if ((item.status !== 'prep' && item.status !== 'running') || !tabs.has(c.sid)) return;
    const q = fvState(c.sid);
    item.status = r && r.ok ? 'done' : 'fail';
    item.msg = (r && r.error) || failed;
    if (q.current === item) q.current = null;
    fvFinished(c.sid, item);
    fvRefreshQueue(c.sid);
    setTimeout(() => fvPump(c.sid), 0);
  }

  // 한쪽에만 있는 파일의 버튼: 내 PC에만 있으면 업로드/삭제, 서버에만 있으면 다운로드/삭제
  // 목록(icons)에서는 줄 오른쪽 위에 아이콘으로 두고, 마우스를 올리거나 Tab으로 초점이 갔을 때 보인다
  function cmpActs(c, row, icons) {
    if (row.dir || (row.status !== 'local' && row.status !== 'remote')) return [];
    const box = el('div', 'cmp-acts');
    const up = row.status === 'local';
    for (const [act, text, tip] of [up ? ['send', T('업로드'), T('이 파일을 서버의 같은 위치에 올리기')] : ['send', T('다운로드'), T('이 파일을 내 PC의 같은 위치에 받기')],
      ['delete', T('삭제'), up ? T('내 PC의 이 파일을 휴지통으로 보내기 (확인 후)') : T('서버의 이 파일 지우기 (확인 후, 되돌릴 수 없음)')]]) {
      const b = el('button', act !== 'delete' ? null : icons ? 'del' : 'danger-btn', icons ? null : text);
      if (icons) b.appendChild(lineIcon(act === 'delete' ? ICON_DELETE : up ? ICON_UPLOAD : ICON_DOWNLOAD));
      b.type = 'button';
      b.dataset.act = act;
      b.title = tip;
      b.setAttribute('aria-label', `${row.name} ${text}`);
      b.disabled = !!c.saving || c.running;
      box.appendChild(b);
    }
    return [box];
  }
  async function cmpAct(i, act) {
    const c = cmp;
    const row = c && c.rows[i];
    if (!row || c.saving || c.running || row.loading) return;
    const side = row.status;
    if (side !== 'local' && side !== 'remote') return;
    c.cur = i;
    row.msg = '';
    cmpSay('');
    const run = { send: cmpSend, delete: cmpDelete, view: cmpView }[act];
    const stop = act === 'view' ? '' : cmpBlocked(c);
    if (stop) row.msg = stop;
    else {
      c.saving = 'act';
      cmpRender();
      try { await run(c, row, side); } finally { c.saving = false; }
    }
    if (cmp === c) { cmpRender(); w$('cmp-list').focus(); } else if (row.msg) notify(`${row.name}: ${row.msg}`);
  }
  async function cmpView(c, row, side) {
    const r = await fvReadView(c.sid, side, row[side]);
    if (r && r.ok) row.view = r; else row.msg = (r && r.error) || T('파일을 읽지 못했습니다.');
  }
  async function cmpSend(c, row, side) {
    const up = side === 'local';
    const to = up ? 'remote' : 'local';
    const join = up ? fvJoinRemote : fvJoinLocal;
    const { base, make } = CMP.targetDir(c.dirs[to], row.name);
    let dir = base;
    for (const k of make) {     // 반대쪽에 없는 폴더는 먼저 만든다
      dir = join(dir, k.split('/').pop());
      let m;
      try { m = await api().user_file_op(c.sid, to, { op: 'mkdir', path: dir, existOk: true }); } catch (_) { m = null; }
      if (!m || !m.ok) { row.msg = (m && m.error) || T('폴더를 만들지 못했습니다.'); return; }
      c.dirs[to].set(k, dir);
    }
    const name = up ? row.local.split('\\').pop() : row.name.split('/').pop();
    const target = join(dir, name);
    const stop = cmpBlocked(c);
    if (stop) { row.msg = stop; return; }
    const item = cmpBegin(c, up ? { dir: 'upload', local: row.local, remote: target, size: row.size }
      : { dir: 'download', local: target, localDir: dir, remote: row.remote, size: row.size });
    const ended = new Promise((resolve) => { item.onEnd = resolve; });
    let r;
    try {
      r = up ? await api().user_upload(c.sid, row.local, target, false, item.ref) : await api().user_download(c.sid, row.remote, dir, false, item.ref);
    } catch (_) { r = null; }
    if (r && r.ok) await ended;
    else cmpEnd(c, item, { error: r && r.conflict ? T('그사이 같은 이름의 파일이 생겨 보내지 않았습니다. 다시 비교하세요.') : r && r.error }, T('전송을 시작하지 못했습니다.'));
    if (item.status !== 'done') { row.msg = item.msg; return; }
    row[to] = target;
    row.ls = row.rs = row.size;
    row[up ? 'rt' : 'lt'] = null;
    row.status = 'same';
    row.view = null;
    row.msg = up ? T('서버에 올렸습니다.') : T('내 PC에 받았습니다.');
    if (cmp === c) cmpSay(`${row.msg} ${target}`);
  }
  async function cmpDelete(c, row, side) {
    const remote = side === 'remote';
    const what = T('파일', 'n');
    const ok = await cmpConfirm({
      title: remote ? T`서버 ${what} 삭제` : T`내 PC ${what} 삭제`,
      lead: remote ? T`서버에서 다음 ${what} ${1}개를 지울까요?` : T`다음 ${what} ${1}개를 휴지통으로 보낼까요?`,
      body: [...(remote ? [T`접속: ${(tabs.get(c.sid) || {}).label}`, { text: T('서버에서 지운 파일은 되돌릴 수 없습니다(백업하지 않음).'), strong: true }]
        : [T('Windows 휴지통으로 보냅니다. 휴지통을 쓸 수 없는 위치이면 Windows가 영구 삭제 여부를 따로 묻습니다.')]), `${row[side]} (${fmtSize(row.size)})`],
      yes: remote ? T`${1}개 삭제` : T`${1}개 휴지통으로`, key: remote ? 'D' : 'R',
    });
    if (!ok || cmp !== c) return;
    row.msg = cmpBlocked(c);   // 묻는 동안 상황이 바뀌었을 수 있다
    if (row.msg) return;
    const path = row[side];
    const r = await fvRunDelete(c.sid, side, [path], []);
    const bad = r && r.ok && (r.results || []).find((x) => x.status === 'failed');
    if (!r || !r.ok || r.failed || r.cancelled) { row.msg = (bad && bad.message) || (r && (r.error || r.text)) || T('삭제하지 못했습니다.'); return; }
    row[side] = null;
    row.ls = row.rs = null;
    row.view = null;
    row.status = 'gone';
    row.msg = remote ? T('서버에서 지웠습니다.') : T('휴지통으로 보냈습니다.');
    if (cmp === c) cmpSay(`${row.msg} ${path}`);
    if (!tabs.has(c.sid)) return;
    const pane = fvState(c.sid)[side];
    if (pane.path && (remote ? fvJoinRemote : fvJoinLocal)(pane.path, path.split(remote ? '/' : '\\').pop()) === path) fvLoad(c.sid, side, pane.path);
  }

  async function cmpSave() {
    const c = cmp;
    const row = c && c.rows[c.cur];
    if (!cmpDirty(row) || c.saving) return;
    const stop = cmpBlocked(c);
    if (stop) { row.msg = stop; cmpRender(); return; }
    const doc = row.doc;
    const text = CMP.buildText(doc);
    const item = cmpBegin(c, { dir: 'upload', local: T('(비교 창에서 고친 내용)'), remote: row.remote, size: null });
    c.saving = 'save';
    row.msg = '';
    cmpSay('');
    cmpRender();
    let r;
    try { r = await api().user_compare_save(c.sid, row.remote, text, { sha: doc.sha, enc: doc.remote.enc }, item.ref); } catch (_) { r = null; }
    c.saving = false;
    cmpEnd(c, item, r, T('저장하지 못했습니다.'));
    if (r && r.ok) {
      if (cmp === c) cmpSay(T`서버에 저장했습니다: ${row.remote}`); else notify(T`서버에 저장했습니다: ${row.remote}`, 'info');
      row.doc = null;
      row.rt = null;          // 방금 바꿨으므로 예전 수정 시각은 맞지 않는다
      row.sync = null;        // 줄 번호가 달라졌을 수 있다
      if (cmp === c) await cmpLoad(c, row);   // 저장된 서버 파일을 다시 읽어 남은 차이를 보인다
      return;
    }
    row.msg = (r && r.error) || T('저장하지 못했습니다.');
    if (cmp === c) cmpRender(); else notify(row.msg, 'error');
  }

  // ---- 비교 윈도우: 열기, 묻기, 닫기 ----
  const compareWindow = (action) => window.pywebview.compareWindow(action);
  let cmpAnswer = null;
  function cmpConfirm({ title, lead, body, yes, key }) {
    if (cmpAnswer) cmpAnswer(false);
    compareWindow('show');
    w$('cmp-confirm-title').textContent = title;
    confirmFill(w$('cmp-confirm-body'), lead, body);
    setKeyButton(w$('cmp-confirm-yes'), yes, key || 'Y');
    w$('cmp-page').inert = true;
    w$('cmp-confirm').hidden = false;
    w$('cmp-confirm-no').focus();
    return new Promise((resolve) => { cmpAnswer = resolve; });
  }
  function cmpReply(ok) {
    const r = cmpAnswer;
    cmpAnswer = null;
    w$('cmp-confirm').hidden = true;
    w$('cmp-page').inert = false;
    if (r) r(ok);
  }
  const cmpAskDrop = (n) => cmpConfirm({ title: T('저장하지 않은 표시'), lead: T`아직 서버에 저장하지 않은 표시가 ${n}줄 있습니다. 버릴까요?`, yes: T('버리기'), key: 'D' });
  // 지금 비교를 버려도 되는지. 저장하지 않은 표시가 있으면 묻는다
  async function cmpLeave() {
    const c = cmp;
    if (!c) return true;
    const n = cmpAllDirty(c);
    if (n && !(await cmpAskDrop(n))) return false;
    if (cmp === c) { c.stop = true; cmp = null; }
    return true;
  }
  async function closeCompare() {
    if (!cmpWin) return true;
    if (!(await cmpLeave())) return false;
    if (cmpAnswer) cmpReply(false);
    cmpWin = null;
    cv = null;
    await compareWindow('close');
    return true;
  }
  // 테마, 글꼴 같은 화면 설정을 새 창에도 맞춘다
  function cmpLook() {
    if (!cmpWin) return;
    const [from, to] = [document.documentElement, cmpWin.document.documentElement];
    to.dataset.theme = from.dataset.theme || 'dark';
    to.style.cssText = from.style.cssText;
  }
  new MutationObserver(cmpLook).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'style'] });
  let cmpOpening = false;
  async function cmpReady() {
    if (cmpOpening) return false;
    cmpOpening = true;
    try {
      if (cmpWin) return await cmpLeave();     // 이미 열려 있으면 그 창을 다시 쓴다
      const win = openWindow('compare.html', '_blank', 'popup,width=1180,height=780');
      for (let i = 0; win && i < 200; i++) {
        let ready = false;
        try { ready = win.document.readyState === 'complete' && !!win.document.getElementById('cmp-confirm-yes'); } catch (_) { /* 아직 여는 중 */ }
        if (ready) {
          cmpWin = win;
          NT_I18N.translatePage(win.document);
          cmpLook();
          cmpBind();
          return true;
        }
        await new Promise((resolve) => { setTimeout(resolve, 50); });
      }
      await compareWindow('close');
      notify(T('비교 창을 열지 못했습니다.'), 'error');
      return false;
    } finally { cmpOpening = false; }
  }
  function cmpMove(d) {
    if (!cmp) return;
    const list = cmpListed(cmp);
    const at = list.indexOf(cmp.cur);
    // 보던 파일이 목록에서 빠졌으면(올리거나 지움) 그 자리의 앞뒤로 간다
    const next = at >= 0 ? list[at + d] : d > 0 ? list.find((i) => i > cmp.cur) : list.findLast((i) => i < cmp.cur);
    if (next !== undefined) cmpShow(next);
  }
  function cmpBind() {
    const on = (id, type, fn) => w$(id).addEventListener(type, fn);
    const doc = cmpWin.document;
    on('cmp-save', 'click', cmpSave);
    on('cmp-prev', 'click', () => cmpGo(-1));
    on('cmp-next', 'click', () => cmpGo(1));
    on('cmp-bprev', 'click', () => cmpGoBlock(-1));
    on('cmp-bnext', 'click', () => cmpGoBlock(1));
    on('cmp-stop', 'click', () => { if (cmp) cmp.stop = true; });
    on('cmp-again', 'click', cmpAgain);
    on('cmp-show', 'change', () => {
      const v = w$('cmp-show').value;
      if (v === 'all' || v === 'changed') setPref('cmpAllFiles', v === 'all' ? 1 : 0);   // 한 종류만 보는 것은 기억하지 않는다
      cmpRender();
    });
    on('cmp-name', 'input', cmpRender);
    const clear = () => { const d = cmpDoc(); if (d && !cmp.saving) { d.applied.clear(); d.rev += 1; cmpRender(); } };
    on('cmp-clear', 'click', clear);
    const reload = async () => {
      const c = cmp;
      const row = c && c.rows[c.cur];
      if (!row || row.loading || c.saving || c.running || !row.local || !row.remote || row.dir) return;
      if (cmpDirty(row) && !(await cmpAskDrop(cmpDirty(row)))) return;
      if (cmp === c && !c.saving) cmpLoad(c, row);
    };
    on('cmp-reload', 'click', reload);

    // 비교 옵션: 규칙은 [적용]을 눌러야, 보기는 바로 바뀐다
    const fillOpts = () => {
      w$('cmpo-ws').value = String(prefs.cmpWs);
      for (const [id, k] of [['cmpo-case', 'cmpCase'], ['cmpo-blank', 'cmpBlank'], ['cmpo-quick', 'cmpQuick']]) w$(id).checked = !!prefs[k];
      w$('cmpo-skip').value = prefs.cmpSkip;
      w$('cmpo-exclude').value = prefs.cmpExclude;
      w$('cmpo-error').textContent = '';
    };
    on('cmp-opts-open', 'click', () => {
      const box = w$('cmp-opts');
      box.hidden = !box.hidden;
      w$('cmp-opts-open').setAttribute('aria-expanded', String(!box.hidden));
      if (!box.hidden) { fillOpts(); w$('cmpo-ws').focus(); }
      cmpFill();
      cmpPaintHere();
    });
    on('cmpo-apply', 'click', cmpApplyOpts);
    for (const id of ['cmpo-skip', 'cmpo-exclude']) on(id, 'keydown', (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); cmpApplyOpts(); } });
    fillOpts();
    const redraw = () => { const d = cmpDoc(); if (d) d.rev += 1; cmpRender(); };
    for (const [id, k, off] of [['cmp-only-lines', 'cmpAllLines', true], ['cmpv-wrap', 'cmpWrap'], ['cmpv-color', 'cmpColor'], ['cmpv-space', 'cmpSpace'], ['cmpv-detail', 'cmpDetail'], ['cmpv-tree', 'cmpTree']]) {
      w$(id).checked = off ? !prefs[k] : !!prefs[k];
      on(id, 'change', () => { setPref(k, w$(id).checked !== !!off ? 1 : 0); redraw(); });
    }
    w$('cmpv-context').value = String(prefs.cmpContext);
    on('cmpv-context', 'change', () => { setPref('cmpContext', Number(w$('cmpv-context').value)); cmpRenderFile(true); });
    w$('cmp-sort').value = prefs.cmpSort;
    on('cmp-sort', 'change', () => { setPref('cmpSort', w$('cmp-sort').value); cmpRender(); });

    // 파일 목록
    on('cmp-list', 'click', (e) => {
      const li = e.target.closest('li');
      const b = e.target.closest('button');
      if (b && b.dataset.dir) {
        const { dir } = b.dataset;
        if (!cmp.closed.delete(dir)) cmp.closed.add(dir);
        cmpRender();
        const again = [...w$('cmp-list').querySelectorAll('button[data-dir]')].find((x) => x.dataset.dir === dir);
        if (again) again.focus({ preventScroll: true });
      } else if (b && b.dataset.act) cmpAct(Number(li.dataset.i), b.dataset.act);
      else if (li && li.dataset.i) cmpShow(Number(li.dataset.i));
    });
    on('cmp-list', 'keydown', (e) => {
      if ((e.key !== 'ArrowDown' && e.key !== 'ArrowUp') || e.altKey) return;
      e.preventDefault();
      cmpMove(e.key === 'ArrowDown' ? 1 : -1);
    });

    // 줄 비교
    const body = w$('cmp-body');
    body.addEventListener('mousedown', (e) => {
      if (e.button !== 0 || !e.target.closest('.cmp-row')) return;
      const right = !!e.target.closest('.c.r, .ln.rn');
      body.classList.toggle('pick-r', right);
      body.classList.toggle('pick-l', !right);
    });
    body.addEventListener('scroll', () => { cmpFill(); cmpPaintHere(); });
    body.addEventListener('wheel', (e) => {
      const dx = e.deltaX || (e.shiftKey ? e.deltaY : 0);
      if (!dx || prefs.cmpWrap) return;
      e.preventDefault();
      w$('cmp-hbar').scrollLeft += dx;
    }, { passive: false });
    on('cmp-hbar', 'scroll', () => body.style.setProperty('--cmp-x', `${-w$('cmp-hbar').scrollLeft}px`));
    new cmpWin.ResizeObserver(() => { if (cmpWin) { cmpFill(); cmpWide(); cmpPaintHere(); } }).observe(body);
    body.addEventListener('click', (e) => {
      const b = e.target.closest('button');
      if (b && b.dataset.act) { cmpAct(cmp.cur, b.dataset.act); return; }
      const d = cmpDoc();
      if (!d) return;
      if (b && b.dataset.open) { d.open.push(b.dataset.open.split(',').map(Number)); cmpRenderFile(true); return; }
      // 다른 행을 누르면 그 행부터 이전/다음으로 이동한다
      const line = e.target.closest('.cmp-row');
      const i = line ? Number(line.dataset.i) : -1;
      if (line && CMP.isDiff(d.rows[i])) { d.at = i; cmpPaintAt(); }
      if (!b || cmp.saving) return;
      if (b.dataset.many) cmpToggle(d, b.classList.contains('sb') ? cmpSelRows(d) : cmpRange(b.dataset.many.split(',').map(Number)));
      else if (b.classList.contains('ab')) cmpToggle(d, [i]);
    });
    on('cmp-map', 'click', (e) => {
      if (!cv || !cv.vis.length) return;
      const r = w$('cmp-map').getBoundingClientRect();
      const k = Math.min(cv.vis.length - 1, Math.floor(((e.clientY - r.top) / r.height) * cv.vis.length));
      const near = [cv.vis[k], cv.vis[k + 1], cv.vis[k - 1]].find((x) => typeof x === 'number');
      if (near !== undefined) cmpScrollTo(near);
    });
    doc.addEventListener('copy', (e) => {
      const text = cmpPicked();
      if (text === null) return;
      e.clipboardData.setData('text/plain', text);
      e.preventDefault();
    });
    doc.addEventListener('mouseup', (e) => {
      if (cmp && e.button === 0 && !(e.target.closest && e.target.closest('button, #cmp-menu'))) setTimeout(() => { if (cmpWin) cmpReadSel(); }, 0);
    });

    // 찾기
    on('cmp-find-open', 'click', () => cmpFindOpen('cmp-find-text'));
    on('cmp-find-text', 'input', () => cmpFind(true));
    on('cmp-find-case', 'change', () => cmpFind(true));
    on('cmp-find-prev', 'click', () => cmpFindGo(-1));
    on('cmp-find-next', 'click', () => cmpFindGo(1));
    on('cmp-find-close', 'click', cmpFindClose);
    on('cmp-find-text', 'keydown', (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); cmpFindGo(e.shiftKey ? -1 : 1); } });
    on('cmp-line', 'keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); cmpGoLine(); } });

    // 너비: 파일 목록, 양쪽 칸
    splitter(w$('cmp-files-split'), { pref: 'cmpFiles', min: 180, max: () => Math.min(1200, Math.max(180, cmpWin.innerWidth - 420)),
      at: (e) => e.clientX - w$('cmp-main').getBoundingClientRect().left, keys: { ArrowLeft: -20, ArrowRight: 20 }, cls: 'resizing-x', css: ['--cmp-files', 'px'] });
    splitter(w$('cmp-split'), { pref: 'cmpLeft', min: 15, max: () => 85,
      at: (e) => { const r = body.getBoundingClientRect(); return ((e.clientX - r.left - 68 - 23) / (body.clientWidth - 166)) * 100; },
      keys: { ArrowLeft: -3, ArrowRight: 3 }, cls: 'resizing-x', css: ['--cmp-left', ''] });

    on('cmp-confirm-yes', 'click', () => cmpReply(true));
    on('cmp-confirm-no', 'click', () => cmpReply(false));
    doc.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      if (cmpAnswer || !cmpDoc()) return;
      const line = e.target.closest('.cmp-row');
      if (line) cmpRowMenu(e, Number(line.dataset.i), e.target.closest('.c.r, .ln.rn') ? 'r' : 'l');
    });
    doc.addEventListener('mousedown', (e) => { if (!w$('cmp-menu').contains(e.target)) cmpMenuHide(false); }, true);
    cmpWin.addEventListener('blur', () => { if (cmpWin) cmpMenuHide(false); });
    on('cmp-menu', 'keydown', (e) => {
      const items = [...w$('cmp-menu').querySelectorAll('[role="menuitem"]:not([aria-disabled])')];
      const at = items.indexOf(doc.activeElement);
      const to = { ArrowDown: at + 1, ArrowUp: at - 1 + items.length, Home: 0, End: items.length - 1 }[e.key];
      if (to !== undefined) items[to % items.length].focus();
      else if ((e.key === 'Enter' || e.key === ' ') && at >= 0) items[at].click();
      else if (e.key === 'Escape' || e.key === 'Tab') cmpMenuHide(true);
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
    doc.addEventListener('keydown', moveButtonFocus);
    doc.addEventListener('keydown', scrollDialog);
    doc.addEventListener('keydown', pressKeyButton);
    dragDialogs(doc);
    // Esc: 묻는 중이면 취소, 찾기가 열려 있으면 닫기, 줄을 끌어 골라 두었으면 그것을 푼다(창은 닫지 않는다)
    doc.addEventListener('keydown', (e) => {
      if (e.isComposing) return;
      const d = cmpDoc();
      if (e.key === 'Escape') {
        e.preventDefault();
        if (cmpAnswer) cmpReply(false);
        else if (!cmpFindClose() && d && (d.sel || d.pick)) { d.sel = d.pick = null; cmpWin.getSelection().removeAllRanges(); cmpPaintSel(); cmpRenderFile(true); }
        return;
      }
      if (cmpAnswer || e.metaKey) return;
      const typing = /^(INPUT|SELECT)$/.test(e.target.tagName);
      const run = {
        'Ctrl+s': cmpSave, 'Ctrl+f': () => cmpFindOpen('cmp-find-text'), 'Ctrl+g': () => cmpFindOpen('cmp-line'),
        F3: () => cmpFindGo(1), 'Shift+F3': () => cmpFindGo(-1), F5: reload, 'Shift+F5': cmpAgain,
        F8: () => cmpGo(1), F7: () => cmpGo(-1), 'Alt+ArrowDown': () => cmpGoBlock(1), 'Alt+ArrowUp': () => cmpGoBlock(-1),
        'Alt+ArrowRight': typing ? null : () => { const k = d ? cmpBlockAt(d) : -1; if (k >= 0) cmpToggle(d, cmpRange(d.blocks[k])); },
      }[`${e.ctrlKey ? 'Ctrl+' : ''}${e.altKey ? 'Alt+' : ''}${e.shiftKey ? 'Shift+' : ''}${e.ctrlKey ? keyLetter(e).toLowerCase() : e.key}`];
      if (!run) return;
      e.preventDefault();
      if (!e.repeat || /^(F3|F7|F8|Arrow)/.test(e.key)) run();
    });
  }
  $('fv-compare').addEventListener('click', () => { const tab = fvTab(); if (tab) cmpStart(tab); });

  // ---- 열 너비: 열 제목의 오른쪽 경계를 끌어 바꾸고, 더블클릭하면 기본 너비로 되돌린다 ----
  const fvColPref = (side, key) => `col${side === 'local' ? 'Local' : 'Remote'}${key[0].toUpperCase()}${key.slice(1)}`;
  function fvApplyCols() {
    const hidden = [!prefs.fvTime && 'time', !prefs.fvMode && 'mode', !prefs.fvOwner && 'owner'].filter(Boolean);
    for (const side of ['local', 'remote']) {
      const widths = {};
      for (const th of fvPane(side).querySelectorAll('th[data-sort]')) {
        const w = widths[th.dataset.sort] = prefs[fvColPref(side, th.dataset.sort)];
        th.style.width = w ? `${w}px` : '';
      }
      Object.assign(fvPane(side).querySelector('.fv-table').style, P.tableWidth(widths, hidden));
    }
  }
  function fvAddGrip(side, th) {
    const grip = el('span', 'fv-grip');
    grip.title = T('끌어서 열 너비 조절 (더블클릭하면 기본 너비)');
    const key = fvColPref(side, th.dataset.sort);
    const nameTh = fvPane(side).querySelector('th[data-sort="name"]');
    const nameKey = fvColPref(side, 'name');
    let drag = null;   // {x, width, name, before}
    grip.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      drag = { x: e.clientX, width: th.offsetWidth, name: nameTh.offsetWidth, before: prefs };
      grip.setPointerCapture(e.pointerId);
      grip.classList.add('dragging');
    });
    grip.addEventListener('pointermove', (e) => {
      if (!drag || (e.clientX === drag.x && prefs === drag.before)) return;
      // 이름 열이 남는 폭을 채우고 있으면 지금 너비로 굳힌다. 그래야 경계가 마우스를 따라온다.
      prefs = { ...prefs, [nameKey]: prefs[nameKey] || P.clampCol(drag.name), [key]: P.clampCol(drag.width + e.clientX - drag.x) };
      fvApplyCols();
    });
    const end = (keep) => {
      if (!drag) return;
      const { before } = drag;
      drag = null;
      grip.classList.remove('dragging');
      if (prefs === before) return;
      if (keep) savePrefs({ [nameKey]: prefs[nameKey], [key]: prefs[key] });
      else { prefs = { ...prefs, [nameKey]: before[nameKey], [key]: before[key] }; fvApplyCols(); }
    };
    grip.addEventListener('pointerup', () => end(true));
    grip.addEventListener('pointercancel', () => end(false));
    grip.addEventListener('lostpointercapture', () => end(true));
    // 경계를 눌러도 정렬되지 않게 한다
    grip.addEventListener('click', (e) => e.stopPropagation());
    grip.addEventListener('dblclick', (e) => { e.stopPropagation(); setPref(key, P.DEFAULTS[key]); fvApplyCols(); });
    th.appendChild(grip);
  }

  // ---- 파일 탭 이벤트 ----
  for (const side of ['local', 'remote']) {
    const pane = fvPane(side);
    const list = pane.querySelector('.fv-list');
    const rowIndex = (e) => { const tr = e.target.closest('tr'); return tr && list.contains(tr) ? Number(tr.dataset.i) : -1; };
    list.addEventListener('click', (e) => { const i = rowIndex(e); if (i >= 0) fvSelect(side, i, e); });
    list.addEventListener('dblclick', (e) => { const i = rowIndex(e); if (i >= 0) fvActivate(side, i); });
    const findRow = typeAhead();
    list.addEventListener('keydown', (e) => {
      const tab = fvTab();
      if (!tab) return;
      const st = fvState(tab.sid)[side];
      const rows = fvRows(side, st);
      const goRow = (to, ev) => {
        const i = Math.max(0, Math.min(rows.length - 1, to));
        fvSelect(side, i, ev);
        const tr = list.querySelector(`tr[data-i="${i}"]`);
        if (tr) tr.scrollIntoView({ block: 'nearest' });
      };
      if (e.key === 'Enter') {
        e.preventDefault();
        const names = [...st.sel];
        if (names.length === 1) {
          const i = rows.findIndex((r) => !r.up && r.name === names[0]);
          if (i >= 0) fvActivate(side, i);
        } else if (names.length > 1) fvEnqueue(tab, side, names);
        else if (rows[st.cur] && rows[st.cur].up) fvGoUp(side);
      } else if (e.key === 'Backspace') { e.preventDefault(); fvGoUp(side); }
      else if (e.key === 'Delete') { e.preventDefault(); fvDelete(tab, side); }
      else if (e.key === 'F2') { e.preventDefault(); fvRename(tab, side); }
      else if (e.key === 'F5') { e.preventDefault(); fvLoad(tab.sid, side, st.path); }
      else if (e.key === 'F4' || ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === 'l') || (e.altKey && e.key.toLowerCase() === 'd')) {
        e.preventDefault();
        fvEditPath(side);
      }
      else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
        e.preventDefault();
        const r = (list.querySelector('tr.sel') || pane.querySelector('.fv-bar')).getBoundingClientRect();
        fvShowMenu(tab, side, r.left + 24, r.bottom);
      }
      else if (!e.altKey && ['ArrowDown', 'ArrowUp', 'Home', 'End', 'PageDown', 'PageUp'].includes(e.key)) {
        e.preventDefault();
        const tr = list.querySelector('tr');
        if (!tr) return;
        const page = Math.max(1, Math.floor(pane.querySelector('.fv-wrap').clientHeight / tr.offsetHeight) - 2);
        const to = { ArrowDown: st.cur + 1, ArrowUp: st.cur - 1, Home: 0, End: rows.length - 1, PageDown: st.cur + page, PageUp: st.cur - page }[e.key];
        goRow(to, e.shiftKey ? e : null);
      } else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && (e.code === 'KeyA' || e.key.toLowerCase() === 'a')) {
        // e.key만 보면 한글 입력 상태('ㅁ')나 Caps Lock('A')에서 놓친다. 자판 위치(e.code)로 본다.
        e.preventDefault();
        st.sel = new Set(rows.filter((x) => !x.up).map((x) => x.name));   // 보이는 것만
        fvUpdateSel(tab, side);
      } else {
        const i = findRow(e, rows.map((r) => r.name), st.cur);
        if (i !== null) e.preventDefault();
        if (i >= 0 && i !== null) goRow(i, null);
      }
    });
    // 오른쪽 클릭: 고른 줄 위면 고른 것 전부에, 아니면 그 줄만 골라 메뉴를 연다. 빈 곳은 현재 폴더의 메뉴.
    pane.querySelector('.fv-wrap').addEventListener('contextmenu', (e) => {
      const tab = fvTab();
      if (!tab || e.target.closest('thead')) return;
      e.preventDefault();
      const st = fvState(tab.sid)[side];
      const i = rowIndex(e);
      const row = i >= 0 ? fvRows(side, st)[i] : null;
      if (!row || row.up) { st.sel = new Set(); st.anchor = st.cur = -1; fvUpdateSel(tab, side); }
      else if (!st.sel.has(row.name)) fvSelect(side, i, null);
      list.focus({ preventScroll: true });
      fvShowMenu(tab, side, e.clientX, e.clientY);
    });
    // 끌어다 놓기: 반대쪽 칸으로만. 폴더 줄에 놓으면 그 폴더로 보낸다.
    list.addEventListener('dragstart', (e) => {
      const tab = fvTab();
      const i = rowIndex(e);
      if (!tab || i < 0) return;
      const st = fvState(tab.sid)[side];
      const row = fvRows(side, st)[i];
      if (!row || row.up) { e.preventDefault(); return; }
      if (!st.sel.has(row.name)) { st.sel = new Set([row.name]); st.anchor = st.cur = i; fvUpdateSel(tab, side); }
      e.dataTransfer.effectAllowed = 'copy';
      e.dataTransfer.setData('application/x-nineterm-files', JSON.stringify({ sid: tab.sid, from: side, names: [...st.sel] }));
    });
    const wrap = pane.querySelector('.fv-wrap');
    // 폴더 줄 위에 놓았으면 그 폴더의 경로
    const dropDir = (tab, e) => {
      const st = fvState(tab.sid)[side];
      const i = rowIndex(e);
      const row = i >= 0 ? fvRows(side, st)[i] : null;
      if (!row || !row.dir || row.up) return null;
      return side === 'local' ? (st.path === '' ? row.name : fvJoinLocal(st.path, row.name)) : fvJoinRemote(st.path, row.name);
    };
    // 목록 아래 빈 곳이나 열 제목을 누르면 초점이 .fv-wrap으로 가서 목록의 키(Ctrl+A, Del 등)가 듣지 않았다. 목록으로 넘긴다.
    wrap.addEventListener('focus', () => list.focus({ preventScroll: true }));
    wrap.addEventListener('dragover', (e) => {
      if (fvOsFiles(e, side)) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; pane.classList.add('drop'); return; }
      if (![...e.dataTransfer.types].includes('application/x-nineterm-files')) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = 'copy';
      pane.classList.add('drop');
    });
    wrap.addEventListener('dragleave', (e) => { if (!wrap.contains(e.relatedTarget)) pane.classList.remove('drop'); });
    wrap.addEventListener('drop', (e) => {
      pane.classList.remove('drop');
      const os = fvOsFiles(e, side);
      const raw = e.dataTransfer.getData('application/x-nineterm-files');
      if (!raw && !os) return;
      e.preventDefault();
      const tab = fvTab();
      if (os) { fvSendDrop(tab, dropDir(tab, e) || fvState(tab.sid).remote.path, e.dataTransfer.files); return; }
      let d;
      try { d = JSON.parse(raw); } catch (_) { return; }
      if (!tab || d.sid !== tab.sid || d.from === side || !Array.isArray(d.names)) return;
      fvEnqueue(tab, d.from, d.names.map(String), dropDir(tab, e));
    });
    const pathInput = pane.querySelector('.fv-path');
    pathInput.addEventListener('keydown', (e) => {
      if (e.isComposing) return;
      if (e.altKey && e.key === 'ArrowDown') { e.preventDefault(); fvShowHist(side); return; }
      if (e.key === 'Escape') {
        // 입력만 취소한다(AI 멈추기 등 앱 전체의 Esc로 넘기지 않음)
        e.preventDefault();
        e.stopPropagation();
        fvFocusList(side);
        fvEndEdit(side);
        return;
      }
      if (e.key !== 'Enter') return;
      e.preventDefault();
      const tab = fvTab();
      if (tab) fvLoad(tab.sid, side, e.target.value.trim());
      fvFocusList(side);
      fvEndEdit(side);
    });
    pathInput.addEventListener('blur', () => fvEndEdit(side));
    // 조각이 아닌 빈 곳을 누르면 글자 입력으로 바꾼다
    pane.querySelector('.fv-addr').addEventListener('click', (e) => {
      if (e.target.closest('button') || e.target === pathInput) return;
      fvEditPath(side);
    });
    // 열 제목: 누르면 그 열로 정렬, 다시 누르면 반대로
    for (const th of pane.querySelectorAll('th[data-sort]')) {
      const label = th.textContent;
      th.tabIndex = 0;
      th.title = T`${label} 차례로 정렬 (다시 누르면 반대로)`;
      const run = () => {
        const name = side === 'local' ? 'sortLocal' : 'sortRemote';
        const [key, dir] = prefs[name].split(':');
        setPref(name, `${th.dataset.sort}:${key === th.dataset.sort && dir === 'asc' ? 'desc' : 'asc'}`);
        const tab = fvTab();
        if (tab) fvRenderPane(tab, side);
      };
      fvAddGrip(side, th);
      th.addEventListener('click', run);
      th.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); run(); } });
    }
    pane.querySelector('.fv-up').addEventListener('click', () => fvGoUp(side));
    pane.querySelector('.fv-hist').addEventListener('click', () => fvShowHist(side));
    pane.querySelector('.fv-analyze').addEventListener('click', () => { const tab = fvTab(); if (tab) fvAnalyze(tab, side); });
    pane.querySelector('.fv-send').addEventListener('click', () => {
      const tab = fvTab();
      if (tab) fvEnqueue(tab, side, [...fvState(tab.sid)[side].sel]);
    });
  }
  for (const b of document.querySelectorAll('#files-view .fv-qbar [data-q]')) {
    b.addEventListener('click', () => {
      const tab = fvTab();
      if (!tab) return;
      fvState(tab.sid).qtab = b.dataset.q;
      fvRenderQueue(tab);
    });
  }
  $('fv-pause').addEventListener('click', () => {
    const tab = fvTab();
    if (!tab) return;
    const q = fvState(tab.sid);
    const start = q.paused || !fvPending(q);
    if (start && q.items.some((x) => x.status === 'wait' && x.hold)) {
      // 넣기만 한 항목을 보내기 시작한다
      if (!fvPending(q)) q.policy = null;
      for (const x of q.items) x.hold = false;
      q.paused = false;
    } else q.paused = !q.paused;
    fvRenderQueue(tab);
    if (!q.paused) fvPump(tab.sid);
  });
  $('fv-stop').addEventListener('click', () => { const tab = fvTab(); if (tab) api().transfer_stop(tab.sid); });
  $('fv-clear').addEventListener('click', () => {
    const tab = fvTab();
    if (!tab) return;
    const q = fvState(tab.sid);
    if (q.qtab === 'wait') q.items = q.items.filter((x) => x.status !== 'wait');
    else if (q.qtab === 'fail') q.items = q.items.filter((x) => x.status !== 'fail' && x.status !== 'cancel');
    else q.items = q.items.filter((x) => x.status !== 'done');
    updateFilesView(tab);
  });

  // ================= 접고 펴는 옆 창 =================
  // 접속 목록(왼쪽)과 AI 창(오른쪽)은 가장자리의 세로 탭으로 열고 닫는다.
  // 열고 닫으면 터미널 크기가 바뀌고, ResizeObserver가 xterm 크기를 다시 맞춘다.
  // 앱은 private_mode로 실행되어 localStorage가 남지 않으므로, 너비는 설정 DB에 저장한다.
  const AI_WIDTH_DEFAULT = 360;
  const AI_WIDTH_MIN = 260;

  function setLeft(open) {
    $('sidebar').hidden = !open;
    $('left-tab').setAttribute('aria-expanded', open ? 'true' : 'false');
    if (!open) focusTerm();
  }
  function setRight(open) {
    $('ai-panel').hidden = !open;
    $('ai-resizer').hidden = !open;
    $('right-tab').setAttribute('aria-expanded', open ? 'true' : 'false');
    // AI 창은 터미널 위에 겹쳐 뜬다. 제안 상자·상태 표시줄 내용이 가려지지 않게 오른쪽 여백을 준다.
    document.body.classList.toggle('ai-open', open);
    if (open) {
      $('right-tab').classList.remove('has-new');
      $('right-tab').title = T('AI 창 (열기/닫기)');
      $('right-tab').setAttribute('aria-label', T('AI 창'));
      const box = $('ai-logs');
      box.scrollTop = box.scrollHeight;
    } else {
      focusTerm();
    }
  }
  function rightOpen() { return !$('ai-panel').hidden; }
  // AI 창이 닫혀 있을 때 새 소식이 오면 탭에 표시한다(질문은 답해야 하므로 창을 연다).
  function noteAIActivity(kind, sid) {
    if (sid !== activeSid || rightOpen()) return;
    if (kind === 'question') { setRight(true); return; }
    if (['assistant', 'proposal', 'notice', 'error', 'result', 'decision', 'transferResult', 'filechange'].includes(kind)) {
      $('right-tab').classList.add('has-new');
      $('right-tab').title = T('AI 창 열기 (새 소식 있음)');
      $('right-tab').setAttribute('aria-label', T('AI 창 (새 소식 있음)'));
    }
  }

  $('left-tab').addEventListener('click', () => setLeft($('sidebar').hidden));
  // AI 탭: 제공사 정보(API 키 또는 주소)가 등록돼 있으면 AI 창을, 없으면 AI 설정 창을 연다.
  // 이미 열린 AI 창을 닫는 것은 등록 여부와 관계없이 그대로 한다.
  function aiProviderConfigured(st) {
    const p = st && st.providers.find((x) => x.id === st.provider);
    if (!p) return false;
    return p.needsKey ? !!p.hasKey : !!p.baseUrl;
  }
  $('right-tab').addEventListener('click', async () => {
    if (rightOpen()) { setRight(false); return; }
    const st = aiSettings || await loadAISettings();
    if (!aiProviderConfigured(st)) { openAISettings('general'); return; }
    setRight(true);
  });

  function maxAIWidth() { return Math.max(AI_WIDTH_MIN, window.innerWidth - 360); }
  function applyAIWidth(w, save) {
    const v = Math.round(Math.min(maxAIWidth(), Math.max(AI_WIDTH_MIN, Number(w) || AI_WIDTH_DEFAULT)));
    document.documentElement.style.setProperty('--ai-width', `${v}px`);
    if (save && apiReady) Promise.resolve(api().save_ui_prefs({ aiWidth: v })).catch(() => {});
    return v;
  }
  applyAIWidth(AI_WIDTH_DEFAULT, false);
  async function loadUIPrefs() {
    const res = await api().get_ui_prefs();
    if (res && res.ok && res.aiWidth) applyAIWidth(res.aiWidth, false);
    if (!res || !res.ok) return;
    autoNoticeOff = res.autoNoticeOff === 1;
    prefs = P.merge(res);
    applyPrefs(false);
    if (prefs.aiStart) setRight(true);
  }

  // 끌거나 화살표 키로 크기를 바꾸는 선. at(이벤트) -> 새 값, step: 화살표 키 하나의 변화
  function splitter(node, { pref, min, max, at, keys, cls, css }) {
    const put = (v, save) => {
      const n = Math.round(Math.min(max(), Math.max(min, v)));
      document.documentElement.style.setProperty(css[0], `${n}${css[1]}`);
      if (save) { setPref(pref, n); fitActive(); }
      return n;
    };
    node.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      node.setPointerCapture(e.pointerId);
      node.classList.add('dragging');
      document.body.classList.add('resizing', cls);
      let last = prefs[pref];
      const move = (ev) => { last = put(at(ev), false); };
      const up = () => {
        node.removeEventListener('pointermove', move);
        node.classList.remove('dragging');
        document.body.classList.remove('resizing', cls);
        put(last, true);
      };
      node.addEventListener('pointermove', move);
      node.addEventListener('lostpointercapture', up, { once: true });
    });
    node.addEventListener('dblclick', () => put(P.DEFAULTS[pref], true));
    node.addEventListener('keydown', (e) => {
      if (!(e.key in keys)) return;
      e.preventDefault();
      put(prefs[pref] + keys[e.key], true);
    });
  }
  splitter($('side-resizer'), { pref: 'sidebarWidth', min: 180, max: () => Math.min(800, Math.max(180, window.innerWidth - 360)),
    at: (e) => e.clientX - $('sidebar').getBoundingClientRect().left, keys: { ArrowLeft: -20, ArrowRight: 20 },
    cls: 'resizing-x', css: ['--side-width', 'px'] });
  splitter($('fv-split'), { pref: 'queueHeight', min: 15, max: () => 70,
    at: (e) => { const r = $('files-view').getBoundingClientRect(); return ((r.bottom - e.clientY) / r.height) * 100; },
    keys: { ArrowUp: 3, ArrowDown: -3 }, cls: 'resizing-y', css: ['--queue-height', '%'] });
  splitter($('fv-vsplit'), { pref: 'fvLeft', min: 15, max: () => 85,
    at: (e) => { const r = $('fv-vsplit').parentElement.getBoundingClientRect(); return ((e.clientX - r.left) / r.width) * 100; },
    keys: { ArrowLeft: -3, ArrowRight: 3 }, cls: 'resizing-x', css: ['--fv-left', ''] });

  // ================= 설정 창 =================
  // 바꾸는 즉시 미리 보이고, [저장]을 눌러야 남는다. [취소]·X·Esc는 연 때의 모습으로 되돌린다.
  const uiFields = [...document.querySelectorAll('#ui-form [data-pref]')];
  // 새 접속의 인코딩 목록은 접속 편집 창과 같다
  document.querySelector('[data-pref="newEncoding"]').replaceChildren(...[...$('f-encoding').options].map((o) => o.cloneNode(true)));
  const uiNames = [...uiFields.map((x) => x.dataset.pref), 'schemes', 'keys'];
  let uiKeys = {};        // 편집 중인 단축키(기본값과 다른 것만)
  let uiSaved = null;     // 창을 열 때의 값
  let uiSchemes = [];     // 편집 중인 내 색 구성표
  let fonts = null;       // [{name, mono, ko}]

  async function loadFonts() {
    if (fonts || !apiReady) return;
    const r = await Promise.resolve(api().list_fonts()).catch(() => null);
    fonts = r && r.ok ? r.items : [];
    const fill = (id, list) => $(id).replaceChildren(...list.map((f) => { const o = el('option'); o.value = f.name; return o; }));
    fill('fonts-mono', fonts.filter((f) => f.mono));
    fill('fonts-ko', fonts.filter((f) => f.ko));
    fill('fonts-all', fonts);
    if (uiSaved) uiHints();
  }
  function fillSchemes(sel, custom, none) {
    const opt = (id, name) => { const o = el('option', null, name); o.value = id; return o; };
    sel.replaceChildren(...(none ? [opt('', none)] : []), ...P.SCHEMES.map((s) => opt(s.id, s.name)),
      ...custom.map((s) => opt(s.id, T`내 색: ${s.name}`)));
  }
  function uiFill(values) {
    uiSchemes = values.schemes.map((s) => ({ ...s, colors: { ...s.colors } }));
    fillSchemes($('ui-scheme'), uiSchemes);
    for (const x of uiFields) {
      const v = values[x.dataset.pref];
      if (x.type === 'checkbox') x.checked = !!v;
      else x.value = String(v);
      // 목록에 없는 값(예: 다른 굵기)이면 기본값을 보인다
      if (x.tagName === 'SELECT' && x.selectedIndex < 0) x.value = String(P.DEFAULTS[x.dataset.pref]);
    }
    showSchemeEdit();
    uiKeys = { ...values.keys };
    drawKeys();
  }

  // ---- 단축키 칸 ----
  const KEY_TEXT = {
    find: T('터미널에서 찾기'), newConn: T('새 접속'), closeTab: T('탭 닫기'), dupTab: T('같은 접속으로 새 탭'), reconnect: T('다시 접속'),
    quick: T('접속 찾기 / 빠른 접속'), snippets: T('자주 쓰는 명령'), split: T('나란히 볼 탭 고르기'), nextPane: T('다음 칸으로'),
  };
  function drawKeys(warn) {
    const all = { ...TM.KEYS, ...uiKeys };
    $('ui-keys').replaceChildren(...Object.keys(TM.KEYS).flatMap((id) => {
      const label = el('label', null, KEY_TEXT[id]);
      const input = el('input');
      input.type = 'text';
      input.readOnly = true;
      input.id = `key-${id}`;
      label.htmlFor = input.id;
      input.value = all[id];
      input.placeholder = T('쓰지 않음');
      input.addEventListener('keydown', (e) => {
        if (['Tab', 'Escape', 'Enter'].includes(e.key)) return;
        e.preventDefault();
        e.stopPropagation();
        if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
        const combo = e.key === 'Backspace' || e.key === 'Delete' ? '' : TM.comboOf(e);
        const other = combo && TM.shortcutFor(combo, uiKeys);
        if (combo === '' && e.key !== 'Backspace' && e.key !== 'Delete') { drawKeys(T('쓸 수 없는 조합입니다.')); }
        else if (combo && TM.taken(combo)) drawKeys(T`${combo}은(는) 앱이 다른 일에 씁니다.`);
        else if (other && other !== id) drawKeys(T`${combo}은(는) '${KEY_TEXT[other]}'에 쓰고 있습니다.`);
        else { uiKeys = { ...uiKeys, [id]: combo }; uiPreview(); drawKeys(); }
        $(`key-${id}`).focus();
      });
      return [label, input];
    }));
    $('ui-keys-warn').textContent = warn || '';
  }
  const keyText = (id) => ({ ...TM.KEYS, ...prefs.keys })[id];
  const SHORTCUT_RUN = {
    find: () => openFind(),
    newConn: () => openEditor(null),
    closeTab: () => { if (activeSid) requestCloseTab(activeSid); },
    dupTab: () => { const t = tabs.get(activeSid); if (t) dupTab(t); },
    reconnect: () => { const t = tabs.get(activeSid); if (t) reconnectTab(t); },
    quick: () => { setLeft(true); $('conn-find').focus(); $('conn-find').select(); },
    snippets: () => { const t = tabs.get(activeSid); if (t) snippetMenu(t); },
    split: () => splitPick(),
    nextPane: () => nextPane(),
  };
  // 앱 단축키면 실행하고 true. 서버로는 보내지 않는다.
  function runShortcut(e) {
    if (!apiReady || e.isComposing || (e.getModifierState && e.getModifierState('AltGraph'))) return false;
    const combo = TM.comboOf(e);
    const n = /^Ctrl\+Alt\+([1-9])$/.exec(combo);
    const id = n ? '' : TM.shortcutFor(combo, prefs.keys);
    if (!n && !id) return false;
    if (e.repeat) return true;
    if (n) { const sid = [...tabs.keys()][Number(n[1]) - 1]; if (sid) activate(sid); }
    else SHORTCUT_RUN[id]();
    return true;
  }

  // ---- 저장된 호스트 키 ----
  async function loadHostKeys() {
    const r = await Promise.resolve(api().list_host_keys()).catch(() => null);
    const items = (r && r.items) || [];
    $('hostkey-empty').hidden = items.length > 0;
    $('hostkey-list').replaceChildren(...items.map((k) => {
      const li = el('li');
      const text = el('span', 'grow', k.host);
      text.appendChild(el('span', 'sub mono', `${k.algorithm} ${k.fingerprint}`));
      const del = el('button', null, T('지우기'));
      del.type = 'button';
      del.setAttribute('aria-label', T`${k.host} 키 지우기`);
      del.addEventListener('click', async () => {
        const ok = await confirmDialog({ title: T('저장된 호스트 키를 지울까요?'), lead: T('다음에 접속할 때 지문을 다시 확인합니다.'),
          body: [{ text: k.host, strong: true }, `${k.algorithm} ${k.fingerprint}`], yes: T('지우기'), key: 'D', danger: true });
        if (!ok) return;
        const x = await api().remove_host_key(k.id);
        if (!x.ok) $('ui-error').textContent = x.error || T('저장된 키를 지우지 못했습니다.');
        loadHostKeys();
      });
      li.append(text, del);
      return li;
    }));
  }
  // 입력 중이라 아직 올바르지 않은 칸은 지금 적용된 값을 쓴다.
  function uiRead() {
    const out = { ...prefs, schemes: uiSchemes, keys: uiKeys };
    for (const x of uiFields) {
      const name = x.dataset.pref;
      if (x.type === 'checkbox') out[name] = x.checked ? 1 : 0;
      else if (!x.checkValidity()) continue;
      else out[name] = typeof P.DEFAULTS[name] === 'number' ? Number(x.value) : x.value.trim();
    }
    return out;
  }
  function uiPreview() {
    const before = prefs.zoom;
    prefs = uiRead();
    if (prefs.zoom !== before) api().preview_zoom(prefs.zoom);
    applyPrefs(true);
    uiHints();
  }
  function uiHints() {
    $('ui-contrast').textContent = prefs.minContrast === 10 ? T('(끔)') : `(${prefs.minContrast / 10})`;
    const known = (n) => !n || !fonts || !fonts.length || fonts.some((f) => f.name.toLowerCase() === n.toLowerCase());
    const missing = [prefs.termFont, prefs.termFontKo, prefs.uiFont].filter((n) => !known(n));
    const wide = fonts && fonts.find((f) => f.name === prefs.termFont && !f.mono);
    $('ui-font-warn').textContent = missing.length ? T`설치된 글꼴에서 찾지 못했습니다: ${missing.join(', ')} (기본 글꼴로 보입니다)`
      : wide ? T('고정폭 글꼴이 아니어서 글자 간격이 어색하게 보일 수 있습니다.') : '';
    drawSample();
  }
  function drawSample() {
    const c = P.findScheme(prefs.scheme, prefs.schemes).colors;
    const box = $('ui-sample');
    const span = (text, fg, bold) => {
      const s = el('span', null, text);
      s.style.color = c[fg];
      if (bold) s.style.fontWeight = String(prefs.fontWeightBold);
      return s;
    };
    const cur = span(' ', 'background');
    cur.className = 'cur';
    const [w, h] = prefs.cursorStyle === 'bar' ? ['inset 2px 0 0', ''] : prefs.cursorStyle === 'underline' ? ['inset 0 -2px 0', ''] : ['', c.cursorColor];
    cur.style.background = h;
    cur.style.boxShadow = w ? `${w} ${c.cursorColor}` : '';
    box.replaceChildren(
      span('user@server', 'green', true), ':', span(T('~/로그'), 'blue', true), '$ ls ', cur, '\n',
      T('가나다라마바사아자차 │ 한글 10자\n'), T('abcdefghijklmnopqrst │ 영문 20자 ─┌┐└┘\n'),
      ...['red', 'green', 'yellow', 'blue', 'purple', 'cyan', 'white'].map((k) => span(`${P.COLOR_LABELS[k]} `, k)),
      ...['red', 'green', 'yellow', 'blue', 'purple', 'cyan'].map((k) => span(`${P.COLOR_LABELS[k]} `, `bright${k[0].toUpperCase()}${k.slice(1)}`)),
    );
    const st = box.style;
    st.background = c.background;
    st.color = c.foreground;
    st.fontFamily = P.fontFamily(prefs.termFont, prefs.termFontKo);
    st.fontSize = `${P.termFontPx(prefs.fontSize, prefs.zoom)}px`;
    st.lineHeight = String(prefs.lineHeight / 100 * 1.17);
    st.letterSpacing = `${prefs.letterSpacing}px`;
    st.fontWeight = String(prefs.fontWeight);
  }

  // ---- 내 색 구성표 ----
  function currentCustom() { return uiSchemes.find((s) => s.id === $('ui-scheme').value); }
  function showSchemeEdit() {
    const s = currentCustom();
    $('scheme-edit').hidden = !s;
    if (!s) return;
    $('scheme-name').value = s.name;
    $('scheme-colors').replaceChildren(...P.COLOR_KEYS.map((k) => {
      const lab = el('label');
      const inp = el('input');
      inp.type = 'color';
      inp.value = s.colors[k];
      inp.addEventListener('input', () => {
        const i = uiSchemes.findIndex((x) => x.id === s.id);
        if (i < 0) return;
        uiSchemes[i] = { ...uiSchemes[i], colors: { ...uiSchemes[i].colors, [k]: inp.value } };
        uiPreview();
      });
      lab.append(inp, P.COLOR_LABELS[k]);
      return lab;
    }));
  }
  function addScheme(name, colors) {
    if (uiSchemes.length >= 30) { $('ui-error').textContent = T('내 색 구성표는 30개까지 만들 수 있습니다.'); return; }
    const id = `my-${Date.now().toString(36)}${Math.floor(Math.random() * 1296).toString(36)}`;
    uiSchemes.push({ id, name, colors: { ...colors } });
    fillSchemes($('ui-scheme'), uiSchemes);
    $('ui-scheme').value = id;
    showSchemeEdit();
    uiPreview();
  }
  $('scheme-copy').addEventListener('click', () => {
    const s = P.findScheme($('ui-scheme').value, uiSchemes);
    addScheme([...T`${s.name} 복사`].slice(0, 40).join(''), s.colors);
  });
  $('scheme-name').addEventListener('change', () => {
    const i = uiSchemes.findIndex((x) => x.id === $('ui-scheme').value);
    const name = $('scheme-name').value.trim();
    if (i < 0) return;
    if (!name) { $('scheme-name').value = uiSchemes[i].name; return; }
    uiSchemes[i] = { ...uiSchemes[i], name };
    const id = uiSchemes[i].id;
    fillSchemes($('ui-scheme'), uiSchemes);
    $('ui-scheme').value = id;
    uiPreview();
  });
  $('scheme-delete').addEventListener('click', () => {
    uiSchemes = uiSchemes.filter((s) => s.id !== $('ui-scheme').value);
    fillSchemes($('ui-scheme'), uiSchemes);
    $('ui-scheme').value = P.DEFAULTS.scheme;
    showSchemeEdit();
    uiPreview();
  });
  let schemeIO = '';
  function openSchemeIO(kind) {
    schemeIO = kind;
    const out = kind === 'export';
    $('scheme-io').hidden = false;
    $('scheme-io-label').textContent = out ? T('아래 내용을 복사해 두세요(Windows Terminal의 색 구성표와 같은 형식).')
      : T('Windows Terminal 형식의 색 구성표 JSON을 붙여넣으세요.');
    $('scheme-io-ok').textContent = out ? T('복사') : T('추가');
    $('scheme-text').readOnly = out;
    $('scheme-text').value = out ? P.formatScheme(P.findScheme($('ui-scheme').value, uiSchemes)) : '';
    $('scheme-text').focus();
    if (out) $('scheme-text').select();
  }
  $('scheme-export').addEventListener('click', () => openSchemeIO('export'));
  $('scheme-import').addEventListener('click', () => openSchemeIO('import'));
  $('scheme-io-close').addEventListener('click', () => { $('scheme-io').hidden = true; });
  $('scheme-io-ok').addEventListener('click', async () => {
    const text = $('scheme-text').value;
    if (schemeIO === 'export') {
      const ok = await navigator.clipboard.writeText(text).then(() => true, () => false);
      notify(ok ? T('색 구성표를 복사했습니다.') : T('복사하지 못했습니다.'), ok ? 'info' : 'error');
      return;
    }
    const r = P.parseScheme(text);
    $('ui-error').textContent = r.error || '';
    if (r.error) return;
    $('scheme-io').hidden = true;
    addScheme(r.name, r.colors);
  });

  const uiTabs = [...document.querySelectorAll('#modal-ui-settings .set-tabs [role="tab"]')];
  function showUITab(t) {
    for (const x of uiTabs) {
      const on = x === t;
      x.setAttribute('aria-selected', on ? 'true' : 'false');
      x.tabIndex = on ? 0 : -1;
      $(x.dataset.panel).hidden = !on;
    }
    $(t.dataset.panel).closest('.dialog-body').scrollTop = 0;
    // 미리보기 글자는 터미널과 색을 고를 때만 보인다
    $('ui-sample').hidden = !['ui-p-term', 'ui-p-color'].includes(t.dataset.panel);
  }
  uiTabs.forEach((t, i) => {
    t.addEventListener('click', () => showUITab(t));
    t.addEventListener('keydown', (e) => {
      const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
      if (!step) return;
      e.preventDefault();
      const next = uiTabs[(i + step + uiTabs.length) % uiTabs.length];
      showUITab(next);
      next.focus();
    });
  });

  function openUISettings() {
    if (!apiReady || topModal()) return;
    uiSaved = prefs;
    $('ui-error').textContent = '';
    $('scheme-io').hidden = true;
    uiFill(prefs);
    $('modal-ui-settings').hidden = false;
    showUITab(uiTabs[0]);
    uiTabs[0].focus();
    uiHints();
    loadFonts();
    loadHostKeys();
  }
  function closeUISettings() {
    if (!uiSaved) return;
    const zoom = prefs.zoom;
    prefs = uiSaved;
    uiSaved = null;
    if (prefs.zoom !== zoom) api().preview_zoom(prefs.zoom);
    applyPrefs(false);
    $('modal-ui-settings').hidden = true;
  }
  $('btn-ui-settings').addEventListener('click', openUISettings);
  $('ui-cancel').addEventListener('click', closeUISettings);
  $('ui-defaults').addEventListener('click', () => {
    // 내가 만든 색 구성표는 지우지 않는다
    uiFill({ ...prefs, ...Object.fromEntries(uiFields.map((x) => [x.dataset.pref, P.DEFAULTS[x.dataset.pref]])), schemes: uiSchemes, keys: {} });
    uiPreview();
  });
  for (const x of uiFields) {
    x.addEventListener(x.type === 'text' ? 'change' : 'input', () => {
      if (x.id === 'ui-scheme') showSchemeEdit();
      uiPreview();
    });
  }
  $('ui-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const bad = uiFields.find((x) => !x.checkValidity());
    if (bad) {
      showUITab(uiTabs.find((t) => $(t.dataset.panel).contains(bad)));
      bad.reportValidity();
      return;
    }
    uiPreview();
    const values = prefs;
    const less = P.keepsLess(uiSaved, values);
    if (less.chats || less.audit) {
      const yes = await confirmDialog({
        title: T('기록을 줄일까요?'), lead: T('지운 기록은 되돌릴 수 없습니다.'), yes: T('줄이고 저장'), key: 'S', danger: true,
        body: [
          ...(less.audit ? [T`${values.auditKeep}일이 지난 감사 기록(명령, 파일 전송)을 지금 지웁니다.`] : []),
          ...(less.chats ? [T`접속마다 최근 채팅 ${values.chatKeep}개만 남깁니다. 넘는 채팅은 새 채팅이 생길 때 지웁니다.`] : []),
        ],
      });
      if (!yes || !uiSaved) return;
    }
    const ok = await savePrefs(Object.fromEntries(uiNames.map((n) => [n, values[n]])));
    if (!ok) { $('ui-error').textContent = T('저장하지 못했습니다. 글꼴이나 구성표 이름에 쓸 수 없는 글자가 있는지 확인하세요.'); return; }
    const langChanged = values.lang !== uiSaved.lang;
    uiSaved = values;
    closeUISettings();
    if (ok.auditPruned > 0) notify(T`오래된 감사 기록 ${ok.auditPruned}건을 지웠습니다.`);
    if (langChanged) notify(T('앱 언어는 앱을 다시 시작하면 바뀝니다.'));
  });

  // 경계선을 끌어 AI 창 너비를 바꾼다. 끄는 동안 터미널이 마우스를 가로채지 않게 한다.
  const resizer = $('ai-resizer');
  resizer.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    try { resizer.setPointerCapture(e.pointerId); } catch (_) { /* 합성 이벤트 등 */ }
    resizer.classList.add('dragging');
    document.body.classList.add('resizing');
    const right = $('ai-panel').getBoundingClientRect().right;
    const move = (ev) => applyAIWidth(right - ev.clientX, false);
    const up = (ev) => {
      try { resizer.releasePointerCapture(ev.pointerId); } catch (_) { /* 이미 해제됨 */ }
      resizer.removeEventListener('pointermove', move);
      resizer.removeEventListener('pointerup', up);
      resizer.removeEventListener('pointercancel', up);
      resizer.classList.remove('dragging');
      document.body.classList.remove('resizing');
      applyAIWidth($('ai-panel').getBoundingClientRect().width, true);
      fitActive();
    };
    resizer.addEventListener('pointermove', move);
    resizer.addEventListener('pointerup', up);
    resizer.addEventListener('pointercancel', up);
  });
  resizer.addEventListener('dblclick', () => { applyAIWidth(AI_WIDTH_DEFAULT, true); fitActive(); });
  // 키보드로도 조절: 경계선에 초점을 두고 ←/→
  resizer.tabIndex = 0;
  resizer.addEventListener('keydown', (e) => {
    const cur = $('ai-panel').getBoundingClientRect().width;
    if (e.key === 'ArrowLeft') applyAIWidth(cur + 20, true);
    else if (e.key === 'ArrowRight') applyAIWidth(cur - 20, true);
    else return;
    e.preventDefault();
  });
  window.addEventListener('resize', () => {
    const cur = $('ai-panel').getBoundingClientRect().width;
    if (rightOpen() && cur > maxAIWidth()) applyAIWidth(maxAIWidth(), false);
  });

  // ================= 터미널 도구: 찾기, 강조, 주소 =================
  // 화면에 남아 있는 줄 [from, to)를 글로 읽는다. 두 칸 글자가 있으면 글자 자리마다 칸 번호를 함께 둔다.
  function readRows(term, from, to) {
    const buf = term.buffer.active;
    const rows = [];
    for (let y = from; y < to; y += 1) {
      const line = buf.getLine(y);
      if (!line) break;
      const next = buf.getLine(y + 1);
      let text = line.translateToString(!(next && next.isWrapped));   // 다음 줄로 이어지면 끝의 빈칸도 글이다
      let map = null;
      if (/[^\x20-\x7e]/.test(text)) {
        const n = text.length;
        text = '';
        map = [];
        for (let x = 0; x < line.length && text.length < n; x += 1) {
          const cell = line.getCell(x);
          if (!cell || cell.getWidth() === 0) continue;
          const c = cell.getChars() || ' ';
          for (let i = 0; i < c.length; i += 1) map.push(x);
          text += c;
        }
      }
      rows.push({ text, map, wrapped: line.isWrapped });
    }
    return rows;
  }

  // ---- 찾기 (Ctrl+Shift+F) ----
  let findAt = null;   // 지금 골라 둔 자리 {row, col}
  let findTimer = null;
  function openFind() {
    const tab = tabs.get(activeSid);
    if (!tab) return;
    if (info(tab.sid).view !== 'terminal') setView('terminal');
    const picked = tab.term.getSelection();
    if (picked && !picked.includes('\n') && picked.length <= 200) $('find-text').value = picked;
    $('find-bar').hidden = false;
    $('find-text').focus();
    $('find-text').select();
    findAt = null;
    findGo(0);
  }
  function closeFind(focus) {
    if ($('find-bar').hidden) return;
    clearTimeout(findTimer);
    $('find-bar').hidden = true;
    findAt = null;
    if (focus) focusTerm();
  }
  // step: 1 아래, -1 위, 0 글자를 고치는 중(보이는 화면의 끝에서 가장 가까운 위쪽부터)
  function findGo(step) {
    const tab = tabs.get(activeSid);
    if (!tab) return;
    const { term } = tab;
    const buf = term.buffer.active;
    const q = $('find-text').value;
    const hits = q ? TM.find(TM.joinRows(readRows(term, 0, buf.length)), q,
      { caseSensitive: $('find-case').getAttribute('aria-pressed') === 'true', cols: term.cols }) : [];
    if (!hits.length) {
      $('find-count').textContent = q ? T('없음') : '';
      term.clearSelection();
      findAt = null;
      return;
    }
    const at = findAt || { row: buf.viewportY + term.rows, col: 0 };
    const after = (h) => h.row > at.row || (h.row === at.row && h.col > at.col);
    const same = hits.findIndex((h) => h.row === at.row && h.col === at.col);
    let i;
    if (step > 0 && findAt) { i = hits.findIndex(after); if (i < 0) i = 0; }
    else if (step === 0 && same >= 0) i = same;
    else { i = hits.findIndex((h) => after(h)); i = (i < 0 ? hits.length : i) - 1; if (i === same && same >= 0) i -= 1; if (i < 0) i = hits.length - 1; }
    const h = hits[i];
    findAt = { row: h.row, col: h.col };
    term.select(h.col, h.row, h.len);
    if (h.row < buf.viewportY || h.row >= buf.viewportY + term.rows) term.scrollToLine(Math.max(0, h.row - Math.floor(term.rows / 2)));
    $('find-count').textContent = `${i + 1}/${hits.length}${hits.length >= 5000 ? '+' : ''}`;
  }
  $('find-text').addEventListener('input', () => { clearTimeout(findTimer); findTimer = setTimeout(() => findGo(0), 150); });
  $('find-text').addEventListener('keydown', (e) => {
    if (e.key !== 'Enter' || e.isComposing) return;
    e.preventDefault();
    clearTimeout(findTimer);
    findGo(e.shiftKey ? -1 : 1);
  });
  $('find-next').addEventListener('click', () => findGo(1));
  $('find-prev').addEventListener('click', () => findGo(-1));
  $('find-close').addEventListener('click', () => closeFind(true));
  $('find-case').addEventListener('click', () => {
    const b = $('find-case');
    b.setAttribute('aria-pressed', b.getAttribute('aria-pressed') === 'true' ? 'false' : 'true');
    findGo(0);
  });

  // ---- 단어 강조: 보이는 줄에만 색을 입힌다. 터미널의 글과 AI가 읽는 글은 바꾸지 않는다 ----
  let hlParsed = { text: '', words: [] };
  function queueHighlights(tab) {
    if (tab.hlTimer || (!prefs.hlOn && !tab.hlMarks)) return;
    tab.hlTimer = setTimeout(() => {
      tab.hlTimer = null;
      if (tabs.get(tab.sid) === tab) drawHighlights(tab);
    }, 80);
  }
  function drawHighlights(tab) {
    const { term } = tab;
    const buf = term.buffer.active;
    const clear = () => { for (const m of tab.hlMarks || []) m.dispose(); tab.hlMarks = null; tab.hlKey = ''; };
    if (!prefs.hlOn || buf.type !== 'normal') { clear(); return; }
    if (tab.box.hidden) return;
    if (hlParsed.text !== prefs.hlWords) hlParsed = { text: prefs.hlWords, words: TM.parseWords(prefs.hlWords) };
    let from = buf.viewportY;
    for (let n = 0; n < 20 && from > 0 && buf.getLine(from).isWrapped; n += 1) from -= 1;
    const rows = readRows(term, from, Math.min(buf.length, buf.viewportY + term.rows));
    const key = [from, term.cols, prefs.hlWords, tab.schemeKey, ...rows.map((r) => r.text)].join('\n');
    if (key === tab.hlKey) return;   // 색을 입힌 일 자체가 다시 그리기를 부른다
    clear();
    tab.hlKey = key;
    tab.hlMarks = [];
    const colors = P.findScheme(connUI(tab.connId).scheme || prefs.scheme, prefs.schemes).colors;
    const cursor = buf.baseY + buf.cursorY;
    for (const line of TM.joinRows(rows, from)) {
      for (const h of TM.highlights(line.text, hlParsed.words)) {
        // 접힌 줄에 걸치면 줄마다 나눠 입힌다
        for (let i = h.from; i < h.to;) {
          const [row, col] = TM.cellAt(line, i);
          let j = i + 1;
          while (j < h.to && TM.cellAt(line, j)[0] === row) j += 1;
          const marker = term.registerMarker(row - cursor);
          if (marker) {
            tab.hlMarks.push(marker);
            term.registerDecoration({ marker, x: col, width: TM.span(line, i, j, term.cols).len, foregroundColor: colors[h.color === 'magenta' ? 'purple' : h.color] });
          }
          i = j;
        }
      }
    }
  }

  // 마우스가 놓인 자리의 http(s) 주소(없으면 ''). 앱은 주소를 열지 않고 복사만 한다.
  function urlUnder(tab, x, y) {
    const { term } = tab;
    const screen = tab.pane.querySelector('.xterm-screen');
    if (!screen) return '';
    const r = screen.getBoundingClientRect();
    const col = Math.floor((x - r.left) / (r.width / term.cols));
    const buf = term.buffer.active;
    const row = buf.viewportY + Math.floor((y - r.top) / (r.height / term.rows));
    if (col < 0 || col >= term.cols || row < 0 || row >= buf.length) return '';
    let from = row;
    while (from > 0 && row - from < 50 && buf.getLine(from).isWrapped) from -= 1;
    let to = row + 1;
    while (to < buf.length && to - row < 50 && buf.getLine(to).isWrapped) to += 1;
    const line = TM.joinRows(readRows(term, from, to), from)[0];
    const i = line ? TM.indexAt(line, row, col) : -1;
    return i < 0 ? '' : TM.urlAt(line.text, i);
  }

  // ---- 도구 메뉴 (상태 표시줄의 [도구], 터미널 오른쪽 클릭) ----
  function toolItems(tab) {
    const shown = splitShown();
    const si = info(tab.sid);
    return [
      { label: T('찾기…'), key: keyText('find'), mn: 'F', run: () => { if (tab.sid !== activeSid) activate(tab.sid); openFind(); } },
      { label: T('자주 쓰는 명령…'), key: keyText('snippets'), mn: 'Q', run: () => snippetMenu(tab) },
      { label: T('나란히 보기…'), key: keyText('split'), mn: 'E', disabled: tabs.size < 2, run: splitPick },
      ...(shown ? [
        ...(split.sids.length === 2 ? [{ label: split.rows ? T('좌우로 놓기') : T('위아래로 놓기'), mn: 'O', run: () => { split.rows = !split.rows; splitChanged(true); } }] : []),
        { label: syncOn ? T('동시 입력 끄기') : T('동시 입력 켜기…'), mn: 'I', run: askSync },
        { label: T('나란히 보기 끝내기'), mn: 'X', run: () => { split.sids = []; splitChanged(true); } },
      ] : []),
      { label: si.log ? T('세션 로그 끝내기') : T('세션 로그 저장…'), mn: 'G', disabled: tab.closed, run: () => toggleLog(tab) },
      ...(tab.transfer ? [{ label: T('SSH 터널…'), mn: 'T', disabled: tab.closed, run: () => openTunnels(tab) }] : []),
    ];
  }
  $('btn-tools').addEventListener('click', () => {
    const tab = tabs.get(activeSid);
    if (!tab) return;
    const r = $('btn-tools').getBoundingClientRect();
    showMenu(r.left, r.top - 4, toolItems(tab));
  });

  // ---- 세션 로그 ----
  async function toggleLog(tab) {
    if (info(tab.sid).log) { await api().log_stop(tab.sid); return; }
    const ok = await confirmDialog({
      title: T('세션 로그를 저장할까요?'),
      lead: T`지금부터 '${tab.name}' 터미널에 보이는 내용을 고른 파일에 저장합니다.`,
      body: [T('화면에 나온 비밀번호, 토큰 같은 비밀 정보도 파일에 남을 수 있습니다. 비밀번호를 묻는 줄의 답과 [AI 가리기] 중의 화면은 저장하지 않습니다.'),
        T('vim 같은 전체 화면 프로그램의 내용은 저장하지 않습니다. 탭을 닫거나 연결이 끊기면 저장도 끝납니다.')],
      yes: T('파일 고르기…'), key: 'S',
    });
    if (!ok || tab.closed) return;
    const r = await api().log_start(tab.sid, !!prefs.logTime);
    if (!r.ok && !r.cancelled) notify(r.error, 'error');
    focusTerm();
  }

  // 코어가 알리는 세션 상태: 세션 로그, 터미널의 현재 폴더, 터널
  function onSessionEvent(ev) {
    const si = info(ev.sid);
    const tab = tabs.get(ev.sid);
    if (ev.type === 'log') {
      const path = String(ev.path || '');
      si.log = ev.on ? path : '';
      addActivity(ev.sid, ev.on ? T`세션 로그 저장 시작: ${path}` : T`세션 로그 저장 끝: ${path}`, 'group');
      if (ev.error) { addActivity(ev.sid, String(ev.error), 'fail'); notify(String(ev.error), 'error'); }
    } else if (ev.type === 'tunnels') {
      const before = new Map((si.tunnels || []).map((t) => [t.id, t]));
      si.tunnels = Array.isArray(ev.items) ? ev.items : [];
      for (const t of si.tunnels) {
        const old = before.get(t.id);
        if (t.on && !(old && old.on)) addActivity(ev.sid, T`터널 열림: ${tunnelText(t)}`, 'ok');
        else if (t.error && !(old && old.error === t.error)) {
          addActivity(ev.sid, T`터널을 열지 못함: ${tunnelText(t)} — ${t.error}`, 'fail');
          if (!tab || tunnelTab !== tab) notify(T`터널을 열지 못했습니다: ${tunnelText(t)} — ${t.error}`, 'error');
        } else if (old && old.on && !t.on) addActivity(ev.sid, T`터널 닫힘: ${tunnelText(t)}`, 'sub');
        before.delete(t.id);
      }
      for (const t of before.values()) if (t.on) addActivity(ev.sid, T`터널 닫힘: ${tunnelText(t)}`, 'sub');
      if (tab && tunnelTab === tab) drawTunnels();
    } else if (ev.type === 'cwd') {
      si.cwd = typeof ev.path === 'string' && ev.path.startsWith('/') ? ev.path : '';
      if (tab && tab.transfer && si.cwd) followCwd(tab);
    }
    if (ev.sid === activeSid) updateStatus();
  }
  // SFTP 서버 칸이 터미널의 폴더를 따라간다(설정). 고른 파일이 있거나 경로를 입력하는 중이면 옮기지 않는다.
  function followCwd(tab) {
    const si = info(tab.sid);
    if (!prefs.fvFollow) { if (fvTab() === tab) fvRenderFoot(tab, 'remote'); return; }
    const st = fvState(tab.sid).remote;
    if (st.path === si.cwd || st.sel.size || st.loading) { if (fvTab() === tab) fvRenderFoot(tab, 'remote'); return; }
    if (fvTab() !== tab) { st.path = si.cwd; st.loaded = false; return; }   // 파일 탭을 열 때 읽는다
    if (fvPane('remote').querySelector('.fv-path').hidden) fvLoad(tab.sid, 'remote', si.cwd);
  }
  $('fv-cwd').addEventListener('click', () => {
    const tab = fvTab();
    if (tab && info(tab.sid).cwd) { fvLoad(tab.sid, 'remote', info(tab.sid).cwd); fvFocusList('remote'); }
  });

  // ---- SSH 터널 (사용자 전용) ----
  let tunnelTab = null;
  function tunnelText(t) {
    const to = `${String(t.host || '').includes(':') ? `[${t.host}]` : t.host}:${t.to_port}`;
    if (t.kind === 'dynamic') return T`동적 127.0.0.1:${t.port} (SOCKS5)`;
    return t.kind === 'remote' ? T`원격 서버 localhost:${t.port} → 내 PC에서 ${to}` : T`로컬 127.0.0.1:${t.port} → 서버에서 ${to}`;
  }
  async function openTunnels(tab) {
    tunnelTab = tab;
    $('tunnels-conn').textContent = `${tab.name} (${tab.label})`;
    $('tunnel-error').textContent = '';
    $('tn-save').checked = false;
    $('tn-save').disabled = !tab.connId;
    syncTunnelForm();
    $('modal-tunnels').hidden = false;
    $('tn-kind').focus();
    const r = await api().tunnel_list(tab.sid);
    if (r.ok && tunnelTab === tab) { info(tab.sid).tunnels = r.items; drawTunnels(); }
  }
  function closeTunnels() { tunnelTab = null; $('modal-tunnels').hidden = true; }
  const TN_HINT = {
    local: T('내 PC의 다른 프로그램이 127.0.0.1의 받는 포트로 연결하면 서버를 거쳐 그 주소로 갑니다. 예: 서버에서만 보이는 DB'),
    remote: T('서버의 localhost 포트로 들어온 연결을 내 PC에서 보이는 주소로 보냅니다. 서버의 다른 사용자도 그 포트를 쓸 수 있습니다.'),
    dynamic: T('브라우저 등에서 SOCKS5 프록시로 127.0.0.1의 받는 포트를 쓰면 서버를 거쳐 나갑니다.'),
  };
  function syncTunnelForm() {
    const kind = $('tn-kind').value;
    $('tn-dest').hidden = kind === 'dynamic';
    $('tn-hint').textContent = `${TN_HINT[kind]} ${T('터널은 암호로 보호되지 않으므로 이 PC의 다른 프로그램도 쓸 수 있습니다.')}`;
  }
  $('tn-kind').addEventListener('change', syncTunnelForm);
  function drawTunnels() {
    const tab = tunnelTab;
    if (!tab) return;
    const items = info(tab.sid).tunnels || [];
    $('tunnel-empty').hidden = items.length > 0;
    const run = async (call) => {
      const r = await Promise.resolve(call).catch(() => ({ ok: false, error: T('작업하지 못했습니다.') }));
      $('tunnel-error').textContent = r.ok ? '' : r.error;
    };
    $('tunnel-list').replaceChildren(...items.map((t) => {
      const li = el('li');
      const text = el('span', 'grow', tunnelText(t));
      if (t.saved) text.appendChild(el('span', 'sub', T('접속할 때마다 열기')));
      if (t.error) text.appendChild(el('span', 'sub bad', t.error));
      const set = el('button', null, t.on ? T('닫기') : T('열기'));
      const del = el('button', null, T('지우기'));
      set.type = del.type = 'button';
      set.setAttribute('aria-label', `${set.textContent}: ${tunnelText(t)}`);
      del.setAttribute('aria-label', `${del.textContent}: ${tunnelText(t)}`);
      set.addEventListener('click', () => run(api().tunnel_set(tab.sid, t.id, !t.on)));
      del.addEventListener('click', () => run(api().tunnel_remove(tab.sid, t.id)));
      li.append(el('span', `state${t.on ? ' on' : ''}`, t.on ? T('열림') : T('닫힘')), text, set, del);
      return li;
    }));
  }
  $('tunnel-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const tab = tunnelTab;
    if (!tab) return;
    const spec = { kind: $('tn-kind').value, port: $('tn-port').value, host: $('tn-host').value.trim() || '127.0.0.1', to_port: $('tn-to').value };
    const r = await api().tunnel_add(tab.sid, spec, $('tn-save').checked);
    $('tunnel-error').textContent = r.ok ? '' : r.error;
    if (r.ok) { $('tn-port').value = $('tn-to').value = ''; $('tn-port').focus(); }
  });
  $('tunnel-close').addEventListener('click', closeTunnels);
  $('btn-tunnels').addEventListener('click', () => { const t = tabs.get(activeSid); if (t) openTunnels(t); });

  // ---- 자주 쓰는 명령 (사용자 전용) ----
  // '붙여넣기'로 보내므로 AI 제안의 승인으로 쓰이지 않는다. 제어권이 사용자에게 있을 때만 넣는다.
  function snippetMenu(tab) {
    const items = prefs.snippets.map((s) => ({ label: s.name || s.text.split('\n')[0].slice(0, 40), key: s.enter ? T('바로 실행') : '', run: () => runSnippet(tab, s) }));
    if (items.length) items.push({ sep: true });
    items.push({ label: T('명령 관리…'), run: openSnippets });
    menuAtCenter(items);
  }
  async function runSnippet(tab, s) {
    const ready = (t) => !t.closed && info(t.sid).control === 'USER' && !info(t.sid).busy;
    if (!ready(tab)) { notify(T('연결이 끊겼거나 AI가 작업 중이라 넣을 수 없습니다.'), 'warn'); return; }
    const text = s.text.replace(/\n+$/, '');
    if (needPasteConfirm(tab, text)) {
      const lines = text.split('\n');
      const ok = await confirmDialog({ title: T('여러 줄을 붙여넣을까요?'), lead: T`'${tab.name}'에 줄바꿈이 든 내용을 붙여넣습니다. 줄마다 바로 실행될 수 있습니다.`,
        body: lines.slice(0, 20).concat(lines.length > 20 ? [T`… 외 ${lines.length - 20}줄`] : []), yes: T('붙여넣기'), key: 'P' });
      if (!ok || !ready(tab)) return;
    }
    for (const t of inputTabs(tab)) {
      t.pasteText(text);
      if (s.enter) enqueueInput(t.sid, 'paste', '\r');
      addActivity(t.sid, T`자주 쓰는 명령 넣음${s.enter ? T(' (Enter까지 보냄)') : ''}: ${s.name || text.split('\n')[0]}`, 'sent');
    }
    tab.term.focus();
  }
  let snList = [];
  let snAt = -1;       // 고치는 중인 항목(-1이면 새 명령)
  const snValue = () => ({ name: $('sn-name').value.trim(), text: $('sn-text').value.replace(/\r/g, ''), enter: $('sn-enter').checked });
  const snDirty = () => JSON.stringify(snValue()) !== JSON.stringify(snList[snAt] || { name: '', text: '', enter: false });
  function openSnippets() {
    snList = prefs.snippets.map((s) => ({ name: s.name, text: s.text, enter: s.enter }));
    showSnippet(snList.length ? 0 : -1);
    $('modal-snippets').hidden = false;
    $('sn-name').focus();
  }
  function showSnippet(i) {
    snAt = i;
    const s = snList[i] || { name: '', text: '', enter: false };
    $('sn-name').value = s.name;
    $('sn-text').value = s.text;
    $('sn-enter').checked = s.enter;
    $('snippet-error').textContent = '';
    $('snippet-delete').hidden = i < 0;
    $('snippet-list').replaceChildren(...snList.map((x, n) => {
      const li = el('li');
      li.tabIndex = 0;
      li.setAttribute('aria-selected', String(n === i));
      const text = el('span', 'sk-text');
      text.append(el('span', 'sk-name', x.name || x.text.split('\n')[0]), el('span', 'sk-desc', x.text.split('\n')[0]));
      li.appendChild(text);
      const go = async () => { if (n !== snAt && await leaveSnippet()) { showSnippet(n); $('snippet-list').children[n].focus(); } };
      li.addEventListener('click', go);
      li.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); go(); }
        const sib = e.key === 'ArrowDown' ? li.nextElementSibling : e.key === 'ArrowUp' ? li.previousElementSibling : null;
        if (sib) { e.preventDefault(); sib.focus(); }
      });
      return li;
    }));
  }
  async function leaveSnippet() {
    if (!snDirty()) return true;
    return confirmDialog({ title: T('저장하지 않은 내용이 있습니다'), body: [T('고친 내용을 버릴까요?')], yes: T('버리기'), key: 'D', danger: true });
  }
  async function leaveSnippets() { if (await leaveSnippet()) $('modal-snippets').hidden = true; }
  async function saveSnippets(list, at) {
    const ok = await savePrefs({ snippets: list });
    if (!ok) { $('snippet-error').textContent = T('저장하지 못했습니다. 명령에 쓸 수 없는 글자가 있는지 확인하세요.'); return; }
    prefs = { ...prefs, snippets: list };
    snList = list.map((s) => ({ ...s }));
    showSnippet(at);
  }
  $('snippet-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const v = snValue();
    if (!v.text.trim()) { $('snippet-error').textContent = T('명령을 입력하세요.'); return; }
    if (snAt < 0 && snList.length >= 100) { $('snippet-error').textContent = T('100개까지 저장할 수 있습니다.'); return; }
    const list = snAt < 0 ? [...snList, v] : snList.map((s, i) => (i === snAt ? v : s));
    await saveSnippets(list, snAt < 0 ? list.length - 1 : snAt);
  });
  $('snippet-new').addEventListener('click', async () => { if (await leaveSnippet()) { showSnippet(-1); $('sn-name').focus(); } });
  $('snippet-delete').addEventListener('click', async () => {
    const s = snList[snAt];
    if (!s) return;
    const ok = await confirmDialog({ title: T('명령을 지울까요?'), body: [{ text: s.name || s.text.split('\n')[0], strong: true }], yes: T('지우기'), key: 'D', danger: true });
    if (!ok) return;
    const list = snList.filter((x) => x !== s);
    await saveSnippets(list, Math.min(snAt, list.length - 1));
  });
  $('snippets-close').addEventListener('click', leaveSnippets);

  // ---- 접속 가져오기 ----
  let importItems = [];
  function openImport() {
    importItems = [];
    drawImport();
    $('import-note').textContent = T('가져올 곳을 고르세요. 비밀번호와 키 내용은 가져오지 않습니다.');
    $('import-error').textContent = '';
    $('import-group').value = '';
    $('import-user').value = prefs.newUser;
    $('modal-import').hidden = false;
    $('import-form').querySelector('[data-source]').focus();
  }
  function closeImport() { importItems = []; $('modal-import').hidden = true; }
  const importChecks = () => [...$('import-list').querySelectorAll('input')];
  function syncImport() {
    const all = importChecks();
    const n = all.filter((x) => x.checked).length;
    $('import-all').checked = !!n && n === all.length;
    $('import-ok').disabled = !n;
  }
  function drawImport() {
    $('import-found').hidden = !importItems.length;
    $('import-list').replaceChildren(...importItems.map((v, i) => {
      const li = el('li');
      const label = el('label', 'grow inline');
      const cb = el('input');
      cb.type = 'checkbox';
      cb.checked = !v.exists;   // 이름과 주소가 같은 접속이 있으면 고르지 않은 채로 둔다
      cb.dataset.i = String(i);
      cb.addEventListener('change', syncImport);
      const notes = [v.label, v.group && T`폴더: ${v.group}`, v.jumpName && T`점프 호스트: ${v.jumpName}`, v.tunnels && v.tunnels.length && T`터널 ${v.tunnels.length}개`,
        v.needUser && T('사용자 이름 없음'), v.exists && T('이미 있음')].filter(Boolean);
      label.append(cb, ` ${v.name}`, el('span', 'sub', notes.join(' · ')));
      li.appendChild(label);
      return li;
    }));
    syncImport();
  }
  for (const b of $('import-form').querySelectorAll('[data-source]')) {
    b.addEventListener('click', async () => {
      $('import-error').textContent = '';
      const r = await Promise.resolve(api().import_scan(b.dataset.source)).catch(() => ({ ok: false, error: T('읽지 못했습니다.') }));
      if (r.cancelled) return;
      importItems = r.ok ? r.items : [];
      $('import-error').textContent = r.ok ? '' : r.error;
      $('import-note').textContent = r.ok ? T`접속 ${importItems.length}개를 찾았습니다.${r.skipped ? T` 쓸 수 없는 항목 ${r.skipped}개는 뺐습니다.` : ''}` : '';
      drawImport();
    });
  }
  $('import-all').addEventListener('change', () => { for (const x of importChecks()) x.checked = $('import-all').checked; syncImport(); });
  $('import-close').addEventListener('click', closeImport);
  $('import-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    const picked = importChecks().filter((x) => x.checked).map((x) => importItems[Number(x.dataset.i)]);
    if (!picked.length) return;
    const user = $('import-user').value.trim();
    if (picked.some((v) => v.needUser) && !user) {
      $('import-error').textContent = T('사용자 이름이 없는 접속이 있습니다. 아래 칸에 사용자 이름을 적으세요.');
      $('import-user').focus();
      return;
    }
    const group = $('import-group').value.trim();
    const r = await api().import_save(picked.map((v) => ({ ...v, ...(v.needUser ? { username: user } : {}), ...(group ? { group } : {}) })));
    if (!r.ok) { $('import-error').textContent = r.error; return; }
    closeImport();
    notify(T`접속 ${r.count}개를 가져왔습니다.`);
    if (r.noJump && r.noJump.length) notify(T`점프 호스트를 찾지 못해 바로 접속하게 된 접속이 있습니다. 수정에서 점프 호스트를 고르세요: ${r.noJump.join(', ')}`, 'warn', 0);
    refreshList();
  });

  // ================= 알림 =================
  // 접속 목록과 상관없는 오류·경고는 화면 아래쪽 알림으로 보인다. 오류는 직접 닫을 때까지 남긴다.
  function notify(msg, kind = 'info', ms) {
    if (!msg) return;
    const box = $('toasts');
    const t = el('div', `toast ${kind}`);
    t.setAttribute('role', kind === 'error' ? 'alert' : 'status');
    t.appendChild(el('span', 'toast-text', msg));
    const x = el('button', null, '×');
    x.type = 'button';
    x.title = T('닫기');
    x.setAttribute('aria-label', T('알림 닫기'));
    x.addEventListener('click', () => t.remove());
    t.appendChild(x);
    box.appendChild(t);
    while (box.childElementCount > 4) box.firstElementChild.remove();
    const life = ms !== undefined ? ms : (kind === 'error' ? 0 : 6000);
    if (life > 0) setTimeout(() => t.remove(), life);
  }

  // ================= Windows 앱처럼: 단축 글자, 글자로 찾기 =================
  // 단축 글자를 붙인다: 영어는 글자에 밑줄, 한국어는 '삭제(D)'. 창의 버튼은 Alt+글자, 메뉴는 글자만 누른다.
  function setKeyLabel(node, label, letter) {
    const at = NT_I18N.LANG === 'en' ? label.toUpperCase().indexOf(letter) : -1;
    if (at >= 0) node.replaceChildren(label.slice(0, at), el('u', null, label[at]), label.slice(at + 1));
    else {
      const dots = label.endsWith('…') ? '…' : '';
      node.replaceChildren(`${dots ? label.slice(0, -1) : label}(`, el('u', null, letter), `)${dots}`);
    }
  }
  function setKeyButton(b, label, letter) {
    setKeyLabel(b, label, letter);
    b.dataset.mn = letter;
    b.setAttribute('aria-keyshortcuts', `Alt+${letter}`);
  }
  // 누른 자판의 영문 글자. 한글 입력 상태('ㅁ')에서도 같은 자리로 본다.
  const keyLetter = (e) => (/^Key[A-Z]$/.test(e.code) ? e.code[3] : '');
  // 목록마다 하나씩 만든다. 글자 키면 옮겨 갈 줄 번호(없으면 -1), 글자 키가 아니면 null.
  function typeAhead() {
    let text = '';
    let last = 0;
    return (e, names, cur) => {
      if (e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return null;
      const c = /^[\x21-\x7e]$/.test(e.key) ? e.key : keyLetter(e);
      const old = e.timeStamp - last > 1000;
      const add = c || (e.key === ' ' && text && !old ? ' ' : '');
      if (!add) return null;
      text = old ? add : text + add;
      last = e.timeStamp;
      return P.typeFind(names, text, cur);
    };
  }

  // ================= 확인 대화상자 (window.confirm 대신) =================
  // body: 문자열 또는 {text, strong} 목록. 결과는 true/false.
  let confirmResolve = null;
  // again: true이면 '다시 안 보기' 칸을 보인다(고른 값은 닫힌 뒤 $('confirm-again').checked로 읽는다).
  function confirmFill(b, lead, body) {
    b.replaceChildren();
    if (lead) b.appendChild(el('p', null, lead));
    const ul = el('ul');
    for (const item of body || []) {
      const li = el('li', null, typeof item === 'string' ? item : item.text);
      if (item && item.strong) li.className = 'strong';
      ul.appendChild(li);
    }
    b.appendChild(ul);
  }
  // key: 실행 버튼의 단축 글자(Alt+글자)
  function confirmDialog({ title, lead, body, yes, key, danger, again }) {
    if (confirmResolve) confirmResolve(false);
    $('confirm-title').textContent = title;
    confirmFill($('confirm-body'), lead, body);
    setKeyButton($('confirm-yes'), yes || T('확인'), key || 'Y');
    $('confirm-yes').className = danger ? 'danger-btn' : 'primary';
    $('confirm-dialog').classList.toggle('danger', !!danger);
    $('confirm-again').checked = false;
    $('confirm-again-row').hidden = !again;
    $('modal-confirm').hidden = false;
    $('confirm-no').focus();   // 기본 초점은 안전한 쪽(취소)
    return new Promise((resolve) => { confirmResolve = resolve; });
  }
  function closeConfirm(ok) {
    $('modal-confirm').hidden = true;
    const r = confirmResolve;
    confirmResolve = null;
    if (r) r(ok);
  }
  $('confirm-yes').addEventListener('click', () => closeConfirm(true));
  $('confirm-no').addEventListener('click', () => closeConfirm(false));

  // ================= 오른쪽 클릭 메뉴 =================
  // items: {label, key?, run, disabled?, danger?}, {label, sub: [items]}(하위 메뉴, 한 단계만) 또는 {sep: true}
  const SUB_DELAY = 250;   // 마우스가 잠깐 스친 항목 때문에 하위 메뉴가 열리고 닫히지 않게 한다
  let subTimer = 0;
  let menuReturn = null;   // 메뉴를 닫으면 초점을 돌려줄 곳(파일 탭 등 터미널이 아닌 곳에서 열었을 때)
  function showMenu(x, y, items) {
    const menu = $('ctx-menu');
    const prev = document.activeElement;
    menuReturn = prev && prev !== document.body && !prev.closest('.xterm') ? prev : null;
    clearTimeout(subTimer);
    fillMenu(menu, items);
    menu.hidden = false;
    const r = menu.getBoundingClientRect();
    menu.style.left = `${P.menuPos(x, r.width, window.innerWidth)}px`;
    menu.style.top = `${P.menuPos(y, r.height, window.innerHeight)}px`;
    const first = menuItems(menu)[0];
    if (first) first.focus();
  }
  const menuItems = (menu) => [...menu.querySelectorAll(':scope > li[role="menuitem"]:not([aria-disabled="true"])')];
  function fillMenu(menu, items) {
    menu.replaceChildren();
    for (const it of items) {
      const li = el('li');
      if (it.sep) { li.className = 'sep'; li.setAttribute('role', 'separator'); menu.appendChild(li); continue; }
      li.setAttribute('role', 'menuitem');
      li.tabIndex = -1;
      const label = el('span', null, it.label);
      if (it.mn) { setKeyLabel(label, it.label, it.mn); li.dataset.mn = it.mn; }
      li.appendChild(label);
      if (it.key) li.appendChild(el('span', 'key', it.key));
      if (it.danger) li.classList.add('danger');
      if (it.disabled) li.setAttribute('aria-disabled', 'true');
      if (it.sub) {
        const arrow = el('span', 'key', '▸');
        arrow.setAttribute('aria-hidden', 'true');
        const ul = el('ul');
        ul.hidden = true;
        ul.setAttribute('role', 'menu');
        ul.setAttribute('aria-label', it.label);
        fillMenu(ul, it.sub);
        li.append(arrow, ul);
        li.setAttribute('aria-label', it.label);
        li.setAttribute('aria-haspopup', 'menu');
        li.setAttribute('aria-expanded', 'false');
      }
      const run = () => {
        if (it.disabled) return;
        if (it.sub) { openSub(li, true); return; }
        hideMenu();
        it.run();
      };
      // 하위 메뉴의 항목에서 올라온 이벤트는 그 항목이 이미 처리했다
      const own = (e) => e.target.closest('li') === li;
      li.addEventListener('click', (e) => { if (own(e)) run(); });
      li.addEventListener('keydown', (e) => { if (own(e) && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); run(); } });
      if (menu.id === 'ctx-menu') {
        li.addEventListener('mouseenter', () => {
          clearTimeout(subTimer);
          subTimer = setTimeout(() => { if (it.sub && !it.disabled) openSub(li, false); else closeSub(); }, SUB_DELAY);
        });
      }
      menu.appendChild(li);
    }
  }
  function openSub(li, focus) {
    clearTimeout(subTimer);
    const ul = li.querySelector('ul');
    if (ul.hidden) {
      closeSub();
      ul.hidden = false;
      li.setAttribute('aria-expanded', 'true');
      // 오른쪽에 자리가 없으면 왼쪽으로 펼친다
      const [p, r] = [li.getBoundingClientRect(), ul.getBoundingClientRect()];
      const left = p.right + r.width <= window.innerWidth ? p.right : p.left - r.width;
      ul.style.left = `${Math.max(0, left)}px`;
      ul.style.top = `${Math.max(0, Math.min(p.top - 5, window.innerHeight - r.height - 4))}px`;
    }
    const first = focus && menuItems(ul)[0];
    if (first) first.focus();
  }
  // 열린 하위 메뉴를 닫는다. 그 안에 초점이 있었으면 부모 항목으로 옮긴다.
  function closeSub() {
    clearTimeout(subTimer);
    const li = $('ctx-menu').querySelector(':scope > li[aria-expanded="true"]');
    if (!li) return;
    if (li.querySelector('ul').contains(document.activeElement)) li.focus();
    li.querySelector('ul').hidden = true;
    li.setAttribute('aria-expanded', 'false');
  }
  function hideMenu() { clearTimeout(subTimer); $('ctx-menu').hidden = true; }
  function menuOpen() { return !$('ctx-menu').hidden; }
  document.addEventListener('mousedown', (e) => { if (menuOpen() && !$('ctx-menu').contains(e.target)) hideMenu(); }, true);
  window.addEventListener('blur', hideMenu);
  window.addEventListener('resize', hideMenu);
  const findItem = typeAhead();
  $('ctx-menu').addEventListener('keydown', (e) => {
    const cur = document.activeElement;
    const list = $('ctx-menu').contains(cur) ? cur.closest('ul') : $('ctx-menu');   // 하위 메뉴 안이면 그 메뉴
    const inSub = list !== $('ctx-menu');
    const items = menuItems(list);
    const i = items.indexOf(cur);
    if (e.key === 'ArrowRight' && !inSub && i >= 0 && cur.hasAttribute('aria-haspopup')) {
      e.preventDefault();
      openSub(cur, true);
    } else if (inSub && (e.key === 'ArrowLeft' || e.key === 'Escape')) {
      e.preventDefault();
      e.stopPropagation();
      closeSub();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!inSub) closeSub();
      const n = items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length];
      if (n) n.focus();
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      if (items.length) items[e.key === 'Home' ? 0 : items.length - 1].focus();
    } else if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      hideMenu();
      if (menuReturn && document.contains(menuReturn) && !menuReturn.closest('[hidden]')) menuReturn.focus();
      else focusTerm();
    } else if (!e.ctrlKey && !e.metaKey && !e.repeat && e.key !== 'Enter' && e.key !== ' ') {
      // 단축 글자가 있으면 바로 실행하고, 없는 메뉴(폴더 목록 등)는 그 글자로 시작하는 항목으로 간다
      const letter = keyLetter(e);
      const hit = letter && items.find((x) => x.dataset.mn === letter);
      if (hit) { e.preventDefault(); e.stopPropagation(); hit.click(); return; }
      if (items.some((x) => x.dataset.mn)) return;
      const n = findItem(e, items.map((x) => x.textContent), i);
      if (n !== null) e.preventDefault();
      if (n !== null && n >= 0) items[n].focus();
    }
  });

  // ---- 입력란과 고른 글자의 오른쪽 클릭 메뉴(브라우저 기본 메뉴는 bridge.js가 막는다) ----
  // 붙여넣기는 키보드와 같은 길(paste 이벤트)을 거쳐 AI 요청란의 이미지도 그대로 받는다.
  async function pasteInto(t) {
    const dt = new DataTransfer();
    try {
      for (const it of await navigator.clipboard.read()) {
        for (const type of it.types) {
          if (type === 'text/plain') dt.setData(type, await (await it.getType(type)).text());
          else if (type.startsWith('image/')) dt.items.add(new File([await it.getType(type)], 'image', { type }));
        }
      }
    } catch (_) {
      notify(T('클립보드를 읽지 못했습니다. Ctrl+V로 붙여넣으세요.'), 'warn');
      return;
    }
    if (!t.isConnected || t.disabled || t.readOnly) return;
    t.focus();
    const go = t.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
    const text = dt.getData('text/plain');
    if (go && text) document.execCommand('insertText', false, text);   // 되돌리기(Ctrl+Z)가 되게 넣는다
  }
  function showEditMenu(t, x, y) {
    t.focus();
    // 숫자 칸은 고른 범위를 알 수 없으므로 골랐다고 본다. 비밀번호는 복사하지 않는다.
    const picked = t.type !== 'password' && (t.selectionStart === null || t.selectionStart !== t.selectionEnd);
    const fixed = t.readOnly || t.disabled;
    const run = (cmd) => () => { t.focus(); document.execCommand(cmd); };
    showMenu(x, y, [
      { label: T('잘라내기'), key: 'Ctrl+X', mn: 'T', disabled: !picked || fixed, run: run('cut') },
      { label: T('복사'), key: 'Ctrl+C', mn: 'C', disabled: !picked, run: run('copy') },
      { label: T('붙여넣기'), key: 'Ctrl+V', mn: 'P', disabled: fixed, run: () => pasteInto(t) },
      { sep: true },
      { label: T('모두 선택'), key: 'Ctrl+A', mn: 'A', disabled: !t.value, run: () => { t.focus(); t.select(); } },
    ]);
  }
  document.addEventListener('contextmenu', (e) => {
    if (e.target.closest('.term-pane, .fv-wrap, .conn-item, .conn-group, .tab, #ctx-menu')) return;   // 자기 메뉴가 있는 곳
    const t = e.target.closest('input, textarea');
    if (t) {
      if (t.matches('textarea, [type="text"], [type="password"], [type="number"], [type="search"], .cm-textfield')) showEditMenu(t, e.clientX, e.clientY);
      return;
    }
    if (fe && e.target.closest('#fe-code .cm-content')) { feMenu(e.clientX, e.clientY); return; }
    const sel = window.getSelection();
    const text = sel.toString();
    if (!text || !sel.containsNode(e.target, true)) return;
    showMenu(e.clientX, e.clientY, [{ label: T('복사'), key: 'Ctrl+C', mn: 'C', run: () => {
      if (!document.execCommand('copy')) navigator.clipboard.writeText(text).catch(() => notify(T('복사하지 못했습니다.'), 'error'));
    } }]);
  });

  function showTermMenu(tab, x, y) {
    const sel = tab.term.hasSelection();
    const url = urlUnder(tab, x, y);
    showMenu(x, y, [
      ...(url ? [{ label: T('주소 복사'), key: url.length > 40 ? `${url.slice(0, 40)}…` : url, mn: 'U', run: () => {
        navigator.clipboard.writeText(url).catch(() => notify(T('복사하지 못했습니다.'), 'error'));
        tab.term.focus();
      } }, { sep: true }] : []),
      { label: T('복사'), key: 'Ctrl+Shift+C', mn: 'C', disabled: !sel, run: () => {
        copySelection(tab, true);
        tab.term.focus();
      } },
      { label: T('붙여넣기'), key: 'Ctrl+V', mn: 'P', disabled: tab.closed, run: () => pasteClipboard(tab) },
      { label: T('모두 선택'), mn: 'A', run: () => { tab.term.selectAll(); tab.term.focus(); } },
      { sep: true },
      ...toolItems(tab),
      { sep: true },
      { label: T('글자 크게'), key: 'Ctrl+=', mn: 'L', run: () => setFontSize(tab, termFontSize(tab) + 1) },
      { label: T('글자 작게'), key: 'Ctrl+-', mn: 'S', run: () => setFontSize(tab, termFontSize(tab) - 1) },
      { label: T`글자 기본 크기 (${P.DEFAULTS.fontSize})`, key: 'Ctrl+0', mn: 'D', run: () => setFontSize(tab, P.DEFAULTS.fontSize) },
      { sep: true },
      { label: T('화면 기록 지우기 (이 창에서만)'), mn: 'R', run: () => { tab.term.clear(); tab.term.focus(); } },
    ]);
  }

  // ================= 모달: 오른쪽 위 닫기(X) 버튼 =================
  // X는 각 창의 [취소]/[닫기]와 똑같이 동작한다(확인 창·호스트 키·동의 창에서는 거부).
  for (const id of ['edit-cancel', 'secret-cancel', 'hk-reject', 'hkc-close', 'consent-no', 'ais-cancel',
    'audit-close', 'viewer-close', 'image-close', 'confirm-no', 'ui-cancel', 'fvname-cancel', 'fvperm-cancel',
    'auth-cancel', 'tunnel-close', 'snippets-close', 'import-close', 'fe-close']) {
    const x = el('button', 'dialog-x', '×');
    x.type = 'button';
    x.title = T('닫기 (Esc)');
    x.setAttribute('aria-label', T('닫기'));
    x.addEventListener('click', () => $(id).click());
    $(id).closest('.dialog').prepend(x);
  }

  // ================= 모달: 초점 가두기와 되돌리기 =================
  // 모달이 열려 있는 동안 Tab으로 뒤쪽 터미널·버튼에 초점이 가지 않게 하고, 닫히면 원래 자리로 돌린다.
  const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';
  function topModal() {
    const open = [...document.querySelectorAll('.modal')].filter((m) => !m.hidden);
    return open.length ? open[open.length - 1] : null;
  }
  function visibleFocusables(root) {
    return [...root.querySelectorAll(FOCUSABLE)].filter((x) => x.offsetParent !== null || x === document.activeElement);
  }
  let focusBeforeModal = null;
  document.addEventListener('focusin', (e) => {
    if (!e.target.closest('.modal') && !e.target.closest('#ctx-menu')) focusBeforeModal = e.target;
  });
  document.addEventListener('keydown', (e) => {
    if (e.key !== 'Tab') return;
    const m = topModal();
    if (!m) return;
    const list = visibleFocusables(m);
    if (!list.length) { e.preventDefault(); return; }
    const i = list.indexOf(document.activeElement);
    if (i < 0 || (e.shiftKey && i === 0) || (!e.shiftKey && i === list.length - 1)) {
      e.preventDefault();
      list[e.shiftKey ? list.length - 1 : 0].focus();
    }
  }, true);
  // 창 아래 버튼 줄([취소] [삭제] 등)에서는 ←→로도 옮긴다. 초점만 옮기고 누르지는 않는다.
  function moveButtonFocus(e) {
    if ((e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') || e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
    const cur = e.target.closest && e.target.closest('.modal .buttons button');
    if (!cur) return;
    e.preventDefault();
    const list = [...cur.closest('.buttons').querySelectorAll('button:not([disabled])')].filter((b) => b.offsetParent !== null);
    const next = list[list.indexOf(cur) + (e.key === 'ArrowRight' ? 1 : -1)];
    if (next) next.focus();
  }
  document.addEventListener('keydown', moveButtonFocus);
  // 아래 버튼에 초점이 있어도 ↑↓, PageUp/PageDown으로 창의 내용을 스크롤한다(버튼은 스크롤 영역 밖에 있다).
  function scrollDialog(e) {
    if (e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
    const cur = e.target.closest && e.target.closest('.modal .buttons button');
    const body = cur && [...cur.closest('.dialog').querySelectorAll('.dialog-body')].find((b) => b.offsetParent !== null);
    if (!body) return;
    const page = body.clientHeight * 0.9;
    const dy = { ArrowUp: -40, ArrowDown: 40, PageUp: -page, PageDown: page }[e.key];
    if (!dy) return;
    e.preventDefault();
    body.scrollTop += dy;
  }
  document.addEventListener('keydown', scrollDialog);
  // Alt+글자: 떠 있는 창의 단축 글자 버튼을 누른다(누르고 있는 키의 반복은 무시)
  function pressKeyButton(e) {
    if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || e.repeat || menuOpen()) return;
    const open = [...e.currentTarget.querySelectorAll('.modal:not([hidden])')].pop();
    const letter = keyLetter(e);
    if (!open || !letter) return;
    const b = [...open.querySelectorAll(`.buttons button[data-mn="${letter}"]:not([disabled])`)].find((x) => x.offsetParent !== null);
    if (b) { e.preventDefault(); b.click(); }
  }
  document.addEventListener('keydown', pressKeyButton);
  const fixedKeys = { 'fe-save': 'S', 'snippet-delete': 'D', 'hkc-forget': 'K', 'edit-save': 'S', 'edit-save-connect': 'C', 'hk-accept': 'T', 'consent-yes': 'A', 'ui-defaults': 'R', 'skill-delete': 'D' };
  for (const [id, letter] of Object.entries(fixedKeys)) setKeyButton($(id), $(id).textContent, letter);
  for (const [root, letter] of [['auth-form', 'O'], ['tunnel-form', 'A'], ['snippet-form', 'S'], ['import-form', 'I'], ['secret-form', 'C'], ['ai-settings-form', 'S'], ['guide-form', 'S'], ['skill-form', 'S'], ['ui-form', 'S'], ['fvperm-form', 'C']]) {
    const b = [...$(root).elements].find((x) => x.type === 'submit');   // 폼 밖(form 속성)에 둔 버튼도 찾는다
    setKeyButton(b, b.textContent, letter);
  }
  // 창의 제목을 끌어 옮긴다. 제목이 화면 밖으로 나가지 않게 하고, 닫았다 열면 가운데로 돌아온다.
  function dragDialogs(doc) {
    for (const m of doc.querySelectorAll('.modal')) {
      const box = m.querySelector('.dialog');
      const head = doc.getElementById(box.getAttribute('aria-labelledby'));
      let at = [0, 0];
      let from = null;
      const put = (x, y) => { at = [x, y]; box.style.transform = x || y ? `translate(${x}px, ${y}px)` : ''; };
      head.classList.add('dialog-title');
      head.addEventListener('pointerdown', (e) => {
        if (e.button !== 0) return;
        const r = head.getBoundingClientRect();
        from = { x: e.clientX, y: e.clientY, at, r };
        head.setPointerCapture(e.pointerId);
      });
      head.addEventListener('mousedown', (e) => e.preventDefault());   // 버튼이나 입력란의 초점을 빼앗지 않는다
      head.addEventListener('pointermove', (e) => {
        if (!from) return;
        const { innerWidth: w, innerHeight: h } = doc.defaultView;
        const keep = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
        put(from.at[0] + keep(e.clientX - from.x, 80 - from.r.right, w - 80 - from.r.left),
          from.at[1] + keep(e.clientY - from.y, 4 - from.r.top, h - 4 - from.r.bottom));
      });
      for (const type of ['pointerup', 'pointercancel']) head.addEventListener(type, () => { from = null; });
      new MutationObserver(() => { if (m.hidden) { from = null; put(0, 0); } }).observe(m, { attributes: true, attributeFilter: ['hidden'] });
    }
  }
  dragDialogs(document);
  const modalObserver = new MutationObserver((list) => {
    // 새로 연 창은 내용의 맨 위부터 보인다
    for (const { target: m } of list) if (!m.hidden) for (const b of m.querySelectorAll('.dialog-body')) b.scrollTop = 0;
    if (topModal()) return;
    const t = focusBeforeModal;
    if (t && document.contains(t) && t.offsetParent !== null) t.focus();
    else focusTerm();
  });
  document.querySelectorAll('.modal').forEach((m) => modalObserver.observe(m, { attributes: true, attributeFilter: ['hidden'] }));

  // ================= 비밀번호 입력란: 보기 토글, Caps Lock 경고 =================
  const pwInputs = [];
  function enhancePassword(input) {
    const wrap = el('span', 'pw-wrap');
    input.parentNode.insertBefore(wrap, input);
    wrap.appendChild(input);
    const btn = el('button', 'pw-toggle', T('보기', 'pw'));
    btn.type = 'button';
    btn.setAttribute('aria-pressed', 'false');
    btn.title = T('입력한 글자 보기/숨기기 (저장된 값은 보이지 않습니다)');
    wrap.appendChild(btn);
    const caps = el('p', 'caps-warn', T('Caps Lock이 켜져 있습니다.'));
    caps.hidden = true;
    wrap.after(caps);
    const setShow = (on) => {
      input.type = on ? 'text' : 'password';
      btn.textContent = on ? T('숨기기') : T('보기', 'pw');
      btn.setAttribute('aria-pressed', on ? 'true' : 'false');
    };
    btn.addEventListener('click', () => { setShow(input.type === 'password'); input.focus(); });
    const capsCheck = (e) => { if (e.getModifierState) caps.hidden = !e.getModifierState('CapsLock'); };
    input.addEventListener('keydown', capsCheck);
    input.addEventListener('keyup', capsCheck);
    input.addEventListener('blur', () => { caps.hidden = true; });
    const syncDisabled = () => { btn.disabled = input.disabled; };
    new MutationObserver(syncDisabled).observe(input, { attributes: true, attributeFilter: ['disabled'] });
    syncDisabled();
    pwInputs.push({ setShow, caps });
  }
  function resetPasswordViews() { for (const p of pwInputs) { p.setShow(false); p.caps.hidden = true; } }
  ['f-password', 'f-passphrase', 'secret-value', 'ais-key'].forEach((id) => enhancePassword($(id)));


  // 터미널 밖(목록, AI 창 등)에 초점이 있어도 Ctrl+Tab으로 탭을 바꾼다.
  document.addEventListener('keydown', (e) => {
    // 터미널 안에서 누른 Ctrl+Tab은 xterm 키 처리기가 이미 처리하고 preventDefault 했다.
    if (e.ctrlKey && !e.altKey && e.key === 'Tab' && !e.defaultPrevented && !topModal()) {
      e.preventDefault();
      cycleTab(e.shiftKey ? -1 : 1);
    }
    if (!e.defaultPrevented && !topModal() && !menuOpen() && runShortcut(e)) e.preventDefault();
    // 터미널 안의 Ctrl+,는 서버로 보내지 않는다(터미널에서는 뜻이 없는 키).
    if (e.ctrlKey && !e.altKey && !e.shiftKey && e.key === ',' && !topModal()) {
      e.preventDefault();
      openUISettings();
    }
  });

  // 외부로 나가는 링크와 새 창을 막는다.
  document.addEventListener('click', (e) => {
    const a = e.target.closest && e.target.closest('a[href]');
    if (a) e.preventDefault();
  }, true);
  window.open = () => null;

  window.addEventListener('pywebviewready', () => {
    apiReady = true;
    pumpInput();
    pumpAck();
    refreshList();
    loadAISettings();
    loadUIPrefs();
  });

  return { onOutput, onEvent };
})();
