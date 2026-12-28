import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
import { isFavorite } from "$/app/people";
import type { AppState } from "$/app/state.svelte";
import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";

/** What can be done with a person, in the list and on their own page. */
export function personMenu(app: AppState, person: Person, ondelete: () => void): MenuItem[] {
	const favorite = isFavorite(person);
	const more: MenuItem[] =
		person.kind !== "persona"
			? [
					{
						label: t("menu.export"),
						icon: "download",
						items: ([["png_v3", "image"], ["json_v3", "overview"], ["charx", "folder"], ["bundle", "world"], ["png_v2", "image"], ["json_v2", "overview"]] as const).map(([format, icon]) => ({ label: t(`people.export.${format}`), icon, separated: format === "png_v2", run: () => void app.exportPerson(person.id, format) })),
					},
				]
			: [{ label: t("providers.makeDefault"), icon: "check", disabled: app.persona?.id === person.id, run: () => void app.change({ defaultPersonaId: person.id }) }];
	return [{ label: t(favorite ? "people.unfavorite" : "people.favorite"), icon: "heart", run: () => void app.favor(person.id, !favorite) }, ...more, { label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: ondelete }];
}
