import type { commands as Commands } from "$/lib/bindings";

/** Pictures by hash. The same hash is always the same picture, so an address stays good. */
export function createPictures(commands: typeof Commands) {
	const known = new Map<string, Promise<string | null>>();
	return {
		url(sha256: string): Promise<string | null> {
			let found = known.get(sha256);
			if (!found) {
				found = commands.blobGetV1({ sha256 }).then(
					async blob => {
						const bytes = Uint8Array.from(atob(blob.dataB64), c => c.charCodeAt(0));
						return URL.createObjectURL(new Blob([bytes], { type: blob.mimeType }));
					},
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
