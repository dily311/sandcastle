/** Empty means the date style of the current language and display surface. */
let saved = $state("");
export const dateFormat = () => saved;
export const setDateFormat = (format: string) => (saved = validDateFormat(format) ? format.trim() : "");

type Token = { kind: "token"; value: string } | { kind: "literal"; value: string };

const LUXON_TOKENS = [
	"MMMMM", "MMMM", "MMM", "MM", "M",
	"yyyy", "yy",
	"dd", "d",
	"ccccc", "cccc", "ccc", "c",
	"EEEEE", "EEEE", "EEE",
	"DDDD", "DDD", "DD", "D",
	"HH", "H", "hh", "h", "mm", "m", "ss", "s", "a",
	"tt", "t",
] as const;

const SAFE_SEPARATOR = /^[ ./,:()·~년월일시분초요일-]$/u;

/** Tokenize a Luxon date format string; returns null if invalid. Must match app_settings.rs. */
function tokenizeLuxon(format: string): Token[] | null {
	if (typeof format !== "string") return null;
	const value = format.trim();
	if (!value) return [];
	if ([...value].length > 48) return null;
	const tokens: Token[] = [];
	let i = 0;
	while (i < value.length) {
		const ch = value[i];
		if (ch === "'") {
			i++;
			let lit = "";
			let closed = false;
			while (i < value.length) {
				if (value[i] === "'") {
					if (value[i + 1] === "'") {
						lit += "'";
						i += 2;
					} else {
						i++;
						closed = true;
						break;
					}
				} else {
					lit += value[i++];
				}
			}
			if (!closed) return null;
			tokens.push({ kind: "literal", value: lit });
			continue;
		}
		if (/[A-Za-z]/.test(ch)) {
			const matched = LUXON_TOKENS.find(tok => value.startsWith(tok, i));
			if (!matched) return null;
			// Reject longer runs of the same letter (e.g. YYYY, yyy, ddd, HHH)
			const next = value[i + matched.length];
			if (next && next === matched[0]) return null;
			tokens.push({ kind: "token", value: matched });
			i += matched.length;
			continue;
		}
		if (!SAFE_SEPARATOR.test(ch)) return null;
		tokens.push({ kind: "literal", value: ch });
		i++;
	}
	return tokens;
}

/** Valid Luxon date format: empty (locale default) or contains either a date macro (D-DDDD) or both month and day. */
export function validDateFormat(format: string): boolean {
	const tokens = tokenizeLuxon(format);
	if (tokens === null) return false;
	if (!tokens.length) return true;
	let hasMacro = false;
	let hasMonth = false;
	let hasDay = false;
	for (const part of tokens) {
		if (part.kind !== "token") continue;
		if (part.value.startsWith("D")) hasMacro = true;
		else if (part.value.startsWith("M")) hasMonth = true;
		else if (part.value === "d" || part.value === "dd") hasDay = true;
	}
	return hasMacro || (hasMonth && hasDay);
}

export function luxonFormatParts(format: string): { hasWeekday: boolean; hasTime: boolean } {
	const tokens = tokenizeLuxon(format) ?? [];
	let hasWeekday = false;
	let hasTime = false;
	for (const part of tokens) {
		if (part.kind !== "token") continue;
		if (part.value.startsWith("c") || part.value.startsWith("E") || part.value === "DDDD") hasWeekday = true;
		if (/^(H|h|m|s|a|t)/.test(part.value)) hasTime = true;
	}
	return { hasWeekday, hasTime };
}

/** Format a date using Luxon tokens in the viewer's timezone and locale. Returns null when empty/invalid. */
export function customDate(at: Date, format: string, language = "ko"): string | null {
	const value = format.trim();
	if (!value || !validDateFormat(value) || !Number.isFinite(at.getTime())) return null;
	const tokens = tokenizeLuxon(value);
	if (!tokens || !tokens.length) return null;
	const year = at.getFullYear();
	const month = at.getMonth() + 1;
	const day = at.getDate();
	const hour24 = at.getHours();
	const hour12 = hour24 % 12 || 12;
	const minute = at.getMinutes();
	const second = at.getSeconds();
	const isoWeekday = at.getDay() === 0 ? 7 : at.getDay();
	const intl = (options: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(language, options).format(at);
	const meridiem = () => new Intl.DateTimeFormat(language, { hour: "numeric", hour12: true }).formatToParts(at).find(p => p.type === "dayPeriod")?.value ?? (hour24 < 12 ? "AM" : "PM");

	return tokens
		.map(part => {
			if (part.kind === "literal") return part.value;
			switch (part.value) {
				case "yyyy": return String(year).padStart(4, "0");
				case "yy": return String(year % 100).padStart(2, "0");
				case "M": return String(month);
				case "MM": return String(month).padStart(2, "0");
				case "MMM": return intl({ month: "short" });
				case "MMMM": return intl({ month: "long" });
				case "MMMMM": return intl({ month: "narrow" });
				case "d": return String(day);
				case "dd": return String(day).padStart(2, "0");
				case "c": return String(isoWeekday);
				case "ccc":
				case "EEE": return intl({ weekday: "short" });
				case "cccc":
				case "EEEE": return intl({ weekday: "long" });
				case "ccccc":
				case "EEEEE": return intl({ weekday: "narrow" });
				case "D": return intl({ dateStyle: "short" });
				case "DD": return intl({ dateStyle: "medium" });
				case "DDD": return intl({ dateStyle: "long" });
				case "DDDD": return intl({ dateStyle: "full" });
				case "H": return String(hour24);
				case "HH": return String(hour24).padStart(2, "0");
				case "h": return String(hour12);
				case "hh": return String(hour12).padStart(2, "0");
				case "m": return String(minute);
				case "mm": return String(minute).padStart(2, "0");
				case "s": return String(second);
				case "ss": return String(second).padStart(2, "0");
				case "a": return meridiem();
				case "t": return intl({ timeStyle: "short" });
				case "tt": return intl({ timeStyle: "medium" });
				default: return part.value;
			}
		})
		.join("");
}