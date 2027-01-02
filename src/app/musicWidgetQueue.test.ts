import { expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import type { AppState } from "./state.svelte";
import { DEFAULT_MUSIC } from "./music";
import { itemOf } from "./music.svelte";
import { createWidgetQueue } from "./musicWidgetQueue";

it("bridges only bounded local labels and revalidates queue/index, settings and contextual menu operations at the host", async () => {
	const c = createMockTransport().commands;
	const first = await c.musicTrackAddLocalV1("C:\\Synthetic\\first.mp3");
	const second = await c.musicTrackAddLocalV1("C:\\Synthetic\\second.mp3");
	const video = await c.musicTrackAddYoutubeV1("https://youtu.be/dQw4w9WgXcQ", "Private video");
	const local = await c.musicPlaylistUpsertV1(null, "Local list", [first.id, second.id]);
	const mixed = await c.musicPlaylistUpsertV1(null, "Mixed list", [first.id, video.id]);
	const settings = { music: { ...DEFAULT_MUSIC } };
	const player = { listed: false, order: "none" };
	const rows = [itemOf(first), itemOf(second)];
	const music = {
		tracks: [first, second, video], playlists: [local, mixed], manualQueue: rows, manualCurrent: rows[0], recent: [rows[0]], manualActive: true,
		arranged: (items: typeof rows) => items, shuffle: false, repeat: "off", switchGen: 5,
		playItem: vi.fn(), rearrange: vi.fn(), stop: vi.fn(), pickFiles: vi.fn(), upsertPlaylist: vi.fn(),
	};
	const song = vi.fn();
	const raw = { music, settings, change: vi.fn(patch => Object.assign(settings, patch)), layout: { player, setPlayer: vi.fn(patch => Object.assign(player, patch)) }, router: { go: vi.fn() } };
	const queue = createWidgetQueue(raw as unknown as AppState, song);
	const { panel } = queue.model();
	expect(panel.rows.map(row => row.title)).toEqual(["first", "second"]);
	expect(panel.choices).toContain("Local list");
	expect(panel.choices[panel.chosen!]).toBe("Local list");
	expect(panel.choices).not.toContain("Mixed list");
	const serialized = JSON.stringify(panel);
	for (const secret of [first.id, second.id, video.id, local.id, "C:\\Synthetic", "Private video", "dQw4w9WgXcQ"]) expect(serialized).not.toContain(secret);
	expect(queue.handle({ epoch: "5", action: { kind: "play_row", revision: panel.revision, index: 1 } })).toBe(true);
	expect(music.playItem).toHaveBeenLastCalledWith(rows[1], rows);
	music.manualQueue = [rows[1], rows[0]];
	expect(queue.handle({ epoch: "5", action: { kind: "play_row", revision: panel.revision, index: 1 } })).toBe(false);
	const next = queue.model().panel;
	expect(queue.handle({ epoch: "5", action: { kind: "play_row", revision: next.revision, index: 9999 } })).toBe(false);
	expect(queue.handle({ epoch: "4", action: { kind: "stop" } })).toBe(false);
	expect(queue.handle({ epoch: "5", action: { kind: "stop" } })).toBe(true);
	expect(music.stop).toHaveBeenCalledOnce();
	expect(queue.handle({ epoch: "5", action: { kind: "set_volume", volume: 101 } })).toBe(false);
	expect(queue.handle({ epoch: "5", action: { kind: "set_volume", volume: 31 } })).toBe(true);
	expect(settings.music.volume).toBe(31);
	expect(queue.handle({ epoch: "5", action: { kind: "set_shuffle", enabled: true } })).toBe(true);
	expect(music.shuffle).toBe(true);
	expect(queue.handle({ epoch: "5", action: { kind: "set_repeat", repeat: "one" } })).toBe(true);
	expect(music.repeat).toBe("one");
	expect(queue.handle({ epoch: "5", action: { kind: "song_context", revision: next.revision, row: -1, operation: "art_place" } })).toBe(true);
	expect(song).toHaveBeenLastCalledWith(first, "art_place");
	expect(queue.handle({ epoch: "5", action: { kind: "add_files" } })).toBe(true);
	expect(music.pickFiles).toHaveBeenCalledOnce();
});
