// 이름 없는 아이콘 버튼 검사 (5-C-3-1, 정식 릴리스 기준 Q6 ③).
// .svelte 파일의 <button>…</button> 중 글자가 없고(태그만) aria-label·aria-labelledby·title도 없는 것을 찾는다.
// IconButton 컴포넌트는 label이 필수 prop이라 타입 검사가 지킨다 — 여기서는 맨 <button>만 본다.
// 쓰임: node scripts/check-a11y.mjs (찾으면 종료 코드 1). 일부러 이름이 필요 없는 버튼은 여는 태그 바로 앞 줄에
// `<!-- a11y-ignore: 이유 -->`를 둔다.
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..");
const srcDir = path.join(root, "src");

function walk(dir, out = []) {
	for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
		const p = path.join(dir, e.name);
		if (e.isDirectory()) walk(p, out);
		else if (e.name.endsWith(".svelte")) out.push(p);
	}
	return out;
}

/** 버튼 안에 읽을 글자가 있는가: 태그·블록 문법을 빼고 남는 글자나 {표현식}이 있으면 있다고 본다 */
function hasText(inner) {
	// 그림의 대체 글(alt)도 버튼 이름이 된다
	if (/<img\b[^>]*\salt=(\{[^}]+\}|"[^"]+")/.test(inner)) return true;
	const stripped = inner
		.replace(/<!--[\s\S]*?-->/g, "")
		.replace(/\{[#:/][^}]*\}/g, "") // {#if}, {:else}, {/if}, {#each} …
		.replace(/\{@const[^}]*\}/g, "")
		.replace(/<[^>]*>/g, "");
	return /\S/.test(stripped);
}

const NAME_ATTR = /\s(aria-label|aria-labelledby|title)\s*=|\{\.\.\.[^}]*\}/; // {...props}는 이름이 들어 있을 수 있어 넘김

/** `<button` 뒤에서 여는 태그의 끝 `>`을 찾는다 ({…}·따옴표 안의 `>`는 건너뜀 — onclick={() => …}) */
function tagEnd(text, from) {
	let depth = 0;
	let quote = null;
	for (let i = from; i < text.length; i++) {
		const c = text[i];
		if (quote) {
			if (c === quote) quote = null;
			continue;
		}
		if (depth === 0 && (c === '"' || c === "'")) quote = c;
		else if (c === "{") depth++;
		else if (c === "}") depth--;
		else if (c === ">" && depth === 0) return i;
	}
	return -1;
}

const problems = [];
for (const file of walk(srcDir)) {
	const text = fs.readFileSync(file, "utf8");
	for (let start = text.indexOf("<button"); start >= 0; start = text.indexOf("<button", start + 7)) {
		if (!/[\s>]/.test(text[start + 7] ?? "")) continue; // <buttonX 같은 다른 이름
		const end = tagEnd(text, start + 7);
		if (end < 0) continue;
		const attrs = text.slice(start + 7, end);
		const close = text.indexOf("</button>", end);
		if (close < 0) continue;
		const inner = text.slice(end + 1, close);
		if (NAME_ATTR.test(` ${attrs}`)) continue;
		if (hasText(inner)) continue;
		const before = text.slice(0, start);
		const lines = before.split("\n");
		if (/a11y-ignore/.test(lines.slice(-2).join("\n"))) continue;
		problems.push(`${path.relative(root, file).replaceAll("\\", "/")}:${lines.length}`);
	}
}

if (problems.length) {
	console.error(`[a11y] 이름 없는 아이콘 버튼 ${problems.length}개 (aria-label 또는 IconButton의 label을 주세요):`);
	for (const p of problems) console.error(`  ${p}`);
	process.exit(1);
}
console.log("[a11y] 이름 없는 아이콘 버튼 없음");
