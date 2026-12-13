import { beforeAll, describe, expect, it } from "vitest";
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { AVAILABLE_LOCALES, getAppLocale, initI18n, setAppLocale } from "./i18n";

function flatten(obj: Record<string, unknown>, prefix = ""): string[] {
	return Object.entries(obj).flatMap(([k, v]) => {
		const key = prefix ? `${prefix}.${k}` : k;
		return v && typeof v === "object" && !Array.isArray(v)
			? flatten(v as Record<string, unknown>, key)
			: [key];
	});
}

const LOCALE_MODULES = import.meta.glob("/src/locales/*/*.json", {
	eager: true,
	import: "default",
}) as Record<string, Record<string, unknown>>;

const SOURCES = import.meta.glob(["/src/**/*.svelte", "/src/**/*.ts", "!/src/**/*.test.ts"], {
	query: "?raw",
	import: "default",
	eager: true,
}) as Record<string, string>;

describe("i18n", () => {
	const keysByLang = new Map<string, string[]>();
	const duplicatesByLang = new Map<string, string[]>();

	for (const lang of AVAILABLE_LOCALES) {
		const seen = new Set<string>();
		const dups: string[] = [];
		for (const [path, mod] of Object.entries(LOCALE_MODULES)) {
			if (!path.includes(`/locales/${lang}/`)) continue;
			for (const k of flatten(mod)) {
				if (seen.has(k)) dups.push(`${path}: ${k}`);
				seen.add(k);
			}
		}
		keysByLang.set(lang, Array.from(seen).sort());
		duplicatesByLang.set(lang, dups);
	}

	beforeAll(async () => {
		await initI18n();
	});

	it("discovers ko locale without duplicate keys", () => {
		expect(AVAILABLE_LOCALES).toEqual(["ko"]);
		expect(duplicatesByLang.get("ko")).toEqual([]);
	});

	it("defines every static $_() key used in source files and keeps no unused keys", () => {
		const re = /(?:\$_|\btr|get\(_\))\(\s*["']([^"'${}]+)["']/g;
		const defined = new Set(keysByLang.get("ko") ?? []);
		const referenced = new Set<string>();
		const missing: string[] = [];

		for (const [file, content] of Object.entries(SOURCES)) {
			for (const m of content.matchAll(re)) {
				const key = m[1];
				referenced.add(key);
				if (!defined.has(key)) missing.push(`${file}: ${key}`);
			}
		}

		const unused = [...defined].filter((key) => !referenced.has(key));
		expect(missing).toEqual([]);
		expect(unused).toEqual([]);
	});

	it("interpolates placeholders across all ko entries", async () => {
		await setAppLocale("ko");
		expect(getAppLocale()).toBe("ko");
		expect(document.documentElement.lang).toBe("ko");

		const translate = get(_);
		const badRender: string[] = [];

		for (const [path, mod] of Object.entries(LOCALE_MODULES)) {
			if (!path.includes("/locales/ko/")) continue;
			const checkEntries = (obj: Record<string, unknown>, prefix = "") => {
				for (const [k, raw] of Object.entries(obj)) {
					const key = prefix ? `${prefix}.${k}` : k;
					if (typeof raw === "string") {
						const vars = [...raw.matchAll(/(?<!\{)\{([A-Za-z0-9_]+)\}(?!\})/g)].map((m) => m[1]);
						const values = Object.fromEntries(vars.map((v) => [v, `__VAL_${v}__`]));
						const rendered = translate(key, vars.length ? { values } : undefined);
						for (const varName of vars) {
							if (!rendered.includes(`__VAL_${varName}__`)) {
								badRender.push(`${key} -> {${varName}} (got: ${rendered})`);
							}
						}
					} else if (raw && typeof raw === "object" && !Array.isArray(raw)) {
						checkEntries(raw as Record<string, unknown>, key);
					}
				}
			};
			checkEntries(mod);
		}

		expect(badRender).toEqual([]);
		expect(translate("ui.chipRemove", { values: { label: "태그" } })).toBe("태그 제거");
	});
});
