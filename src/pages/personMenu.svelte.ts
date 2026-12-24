import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { isFavorite } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";

/** What can be done with a character, in the list and on their own page. */
export function personMenu(app: AppState, person: Person, ondelete: () => void): MenuItem[] {
	const favorite = isFavorite(person);
	return [
		{ label: t(favorite ? "people.unfavorite" : "people.favorite"), icon: "heart", run: () => void app.favor(person.id, !favorite) },
		{ label: t("people.exportPng"), icon: "image", run: () => void app.exportPerson(person.id, "png_v3") },
		{ label: t("people.exportJson"), icon: "download", run: () => void app.exportPerson(person.id, "json_v3") },
		{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: ondelete },
	];
}
