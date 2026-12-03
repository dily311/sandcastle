// 대화마다의 다인봇 등장인물과 그림 (5-F-2-4). "멀티 프로필 그림"을 켰을 때만 읽는다 (Lazy Initialization).
// 그림 고르기는 castLook.ts의 순수 함수. 로어북에서 그림을 바꾸면 forget()으로 다시 읽게 한다.
import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { fileSrc } from "$shared/ipc/file";
import { library } from "./library.svelte";
import { lookFor, type LookCharacter } from "./castLook";

class CastStore {
	byConv = $state<Record<string, CastMember[]>>({});
	private loading = new Set<string>();

	private imagesFor = new Set<string>();

	/** 아직 안 읽었으면 읽는다: 대화의 등장인물과, 대화 캐릭터의 에셋(감정 그림). effect에서 부를 것 — derived 안에서 부르면 상태를 바꾸게 됨 */
	ensure(convId: string, mainCharId?: string | null) {
		if (mainCharId && !library.images[mainCharId] && !this.imagesFor.has(mainCharId)) {
			this.imagesFor.add(mainCharId);
			void library.loadImages(mainCharId).finally(() => this.imagesFor.delete(mainCharId));
		}
		if (this.byConv[convId] || this.loading.has(convId)) return;
		this.loading.add(convId);
		call(commands.listConversationCast(convId), { source: "chat", silent: true })
			.then((list) => (this.byConv = { ...this.byConv, [convId]: list }))
			.catch(() => {})
			.finally(() => this.loading.delete(convId));
	}

	/** 등장인물 그림이 바뀌면 (로어북 편집) */
	forget() {
		this.byConv = {};
	}

	/** 말한 사람 그림 고르기. 대화의 캐릭터가 같은 이름의 다른 캐릭터보다 먼저 */
	avatarOf(convId: string, mainCharId: string | null | undefined): (name: string, emotion: string | null) => { src: string; full: string } | null {
		const cast = this.byConv[convId] ?? [];
		const main = library.character(mainCharId);
		const look = (c: NonNullable<ReturnType<typeof library.character>>): LookCharacter => ({
			name: c.name,
			avatar: c.avatar,
			assets: library.images[c.id],
			version: library.assetVersion[c.id],
		});
		const characterOf = (name: string) => {
			const c = main && main.name === name ? main : library.characterByName(name);
			return c ? look(c) : undefined;
		};
		return (name, emotion) => {
			const l = lookFor({ name, emotion }, characterOf, cast);
			return l ? { src: fileSrc(l.src) ?? l.src, full: fileSrc(l.full) ?? l.full } : null;
		};
	}
}
export const castStore = new CastStore();
