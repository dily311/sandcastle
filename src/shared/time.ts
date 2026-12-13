import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { getAppLocale } from "$/lib/utils/i18n";

const $_ = (key: string, values?: Record<string, string | number>) => get(_)(key, values ? { values } : undefined);

function intlTag(): string {
	return getAppLocale().startsWith("ko") ? "ko-KR" : "en-US";
}

export function relative(at: number | null | undefined, now = Date.now()): string {
	if (!at) return "";
	const min = Math.floor((now - at) / 60_000);
	if (min < 1) return $_("settings.time.justNow");
	if (min < 60) return $_("settings.time.minutesAgo", { n: min });
	const h = Math.floor(min / 60);
	if (h < 24) return $_("settings.time.hoursAgo", { n: h });
	const d = Math.floor(h / 24);
	if (d < 30) return $_("settings.time.daysAgo", { n: d });
	const mo = Math.floor(d / 30);
	if (mo < 12) return $_("settings.time.monthsAgo", { n: mo });
	return $_("settings.time.yearsAgo", { n: Math.floor(mo / 12) });
}

export function absolute(at: number | null | undefined): string {
	if (!at) return "";
	return new Intl.DateTimeFormat(intlTag(), { dateStyle: "full", timeStyle: "medium" }).format(new Date(at));
}

export function formatNumber(n: number): string {
	return new Intl.NumberFormat(intlTag()).format(n);
}
