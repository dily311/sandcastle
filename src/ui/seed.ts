/** A stable number for an id, so a story keeps its face and cover on every device. */
export function seed(id: string): number {
	let n = 0x811c9dc5;
	for (const c of id) n = Math.imul(n ^ c.charCodeAt(0), 0x01000193);
	// Spreads small differences over every bit, or similar ids would look the same.
	n = Math.imul(n ^ (n >>> 15), 0x85ebca6b);
	return (n ^ (n >>> 13)) >>> 0;
}
