// 다인봇 말한 사람 그림 고르기 (5-F-2-4, ADR-023 추가, M47-4). 순수 함수 — 화면·store와 떨어져 시험할 수 있게.
// 말머리 `이름|감정: 대사`에서 이름과 감정을 나누고, 그림은
//   대화의 캐릭터(감정 = 에셋 키, `캐릭터이름_감정`도) → 아바타
//   → 이 대화방의 출연진(감정 = 대화 캐릭터 에셋 중 `출연진이름_감정` → `출연진이름` 기본 그림) → 출연진 프사
//   → 같은 이름의 다른 앱 캐릭터(그 캐릭터의 에셋) → 아바타
//   → 없음(이름 첫 글자)
// 순서로 고른다. 에셋은 지금 판(폴더) → 공통, 켜진 것만.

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

const isWord = (c: string) => /[\p{L}\p{N}]/u.test(c);

/**
 * 에셋 키에서 사람 이름 떼기 (M47-4, 백엔드 `cast::split_asset_key`와 같은 규칙):
 * `이름_감정`·`이름-감정`·`이름 감정` → 그 이름의 순번과 감정, `이름`만 → 빈 감정(기본 그림).
 * 대소문자 무시, 긴 이름부터, 이름 바로 뒤가 끝이거나 글자·숫자가 아닐 때만. `tail`은 이름 뒤 그대로(구분자 포함, 이름 바꾸기용)
 */
export function splitAssetKey(key: string, names: string[]): { index: number; emotion: string; tail: string } | null {
	const k = [...key.trim()];
	const order = names
		.map((n, i) => ({ n: [...n.trim()], i }))
		.filter((x) => x.n.length)
		.sort((a, b) => b.n.length - a.n.length);
	for (const { n, i } of order) {
		if (k.length < n.length || !n.every((c, j) => c.toLowerCase() === k[j].toLowerCase())) continue;
		const tail = k.slice(n.length).join("");
		if (tail && isWord(tail[0])) continue;
		let at = 0;
		const t = [...tail];
		while (at < t.length && !isWord(t[at])) at++;
		return { index: i, emotion: t.slice(at).join("").trim(), tail };
	}
	return null;
}

/** 사람마다 여러 이름(이름·별칭, M48-4)일 때: 그 사람의 순번과 감정 */
export function splitPerson(key: string, people: string[][]): { index: number; emotion: string; tail: string } | null {
	const names: string[] = [];
	const owner: number[] = [];
	people.forEach((p, i) => p.forEach((n) => (names.push(n), owner.push(i))));
	const s = splitAssetKey(key, names);
	return s ? { ...s, index: owner[s.index] } : null;
}

/** 에셋 키에서 이 출연진으로 볼 이름들: 이름과 별칭 */
export const namesOf = (c: { name: string; aliases?: string[] }) => [c.name, ...(c.aliases ?? [])].map((n) => n.trim()).filter(Boolean);

export interface LookAsset {
	key: string;
	path: string;
	thumbnailPath?: string | null;
	enabled: boolean;
	folder: string;
}

export interface LookCharacter {
	name: string;
	avatar: string | null;
	/** 이 캐릭터의 에셋 (불러온 것만). 없으면 감정 그림 없이 아바타 */
	assets?: LookAsset[];
	/** 지금 쓰는 에셋 판 (없으면 공통만) */
	version?: string | null;
}

export interface LookCast {
	name: string;
	avatar?: string | null;
	/** 에셋 키에서 이 사람으로 볼 다른 이름 (M48-4) */
	aliases?: string[];
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** 고른 그림: 보일 그림(썸네일이 있으면 썸네일)과 크게 볼 원래 그림 */
export interface Look {
	src: string;
	full: string;
}
const pic = (p: { path: string; thumbnailPath?: string | null }): Look => ({ src: p.thumbnailPath || p.path, full: p.path });
const plain = (p: string): Look => ({ src: p, full: p });

/** 켜진 에셋 중 맞는 것: 지금 판 → 공통 */
function pickAsset(ch: LookCharacter, match: (a: LookAsset) => boolean): LookAsset | undefined {
	const usable = (ch.assets ?? []).filter((a) => a.enabled && match(a));
	const ver = (ch.version ?? "").toLowerCase();
	return usable.find((a) => a.folder.toLowerCase() === ver) ?? usable.find((a) => !a.folder);
}

/** 캐릭터 자기 감정 그림: 키가 감정 그대로이거나 `캐릭터이름_감정` (출연진 이름이 붙은 키는 빼고) */
function ownEmotion(ch: LookCharacter, emotion: string, cast: LookCast[]): LookAsset | undefined {
	const people = [[ch.name], ...cast.map(namesOf)];
	return pickAsset(ch, (a) => {
		const s = splitPerson(a.key, people);
		return s ? s.index === 0 && same(s.emotion, emotion) : same(a.key, emotion);
	});
}

/**
 * 그림. 없으면 null → 이름 첫 글자.
 * `main`: 대화의 캐릭터 (출연진 그림도 이 캐릭터의 에셋), `cast`: 이 대화방의 출연진, `characterOf`: 같은 이름의 다른 앱 캐릭터
 */
export function lookFor(who: Who, main: LookCharacter | undefined, cast: LookCast[], characterOf: (name: string) => LookCharacter | undefined): Look | null {
	if (main && same(main.name, who.name)) {
		const hit = who.emotion ? ownEmotion(main, who.emotion, cast) : undefined;
		if (hit) return pic(hit);
		if (main.avatar) return plain(main.avatar);
	}
	const at = cast.findIndex((m) => same(m.name, who.name));
	const member = cast[at];
	if (member) {
		if (main) {
			const people = [[main.name], ...cast.map(namesOf)];
			const mine = (want: string) => (a: LookAsset) => {
				const s = splitPerson(a.key, people);
				return !!s && s.index === at + 1 && same(s.emotion, want);
			};
			const hit = (who.emotion ? pickAsset(main, mine(who.emotion)) : undefined) ?? pickAsset(main, mine(""));
			if (hit) return pic(hit);
		}
		if (member.avatar) return plain(member.avatar);
	}
	const other = characterOf(who.name);
	if (other) {
		const hit = who.emotion ? ownEmotion(other, who.emotion, []) : undefined;
		if (hit) return pic(hit);
		if (other.avatar) return plain(other.avatar);
	}
	return null;
}
