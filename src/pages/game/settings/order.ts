/** The same list with one thing a step further up or down. */
export function moved<T>(list: T[], from: number, by: 1 | -1): T[] {
	const next = [...list];
	const [one] = next.splice(from, 1);
	next.splice(from + by, 0, one);
	return next;
}
