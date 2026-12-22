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
/** A point in story time, short enough for a panel. */
export const moment = (at: number, language: string) => new Date(at).toLocaleString(language, { dateStyle: "medium", timeStyle: "short" });
