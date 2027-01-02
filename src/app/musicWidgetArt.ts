import type { AppState } from "./state.svelte";
import { widgetArt } from "./musicWidget";

/** Rasterize only local tracks chosen by the host. Never transfer file paths or object URLs. */
export function createWidgetArt(app: AppState, edge = 320) {
	let key = "", serial = 0, art: string | null = null;
	let pending: Promise<void> | null = null;
	let releasePending: (() => void) | undefined;
	function reset() { releasePending?.(); releasePending = undefined; key = ""; serial++; art = null; pending = null; }
	function read(item = app.music.manualCurrent) {
		const of = item?.source.kind === "local" ? app.music.pictureOf(item) : null;
		if (!of || of.kind !== "local") { reset(); return null; }
		const look = of.look;
		const next = JSON.stringify([of.trackId, look?.blobSha256, look?.x, look?.y, look?.zoom]);
		if (key === next) return art;
		releasePending?.();
		releasePending = undefined;
		key = next;
		const revision = ++serial;
		art = null;
		pending = (async () => {
			const chosen = of.look?.blobSha256;
			const lease = chosen ? app.pictures.acquire(chosen, {}, { thumbnail: true }) : null;
			let released = false;
			const release = () => { if (!released) { released = true; lease?.release(); } };
			releasePending = release;
			try {
				const url = await lease?.url || await app.music.art(of, edge === 320);
				if (!url || revision !== serial) return;
				// The main player already resolved the picture. Render a bounded square JPEG
				// so the external view cannot use file/asset/blob URLs or load remote content.
				const image = new Image();
				image.src = url;
				await image.decode();
				if (revision !== serial || !image.naturalWidth || !image.naturalHeight) return;
				const canvas = document.createElement("canvas");
				canvas.width = canvas.height = edge;
				const pen = canvas.getContext("2d");
				if (!pen) return;
				const zoom = (look?.zoom ?? 100) / 100;
				const x = (look?.x ?? 50) / 100, y = (look?.y ?? 50) / 100;
				const scale = Math.max(edge / image.naturalWidth, edge / image.naturalHeight);
				const w = image.naturalWidth * scale * zoom, h = image.naturalHeight * scale * zoom;
				pen.drawImage(image, (edge - w) * x, (edge - h) * y, w, h);
				const rendered = widgetArt(canvas.toDataURL("image/jpeg", edge === 320 ? 0.82 : 0.68));
				if (revision === serial) art = rendered;
			} catch { /* Same default icon as the main player when a picture is missing. */ }
			finally { release(); if (releasePending === release) releasePending = undefined; }
		})().catch(() => {}).finally(() => { if (revision === serial) pending = null; });
		return art;
	}
	return { read, reset, get pending() { return pending; } };
}
