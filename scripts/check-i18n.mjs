#!/usr/bin/env node
// 프런트엔드 i18n 통합 검사 (plans/roadmap.md 5-C-2-2, ADR-032 ⑥, 감사 Q-02):
// 1. 하드코딩 한글 회귀 검사 (톱니바퀴 방식):
//    - 주석(//, /* */, <!-- -->), 테스트(*.test.ts), 가짜 백엔드(dev-mock), 자동 생성 바인딩(bindings.ts),
//      시안(design-preview, mockup.ts), 콘솔/내부 로그(console.*, logs.*), 명시적 예외(i18n-ignore)는 제외한다.
//    - 파일별 한글 포함 줄 수가 scripts/i18n-baseline.json 기준보다 늘어나면(새 파일은 0 기준) 실패(exit 1)한다.
// 2. 번역 사전 무결성 검사 (src/locales/<lang>/*.json):
//    - 지원 언어 간 전체 키 집합 완전 일치 및 영역 파일 간 중복 키 금지
//    - 동일 키의 ICU 보간 변수({name}) 집합 일치 검사
//    - 소스 코드에서 정적으로 참조하는 $_("...") 키가 모든 언어 사전에 존재하는지 검사

import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const BASELINE_PATH = path.join(ROOT, "scripts", "i18n-baseline.json");
const LOCALES_DIR = path.join(ROOT, "src", "locales");
const HAS_HANGUL = /[가-힣]/;

function walk(dir) {
	const out = [];
	for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
		const p = path.join(dir, e.name);
		if (e.isDirectory()) out.push(...walk(p));
		else out.push(p);
	}
	return out;
}

function toRel(absPath) {
	return path.relative(ROOT, absPath).replace(/\\/g, "/");
}

function isCheckedFile(rel) {
	if (!rel.endsWith(".svelte") && !rel.endsWith(".ts")) return false;
	if (rel.endsWith(".test.ts")) return false;
	if (rel.startsWith("src/ipc/dev-mock/")) return false;
	if (rel === "src/ipc/bindings.ts") return false;
	if (rel.startsWith("src/design-preview/")) return false;
	if (rel === "src/data/mockup.ts") return false;
	if (rel.startsWith("src/locales/")) return false;
	return true;
}

/** 줄 번호를 유지한 채 주석과 i18n-ignore 표시 줄을 비운다 */
export function stripCommentsPreserveLines(code) {
	const rawLines = code.split(/\r?\n/);
	let s = code.replace(/<!--[\s\S]*?-->/g, (m) => m.replace(/[^\n]/g, " "));
	s = s.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " "));
	return s.split(/\r?\n/).map((line, idx) => {
		if (rawLines[idx]?.includes("i18n-ignore") || line.includes("i18n-ignore")) return "";
		let inS = false;
		let inD = false;
		let inB = false;
		for (let i = 0; i < line.length; i++) {
			const c = line[i];
			if (c === "\\") {
				i++;
				continue;
			}
			if (!inD && !inB && c === "'") inS = !inS;
			else if (!inS && !inB && c === '"') inD = !inD;
			else if (!inS && !inD && c === "`") inB = !inB;
			else if (!inS && !inD && !inB && c === "/" && line[i + 1] === "/") {
				return line.slice(0, i);
			}
		}
		return line;
	});
}

function isLogLine(line) {
	if (/^\s*(console|logs)\.(log|info|warn|error|debug|add)\b/.test(line)) return true;
	if (/=>\s*(void\s+)?(console|logs)\.(log|info|warn|error|debug|add)\b/.test(line)) return true;
	if (/\bfor\s*\([^)]*\)\s*(console|logs)\.(log|info|warn|error|debug|add)\b/.test(line)) return true;
	return false;
}

export function scanWorkspace(srcRoot = path.join(ROOT, "src")) {
	const counts = {};
	const details = {};
	for (const abs of walk(srcRoot)) {
		const rel = toRel(abs);
		if (!isCheckedFile(rel)) continue;
		const raw = fs.readFileSync(abs, "utf8");
		const lines = stripCommentsPreserveLines(raw);
		const hits = [];
		lines.forEach((l, idx) => {
			if (!HAS_HANGUL.test(l)) return;
			if (isLogLine(l)) return;
			hits.push({ line: idx + 1, text: l.trim() });
		});
		if (hits.length > 0) {
			counts[rel] = hits.length;
			details[rel] = hits;
		}
	}
	const sorted = Object.fromEntries(Object.entries(counts).sort(([a], [b]) => a.localeCompare(b)));
	return { counts: sorted, details };
}

function flattenLocaleValues(obj, prefix = "", out = new Map(), dups = [], relFile = "") {
	for (const [k, v] of Object.entries(obj)) {
		const key = prefix ? `${prefix}.${k}` : k;
		if (v && typeof v === "object" && !Array.isArray(v)) {
			flattenLocaleValues(v, key, out, dups, relFile);
		} else {
			if (out.has(key)) dups.push(`${relFile}: ${key}`);
			out.set(key, typeof v === "string" ? v : String(v ?? ""));
		}
	}
}

// 한국어 고유 문법 변수(받침 조사 `particle`, 수분류사 `unit`)는 영어 등 비-조사 언어에서 생략될 수 있다.
const LANG_GRAMMAR_VARS = new Set(["particle", "unit"]);

function extractPlaceholders(text) {
	// ICU 단순 변수({name}) 및 select/plural 변수({count, plural, ...}) 이름 추출
	const vars = new Set();
	for (const m of text.matchAll(/(?<!\{)\{([A-Za-z0-9_]+)(?:\s*,|\})/g)) {
		vars.add(m[1]);
	}
	return Array.from(vars).sort();
}

function diffPlaceholders(baseVars, curVars) {
	const baseReq = baseVars.filter((v) => !LANG_GRAMMAR_VARS.has(v));
	const curReq = curVars.filter((v) => !LANG_GRAMMAR_VARS.has(v));
	if (baseReq.join(",") !== curReq.join(",")) return true;
	// 비-기준 언어에만 등장한 알 수 없는 문법 변수는 불일치로 간주
	const baseSet = new Set(baseVars);
	return curVars.some((v) => !baseSet.has(v));
}

export function checkLocaleIntegrity(localesRoot = LOCALES_DIR, srcRoot = path.join(ROOT, "src")) {
	const errors = [];
	if (!fs.existsSync(localesRoot)) {
		return { langs: [], keyCount: 0, errors: [`로케일 폴더 없음: ${toRel(localesRoot)}`] };
	}

	const langs = fs
		.readdirSync(localesRoot, { withFileTypes: true })
		.filter((e) => e.isDirectory())
		.map((e) => e.name)
		.sort();

	if (langs.length === 0) {
		return { langs: [], keyCount: 0, errors: ["지원 언어 폴더가 하나도 없습니다"] };
	}

	const dictByLang = new Map();
	for (const lang of langs) {
		const langDir = path.join(localesRoot, lang);
		const map = new Map();
		const dups = [];
		for (const f of fs.readdirSync(langDir).filter((n) => n.endsWith(".json")).sort()) {
			const abs = path.join(langDir, f);
			const parsed = JSON.parse(fs.readFileSync(abs, "utf8"));
			flattenLocaleValues(parsed, "", map, dups, toRel(abs));
		}
		for (const d of dups) errors.push(`[중복 키] ${lang}: ${d}`);
		dictByLang.set(lang, map);
	}

	const baseLang = langs.includes("ko") ? "ko" : langs[0];
	const baseMap = dictByLang.get(baseLang);
	const baseKeys = Array.from(baseMap.keys()).sort();

	for (const lang of langs) {
		if (lang === baseLang) continue;
		const curMap = dictByLang.get(lang);
		for (const k of baseKeys) {
			if (!curMap.has(k)) {
				errors.push(`[누락 키] ${lang}에 '${k}' 없음 (${baseLang} 기준)`);
				continue;
			}
			const baseVars = extractPlaceholders(baseMap.get(k));
			const curVars = extractPlaceholders(curMap.get(k));
			if (diffPlaceholders(baseVars, curVars)) {
				errors.push(`[보간 변수 불일치] ${k}: ${baseLang}={${baseVars.join(",")}} vs ${lang}={${curVars.join(",")}}`);
			}
		}
		for (const k of curMap.keys()) {
			if (!baseMap.has(k)) {
				errors.push(`[여분 키] ${lang}에만 '${k}' 존재 (${baseLang}에 없음)`);
			}
		}
	}

	// 소스 코드 정적 $_("...") 참조 키 존재 검사
	const staticRefRe = /\$_\(\s*["']([^"'${}]+)["']/g;
	for (const abs of walk(srcRoot)) {
		const rel = toRel(abs);
		if (!isCheckedFile(rel)) continue;
		const content = fs.readFileSync(abs, "utf8");
		for (const m of content.matchAll(staticRefRe)) {
			const key = m[1];
			if (!baseMap.has(key)) {
				errors.push(`[미정의 참조 키] ${rel}: $_("${key}")`);
			}
		}
	}

	return { langs, keyCount: baseKeys.length, errors };
}

function main() {
	const args = new Set(process.argv.slice(2));
	const writeBaseline = args.has("--write-baseline");
	const verbose = args.has("--verbose");

	const { counts, details } = scanWorkspace();
	const totalLines = Object.values(counts).reduce((a, b) => a + b, 0);
	const totalFiles = Object.keys(counts).length;

	if (writeBaseline) {
		fs.writeFileSync(BASELINE_PATH, JSON.stringify(counts, null, "\t") + "\n", "utf8");
		console.log(`[i18n] 기준표 저장 완료: 파일 ${totalFiles}개 · 하드코딩 한글 ${totalLines}줄 (${toRel(BASELINE_PATH)})`);
		return;
	}

	if (!fs.existsSync(BASELINE_PATH)) {
		console.error(`[i18n] 기준표 파일이 없습니다: ${toRel(BASELINE_PATH)} (pnpm i18n:baseline 실행 필요)`);
		process.exit(1);
	}

	const baseline = JSON.parse(fs.readFileSync(BASELINE_PATH, "utf8"));
	const regressions = [];
	const improvements = [];

	const allFiles = new Set([...Object.keys(baseline), ...Object.keys(counts)]);
	for (const file of Array.from(allFiles).sort()) {
		const prev = baseline[file] ?? 0;
		const cur = counts[file] ?? 0;
		if (cur > prev) {
			regressions.push({ file, prev, cur, hits: details[file] ?? [] });
		} else if (cur < prev) {
			improvements.push({ file, prev, cur });
		}
	}

	if (verbose) {
		for (const [file, hits] of Object.entries(details)) {
			console.log(`\n${file} (${hits.length})`);
			for (const h of hits) console.log(`  L${h.line}: ${h.text}`);
		}
	}

	if (regressions.length > 0) {
		console.error(`[i18n] 하드코딩 한글이 기준표보다 늘었습니다 (${regressions.length}개 파일):`);
		for (const r of regressions) {
			console.error(`  - ${r.file}: 기준 ${r.prev}줄 → 현재 ${r.cur}줄`);
			for (const h of r.hits.slice(0, 8)) {
				console.error(`      L${h.line}: ${h.text}`);
			}
			if (r.hits.length > 8) console.error(`      ... 외 ${r.hits.length - 8}줄`);
		}
		console.error("\n화면 문구는 src/locales/<언어>/<영역>.json 키와 $_()를 사용하세요.");
		process.exit(1);
	}

	console.log(`[i18n] 하드코딩 한글 회귀 검사 통과 (현재 파일 ${totalFiles}개 · ${totalLines}줄)`);
	if (improvements.length > 0) {
		const saved = improvements.reduce((s, x) => s + (x.prev - x.cur), 0);
		console.log(`[i18n] ${improvements.length}개 파일에서 ${saved}줄 줄었습니다. \`pnpm i18n:baseline\`으로 기준표를 낮춰 주세요.`);
	}

	const localeReport = checkLocaleIntegrity();
	if (localeReport.errors.length > 0) {
		console.error(`[i18n] 번역 사전 무결성 검사 실패 (${localeReport.errors.length}건):`);
		for (const e of localeReport.errors.slice(0, 30)) {
			console.error(`  - ${e}`);
		}
		if (localeReport.errors.length > 30) {
			console.error(`  ... 외 ${localeReport.errors.length - 30}건`);
		}
		process.exit(1);
	}
	console.log(`[i18n] 번역 사전 일치·보간·참조 검사 통과 (언어: ${localeReport.langs.join(", ")} · 키 ${localeReport.keyCount}개)`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	main();
}
