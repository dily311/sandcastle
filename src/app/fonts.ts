import type { AppSettingsV1_Serialize as Settings, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import type { Library } from "./library.svelte";
import type { Pictures } from "./pictures";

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
const places = { appFontId: ["--font-ui"], textFontId: ["--font-story"], monoFontId: ["--font-code"] } as const;

/** Puts the person's own fonts in place of the built-in ones. Only the newest wish is put in place. */
export function createFonts(library: Library, files: Pick<Pictures, "acquire">) {
	const loaded = new Map<string, Promise<FontFace[]>>();
	let worn: FontFace[] = [];
	let applyGen = 0;
	let disposed = false;
	const faceOf = async (item: Item, face: Face) => {
		const lease = files.acquire(face.blobSha256);
		try {
			const url = await lease.url;
			return url ? await new FontFace(item.name, `url(${url})`, { weight: String(face.weight), style: face.italic ? "italic" : "normal" }).load() : null;
		} finally {
			lease.release();
		}
	};
	const load = (item: Item) => {
		let done = loaded.get(item.id);
		if (!done) {
			const made = Promise.all(facesOf(item).map(face => faceOf(item, face))).then(
				faces => faces.filter(face => face !== null),
				() => {
					if (loaded.get(item.id) === made) loaded.delete(item.id);
					return [];
				},
			);
			loaded.set(item.id, made);
			done = made;
		}
		return done;
	};
	const wear = (faces: FontFace[]) => {
		for (const face of worn) if (!faces.includes(face)) document.fonts.delete(face);
		for (const face of faces) if (!worn.includes(face)) document.fonts.add(face);
		worn = faces;
	};
	return {
		async apply(settings: Settings) {
			const mine = ++applyGen;
			const stale = () => disposed || mine !== applyGen;
			const ids = Object.keys(places) as (keyof typeof places)[];
			if (ids.some(id => settings[id]) && !library.all("font").length) await library.load().catch(() => {});
			if (stale()) return;
			const items = ids.map(id => library.get(settings[id]));
			const faces = (await Promise.all(items.map(item => (item ? load(item) : [])))).flat();
			if (stale()) return;
			wear(faces);
			ids.forEach((id, i) => {
				const item = items[i];
				for (const name of places[id]) {
					if (item) document.documentElement.style.setProperty(name, `${JSON.stringify(item.name)}, "IBM Plex Sans KR", system-ui, sans-serif`);
					else if (id === "textFontId" && settings.textLook.serif) document.documentElement.style.setProperty(name, "var(--font-serif)");
					else document.documentElement.style.removeProperty(name);
				}
			});
		},
		destroy() {
			if (disposed) return;
			disposed = true;
			applyGen++;
			wear([]);
			loaded.clear();
		},
	};
}
