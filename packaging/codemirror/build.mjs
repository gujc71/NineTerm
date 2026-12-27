// CodeMirror를 파일 하나로 묶어 web/vendor/에 넣는다. 버전을 올리거나 언어를 더할 때만 실행한다.
//   cd packaging\codemirror
//   npm ci --ignore-scripts
//   node build.mjs
// 만드는 것: web/vendor/codemirror.js, LICENSE.codemirror, VERSIONS.txt의 codemirror 줄
import { build } from 'esbuild';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const vendor = path.join(here, '..', '..', 'web', 'vendor');
const result = await build({
  absWorkingDir: here,
  entryPoints: ['entry.js'],
  outfile: path.join(vendor, 'codemirror.js'),
  bundle: true,
  minify: true,
  format: 'iife',
  globalName: 'NT_CM',
  target: 'es2022',
  legalComments: 'none',
  metafile: true,
  banner: { js: '/* CodeMirror 6 (MIT). packaging/codemirror/build.mjs로 만든 파일. 직접 고치지 않는다. */' },
  footer: { js: "if (typeof module !== 'undefined') module.exports = NT_CM;" },
});

// 실제로 묶음에 들어간 패키지만 라이선스를 모은다
const used = new Set();
for (const out of Object.values(result.metafile.outputs)) {
  for (const [file, { bytesInOutput }] of Object.entries(out.inputs)) {
    const m = bytesInOutput > 0 && file.match(/node_modules\/((?:@[^/]+\/)?[^/]+)\//);
    if (m) used.add(m[1]);
  }
}
const parts = [...used].sort().map((name) => {
  const dir = path.join(here, 'node_modules', name);
  const { version, license } = JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8'));
  if (license !== 'MIT') throw new Error(`라이선스를 확인하세요: ${name} ${license}`);
  return { id: `${name} ${version}`, text: fs.readFileSync(path.join(dir, 'LICENSE'), 'utf8').trim() };
});
const byText = new Map();
for (const { id, text } of parts) byText.set(text, [...(byText.get(text) || []), id]);
fs.writeFileSync(path.join(vendor, 'LICENSE.codemirror'),
  `${[...byText].map(([text, ids]) => `${ids.join('\n')}\n\n${text}`).join(`\n\n${'-'.repeat(40)}\n\n`)}\n`);

const list = path.join(vendor, 'VERSIONS.txt');
const view = parts.find((p) => p.id.startsWith('@codemirror/view ')).id;
const rest = fs.readFileSync(list, 'utf8').split(/\r?\n/).filter((l) => l && !l.startsWith('codemirror 6'));
rest.splice(-1, 0, `codemirror 6 (MIT) ${view}, packages: LICENSE.codemirror, bundle: packaging/codemirror`);
fs.writeFileSync(list, `${rest.join('\n')}\n`);
console.log(`${parts.length}개 패키지, ${Math.round(fs.statSync(path.join(vendor, 'codemirror.js')).size / 1024)}KB`);
