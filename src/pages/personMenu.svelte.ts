import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { isFavorite } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";

/** What can be done with a character. A page leaves out what it has a button for. */
export function personMenu(app: AppState, person: Person, ondelete: () => void, shown: ("start" | "edit" | "favorite")[] = []): MenuItem[] {
	const favorite = isFavorite(person);
	const buttons: MenuItem[] = [
		{ label: t("people.start"), icon: "send", run: () => void app.startWith(person) },
		{ label: t("people.edit"), icon: "edit", run: () => app.router.go({ page: "characters", id: person.id, edit: true }) },
		{ label: t(favorite ? "people.unfavorite" : "people.favorite"), icon: "heart", run: () => void app.favor(person.id, !favorite) },
	];
	return [
		...buttons.filter((_, i) => !shown.includes((["start", "edit", "favorite"] as const)[i])),
		{ label: t("people.write"), icon: "chat", run: () => void app.writeTo(person.id) },
		{ label: t("people.exportPng"), icon: "image", run: () => void app.exportPerson(person.id, "png_v3") },
		{ label: t("people.exportJson"), icon: "download", run: () => void app.exportPerson(person.id, "json_v3") },
		{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: ondelete },
	];
}
