import { getAppLocale, tr } from "$/lib/utils/i18n";

const $_ = tr;

function intlTag(): string {
	return getAppLocale().startsWith("ko") ? "ko-KR" : "en-US";
}

export function relative(at: number, now = Date.now()): string {
	const min = Math.floor((now - at) / 60_000);
	if (min < 1) return $_("scene.time.justNow");
	if (min < 60) return $_("scene.time.minutesAgo", { n: min });
	const h = Math.floor(min / 60);
	if (h < 24) return $_("scene.time.hoursAgo", { n: h });
	const d = Math.floor(h / 24);
	if (d < 30) return $_("scene.time.daysAgo", { n: d });
	const mo = Math.floor(d / 30);
	if (mo < 12) return $_("scene.time.monthsAgo", { n: mo });
	return $_("scene.time.yearsAgo", { n: Math.floor(mo / 12) });
}

export function absolute(at: number): string {
	return new Intl.DateTimeFormat(intlTag(), { dateStyle: "full", timeStyle: "medium" }).format(new Date(at));
}
