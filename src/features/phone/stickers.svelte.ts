// 이모티콘 팩 (5-K-3, ADR-039 ③): 갤러리 그림에 태그 `sticker:<팩>`. 이름은 "팩/이름" (백엔드 phone_extras::sticker_key와 같은 규칙)
import type { GeneratedImage } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";

export const STICKER_TAG = "sticker:";

export type Sticker = { key: string; pack: string; path: string };

export function stickerKey(pack: string, name: string | null | undefined, path: string): string {
	const base = name?.trim() ? name : (path.split(/[\\/]/).pop() ?? path);
	const dot = base.lastIndexOf(".");
	return `${pack.trim()}/${(dot > 0 ? base.slice(0, dot) : base).trim()}`;
}

export function stickersOf(images: GeneratedImage[]): Sticker[] {
	return images.flatMap((g) =>
		(g.tags ?? []).filter((t) => t.startsWith(STICKER_TAG)).map((t) => {
			const pack = t.slice(STICKER_TAG.length);
			return { key: stickerKey(pack, g.name, g.path), pack, path: g.path };
		}),
	);
}

class Stickers {
	list = $state<Sticker[]>([]);
	loaded = $state(false);

	get packs(): string[] {
		return [...new Set(this.list.map((s) => s.pack))];
	}
	async load() {
		const all = await call(commands.listGeneratedImages(), { source: "phone", silent: true }).catch(() => [] as GeneratedImage[]);
		this.list = stickersOf(all);
		this.loaded = true;
	}
	/** "팩/이름" → 그림 경로 */
	pathOf(key: string): string | null {
		return this.list.find((s) => s.key === key)?.path ?? null;
	}
	/** 그림 파일들을 갤러리로 가져와 팩에 넣는다 */
	async add(pack: string, paths: string[]) {
		const imported = await call(commands.importGalleryImages(paths), { source: "phone" });
		for (const g of imported) await call(commands.setImageTags(g.path, [...(g.tags ?? []), `${STICKER_TAG}${pack.trim()}`]), { source: "phone" });
		await this.load();
	}
}

export const stickers = new Stickers();
