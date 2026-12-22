/** Writes to one thing go one after another. Otherwise an older text could arrive last, or an old answer could cover what was typed meanwhile. */
export function createWrites() {
	const lines = new Map<string, { waiting: number; tail: Promise<unknown> }>();
	return {
		/** Whether nothing newer is on its way, so that an answer may be shown. */
		idle: (key: string) => !lines.get(key)?.waiting,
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
			}
		},
	};
}
export type Writes = ReturnType<typeof createWrites>;
