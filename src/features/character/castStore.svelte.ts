// 대화마다의 다인봇 출연진 (5-F-2-4, M46). 감정 그림은 대화 캐릭터의 에셋 (M47-4). "멀티 프로필 그림"을 켰을 때만 읽는다 (Lazy Initialization).
// 그림 고르기는 castLook.ts의 순수 함수. 출연진을 고치면 forget()으로 다시 읽게 한다.
import type { RoomCastMember_Serialize as RoomCastMember } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { fileSrc } from "$shared/ipc/file";
import { library } from "./library.svelte";
import { lookFor, type LookCharacter } from "./castLook";

class CastStore {
  byConv = $state<Record<string, RoomCastMember[]>>({});
  private loading = new Set<string>();

  private imagesFor = new Set<string>();

  /** 아직 안 읽었으면 읽는다: 대화의 등장인물과, 대화 캐릭터의 에셋(감정 그림). effect에서 부를 것 — derived 안에서 부르면 상태를 바꾸게 됨 */
  ensure(convId: string, mainCharId?: string | null) {
    if (
      mainCharId &&
      !library.images[mainCharId] &&
      !this.imagesFor.has(mainCharId)
    ) {
      this.imagesFor.add(mainCharId);
      void library
        .loadImages(mainCharId)
        .finally(() => this.imagesFor.delete(mainCharId));
    }
    if (this.byConv[convId] || this.loading.has(convId)) return;
    this.loading.add(convId);
    call(commands.getRoomCast(convId), { source: "chat", silent: true })
      .then(
        (room) => (this.byConv = { ...this.byConv, [convId]: room.members }),
      )
      .catch(() => {})
      .finally(() => this.loading.delete(convId));
  }

  /** 출연진·그림이 바뀌면 */
  forget() {
    this.byConv = {};
  }

  /** 말한 사람 그림 고르기: 대화의 캐릭터 → 이 대화방 출연진(대화 캐릭터 에셋의 `이름_감정`) → 같은 이름의 다른 앱 캐릭터 (M47-4) */
  avatarOf(
    convId: string,
    mainCharId: string | null | undefined,
  ): (
    name: string,
    emotion: string | null,
  ) => { src: string; full: string } | null {
    const cast = (this.byConv[convId] ?? []).map((m) => ({
      name: m.name,
      avatar: m.avatar,
    }));
    const look = (
      c: NonNullable<ReturnType<typeof library.character>>,
    ): LookCharacter => ({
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
      return l
        ? { src: fileSrc(l.src) ?? l.src, full: fileSrc(l.full) ?? l.full }
        : null;
    };
  }
}
export const castStore = new CastStore();
