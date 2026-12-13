import type { RoomCastMember } from "$/features/cast/types";
import { invokeGetRoomCast } from "$/features/cast/cast.svelte";
import { call } from "$shared/ipc/client";
import { fileSrc } from "$shared/ipc/file";
import { library } from "./library.svelte";
import { lookFor, type LookCharacter } from "./castLook";

class CastStore {
	byStory = $state<Record<string, RoomCastMember[]>>({});
	private loading = new Set<string>();
	private imagesFor = new Set<string>();

	ensure(storyId: string, mainCharId?: string | null) {
		if (mainCharId && !library.images[mainCharId] && !this.imagesFor.has(mainCharId)) {
			this.imagesFor.add(mainCharId);
			void library.loadImages(mainCharId).finally(() => this.imagesFor.delete(mainCharId));
		}
		if (this.byStory[storyId] || this.loading.has(storyId)) return;
		this.loading.add(storyId);
		call(invokeGetRoomCast(storyId), { source: "chat", silent: true })
			.then((room) => {
				if (room && Array.isArray(room.members)) {
					this.byStory = { ...this.byStory, [storyId]: room.members };
				}
			})
			.catch(() => {})
			.finally(() => this.loading.delete(storyId));
	}

	forget() {
		this.byStory = {};
	}

	avatarOf(
		storyId: string,
		mainCharId: string | null | undefined,
	): (name: string, emotion: string | null) => { src: string; full: string } | null {
		const cast = (this.byStory[storyId] ?? []).map((m) => ({
			name: m.name,
			avatar: m.avatar,
			aliases: m.aliases,
		}));
		const look = (c: NonNullable<ReturnType<typeof library.character>>): LookCharacter => ({
			name: c.name,
			avatar: c.avatar,
			assets: library.images[c.id],
			version: library.assetVersion[c.id],
		});
		const mainChar = library.character(mainCharId);
		const main = mainChar ? look(mainChar) : undefined;
		const characterOf = (name: string) => {
			const c = library.characterByName(name);
			return c && c.id !== mainChar?.id ? look(c) : undefined;
		};
		return (name, emotion) => {
			const l = lookFor({ name, emotion }, main, cast, characterOf);
			return l ? { src: fileSrc(l.src) ?? l.src, full: fileSrc(l.full) ?? l.full } : null;
		};
	}
}
export const castStore = new CastStore();
