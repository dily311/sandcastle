import { expect, it, vi } from "vitest";
import type { AppState } from "./state.svelte";
import { createWidgetArt } from "./musicWidgetArt";

it("renders only the latest manual artwork and releases the custom thumbnail", async () => {
	const saved = globalThis.Image;
	const finish: (() => void)[] = [];
	const pendingImage = class {
		src = "";
		naturalWidth = 640;
		naturalHeight = 320;
		decode() { return new Promise<void>(done => finish.push(done)); }
	};
	vi.stubGlobal("Image", pendingImage);
	const draw = vi.fn();
	vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: draw } as unknown as CanvasRenderingContext2D);
	vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue("data:image/jpeg;base64,AA==");
	const release = vi.fn();
	let current = { source: { kind: "local" }, key: "one" };
	const music = { get manualCurrent() { return current; }, pictureOf: (item: typeof current) => ({ kind: "local", trackId: item.key, look: { blobSha256: item.key, x: 25, y: 50, zoom: 100 } }), art: vi.fn(async () => null) };
	const app = { music, pictures: { acquire: () => ({ url: Promise.resolve("blob:synthetic"), release }) } } as unknown as AppState;
	try {
		const art = createWidgetArt(app);
		expect(art.read()).toBeNull();
		const old = art.pending!;
		await Promise.resolve();
		current = { ...current, key: "two" };
		expect(art.read()).toBeNull();
		const latest = art.pending!;
		await Promise.resolve();
		expect(finish).toHaveLength(2);
		finish[0]();
		await old;
		expect(art.read()).toBeNull();
		finish[1]();
		await latest;
		expect(art.read()).toBe("data:image/jpeg;base64,AA==");
		expect(draw).toHaveBeenCalledOnce();
		expect(draw.mock.calls[0].slice(1)).toEqual([-80, 0, 640, 320]);
		expect(release).toHaveBeenCalledTimes(2);
		art.reset();
		current = { ...current, source: { kind: "youtube" } };
		expect(art.read()).toBeNull();
	} finally {
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
		if (globalThis.Image !== saved) globalThis.Image = saved;
	}
});
