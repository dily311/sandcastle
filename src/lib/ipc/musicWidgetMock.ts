import type { commands } from "$/lib/bindings";
type Actions = Pick<typeof commands, Extract<keyof typeof commands, `musicWidget${string}`>>;
export function createMusicWidgetMock(): Actions {
	let open = false;
	let snapshot: Awaited<ReturnType<typeof commands.musicWidgetPollV1>>["snapshot"] = null;
	const stored = (next: Parameters<typeof commands.musicWidgetExchangeV1>[0]): NonNullable<typeof snapshot> => ({
		...next, art: next.art ?? null,
		panel: next.panel ? { ...next.panel, chosen: next.panel.chosen ?? null, current: next.panel.current ?? null, rows: next.panel.rows.map(row => ({ ...row, art: row.art ?? null, context: row.context ?? null })) } : null,
	});
	return {
		musicWidgetSetOpenV1: async (next, initial) => { snapshot = next && initial ? stored(initial) : null; return open = next; },
		musicWidgetExchangeV1: async next => { if (open) snapshot = stored(next); return { open, request: null }; },
		musicWidgetPollV1: async () => ({ snapshot, alwaysOnTop: false }),
		musicWidgetActionV1: async () => false,
	};
}
