/** Writes to one thing go one after another. Otherwise an older text could arrive last, or an old answer could cover what was typed meanwhile. */
export function createWrites(stamp: () => string = () => "") {
	const lines = new Map<string, { waiting: number; tail: Promise<unknown> }>();
	/** Things shown ahead of the engine, with who could see what when that was done. */
	const overlays = new Map<string, string>();
	const idle = (key: string) => !lines.get(key)?.waiting;
	return {
		/** Whether nothing newer is on its way, so that an answer may be shown. */
		idle,
		/** Who could see what now. An answer to a write begun under another stamp is not shown. */
		get stamp() {
			return stamp();
		},
		/** Notes that what is shown of `key` runs ahead of the engine. */
		overlay: (key: string) => void overlays.set(key, stamp()),
		/** Whether what is shown of `key` was changed here, in this epoch, and still waits for the engine. */
		ahead: (key: string) => !idle(key) && overlays.get(key) === stamp(),
		/** Who may see what changed. What was shown ahead belongs to the engine again. */
		invalidate: () => overlays.clear(),
		async run<T>(key: string, work: () => Promise<T>): Promise<T> {
			const line = lines.get(key) ?? { waiting: 0, tail: Promise.resolve() };
			lines.set(key, line);
			line.waiting++;
			const mine = line.tail.then(work);
			line.tail = mine.catch(() => {});
			try {
				return await mine;
			} finally {
				line.waiting--;
				if (!line.waiting) overlays.delete(key);
			}
		},
	};
}
export type Writes = ReturnType<typeof createWrites>;
