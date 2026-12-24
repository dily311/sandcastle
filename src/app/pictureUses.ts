import type { BlobRecordV1 as Kept } from "$/lib/bindings";
import { language, t } from "$/i18n/index.svelte";
import { stickersOf } from "$/pages/story/rendered";
import { assetsOf, chapterNotesOf } from "./people";
import type { AppState } from "./state.svelte";

export type Where = "people" | "items" | "stories";
export type Uses = Map<string, { where: Where; name: string }[]>;
/** Pictures are named by hash wherever they are used. */
export function usesOf(app: AppState): Uses {
	const found: Uses = new Map();
	const note = (sha: string | null, where: Where, name: string) => sha && found.set(sha, [...(found.get(sha) ?? []), { where, name }]);
	for (const p of app.people) {
		const { avatar, background, expressions } = assetsOf(p);
		note(avatar, "people", p.name);
		note(background, "people", t("pictures.background", { name: p.name }));
		for (const e of expressions) note(e.blobSha256, "people", `${p.name} · ${e.label}`);
	}
	for (const pack of app.library.all("sticker_pack")) for (const s of stickersOf(pack)) note(s.blobSha256, "items", `${pack.name} · ${s.label}`);
	for (const s of app.everyStory) {
		note(assetsOf(s).background, "stories", s.title);
		for (const sha of Object.values(chapterNotesOf(s).banners)) note(sha, "stories", s.title);
	}
	return found;
}
/** Pictures have no names of their own: who uses one says what it is, or else the day it came. */
export const nameOf = (uses: Uses, kept: Kept) => [...new Set(uses.get(kept.sha256)?.map(u => u.name))].join(", ") || new Date(Number(kept.createdAt)).toLocaleDateString(language());
