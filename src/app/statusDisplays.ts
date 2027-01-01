import type { LibraryItemV1_Serialize as Item, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { hostIdOf, parse } from "./people";
import type { AppState } from "./state.svelte";

export const statusPlaces = ["inline", "sticker", "top", "frame"] as const;
export type StatusPlace = (typeof statusPlaces)[number];
export interface StatusDisplay {
	panelId: string;
	place: StatusPlace;
	emoji?: string;
	blobSha256?: string;
}
export type ResolvedStatusDisplay = StatusDisplay & { name: string };
/** Missing means an old story; "character" (or imported null) means explicitly inherit a single character; [] means none. */
export function statusDisplaysOf(record: { metaJson: string }): StatusDisplay[] | null | undefined {
	const meta = parse(record.metaJson);
	if (!("statusDisplays" in meta)) return undefined;
	if (meta.statusDisplays === null || meta.statusDisplays === "character") return null;
	if (!Array.isArray(meta.statusDisplays)) return [];
	const seen = new Set<string>();
	return meta.statusDisplays.flatMap((raw): StatusDisplay[] => {
		if (!raw || typeof raw !== "object" || typeof raw.panelId !== "string" || !raw.panelId || seen.has(raw.panelId) || !statusPlaces.includes(raw.place)) return [];
		seen.add(raw.panelId);
		const icon = typeof raw.blobSha256 === "string" && /^[a-f0-9]{64}$/.test(raw.blobSha256) ? { blobSha256: raw.blobSha256 }
			: typeof raw.emoji === "string" && raw.emoji.trim() ? { emoji: [...raw.emoji.trim()].slice(0, 16).join("") } : {};
		return [{ panelId: raw.panelId, place: raw.place, ...icon }];
	});
}
export function applicableStatusPanels(items: Item[], owners: string[], storyId?: string): Item[] {
	return items.filter(item => item.kind === "status_panel" && item.enabled && !item.deletedAtMs &&
		(item.scope === "global" || (item.scope === "character" && !!item.scopeId && owners.includes(item.scopeId)) || (item.scope === "story" && storyId !== undefined && item.scopeId === storyId)) &&
		(typeof parse(item.dataJson).template === "string" && String(parse(item.dataJson).template).trim()));
}
export const statusPanelsFor = (app: AppState, story: Story) => applicableStatusPanels(app.library.all("status_panel"), [...app.castOf(story.id), ...[hostIdOf(story)].filter((id): id is string => id !== null)], story.id);
export const singleStatusCharacter = (app: AppState, story: Story) => {
	const cast = app.castOf(story.id);
	return cast.length === 1 ? app.person(cast[0]) : undefined;
};
export function statusConfigFor(app: AppState, story: Story): { legacy: boolean; inherited: boolean; entries: StatusDisplay[] } {
	const own = statusDisplaysOf(story);
	if (Array.isArray(own)) return { legacy: false, inherited: false, entries: own };
	const character = singleStatusCharacter(app, story);
	const defaults = character && statusDisplaysOf(character);
	if (character && Array.isArray(defaults)) {
		const allowed = new Set(applicableStatusPanels(app.library.all("status_panel"), [character.id]).map(p => p.id));
		return { legacy: false, inherited: true, entries: defaults.filter(d => allowed.has(d.panelId)) };
	}
	return { legacy: own === undefined, inherited: false, entries: [] };
}
export function statusForPlace(app: AppState, story: Story, place: StatusPlace): { legacy: boolean; entries: ResolvedStatusDisplay[] } {
	const { legacy, entries } = statusConfigFor(app, story);
	const panels = statusPanelsFor(app, story);
	return { legacy: legacy && app.settings?.statusPlace === place, entries: entries.flatMap(display => {
		const panel = panels.find(item => item.id === display.panelId);
		return panel && display.place === place ? [{ ...display, name: panel.name }] : [];
	}) };
}
