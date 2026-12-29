/** Keep the existing file and system bar callers behind one origin-bound Android port. */
declare global {
	interface Window {
		SandcastleMainBridge?: { postMessage(data: string): void; onmessage: ((event: MessageEvent<string>) => void) | null };
		SandcastleNotify?: { take(): Promise<string | null> };
		SandcastleBars?: { setDark(dark: boolean): void };
	}
}

export function installAndroidBridge() {
	const bridge = window.SandcastleMainBridge;
	if (!bridge || window.top !== window || window.SandcastleNotify) return;
	const post = (kind: string, data: object) => bridge.postMessage(JSON.stringify({ kind, ...data }));
	window.SandcastleBars = { setDark: dark => post("bars.dark", { dark }) };
	window.SandcastleFiles = {
		save: (name, mimeType, dataBase64) => post("files.save", { name, mimeType, dataBase64 }),
		saveFrom: (path, name, mimeType) => post("files.saveFrom", { path, name, mimeType }),
	};
	const replies = new Map<string, (payload: string | null) => void>();
	let serial = 0;
	bridge.onmessage = event => {
		try {
			const { id, payload } = JSON.parse(event.data);
			if (typeof id === "string" && (payload === null || typeof payload === "string")) replies.get(id)?.(payload);
		} catch { /* Ignore malformed native replies. */ }
	};
	window.SandcastleNotify = {
		take: () => new Promise(resolve => {
			const id = String(++serial);
			const done = (payload: string | null) => {
				clearTimeout(timer);
				replies.delete(id);
				resolve(payload);
			};
			const timer = setTimeout(() => done(null), 5000);
			replies.set(id, done);
			try { post("notify.take", { id }); } catch { done(null); }
		}),
	};
}
