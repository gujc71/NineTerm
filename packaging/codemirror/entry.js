// web/vendor/codemirror.js에 넣을 것만 골라 내보낸다(전역 이름 NT_CM). web/editor.js가 쓴다.
export { EditorState, EditorSelection, Compartment, ChangeSet, Text } from '@codemirror/state';
export { EditorView, keymap, lineNumbers, highlightSpecialChars } from '@codemirror/view';
export { StreamLanguage, syntaxHighlighting, indentUnit } from '@codemirror/language';
export { classHighlighter, tags, highlightCode } from '@lezer/highlight';
export { search, searchKeymap, openSearchPanel } from '@codemirror/search';
export { selectAll, history, historyKeymap, defaultKeymap, undo, redo, undoDepth, redoDepth, indentMore, indentLess } from '@codemirror/commands';

export { yaml } from '@codemirror/lang-yaml';
export { json } from '@codemirror/lang-json';
export { python } from '@codemirror/lang-python';
export { javascript } from '@codemirror/lang-javascript';
export { java } from '@codemirror/lang-java';
export { go } from '@codemirror/lang-go';
export { rust } from '@codemirror/lang-rust';
export { cpp } from '@codemirror/lang-cpp';
export { php } from '@codemirror/lang-php';
export { sql } from '@codemirror/lang-sql';
export { html } from '@codemirror/lang-html';
export { css } from '@codemirror/lang-css';
export { xml } from '@codemirror/lang-xml';
export { markdown } from '@codemirror/lang-markdown';

export { shell } from '@codemirror/legacy-modes/mode/shell';
export { toml } from '@codemirror/legacy-modes/mode/toml';
export { properties } from '@codemirror/legacy-modes/mode/properties';
export { nginx } from '@codemirror/legacy-modes/mode/nginx';
export { dockerFile } from '@codemirror/legacy-modes/mode/dockerfile';
export { powerShell } from '@codemirror/legacy-modes/mode/powershell';
export { ruby } from '@codemirror/legacy-modes/mode/ruby';
export { perl } from '@codemirror/legacy-modes/mode/perl';
export { lua } from '@codemirror/legacy-modes/mode/lua';
export { diff } from '@codemirror/legacy-modes/mode/diff';
