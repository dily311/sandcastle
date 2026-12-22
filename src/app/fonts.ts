import type { AppSettingsV1_Serialize as Settings, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import type { Library } from "./library.svelte";
import type { createPictures } from "./pictures";

interface Face {
	blobSha256: string;
	weight: number;
	italic: boolean;
}
const facesOf = (item: Item): Face[] => {
	try {
		const { faces } = JSON.parse(item.dataJson);
		return Array.isArray(faces) ? faces : [];
	} catch {
		return [];
	}
};
const places = { appFontId: ["--font-ui", "--font-heading"], textFontId: ["--font-story"], monoFontId: ["--font-mono"] } as const;

/** Puts the person's own fonts in place of the built-in ones. */
export function createFonts(library: Library, files: ReturnType<typeof createPictures>) {
	const loaded = new Map<string, Promise<unknown>>();
	const load = (item: Item) => {
		let done = loaded.get(item.id);
		if (!done) {
			done = Promise.all(
				facesOf(item).map(async face => {
					const url = await files.url(face.blobSha256);
					if (url) document.fonts.add(await new FontFace(item.name, `url(${url})`, { weight: String(face.weight), style: face.italic ? "italic" : "normal" }).load());
				}),
			).catch(() => loaded.delete(item.id));
			loaded.set(item.id, done);
		}
		return done;
	};
	return {
		load,
		async apply(settings: Settings) {
			const ids = Object.keys(places) as (keyof typeof places)[];
			if (ids.some(id => settings[id]) && !library.all("font").length) await library.load().catch(() => {});
			for (const id of ids) {
				const item = library.get(settings[id]);
				if (item) await load(item);
				for (const name of places[id]) {
					if (item) document.documentElement.style.setProperty(name, `${JSON.stringify(item.name)}, "Pretendard Variable", system-ui, sans-serif`);
					else if (id === "textFontId" && settings.textLook.serif) document.documentElement.style.setProperty(name, "var(--font-serif)");
					else document.documentElement.style.removeProperty(name);
				}
			}
		},
	};
}
