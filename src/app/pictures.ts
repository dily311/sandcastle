import type { commands as Commands } from "$/lib/bindings";

/** The story and room a picture is shown in. Without one it is a picture of the shared gallery or of someone's card. */
export interface PictureScope {
	storyId?: string | null;
	channel?: string | null;
}
export interface PictureOptions {
	/** Small enough for a grid. Opening it large asks for the whole picture again. */
	thumbnail?: boolean;
	priority?: "high" | "normal";
}
/** An address that stays good until it is let go. */
export interface PictureLease {
	readonly url: Promise<string | null>;
	release(): void;
}
export interface PictureLimits {
	/** Reads and decodes running at once. */
	reading: number;
	/** Pictures no one shows that are kept for when they come back. */
	idleEntries: number;
	idleBytes: number;
	/** Past this, pictures in use leave no room for idle ones. */
	activeBytes: number;
	/** Longest side of a thumbnail. */
	thumbnailEdge: number;
}
const LIMITS: PictureLimits = {
	reading: 4,
	idleEntries: 64,
	idleBytes: 64 * 1024 * 1024,
	activeBytes: 256 * 1024 * 1024,
	thumbnailEdge: 320,
};
const STILL = /^image\/(png|jpe?g|webp|bmp|avif)$/;

interface Entry {
	key: string;
	storyScoped: boolean;
	refs: number;
	bytes: number;
	objectUrl: string | null;
	url: Promise<string | null>;
	settle: (url: string | null) => void;
}

async function thumbnailOf(blob: Blob, edge: number): Promise<Blob> {
	if (!STILL.test(blob.type) || typeof createImageBitmap !== "function" || typeof document === "undefined") return blob;
	try {
		const image = await createImageBitmap(blob);
		try {
			const scale = edge / Math.max(image.width, image.height);
			if (scale >= 1) return blob;
			const canvas = document.createElement("canvas");
			canvas.width = Math.max(1, Math.round(image.width * scale));
			canvas.height = Math.max(1, Math.round(image.height * scale));
			const pen = canvas.getContext("2d");
			if (!pen) return blob;
			pen.drawImage(image, 0, 0, canvas.width, canvas.height);
			const small = await new Promise<Blob | null>(done => canvas.toBlob(done, "image/webp", 0.82));
			return small && small.size < blob.size ? small : blob;
		} finally {
			image.close();
		}
	} catch {
		return blob;
	}
}

/** Pictures by hash. The same hash is always the same picture, so an address stays good while who may see it stays the same. */
export function createPictures(commands: typeof Commands, epoch: () => number = () => 0, limits: Partial<PictureLimits> = {}) {
	const most = { ...LIMITS, ...limits };
	const known = new Map<string, Entry>();
	/** Let go by everyone, oldest first. */
	const idle = new Set<Entry>();
	const waiting = new Map<Entry, () => void>();
	const urgent = new Set<Entry>();
	let reading = 0;
	let destroyed = false;

	const keyOf = (sha256: string, { storyId = null, channel = null }: PictureScope, thumbnail: boolean) =>
		storyId ? JSON.stringify(thumbnail ? [epoch(), storyId, channel, sha256, "thumb"] : [epoch(), storyId, channel, sha256]) : thumbnail ? `${sha256}#thumb` : sha256;
	const sum = (entries: Iterable<Entry>) => [...entries].reduce((total, e) => total + e.bytes, 0);
	const current = (entry: Entry) => !destroyed && known.get(entry.key) === entry;

	function drop(entry: Entry) {
		if (known.get(entry.key) === entry) known.delete(entry.key);
		idle.delete(entry);
		waiting.delete(entry);
		urgent.delete(entry);
		if (entry.objectUrl) URL.revokeObjectURL(entry.objectUrl);
		entry.objectUrl = null;
		entry.settle(null);
	}
	function trim() {
		const room = sum(known.values()) - sum(idle) > most.activeBytes ? 0 : most.idleBytes;
		let bytes = sum(idle);
		for (const entry of idle) {
			if (idle.size <= most.idleEntries && bytes <= room) break;
			bytes -= entry.bytes;
			drop(entry);
		}
	}
	function next() {
		while (reading < most.reading && waiting.size) {
			const entry = urgent.values().next().value ?? waiting.keys().next().value!;
			const run = waiting.get(entry)!;
			waiting.delete(entry);
			urgent.delete(entry);
			run();
		}
	}
	function errorCodeOf(error: unknown): string | null {
		return error && typeof error === "object" && "code" in error && typeof error.code === "string" ? error.code : null;
	}
	const NO_THUMB_FALLBACK = new Set(["BLOB_NOT_FOUND", "UNAUTHORIZED", "STALE_VISIBILITY_EPOCH"]);

	function read(entry: Entry, sha256: string, scope: PictureScope, thumbnail: boolean, priority: PictureOptions["priority"]) {
		if (priority === "high") urgent.add(entry);
		waiting.set(entry, async () => {
			if (!current(entry) || entry.refs === 0) {
				if (current(entry)) drop(entry);
				return;
			}
			reading++;
			const asked = epoch();
			try {
				const input = {
					sha256,
					storyId: scope.storyId ?? null,
					channel: scope.channel ?? null,
				};
				let blob: Awaited<ReturnType<typeof commands.blobGetV1>>;
				let alreadyThumb = false;
				if (thumbnail && typeof commands.blobThumbnailV1 === "function") {
					try {
						blob = await commands.blobThumbnailV1(input);
						alreadyThumb = true;
					} catch (error) {
						const code = errorCodeOf(error);
						if (code && NO_THUMB_FALLBACK.has(code)) throw error;
						blob = await commands.blobGetV1(input);
					}
				} else {
					blob = await commands.blobGetV1(input);
				}
				if (!current(entry) || (scope.storyId && asked !== epoch())) return entry.settle(null);
				const full = new Blob([Uint8Array.from(atob(blob.dataB64), c => c.charCodeAt(0))], { type: blob.mimeType });
				const shown = thumbnail && !alreadyThumb ? await thumbnailOf(full, most.thumbnailEdge) : full;
				if (!current(entry)) return entry.settle(null);
				entry.objectUrl = URL.createObjectURL(shown);
				entry.bytes = shown.size;
				entry.settle(entry.objectUrl);
				if (entry.refs === 0) trim();
			} catch {
				// It may still arrive with a sync.
				if (known.get(entry.key) === entry) known.delete(entry.key);
				idle.delete(entry);
				entry.settle(null);
			} finally {
				reading--;
				next();
			}
		});
		next();
	}

	function acquire(sha256: string, scope: PictureScope = {}, { thumbnail = false, priority = "normal" }: PictureOptions = {}): PictureLease {
		if (destroyed) return { url: Promise.resolve(null), release() {} };
		const key = keyOf(sha256, scope, thumbnail);
		let entry = known.get(key);
		if (!entry) {
			let settle!: (url: string | null) => void;
			const url = new Promise<string | null>(done => (settle = done));
			const made: Entry = {
				key,
				storyScoped: key.startsWith("["),
				refs: 0,
				bytes: 0,
				objectUrl: null,
				url,
				settle,
			};
			known.set(key, made);
			entry = made;
			entry.refs++;
			read(made, sha256, scope, thumbnail, priority);
		} else {
			entry.refs++;
			if (priority === "high" && waiting.has(entry)) urgent.add(entry);
			idle.delete(entry);
		}
		const held = entry;
		let released = false;
		return {
			url: held.url,
			release() {
				if (released) return;
				released = true;
				held.refs--;
				if (held.refs > 0 || !current(held)) return;
				if (waiting.has(held)) return drop(held);
			idle.add(held);
				trim();
			},
		};
	}

	return {
		acquire,
		/** For a look that needs no hold. The address may go once others let it go. */
		url(sha256: string, scope: PictureScope = {}, options: PictureOptions = {}): Promise<string | null> {
			const lease = acquire(sha256, scope, options);
			return lease.url.finally(() => lease.release());
		},
		/** Who may see what changed. Pictures of stories are read again; shared ones stay. */
		forget() {
			for (const entry of [...known.values()].filter(e => e.storyScoped)) drop(entry);
		},
		destroy() {
			if (destroyed) return;
			destroyed = true;
			waiting.clear();
			urgent.clear();
			for (const entry of known.values()) {
				if (entry.objectUrl) URL.revokeObjectURL(entry.objectUrl);
				entry.objectUrl = null;
				entry.settle(null);
			}
			known.clear();
			idle.clear();
		},
		stats() {
			return {
				entries: known.size,
				idle: idle.size,
				idleBytes: sum(idle),
				activeBytes: sum(known.values()) - sum(idle),
				reading,
				waiting: waiting.size,
			};
		},
	};
}
export type Pictures = ReturnType<typeof createPictures>;
