<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Menu from "$/ui/Menu.svelte";
	import DeleteStoryDialog from "./DeleteStoryDialog.svelte";
	import FolderDialog from "./FolderDialog.svelte";
	import { isPinned } from "./people";
	import RenameStoryDialog from "./RenameStoryDialog.svelte";
	import { useApp } from "./state.svelte";

	/** What can be done with a story without opening it. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	let asking = $state<"rename" | "folder" | "delete" | null>(null);
	const close = () => (asking = null);
	let menu = $state<ReturnType<typeof Menu>>();
	export const onContext = (e: MouseEvent) => menu?.onContext(e, true);
</script>

<Menu
	bind:this={menu}
	label={t("stories.menu", { title: story.title })}
	items={[
		{ label: t("stories.rename"), icon: "edit", run: () => (asking = "rename") },
		{ label: t(isPinned(story) ? "menu.unpin" : "menu.pin"), icon: "pin", run: () => app.patchStoryMeta(story.id, { pinned: isPinned(story) ? undefined : true }) },
		{ label: t("stories.folder"), icon: "folder", run: () => (asking = "folder") },
		{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: () => (asking = "delete") },
	]}
/>
{#if asking === "rename"}<RenameStoryDialog {story} onclose={close} />{/if}
{#if asking === "folder"}<FolderDialog {story} onclose={close} />{/if}
{#if asking === "delete"}<DeleteStoryDialog {story} onclose={close} />{/if}
