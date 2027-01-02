import { t } from "$/i18n/index.svelte";
import { customDate, dateFormat, luxonFormatParts } from "./dateFormat.svelte";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

/** Close times in words, others as a date. */
export function ago(at: number, language: string, now = Date.now(), format = dateFormat()): string {
	const words = new Intl.RelativeTimeFormat(language, { numeric: "auto" });
	const past = Math.max(0, now - at);
	if (past < MINUTE) return t("time.now");
	if (past < HOUR) return words.format(-Math.floor(past / MINUTE), "minute");
	const midnight = new Date(now).setHours(0, 0, 0, 0);
	if (at >= midnight) return words.format(-Math.floor(past / HOUR), "hour");
	if (at >= new Date(midnight).setDate(new Date(midnight).getDate() - 1)) return words.format(-1, "day");
	const sameYear = new Date(at).getFullYear() === new Date(now).getFullYear();
	return displayDate(at, language, { year: sameYear ? undefined : "numeric", month: "short", day: "numeric" }, format);
}
/** The same, but counts the days of the last month. */
export function since(at: number, language: string, now = Date.now(), format = dateFormat()): string {
	const days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / (24 * HOUR));
	return days > 1 && days <= 30 ? new Intl.RelativeTimeFormat(language).format(-days, "day") : ago(at, language, now, format);
}
/** A point in story time, short enough for a panel. */
export const moment = (at: number, language: string, format = dateFormat()) =>
	displayDate(at, language, { dateStyle: "medium", timeStyle: "short" }, format);

/** Preserve the original locale presentation unless a valid custom date is set. */
export function displayDate(at: number | Date, language: string, options: Intl.DateTimeFormatOptions, format = dateFormat()): string {
	const date = at instanceof Date ? at : new Date(at);
	const custom = customDate(date, format, language);
	if (custom === null) return date.toLocaleString(language, options);
	const { weekday, timeStyle, hour, minute, second } = options;
	const { hasWeekday, hasTime } = luxonFormatParts(format);
	const clock = !hasTime && (timeStyle || hour || minute || second) ? date.toLocaleTimeString(language, { timeStyle, hour, minute, second }) : "";
	const week = !hasWeekday && weekday ? date.toLocaleDateString(language, { weekday }) : "";
	return [custom, week, clock].filter(Boolean).join(" ");
}
