import { describe, expect, it, vi } from "vitest";
import type { AppState } from "./state.svelte";
import { connectMusicWidget, guardMusicWidget, musicWidgetAvailable, musicWidgetMenuItems, musicWidgetOpen, toggleMusicWidget } from "./musicWidgetHost.svelte";
it("opens only the local Windows player and stops polling on persona change", async () => {
	vi.useFakeTimers();
	const agent = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows");
	const prior = Object.getOwnPropertyDescriptor(navigator, "locks");
	const release = vi.fn();
	const request = vi.fn(async (_name: string, _options: LockOptions, callback: () => unknown) => { await callback(); release(); });
	Object.defineProperty(navigator, "locks", { configurable: true, value: { request } });
	const player = { tracks: [], playlists: [], recent: [], refresh: vi.fn(async () => {}), arranged: (items: unknown[]) => items, manualActive: true, shuffle: false, repeat: "off", manualCurrent: { title: "Test track", artist: "", source: { kind: "local" } }, manualQueue: [], manualStatusKind: "paused", manualPlaying: false, currentTime: 0, duration: 30, switchGen: 1, toggleManual: vi.fn(), pictureOf: vi.fn(() => null) };
	const commands = { musicWidgetSetOpenV1: vi.fn(async (open: boolean) => open), musicWidgetExchangeV1: vi.fn(async () => ({ open: true, request: { epoch: "1", action: { kind: "play" } } })) };
	const raw = { layout: { player: { listed: false, order: "none" } }, frame: { window: true }, transport: { remote: false }, notify: { disguiseMode: false }, persona: { id: "one" }, music: player, commands };
	const app = raw as unknown as AppState;
	const dispose = connectMusicWidget(app);
	try {
		await toggleMusicWidget(app);
		await vi.advanceTimersByTimeAsync(0);
		expect(musicWidgetOpen()).toBe(true);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenCalledWith(true, expect.objectContaining({ title: "Test track", status: "paused", duration: 30 }));
		expect(musicWidgetMenuItems(app).map(item => item.label)).toEqual(["음악 위젯 닫기"]);
		expect(request).toHaveBeenCalledOnce();
		expect(release).not.toHaveBeenCalled();
		expect(commands.musicWidgetExchangeV1).toHaveBeenCalledWith(expect.objectContaining({ title: "Test track" }));
		expect(player.toggleManual).toHaveBeenCalledOnce();
		raw.persona.id = "two";
		guardMusicWidget(app);
		expect(musicWidgetOpen()).toBe(false);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenLastCalledWith(false, null);
		await vi.advanceTimersByTimeAsync(1500);
		expect(commands.musicWidgetExchangeV1).toHaveBeenCalledTimes(1);
		expect(release).toHaveBeenCalledOnce();
		raw.transport.remote = true;
		expect(musicWidgetAvailable(app)).toBe(false);
		expect(musicWidgetMenuItems(app)).toEqual([]);
		raw.transport.remote = false;
		raw.notify.disguiseMode = true;
		expect(musicWidgetAvailable(app)).toBe(false);
		await toggleMusicWidget(app);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenCalledTimes(2);
	} finally { dispose(); agent.mockRestore(); if (prior) Object.defineProperty(navigator, "locks", prior); else Reflect.deleteProperty(navigator, "locks"); vi.useRealTimers(); }
});

it("does not exchange or reveal a pending window after the persona changes", async () => {
	const ua = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows");
	let finish: (open: boolean) => void = () => {};
	const pending = new Promise<boolean>(done => { finish = done; });
	const commands = {
		musicWidgetSetOpenV1: vi.fn((open: boolean) => open ? pending : Promise.resolve(false)),
		musicWidgetExchangeV1: vi.fn(async () => ({ open: true, request: null })),
	};
	const raw = {
		layout: { player: { listed: false, order: "none" } }, frame: { window: true }, transport: { remote: false }, notify: { disguiseMode: false },
		persona: { id: "one" }, commands,
		music: { tracks: [], playlists: [], recent: [], refresh: vi.fn(async () => {}), arranged: (items: unknown[]) => items, manualActive: true, shuffle: false, repeat: "off", manualCurrent: { title: "Synthetic", artist: "", source: { kind: "local" } }, manualQueue: [], manualStatusKind: "playing", manualPlaying: true, currentTime: 3, duration: 30, switchGen: 1, pictureOf: () => null },
	};
	const app = raw as unknown as AppState;
	const dispose = connectMusicWidget(app);
	try {
		const opening = toggleMusicWidget(app);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenCalledWith(true, expect.objectContaining({ title: "Synthetic" }));
		raw.persona.id = "two";
		guardMusicWidget(app);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenLastCalledWith(false, null);
		finish(true); // Even if the native build completed before receiving the close.
		await opening;
		expect(commands.musicWidgetExchangeV1).not.toHaveBeenCalled();
		expect(musicWidgetOpen()).toBe(false);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenLastCalledWith(false, null);
	} finally { dispose(); ua.mockRestore(); }
});
