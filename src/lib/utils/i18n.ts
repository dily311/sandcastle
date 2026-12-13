import { get } from "svelte/store";
import { _, addMessages, getLocaleFromNavigator, init, locale, waitLocale } from "svelte-i18n";

export { _ };

export function tr(
	key: string,
	values?: Record<string, string | number | boolean | Date | null | undefined>,
): string {
	return get(_)(key, values ? { values } : undefined);
}

const LOCALE_MODULES = import.meta.glob("../../locales/*/*.json", {
	eager: true,
	import: "default",
}) as Record<string, Record<string, unknown>>;

export const AVAILABLE_LOCALES: string[] = Array.from(
	new Set(
		Object.keys(LOCALE_MODULES)
			.map((p) => p.match(/\/locales\/([^/]+)\/[^/]+\.json$/)?.[1])
			.filter((v): v is string => Boolean(v)),
	),
).sort();

export type AppLocale = "ko" | (string & {});

const DEFAULT_LOCALE: AppLocale = AVAILABLE_LOCALES.includes("ko") ? "ko" : (AVAILABLE_LOCALES[0] ?? "ko");
const STORAGE_KEY = "sc.locale";

function isSupportedLocale(v: string | null | undefined): v is AppLocale {
	return Boolean(v && AVAILABLE_LOCALES.includes(v));
}

function deepMerge(target: Record<string, unknown>, source: Record<string, unknown>): Record<string, unknown> {
	for (const [k, v] of Object.entries(source)) {
		if (
			v &&
			typeof v === "object" &&
			!Array.isArray(v) &&
			target[k] &&
			typeof target[k] === "object" &&
			!Array.isArray(target[k])
		) {
			deepMerge(target[k] as Record<string, unknown>, v as Record<string, unknown>);
		} else {
			target[k] = v;
		}
	}
	return target;
}

for (const lang of AVAILABLE_LOCALES) {
	const prefix = `/locales/${lang}/`;
	const merged: Record<string, unknown> = {};
	for (const [path, mod] of Object.entries(LOCALE_MODULES)) {
		if (!path.includes(prefix)) continue;
		deepMerge(merged, mod);
	}
	addMessages(lang, merged as Parameters<typeof addMessages>[1]);
}

export function detectOsLocale(): AppLocale {
	const raw = (getLocaleFromNavigator() ?? DEFAULT_LOCALE).toLowerCase();
	if (raw.startsWith("ko") && isSupportedLocale("ko")) return "ko";
	const base = raw.split("-")[0];
	if (isSupportedLocale(base)) return base;
	return DEFAULT_LOCALE;
}

function detectInitialLocale(): AppLocale {
	try {
		const saved = localStorage.getItem(STORAGE_KEY);
		if (isSupportedLocale(saved)) return saved;
	} catch {
		// localStorage unavailable
	}
	return detectOsLocale();
}

let currentLocaleCache: AppLocale = detectInitialLocale();

init({
	fallbackLocale: DEFAULT_LOCALE,
	initialLocale: currentLocaleCache,
});

if (typeof document !== "undefined") {
	document.documentElement.lang = currentLocaleCache;
}

let bootPromise: Promise<AppLocale> | null = null;

export function initI18n(): Promise<AppLocale> {
	bootPromise ??= waitLocale(currentLocaleCache).then(() => currentLocaleCache);
	return bootPromise;
}

export async function setAppLocale(next: AppLocale): Promise<void> {
	await initI18n();
	const resolved: AppLocale = isSupportedLocale(next) ? next : DEFAULT_LOCALE;
	currentLocaleCache = resolved;
	try {
		localStorage.setItem(STORAGE_KEY, resolved);
	} catch {
		// ignore
	}
	if (typeof document !== "undefined") {
		document.documentElement.lang = resolved;
	}
	locale.set(resolved);
	await waitLocale(resolved);
}

export function getAppLocale(): AppLocale {
	try {
		const saved = localStorage.getItem(STORAGE_KEY);
		if (isSupportedLocale(saved)) {
			currentLocaleCache = saved;
			return saved;
		}
	} catch {
		// ignore
	}
	return currentLocaleCache;
}
