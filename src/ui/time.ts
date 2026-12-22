import { t } from "$/i18n/index.svelte";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

/** Close times in words, others as a date. */
export function ago(at: number, language: string, now = Date.now()): string {
	const words = new Intl.RelativeTimeFormat(language, { numeric: "auto" });
	const past = Math.max(0, now - at);
	if (past < MINUTE) return t("time.now");
	if (past < HOUR) return words.format(-Math.floor(past / MINUTE), "minute");
	const midnight = new Date(now).setHours(0, 0, 0, 0);
	if (at >= midnight) return words.format(-Math.floor(past / HOUR), "hour");
	if (at >= new Date(midnight).setDate(new Date(midnight).getDate() - 1)) return words.format(-1, "day");
	const sameYear = new Date(at).getFullYear() === new Date(now).getFullYear();
	return new Date(at).toLocaleDateString(language, { year: sameYear ? undefined : "numeric", month: "short", day: "numeric" });
}
/** The same, but counts the days of the last month. */
export function since(at: number, language: string, now = Date.now()): string {
	const days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / (24 * HOUR));
	return days > 1 && days <= 30 ? new Intl.RelativeTimeFormat(language).format(-days, "day") : ago(at, language, now);
}
/** A point in story time, short enough for a panel. */
export const moment = (at: number, language: string) => new Date(at).toLocaleString(language, { dateStyle: "medium", timeStyle: "short" });
