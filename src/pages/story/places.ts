const KEY = "sandcastle.places";
const MOST = 200;

function read(): Record<string, string> {
	try {
		return JSON.parse(localStorage.getItem(KEY) ?? "{}");
	} catch {
		return {};
	}
}
/** Which entry each story was left at. A story left at its end has none. */
export const placeOf = (story: string): string | null => read()[story] ?? null;
export function keepPlace(story: string, seq: string | null) {
	const { [story]: _, ...others } = read();
	const next = seq === null ? others : { ...others, [story]: seq };
	localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(Object.entries(next).slice(-MOST))));
}
