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

function hasText(inner) {
	if (/<img\b[^>]*\salt=(\{[^}]+\}|"[^"]+")/.test(inner)) return true;
	const stripped = inner
		.replace(/<!--[\s\S]*?-->/g, "")
		.replace(/\{[#:/][^}]*\}/g, "")
		.replace(/\{@const[^}]*\}/g, "")
		.replace(/<[^>]*>/g, "");
	return /\S/.test(stripped);
}

const NAME_ATTR = /\s(aria-label|aria-labelledby|title)\s*=|\{\.\.\.[^}]*\}/;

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
		if (!/[\s>]/.test(text[start + 7] ?? "")) continue;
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
