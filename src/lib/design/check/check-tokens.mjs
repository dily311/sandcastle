// 토큰 검사: node src/lib/design/check/check-tokens.mjs
// 1) 컴포넌트에 직접 쓴 값(px, 색, 시간, 굵기, 레이어)이 있는지
// 2) 없는 토큰을 쓰는지, 아무도 안 쓰는 토큰이 있는지
// 3) 테마가 고정 토큰을 바꾸지 않는지
// 4) 테마가 역할의 글자 크기를 바꾸지 않는지, 버튼의 호버에 강조색을 쓰지 않는지
import { globSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const files = (dir) =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
const read = (path) => readFileSync(path, 'utf8').replace(/\/\*[\s\S]*?\*\//g, (text) => text.replace(/[^\n]/g, ' '));
const app = join(root, '../../..'); // 앱의 부품은 src/{app,pages,ui}에 있어요
const own = globSync('src/{app,pages,ui}/**/*.{svelte,ts}', { cwd: app }).map((path) => join(app, path)).filter((path) => !path.endsWith('.test.ts'));
const all = [...files(root).filter((path) => /\.(css|ts)$/.test(path)), join(app, 'src/styles/base.css'), ...own];
const parts = all.filter((path) => path.endsWith('.svelte') || path.endsWith(join('tokens', 'base.css')));
const SHARED = join('src', 'ui'); // 크기는 어디서나 쓰는 부품에서만 봐요. 화면마다 다른 폭은 그 화면이 정해요
const themes = all.filter((path) => path.endsWith('theme.css') && path.includes('themes'));

const RAW = [
  [/(?<![\w-])\d*\.?\d+(px|rem|pt)\b/, '크기'],
  [/#(?!(ffffff00|000000)\b)[0-9a-f]{3,8}\b/i, '색'], // 투명과 가림막 계산용 검정만 허용
  [/\b(rgba?|hsla?|oklch)\(/, '색'],
  [/(?<![\w.-])(?!0m?s)\d*\.?\d+m?s\b/, '시간'],
  [/font-weight:\s*\d/, '굵기'],
  [/z-index:\s*-?\d/, '레이어'],
  [/font-size:\s*\d|line-height:\s*[\d.]/, '글자'],
  [/font-family:(?! (inherit|sans-serif))/, '글꼴'],
  [/opacity:\s*0?\.\d/, '투명도'],
];
const problems = [];
for (const path of parts) {
  const text = read(path);
  const start = path.endsWith('.svelte') ? text.indexOf('<style>') : 0;
  if (start < 0) continue;
  const first = text.slice(0, start).split('\n').length;
  text.slice(start).split('\n').forEach((line, index) => {
    for (const [pattern, kind] of RAW)
      if (pattern.test(line) && (kind !== '크기' || path.includes(SHARED))) problems.push(`${relative(app, path)}:${first + index} 직접 쓴 ${kind}: ${line.trim()}`);
  });
}

const names = (paths, pattern) => new Set(paths.flatMap((path) => [...read(path).matchAll(pattern)].map((match) => match[1])));
const DEFINE = /(--[\w-]+)\s*:/g;
const USE = /var\((--[\w-]+)/g;
const defined = names(all, DEFINE);
for (const match of parts.flatMap((path) => [...read(path).matchAll(/style:(--[\w-]+)/g)])) defined.add(match[1]);
const used = names(all, USE);
for (const name of used) if (!defined.has(name) && !name.endsWith('-')) problems.push(`없는 토큰: ${name}`);
// 무지개 색은 쓰기 전에 미리 갖춰 둔 것이라 안 써도 괜찮아요
const HUE = /^--(color-)?(on-)?(red|orange|yellow|green|teal|sky|blue|purple|pink)(-|$)/;
const tokenFiles = ['global', 'fixed', 'theme'].map((name) => join(root, 'tokens', `${name}.css`));
const themed = names(all.filter((path) => path.includes('themes')), DEFINE); // 테마가 값을 주는 자리는 남겨 둬요
const code = all.filter((path) => path.endsWith('.ts') || path.endsWith('.svelte')).map(read).join('\n');
for (const name of names(tokenFiles, DEFINE))
  if (!used.has(name) && !code.includes(name) && !HUE.test(name) && !themed.has(name)) problems.push(`안 쓰는 토큰: ${name}`);

const fixed = names([tokenFiles[1]], DEFINE);
for (const path of themes)
  for (const name of names([path], DEFINE)) if (fixed.has(name)) problems.push(`${relative(root, path)}: 고정 토큰을 바꿈 ${name}`);

// 크기를 테마가 정해도 되는 글자는 표지에 가까운 세 가지뿐이에요
const OWN_SIZE = ['--text-title', '--text-chapter', '--text-dialogue'];
const sizeOf = (font) => font.match(/(\d+px|var\(--font-\d+\)|var\(--text-[\w-]+\))/)?.[1];
const fonts = (path) => [...read(path).matchAll(/(--text-[\w-]+)\s*:\s*([^;]+);/g)].map((match) => [match[1], match[2]]);
// 뒤에 다시 나오는 것은 옆 패널의 작은 글자라, 처음 적은 크기가 역할의 크기예요
const roles = Object.fromEntries(fonts(tokenFiles[2]).reverse());
for (const path of all.filter((item) => item.includes('themes') && item.endsWith('.css')))
  for (const [name, font] of fonts(path))
    if (!OWN_SIZE.includes(name) && sizeOf(font) !== sizeOf(roles[name] ?? '')) problems.push(`${relative(root, path)}: 역할의 글자 크기를 바꿈 ${name}: ${font}`);
for (const path of parts)
  for (const match of read(path).matchAll(/--press-(?:hover|pressed)\s*:\s*[^;]*(?:accent|danger)[^;]*;/g)) problems.push(`${relative(root, path)}: 호버에 강조색 ${match[0]}`);

const icons = names([join(root, 'tokens/icons.css')], /--icon-([\w-]+)\s*:/g);
for (const match of read(join(app, 'src/ui/icons.ts')).matchAll(/^\t\w+: "([\w-]+)"/gm)) if (!icons.has(match[1])) problems.push(`없는 아이콘: ${match[1]}`);

console.log(problems.length ? problems.join('\n') : `이상 없음: 파일 ${parts.length}개, 토큰 ${names(tokenFiles, DEFINE).size}개, 아이콘 ${icons.size}개`);
process.exitCode = problems.length ? 1 : 0;
