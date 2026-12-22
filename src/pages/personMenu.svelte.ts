import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { isFavorite } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";

/** What can be done with a person, in the list and on their own page. */
export function personMenu(app: AppState, person: Person, ondelete: () => void): MenuItem[] {
	const favorite = isFavorite(person);
	const more: MenuItem[] =
		person.kind === "character"
			? [
					{ label: t("people.exportPng"), icon: "image", run: () => void app.exportPerson(person.id, "png_v3") },
					{ label: t("people.exportJson"), icon: "download", run: () => void app.exportPerson(person.id, "json_v3") },
				]
			: [{ label: t("providers.makeDefault"), icon: "check", disabled: app.persona?.id === person.id, run: () => void app.change({ defaultPersonaId: person.id }) }];
	return [{ label: t(favorite ? "people.unfavorite" : "people.favorite"), icon: "heart", run: () => void app.favor(person.id, !favorite) }, ...more, { label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: ondelete }];
}
