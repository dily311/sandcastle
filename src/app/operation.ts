// One confirmation owns one key. A transport retry reuses it, a completed action never does.
const pending = new Map<string, Promise<unknown>>();
const retry = new Map<string, string>();

export function operation<T>(parts: unknown[], run: (id: string) => Promise<T>): Promise<T> {
	const key = JSON.stringify(parts);
	const prior = pending.get(key);
	if (prior) return prior as Promise<T>;
	const id = retry.get(key) ?? crypto.randomUUID();
	retry.delete(key);
	const result = Promise.resolve().then(() => run(id)).catch((error) => {
		if (/timeout|channel closed|connection lost|disconnected/i.test(String(error?.message ?? error))) {
			if (retry.size >= 16) retry.clear();
			retry.set(key, id);
		}
		throw error;
	}).finally(() => pending.delete(key));
	pending.set(key, result);
	return result;
}
