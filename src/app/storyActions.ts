import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";
import { choosePicture } from "./choosing.svelte";
import { assetsOf, isPinned } from "./people";
import type { AppState } from "./state.svelte";

/** What a window has to ask before it is done to a story. */
export type Asking = { story: Story; what: "rename" | "folder" | "delete" };

/** The cover people pick themselves. Without one the app finds a picture. */
export function coverItems(app: AppState, story: Story): MenuItem[] {
	const own = assetsOf(story).background;
	const pick = async () => {
		const sha = await choosePicture();
		if (sha) await app.setCover(story.id, sha);
	};
	return [{ label: t(own ? "menu.changeCover" : "menu.cover"), icon: "image", run: () => void pick() }, ...(own ? [{ label: t("menu.noCover"), icon: "close" as const, run: () => void app.setCover(story.id, null) }] : [])];
}
export const pinItem = (app: AppState, story: Story): MenuItem => ({ label: t(isPinned(story) ? "menu.unpin" : "menu.pin"), icon: "pin", run: () => void app.patchStoryMeta(story.id, { pinned: isPinned(story) ? undefined : true }) });

/** The menu of a story in any list. */
export const storyItems = (app: AppState, story: Story, ask: (asking: Asking) => void): MenuItem[] => [
	{ label: t("stories.rename"), icon: "edit", run: () => ask({ story, what: "rename" }) },
	pinItem(app, story),
	...coverItems(app, story),
	{ label: t("stories.folder"), icon: "folder", run: () => ask({ story, what: "folder" }) },
	{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: () => ask({ story, what: "delete" }) },
];
