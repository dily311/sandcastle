/** `name`, or the first of `name 2`, `name 3`… that is not taken. */
export function freeName(name: string, taken: string[]): string {
	let free = name;
	for (let n = 2; taken.includes(free); n++) free = `${name} ${n}`;
	return free;
}
