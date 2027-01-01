/** Empty means the date style of the current language and display surface. */
let saved = $state("");
export const dateFormat = () => saved;
export const setDateFormat = (format: string) => (saved = validDateFormat(format) ? format.trim() : "");

/** The same grammar is validated in app_settings.rs: month and day once, year optional. */
export function validDateFormat(format: string): boolean {
	if (typeof format !== "string") return false;
	const value = format.trim();
	if (!value) return true;
	if (value.length > 48) return false;
	const parts = value.match(/YYYY|MM|M|DD|D|[ ./,년월일-]/gu) ?? [];
	if (parts.join("") !== value) return false;
	return parts.filter(p => p === "YYYY").length <= 1
		&& parts.filter(p => p.startsWith("M")).length === 1
		&& parts.filter(p => p.startsWith("D")).length === 1;
}

/** A date in the viewer's existing timezone. With no valid custom format, return null. */
export function customDate(at: Date, format: string): string | null {
	const value = format.trim();
	if (!value || !validDateFormat(value) || !Number.isFinite(at.getTime())) return null;
	const month = String(at.getMonth() + 1);
	const day = String(at.getDate());
	const values = { YYYY: String(at.getFullYear()).padStart(4, "0"), M: month, MM: month.padStart(2, "0"), D: day, DD: day.padStart(2, "0") };
	return value.replace(/YYYY|MM|M|DD|D/g, token => values[token as keyof typeof values]);
}