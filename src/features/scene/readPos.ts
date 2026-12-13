export interface ReadPos {
	messageId: string;
	ratio: number;
}

const KEY = "sandcastle.readPos";
export const MAX_KEPT = 200;

type Store = Record<string, ReadPos & { at: number }>;

function read(): Store {
	try {
		const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		return v && typeof v === "object" ? (v as Store) : {};
	} catch {
		return {};
	}
}

export function getReadPos(storyId: string): ReadPos | null {
	const p = read()[storyId];
	return p && typeof p.messageId === "string"
		? { messageId: p.messageId, ratio: Math.min(Math.max(Number(p.ratio) || 0, 0), 1) }
		: null;
}

export function setReadPos(storyId: string, pos: ReadPos, now = Date.now()) {
	const all = read();
	all[storyId] = { ...pos, at: now };
	const ids = Object.keys(all);
	if (ids.length > MAX_KEPT) {
		ids.sort((a, b) => all[a].at - all[b].at);
		for (const id of ids.slice(0, ids.length - MAX_KEPT)) delete all[id];
	}
	try {
		localStorage.setItem(KEY, JSON.stringify(all));
	} catch {
		// ignore storage failure
	}
}

export function anchorIn(scroller: HTMLElement): ReadPos | null {
	const top = scroller.getBoundingClientRect().top;
	for (const el of scroller.querySelectorAll<HTMLElement>("[id^=msg-]")) {
		const r = el.getBoundingClientRect();
		if (r.bottom > top + 1) {
			return {
				messageId: el.id.slice(4),
				ratio: r.height ? Math.min(Math.max((top - r.top) / r.height, 0), 1) : 0,
			};
		}
	}
	return null;
}

export function scrollToPos(scroller: HTMLElement, pos: ReadPos): boolean {
	const el = scroller.querySelector<HTMLElement>(`#msg-${CSS.escape(pos.messageId)}`);
	if (!el) return false;
	const r = el.getBoundingClientRect();
	scroller.scrollTop += r.top - scroller.getBoundingClientRect().top + pos.ratio * r.height;
	return true;
}

export function messageAtMiddle(scroller: HTMLElement): string | null {
	const all = scroller.querySelectorAll<HTMLElement>("[id^=msg-]");
	if (!all.length) return null;
	if (scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2) return all[all.length - 1].id.slice(4);
	if (scroller.scrollTop <= 0) return all[0].id.slice(4);
	const r = scroller.getBoundingClientRect();
	const mid = r.top + r.height / 2;
	let last: string | null = null;
	for (const el of all) {
		const b = el.getBoundingClientRect();
		if (b.top > mid) break;
		last = el.id.slice(4);
	}
	return last;
}
