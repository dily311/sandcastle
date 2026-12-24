import type { commands as Commands } from "$/lib/bindings";
import { shrink } from "./files";

const TILE = 320;

/** Pictures by hash. The same hash is always the same picture, so an address stays good. */
export function createPictures(commands: typeof Commands) {
	const known = new Map<string, Promise<string | null>>();
	const small = new Map<string, Promise<string | null>>();
	const read = async (sha256: string) => {
		const { dataB64, mimeType } = await commands.blobGetV1({ sha256 });
		return new Blob([Uint8Array.from(atob(dataB64), c => c.charCodeAt(0))], { type: mimeType });
	};
	/** For lists: only as large as a tile, so that hundreds fit in memory. */
	async function tile(sha256: string): Promise<string | null> {
		try {
			const blob = await read(sha256);
			if (typeof createImageBitmap === "undefined" || blob.type === "image/svg+xml" || blob.size < 40_000) return URL.createObjectURL(blob);
			return URL.createObjectURL(await shrink(blob, TILE));
		} catch {
			small.delete(sha256);
			return null;
		}
	}
	return {
		read,
		small(sha256: string): Promise<string | null> {
			let found = small.get(sha256);
			if (!found) small.set(sha256, (found = tile(sha256)));
			return found;
		},
		url(sha256: string): Promise<string | null> {
			let found = known.get(sha256);
			if (!found) {
				found = read(sha256).then(
					blob => URL.createObjectURL(blob),
					() => {
						// It may still arrive with a sync.
						known.delete(sha256);
						return null;
					},
				);
				known.set(sha256, found);
			}
			return found;
		},
	};
}
