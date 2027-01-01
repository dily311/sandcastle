import { describe, expect, it, vi } from "vitest";
import type { AppState } from "./state.svelte";
import { connectMusicWidget, guardMusicWidget, musicWidgetAvailable, musicWidgetOpen, toggleMusicWidget } from "./musicWidgetHost.svelte";
it("opens only the local Windows player and stops polling on persona change", async () => {
	vi.useFakeTimers();
	const agent = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows");
	const prior = Object.getOwnPropertyDescriptor(navigator, "locks");
	const release = vi.fn();
	const request = vi.fn(async (_name: string, _options: LockOptions, callback: () => unknown) => { await callback(); release(); });
	Object.defineProperty(navigator, "locks", { configurable: true, value: { request } });
	const player = { origin: "manual", current: { title: "Test track", artist: "", source: { kind: "local" } }, queue: [], statusKind: "paused", playing: false, buffering: false, currentTime: 0, duration: 30, switchGen: 1, resume: vi.fn() };
	const commands = { musicWidgetSetOpenV1: vi.fn(async (open: boolean) => open), musicWidgetExchangeV1: vi.fn(async () => ({ open: true, request: { epoch: "1", action: { kind: "play" } } })) };
	const raw = { frame: { window: true }, transport: { remote: false }, notify: { disguiseMode: false }, persona: { id: "one" }, music: player, commands };
	const app = raw as unknown as AppState;
	const dispose = connectMusicWidget(app);
	try {
		await toggleMusicWidget(app);
		await vi.advanceTimersByTimeAsync(0);
		expect(musicWidgetOpen()).toBe(true);
		expect(request).toHaveBeenCalledOnce();
		expect(release).not.toHaveBeenCalled();
		expect(commands.musicWidgetExchangeV1).toHaveBeenCalledWith(expect.objectContaining({ title: "Test track" }));
		expect(player.resume).toHaveBeenCalledOnce();
		raw.persona.id = "two";
		guardMusicWidget(app);
		expect(musicWidgetOpen()).toBe(false);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenLastCalledWith(false);
		await vi.advanceTimersByTimeAsync(1500);
		expect(commands.musicWidgetExchangeV1).toHaveBeenCalledTimes(1);
		expect(release).toHaveBeenCalledOnce();
		raw.transport.remote = true;
		expect(musicWidgetAvailable(app)).toBe(false);
		raw.transport.remote = false;
		raw.notify.disguiseMode = true;
		expect(musicWidgetAvailable(app)).toBe(false);
		await toggleMusicWidget(app);
		expect(commands.musicWidgetSetOpenV1).toHaveBeenCalledTimes(2);
	} finally { dispose(); agent.mockRestore(); if (prior) Object.defineProperty(navigator, "locks", prior); else Reflect.deleteProperty(navigator, "locks"); vi.useRealTimers(); }
});
