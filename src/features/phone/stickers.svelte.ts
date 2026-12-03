// 이모티콘 팩 (5-K-3·5-L, ADR-039): 갤러리 그림에 태그 `sticker:<팩>`, 대표 그림은 `sticker-cover:<팩>`, 뜻은 그림 정보의 description.
// 이름은 "팩/이름" (백엔드 phone_extras::sticker_key와 같은 규칙)
import type { GeneratedImage } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";

export const STICKER_TAG = "sticker:";
export const COVER_TAG = "sticker-cover:";
/** 이전 메시지의 팩/이름 키를 이름 변경 뒤에도 해석하기 위한 태그 */
export const ALIAS_TAG = "sticker-alias:";

export type Sticker = { key: string; aliases: string[]; pack: string; path: string; name: string; description: string; cover: boolean; tags: string[] };
export type Pack = { name: string; cover: string | null; count: number };

export function stickerKey(pack: string, name: string | null | undefined, path: string): string {
	return `${pack.trim()}/${stickerName(name, path)}`;
}

/** 보일 이름: 원래 이름 또는 파일 이름, 확장자 뺌 */
export function stickerName(name: string | null | undefined, path: string): string {
	const base = name?.trim() ? name : (path.split(/[\\/]/).pop() ?? path);
	const dot = base.lastIndexOf(".");
	return (dot > 0 ? base.slice(0, dot) : base).trim();
}

export function stickersOf(images: GeneratedImage[]): Sticker[] {
	return images.flatMap((g) => {
		const tags = g.tags ?? [];
		return tags
			.filter((t) => t.startsWith(STICKER_TAG))
			.map((t) => {
				const pack = t.slice(STICKER_TAG.length);
				return {
					key: stickerKey(pack, g.name, g.path),
					aliases: tags.filter((tag) => tag.startsWith(ALIAS_TAG)).map((tag) => tag.slice(ALIAS_TAG.length)),
					pack,
					path: g.path,
					name: stickerName(g.name, g.path),
					description: (g as { description?: string | null }).description ?? "",
					cover: tags.includes(COVER_TAG + pack),
					tags,
				};
			});
	});
}

/** 팩 목록: 이름 순, 대표 그림(없으면 첫 그림) */
export function packsOf(list: Sticker[]): Pack[] {
	const names = [...new Set(list.map((s) => s.pack))].sort((a, b) => a.localeCompare(b));
	return names.map((name) => {
		const items = list.filter((s) => s.pack === name);
		return { name, cover: (items.find((s) => s.cover) ?? items[0])?.path ?? null, count: items.length };
	});
}

/** 보내는 줄: 뜻이 있으면 title로 같이 (AI가 키워드만이 아니라 뜻을 앎, 5-L-1) */
export function stickerLine(s: Pick<Sticker, "key" | "description">): string {
	const d = s.description.trim().replace(/"/g, "'").slice(0, 120);
	return d ? `<sticker title="${d}">${s.key}</sticker>` : `<sticker>${s.key}</sticker>`;
}

/** 새 팩 이름: "<기본> N" 중 비어 있는 첫 번호 */
export function nextPackName(packs: string[], base: string): string {
	for (let n = 1; ; n++) if (!packs.includes(`${base} ${n}`)) return `${base} ${n}`;
}

/** 태그 고치기: 팩 이름 바꾸기·빼기에 쓰는 순수 함수 */
export function retag(tags: string[], from: string, to: string | null): string[] {
	const out = tags.filter((t) => t !== STICKER_TAG + from && t !== COVER_TAG + from);
	if (to) {
		out.push(STICKER_TAG + to);
		if (tags.includes(COVER_TAG + from)) out.push(COVER_TAG + to);
	}
	return [...new Set(out)];
}

class Stickers {
	list = $state<Sticker[]>([]);
	loaded = $state(false);

	get packs(): Pack[] {
		return packsOf(this.list);
	}
	async load() {
		const all = await call(commands.listGeneratedImages(), { source: "phone", silent: true }).catch(() => [] as GeneratedImage[]);
		this.list = stickersOf(all);
		this.loaded = true;
	}
	byKey(key: string): Sticker | null {
		return this.list.find((s) => s.key === key) ?? this.list.find((s) => s.aliases.includes(key)) ?? null;
	}
	/** "팩/이름" → 그림 경로 */
	pathOf(key: string): string | null {
		return this.byKey(key)?.path ?? null;
	}
	private async tags(path: string, tags: string[]) {
		await call(commands.setImageTags(path, tags), { source: "phone" });
	}
	/** 그림 파일들을 갤러리로 가져와 팩에 넣는다 (이름은 파일 이름에서) */
	async add(pack: string, paths: string[]) {
		const imported = await call(commands.importGalleryImages(paths), { source: "phone" });
		for (const g of imported) await this.tags(g.path, [...(g.tags ?? []), STICKER_TAG + pack.trim()]);
		await this.load();
	}
	async renamePack(from: string, to: string) {
		const name = to.trim();
		if (!name || name === from || name.includes("/")) return;
		for (const s of this.list.filter((x) => x.pack === from)) await this.tags(s.path, [...new Set([...retag(s.tags, from, name), ALIAS_TAG + s.key])]);
		await this.load();
	}
	/** 팩 지우기: 태그만 뗌 (그림은 갤러리에 남음) */
	async deletePack(name: string) {
		for (const s of this.list.filter((x) => x.pack === name)) await this.tags(s.path, retag(s.tags, name, null));
		await this.load();
	}
	/** 팩에서 빼기 (그림은 갤러리에 남음) */
	async remove(s: Sticker) {
		await this.tags(s.path, retag(s.tags, s.pack, null));
		await this.load();
	}
	/** 팩 대표 그림 (팩마다 하나) */
	async setCover(s: Sticker) {
		for (const x of this.list.filter((y) => y.pack === s.pack && y.cover && y.path !== s.path)) await this.tags(x.path, x.tags.filter((t) => t !== COVER_TAG + s.pack));
		if (!s.cover) await this.tags(s.path, [...s.tags, COVER_TAG + s.pack]);
		await this.load();
	}
	async rename(s: Sticker, name: string) {
		const n = name.trim();
		if (!n || n === s.name || n.includes("/")) return;
		if (!s.tags.includes(ALIAS_TAG + s.key)) await this.tags(s.path, [...s.tags, ALIAS_TAG + s.key]);
		await call(commands.renameGalleryImage(s.path, n), { source: "phone" });
		await this.load();
	}
	async describe(s: Sticker, description: string) {
		if (description.trim() === s.description) return;
		await call(commands.setImageDescription(s.path, description), { source: "phone" });
		await this.load();
	}
}

export const stickers = new Stickers();
