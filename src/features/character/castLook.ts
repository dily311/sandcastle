// 다인봇 말한 사람 그림 고르기 (5-F-2-4, ADR-023 추가). 순수 함수 — 화면·store와 떨어져 시험할 수 있게.
// 말머리 `이름|감정: 대사`에서 이름과 감정을 나누고, 그림은
//   앱의 같은 이름 캐릭터(감정 = 그 캐릭터의 에셋 키, 지금 판 → 공통) → 아바타
//   → 로어북 등장인물 그림(감정이 맞는 것 → 기본(감정 없음) → 첫 그림)
//   → 없음(이름 첫 글자)
// 순서로 고른다.

export interface Who {
	name: string;
	emotion: string | null;
}

/** `유나|smile` → { 유나, smile }. 감정이 없거나 비면 null */
export function splitWho(raw: string): Who {
	const i = raw.indexOf("|");
	if (i < 0) return { name: raw.trim(), emotion: null };
	const emotion = raw.slice(i + 1).trim();
	return { name: raw.slice(0, i).trim(), emotion: emotion || null };
}

export interface LookCharacter {
	name: string;
	avatar: string | null;
	/** 이 캐릭터의 에셋 (불러온 것만). 없으면 감정 그림 없이 아바타 */
	assets?: { key: string; path: string; thumbnailPath?: string | null; enabled: boolean; folder: string }[];
	/** 지금 쓰는 에셋 판 (없으면 공통만) */
	version?: string | null;
}

export interface LookCast {
	name: string;
	images: { emotion: string; path: string; thumbnailPath?: string | null }[];
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** 고른 그림: 보일 그림(썸네일이 있으면 썸네일)과 크게 볼 원래 그림 */
export interface Look {
	src: string;
	full: string;
}
const pic = (p: { path: string; thumbnailPath?: string | null }): Look => ({ src: p.thumbnailPath || p.path, full: p.path });

/** 그림. 없으면 null → 이름 첫 글자 */
export function lookFor(who: Who, characterOf: (name: string) => LookCharacter | undefined, cast: LookCast[]): Look | null {
	const ch = characterOf(who.name);
	if (ch) {
		if (who.emotion && ch.assets?.length) {
			const usable = ch.assets.filter((a) => a.enabled && same(a.key, who.emotion!));
			const ver = (ch.version ?? "").toLowerCase();
			const hit = usable.find((a) => a.folder.toLowerCase() === ver) ?? usable.find((a) => !a.folder);
			if (hit) return pic(hit);
		}
		if (ch.avatar) return { src: ch.avatar, full: ch.avatar };
	}
	const member = cast.find((m) => m.name === who.name);
	if (member?.images.length) {
		const img =
			(who.emotion && member.images.find((i) => same(i.emotion, who.emotion!))) || member.images.find((i) => !i.emotion) || member.images[0];
		return pic(img);
	}
	return null;
}
