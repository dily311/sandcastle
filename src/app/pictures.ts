import type { commands as Commands } from "$/lib/bindings";

/** The story and room a picture is shown in. Without one it is a picture of the shared gallery or of someone's card. */
export interface PictureScope {
	storyId?: string | null;
	channel?: string | null;
}

/** Pictures by hash. The same hash is always the same picture, so an address stays good while who may see it stays the same. */
export function createPictures(commands: typeof Commands, epoch: () => number = () => 0) {
	const known = new Map<string, Promise<string | null>>();
	const made = new Map<string, string>();
	const keyOf = (sha256: string, { storyId = null, channel = null }: PictureScope) => (storyId ? JSON.stringify([epoch(), storyId, channel, sha256]) : sha256);
	return {
		url(sha256: string, scope: PictureScope = {}): Promise<string | null> {
			const key = keyOf(sha256, scope);
			let found = known.get(key);
			if (!found) {
				const asked = epoch();
				found = commands.blobGetV1({ sha256, storyId: scope.storyId ?? null, channel: scope.channel ?? null }).then(
					async blob => {
						if (scope.storyId && asked !== epoch()) return null;
						const bytes = Uint8Array.from(atob(blob.dataB64), c => c.charCodeAt(0));
						const url = URL.createObjectURL(new Blob([bytes], { type: blob.mimeType }));
						made.set(key, url);
						return url;
					},
					() => {
						// It may still arrive with a sync.
						known.delete(key);
						return null;
					},
				);
				known.set(key, found);
			}
			return found;
		},
		/** Who may see what changed. Pictures of stories are read again; shared ones stay. */
		forget() {
			for (const key of [...known.keys()].filter(key => key.startsWith("["))) {
				const url = made.get(key);
				if (url) URL.revokeObjectURL(url);
				made.delete(key);
				known.delete(key);
			}
		},
	};
}
export type Pictures = ReturnType<typeof createPictures>;
