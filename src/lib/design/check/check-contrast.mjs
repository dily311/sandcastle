// 대비 검사: node check/check-contrast.mjs
// 테마마다 글자색과 바탕색 짝이 4.5:1을 넘는지 봐요. 구역에서 다시 정한 색도 같이 봐요.
// 올린 색은 글자색을 얇게 덮은 막이에요. 놓인 면과도, 둘레의 바탕과도 구분되고 글자가 읽히는지 봐요.
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const read = (path) => readFileSync(join(root, path), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
const rules = (css) => [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selector, body]) => ({
  selector: selector.trim(),
  values: Object.fromEntries([...body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)].map((match) => [match[1], match[2].trim()])),
}));
const base = Object.assign({}, ...[...rules(read('tokens/global.css')), ...rules(read('tokens/theme.css')), ...rules(read('tokens/fixed.css'))].filter((rule) => /^:root(,|$)/.test(rule.selector)).map((rule) => rule.values));

// 구역마다 다르게 정하는 기본값
const regional = rules(read('tokens/theme.css'));
const inRegion = (region) => Object.assign({}, ...regional.filter((rule) => rule.selector.split(/,\s*/).some((one) => one === '[data-region]' || one === `[data-region='${region}']`)).map((rule) => rule.values));
const HUES = ['red', 'orange', 'yellow', 'green', 'teal', 'sky', 'blue', 'purple', 'pink'];
const REGIONS = ['main', 'panel', 'nav', 'composer', 'popover', 'quote'];
const PAIRS = [
  ['text', 'background'], ['text-soft', 'background'], ['text-faint', 'background'], ['label', 'background'], ['accent-text', 'background'],
  ['accent-text', 'accent-soft'], ['text', 'field'], ['text-faint', 'field'], ['text', 'input'], ['text-faint', 'input'], ['text', 'input-card'], ['text-faint', 'input-card'], ['text', 'card'], ['text-soft', 'card'], ['on-selected', 'selected'], ['on-accent', 'accent'], ['on-danger', 'danger'], ['danger-text', 'danger-soft'], ['on-inverse', 'inverse'], ['on-badge', 'badge'],
  ...HUES.flatMap((hue) => [[`${hue}-text`, 'background'], [`${hue}-text`, `${hue}-soft`], [`on-${hue}`, `${hue}-fill`], ['text', `${hue}-soft`], ['text', `${hue}-mark`]]),
];
// 옅은 면과 올린 줄은 글과 버튼이 많은 세 구역에서만 써요
// 설정의 바탕과 카드
const ON_GROUND = ['text', 'text-soft', 'text-faint', 'label', 'accent-text', 'danger-text'].flatMap((ink) => [[ink, 'ground'], [ink, 'ground-card']]);
const ON_FACES = [['text-soft', 'sunken'], ['text-faint', 'sunken']];
const light = (hex) => {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [x, y] = [light(a), light(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

let checked = 0;
const problems = [];
// 테마 이름은 themes/index.ts에서 읽어요. 다크가 있으면 '이름-dark'도 따로 봐요.
const THEMES = [...read('themes/index.ts').matchAll(/id: "([\w-]+)", modes: \[([^\]]+)\]/g)].flatMap(([, id, modes]) => [id, ...(modes.includes('dark') ? [`${id}-dark`] : [])]);
const sheets = [...read('themes/index.css').matchAll(/@import '\.\/([^']+)'/g)].flatMap((match) => rules(read(`themes/${match[1]}`)));
// 선택자 첫머리의 [data-theme='이름']과 [data-theme^='이름']이 이 테마에 맞는지
const matches = (head, theme) => [...head.matchAll(/\[data-theme(\^?)='([\w-]+)'\]/g)].some(([, starts, id]) => (starts ? theme.startsWith(id) : theme === id));
const split = (selector) => {
  let depth = 0;
  for (let at = 0; at < selector.length; at += 1) {
    if (selector[at] === '(') depth += 1;
    if (selector[at] === ')') depth -= 1;
    if (selector[at] === ' ' && !depth) return [selector.slice(0, at), selector.slice(at + 1).trim()];
  }
  return [selector, ''];
};
const parts = (selector) => selector.split(/,\s*(?=:is\(|\[data-theme)(?![^(]*\))/).map(split);
for (const theme of THEMES) {
  const own = sheets.filter((rule) => parts(rule.selector).some(([head]) => matches(head, theme)));
  const themed = Object.assign({}, base, ...own.filter((rule) => parts(rule.selector).some(([head, rest]) => !rest && matches(head, theme))).map((rule) => rule.values));
  for (const region of REGIONS) {
    const local = own.filter((rule) => parts(rule.selector).some(([head, rest]) => matches(head, theme) && (rest === `[data-region='${region}']` || (rest.startsWith(':is(') && !/\) \S/.test(rest) && rest.includes(`[data-region='${region}']`)))));
    const values = Object.assign({}, themed, inRegion(region), ...local.map((rule) => rule.values));
    const color = (name, depth = 0) => {
      const value = values[name] ?? '';
      const alias = value.match(/^var\((--[\w-]+)\)$/);
      return alias && depth < 9 ? color(alias[1], depth + 1) : value;
    };
    values['--color-background'] = `var(--color-${region})`;
    // 올린 색과 누른 색은 글자색을 얇게 덮은 막이라, 놓인 면 위에 겹친 색으로 봐요
    const over = (state, face, by = 'over') => {
      const [ink, share] = [color(`--color-${by}`), parseFloat(color(state === 'hover' ? '--mix-over' : '--mix-press')) / 100];
      return `#${[1, 3, 5].map((at) => Math.round(parseInt(ink.slice(at, at + 2), 16) * share + parseInt(face.slice(at, at + 2), 16) * (1 - share)).toString(16).padStart(2, '0')).join('')}`;
    };
    for (const [ink, face] of [...PAIRS, ...(['main', 'panel', 'popover'].includes(region) ? ON_FACES : []), ...(region === 'main' ? ON_GROUND : [])]) {
      const [a, b] = [color(`--color-${ink}`), color(`--color-${face}`)];
      if (!/^#[0-9a-f]{6}$/i.test(a) || !/^#[0-9a-f]{6}$/i.test(b)) continue;
      checked += 1;
      if (ratio(a, b) < 4.5) problems.push(`${theme} ${region}: ${ink} / ${face} ${ratio(a, b).toFixed(2)}`);
    }
    // 꺼 둔 것의 글자는 흐려도 읽을 수 있어야 해요
    if (['main', 'panel', 'popover'].includes(region)) {
      const [ink, ground, share] = [color('--color-text'), color('--color-background'), parseFloat(color('--mix-off')) / 100];
      const mixed = `#${[1, 3, 5].map((at) => Math.round(parseInt(ink.slice(at, at + 2), 16) * share + parseInt(ground.slice(at, at + 2), 16) * (1 - share)).toString(16).padStart(2, '0')).join('')}`;
      const card = color('--color-card');
      for (const face of [ground, card.length === 9 ? ground : card]) if (ratio(mixed, face) < 3) problems.push(`${theme} ${region}: 꺼진 글자 ${mixed} / ${face} ${ratio(mixed, face).toFixed(2)}`);
      if (process.env.SHOW) console.log(theme, region, ratio(mixed, ground).toFixed(2), ratio(mixed, card.length === 9 ? ground : card).toFixed(2));
    }
    // 입력칸은 놓인 면과 눈으로 구분돼야 해요. 카드가 투명하면 뒤의 바탕과 견줘요
    if (['main', 'panel', 'popover', 'nav'].includes(region)) {
      const card = color('--color-card');
      for (const [input, face] of [['input', color('--color-background')], ['input-card', card.length === 9 ? color('--color-background') : card]]) {
        const own = color(`--color-${input}`);
        if (/^#[0-9a-f]{6}$/i.test(own) && /^#[0-9a-f]{6}$/i.test(face) && ratio(own, face) < 1.07 && !(region === 'nav' && input === 'input-card')) problems.push(`${theme} ${region}: ${input} ${own}가 바탕 ${face}와 구분되지 않음`);
      }
    }
    if (['main', 'panel', 'popover', 'nav'].includes(region))
      for (const [ink, name] of [['text', 'background'], ['text-soft', 'background'], ['text', 'input'], ['text', 'card'], ['on-selected', 'selected']]) {
        const [a, b] = [color(`--color-${ink}`), color(`--color-${name}`)];
        if (!/^#[0-9a-f]{6}$/i.test(a) || !/^#[0-9a-f]{6}$/i.test(b)) continue;
        const face = over('hover', b, name === 'selected' ? 'on-selected' : 'over');
        checked += 1;
        if (ratio(a, face) < 4.5) problems.push(`${theme} ${region}: ${ink} / 올린 ${name} ${ratio(a, face).toFixed(2)}`);
        if (ratio(face, b) < 1.08) problems.push(`${theme} ${region}: 올린 ${name} ${face}가 ${b}와 구분되지 않음`);
        if (name !== 'background' && ratio(face, color('--color-background')) < 1.05) problems.push(`${theme} ${region}: 올린 ${name} ${face}가 바탕 ${color('--color-background')}와 구분되지 않음`);
      }
  }
}
console.log(problems.length ? problems.join('\n') : `이상 없음: 테마 ${THEMES.length}개, 짝 ${checked}개`);
process.exitCode = problems.length ? 1 : 0;
