export interface Who {
	name: string;
	emotion: string | null;
}

export function splitWho(raw: string): Who {
	const i = raw.indexOf("|");
	if (i < 0) return { name: raw.trim(), emotion: null };
	const emotion = raw.slice(i + 1).trim();
	return { name: raw.slice(0, i).trim(), emotion: emotion || null };
}

const isWord = (c: string) => /[\p{L}\p{N}]/u.test(c);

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

export function splitPerson(key: string, people: string[][]): { index: number; emotion: string; tail: string } | null {
	const names: string[] = [];
	const owner: number[] = [];
	people.forEach((p, i) => p.forEach((n) => (names.push(n), owner.push(i))));
	const s = splitAssetKey(key, names);
	return s ? { ...s, index: owner[s.index] } : null;
}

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
	assets?: LookAsset[];
	version?: string | null;
}

export interface LookCast {
	name: string;
	avatar?: string | null;
	aliases?: string[];
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

export interface Look {
	src: string;
	full: string;
}
const pic = (p: { path: string; thumbnailPath?: string | null }): Look => ({ src: p.thumbnailPath || p.path, full: p.path });
const plain = (p: string): Look => ({ src: p, full: p });

function pickAsset(ch: LookCharacter, match: (a: LookAsset) => boolean): LookAsset | undefined {
	const usable = (ch.assets ?? []).filter((a) => a.enabled && match(a));
	const ver = (ch.version ?? "").toLowerCase();
	return usable.find((a) => a.folder.toLowerCase() === ver) ?? usable.find((a) => !a.folder);
}

function ownEmotion(ch: LookCharacter, emotion: string, cast: LookCast[]): LookAsset | undefined {
	const people = [[ch.name], ...cast.map(namesOf)];
	return pickAsset(ch, (a) => {
		const s = splitPerson(a.key, people);
		return s ? s.index === 0 && same(s.emotion, emotion) : same(a.key, emotion);
	});
}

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
