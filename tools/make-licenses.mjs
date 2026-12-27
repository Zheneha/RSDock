// licenses.html（RSDock と、exe に入っている部品のライセンス）を作る。
//   node tools/make-licenses.mjs          作り直す
//   node tools/make-licenses.mjs --check  今の依存と合っているか確かめる（違えば終了コード 1。build.ps1 が使う）
// 部品は cargo metadata で拾う: Cargo.lock の依存と、Rust の標準ライブラリの依存（どちらも Windows 用だけ。
// ビルド中に動くだけの部品は除く）。ライセンス文が見つからない部品があれば、止まる。
// Rust には rust-src が要る（rustup component add rust-src）。
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

const TARGET = 'x86_64-pc-windows-gnu';
const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, 'licenses.html');
const bin = path.join(process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'), 'bin');
const run = (exe, args, env) =>
  execFileSync(path.join(bin, exe), args, { encoding: 'utf8', cwd: root, maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, ...env } }).trim();
const norm = (s) => s.replace(/^\uFEFF/, '').replace(/\r\n/g, '\n').replace(/[ \t]+$/gm, '').replace(/^\n+|\s+$/g, '');
const read = (...p) => norm(fs.readFileSync(path.join(...p), 'utf8'));

// ---- 部品を拾う --------------------------------------------------------

function deps(manifest, start, extra = [], env) {
  const m = JSON.parse(run('cargo.exe', ['metadata', '--offline', '--locked', '--format-version', '1', '--filter-platform', TARGET, '--manifest-path', manifest, ...extra], env));
  const pkgs = new Map(m.packages.map((p) => [p.id, p]));
  const nodes = new Map(m.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const walk = (id) => {
    if (seen.has(id)) return;
    seen.add(id);
    for (const d of nodes.get(id).deps) {
      const macro = pkgs.get(d.pkg).targets.some((t) => t.kind.includes('proc-macro'));
      if (!macro && d.dep_kinds.some((k) => k.kind === null)) walk(d.pkg);
    }
  };
  const first = m.packages.find((p) => p.name === start);
  walk(first.id);
  seen.delete(first.id);
  return [...seen].map((id) => pkgs.get(id)).sort((a, b) => (a.name < b.name ? -1 : 1));
}

const texts = new Map(); // 中身 → { id, title, text }
/** ライセンス文を登録して、ページ内の id を返す。同じ文は 1 つにまとめる。 */
function addText(title, text, key = text) {
  key = key.replace(/\s+/g, ' ').trim();
  if (!texts.has(key)) texts.set(key, { id: `text-${texts.size + 1}`, title, text });
  return texts.get(key).id;
}
/** MIT の文は、著作権の行を部品ごとに残して、本文だけをまとめる。 */
function addMit(text) {
  const lines = text.split('\n');
  const copy = lines.filter((l) => /^\s*Copyright\b/i.test(l)).map((l) => l.trim());
  const body = norm(lines.filter((l) => !/^\s*Copyright\b/i.test(l) && !/^\s*(The )?MIT License( \(MIT\))?\s*$/i.test(l)).map((l) => l.trim()).join('\n').replace(/\n{3,}/g, '\n\n'));
  if (!/Permission is hereby granted/.test(body)) throw new Error('MIT の文に見えません:\n' + text.slice(0, 200));
  return { copy, id: addText('MIT License', body, body.replace(/[.\s]+$/, '')) };
}

/** crate のフォルダから、ライセンス文と NOTICE を読む。MIT を選べるものは MIT を使う。 */
function crate(p, note) {
  const dir = path.dirname(p.manifest_path);
  const files = fs.readdirSync(dir).filter((f) => /^(licen[sc]e|copying|unlicense|copyright|notice)/i.test(f) && fs.statSync(path.join(dir, f)).isFile());
  const expr = p.license || '';
  const mitOk = !/\bAND\b/.test(expr) && expr.split(/\s+OR\s+|\//).some((x) => x.replace(/[()\s]/g, '') === 'MIT');
  const c = { name: p.name, version: p.version, url: `https://crates.io/crates/${p.name}/${p.version}`, license: expr, note, copy: [], ids: [] };
  const plain = files.filter((f) => !/^notice/i.test(f));
  const mit = mitOk && (plain.find((f) => /mit/i.test(f)) || (plain.length === 1 && plain[0]));
  if (mit) {
    const r = addMit(read(dir, mit));
    c.copy = r.copy;
    c.ids.push(r.id);
    if (expr !== 'MIT') c.license += '（MIT を選択）';
  } else {
    for (const f of plain) c.ids.push(addText(`${p.name}: ${f}`, read(dir, f)));
  }
  if (!c.ids.length) throw new Error(`${p.name} ${p.version}（${expr || 'ライセンスの記載なし'}）のライセンス文が見つかりません: ${dir}`);
  for (const f of files.filter((f) => /^notice/i.test(f))) c.ids.push(addText(`${p.name}: ${f}`, read(dir, f)));
  if (!c.copy.length && mit && p.authors.length) c.copy = [`（ライセンス文に著作権の行なし）作者: ${p.authors.map((a) => a.replace(/\s*<.*>/, '')).join(', ')}`];
  return c;
}

const own = read(root, 'LICENSE');
const ownCopy = own.split('\n').find((l) => l.startsWith('Copyright '));
if (!ownCopy) throw new Error('LICENSE に著作権の行がありません');
const meta = fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8');
const app = meta.match(/^display-name\s*=\s*"([^"]+)"/m)[1];
const pkg = meta.match(/^name\s*=\s*"([^"]+)"/m)[1];

const sys = run('rustc.exe', ['--print', 'sysroot']);
const rust = run('rustc.exe', ['--version']);
const lib = path.join(sys, 'lib', 'rustlib', 'src', 'rust', 'library');
const doc = path.join(sys, 'share', 'doc');
if (!fs.existsSync(path.join(lib, 'Cargo.lock'))) throw new Error('Rust の標準ライブラリのソースがありません: rustup component add rust-src');

const groups = [];
groups.push({ title: 'crate', items: deps(path.join(root, 'Cargo.toml'), pkg).map((p) => crate(p)) });

// Rust の標準ライブラリ。sysroot から拾うと、配布されているものと同じ機能（backtrace など）が有効になる
const vendor = path.join(lib, 'vendor').replaceAll('\\', '/');
const std = deps(path.join(lib, 'sysroot', 'Cargo.toml'), 'std', ['--config', "source.crates-io.replace-with='v'", '--config', `source.v.directory='${vendor}'`], { RUSTC_BOOTSTRAP: '1' });
const mitText = addMit(read(doc, 'rust', 'licenses', 'MIT.txt'));
const inTree = (name, license, note, copy, ids) => ({ name, version: rust.replace(/^rustc /, ''), url: 'https://github.com/rust-lang/rust', license, note, copy, ids });
groups.push({
  title: 'Rust の標準ライブラリ',
  items: [
    inTree('Rust Standard Library', 'MIT OR Apache-2.0（MIT を選択）', '', ['The Rust Project Developers (see https://thanks.rust-lang.org)', 'Copyright (c) 2019 The Crossbeam Project Developers (library/std/src/sync/mpmc)'], [mitText.id]),
    inTree('Unicode のデータ', 'Unicode-3.0', 'library/core/src/unicode', [], [addText('Unicode License v3', read(doc, 'rust', 'licenses', 'Unicode-3.0.txt'))]),
    inTree('compiler-builtins', 'MIT AND Apache-2.0 WITH LLVM-exception', '', [], [addText('compiler-builtins: LICENSE.txt', read(lib, 'compiler-builtins', 'LICENSE.txt')), addText('libm: LICENSE.txt', read(lib, 'compiler-builtins', 'libm', 'LICENSE.txt'))]),
    (() => {
      const r = addMit(read(lib, 'backtrace', 'LICENSE-MIT'));
      return inTree('backtrace', 'MIT OR Apache-2.0（MIT を選択）', '', r.copy, [r.id]);
    })(),
    ...std.filter((p) => p.source).map((p) => crate(p, '標準ライブラリが使う crate')),
  ],
});
groups.push({
  title: 'GCC・MinGW-w64 の実行用ライブラリ',
  items: [
    { name: 'GCC runtime library (libgcc)', version: '', url: 'https://gcc.gnu.org/', license: 'GPL-3.0-or-later WITH GCC-exception-3.1', note: `例外により、${app} 自体は GPL になりません。例外の文と、例外が参照する GPL の本文を載せています。`, copy: [], ids: [addText('GCC Runtime Library Exception 3.1', read(doc, 'COPYING.RUNTIME')), addText('GNU General Public License version 3', read(doc, 'COPYING3'))] },
    { name: 'MinGW-w64 runtime', version: '', url: 'https://www.mingw-w64.org/', license: '複数（下の文のとおり）', note: '', copy: [], ids: [addText('MinGW-w64 runtime licensing', read(import.meta.dirname, 'mingw-w64-runtime.txt'))] },
  ],
});

// ---- HTML ---------------------------------------------------------------

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const slug = (c) => 'part-' + `${c.name}-${c.version}`.toLowerCase().replace(/\(.*?\)/g, '').replace(/[^a-z0-9.]+/g, '-').replace(/^-+|-+$/g, '');
const byId = new Map([...texts.values()].map((t) => [t.id, t]));
const all = groups.flatMap((g) => g.items);
const ids = all.map(slug);
if (new Set(ids).size !== ids.length) throw new Error('ページ内の id が重なっています: ' + ids);
const label = (c) => esc(c.name + (c.version ? ' ' + c.version : ''));

const html = `<!DOCTYPE html>
<!-- tools/make-licenses.mjs が作る。手で直さない -->
<html lang="ja">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(app)} のライセンス</title>
<style>
:root { color-scheme: light dark; --bg: #fafafa; --card: #fff; --text: #1b1b1b; --sub: #5f5f5f; --line: #e2e2e2; --link: #4b45d6; }
@media (prefers-color-scheme: dark) { :root { --bg: #202020; --card: #2b2b2b; --text: #f2f2f2; --sub: #b4b4b4; --line: #3d3d3d; --link: #b3aeff; } }
body { margin: 0; background: var(--bg); color: var(--text); font: 15px/1.7 "Segoe UI", "Yu Gothic UI", Meiryo, sans-serif; }
main { max-width: 820px; margin: 0 auto; padding: 40px 20px 80px; }
h1 { font-size: 28px; } h2 { font-size: 21px; margin-top: 48px; } h3 { font-size: 16px; margin: 0 0 4px; }
a { color: var(--link); } p { margin: 4px 0; } .sub { color: var(--sub); font-size: 13px; }
section { background: var(--card); border: 1px solid var(--line); border-radius: 8px; padding: 16px 20px; margin: 12px 0; }
pre { white-space: pre-wrap; overflow-wrap: anywhere; font: 12.5px/1.55 Consolas, monospace; margin: 8px 0 0; }
</style>
</head>
<body>
<main>
<h1 id="top">${esc(app)} のライセンス</h1>
<section id="own">
<pre>${esc(own)}</pre>
</section>
<h2 id="parts">使っている部品</h2>
<p>${esc(app)} には、次の部品が含まれています。</p>
${groups.map((g) => `<p class="sub">${esc(g.title)}</p>\n<ul>\n${g.items.map((c) => `<li><a href="#${slug(c)}">${label(c)}</a></li>`).join('\n')}\n</ul>`).join('\n')}
<h2>部品ごとの表記</h2>
${all.map((c) => `<section id="${slug(c)}">
<h3>${label(c)}</h3>
<p class="sub"><a href="${esc(c.url)}">${esc(c.url)}</a></p>
<p>${esc(c.license)}</p>
${c.note ? `<p class="sub">${esc(c.note)}</p>\n` : ''}${c.copy.map((l) => `<p>${esc(l)}</p>\n`).join('')}<p>ライセンス文: ${c.ids.map((i) => `<a href="#${i}">${esc(byId.get(i).title)}</a>`).join('、')}</p>
</section>`).join('\n')}
<h2>ライセンス文</h2>
<p class="sub">同じ文は 1 つにまとめています。</p>
${[...texts.values()].map((t) => `<section id="${t.id}">
<h3>${esc(t.title)}</h3>
<p class="sub">${all.filter((c) => c.ids.includes(t.id)).map((c) => `<a href="#${slug(c)}">${esc(c.name)}</a>`).join('、')}</p>
<pre>${esc(t.text)}</pre>
</section>`).join('\n')}
<p><a href="#top">先頭へ</a></p>
</main>
</body>
</html>
`;

if (process.argv.includes('--check')) {
  const old = fs.existsSync(out) ? fs.readFileSync(out, 'utf8').replace(/\r\n/g, '\n') : '';
  if (old !== html) {
    const list = (s) => new Set([...s.matchAll(/<li><a href="#[^"]*">([^<]*)<\/a>/g)].map((m) => m[1]));
    const [a, b] = [list(old), list(html)];
    for (const x of b) if (!a.has(x)) console.error('  載っていない: ' + x);
    for (const x of a) if (!b.has(x)) console.error('  もう使っていない: ' + x);
    console.error('licenses.html が今の依存やライセンス文と合っていません。node tools/make-licenses.mjs で作り直して、中身を確かめてください');
    process.exit(1);
  }
  console.log(`licenses.html は今の依存と合っています（部品 ${all.length} 件）`);
} else {
  fs.writeFileSync(out, html);
  console.log(`${out}: 部品 ${all.length} 件、ライセンス文 ${texts.size} 件、${Buffer.byteLength(html)} バイト`);
}
