<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import DeleteStoryDialog from "./DeleteStoryDialog.svelte";
	import FolderDialog from "./FolderDialog.svelte";
	import { pick } from "./files";
	import { assetsOf, isPinned } from "./people";
	import RenameStoryDialog from "./RenameStoryDialog.svelte";
	import TellDialog from "./TellDialog.svelte";
	import ExportStory from "./side/ExportStory.svelte";
	import { useApp } from "./state.svelte";

	let { story, listOpen, toggleList }: { story: Story; listOpen: boolean; toggleList: () => void } = $props();
	const app = useApp();
	const { router } = app;
	const pages = ["home", "stories", "characters", "world", "phone", "library", "settings"] as const;
	let asking = $state<"rename" | "export" | "folder" | "tell" | "delete" | null>(null);
	const parent = $derived(app.parentOf(story));
	const branches = $derived(app.branchesOf(story.id));
	const reading = $derived(app.reading.has(story.id));
	const pinned = $derived(isPinned(story));

	async function cover() {
		if (assetsOf(story).background) return app.setCover(story.id, null);
		const [file] = await pick("image/*", false);
		const sha = file && (await app.savePicture(file));
		if (sha) await app.setCover(story.id, sha);
	}
	const items = $derived<MenuItem[]>([
		{ label: t(listOpen ? "menu.closeList" : "menu.openList"), icon: "left", run: toggleList },
		{ label: t("menu.goTo"), icon: "undo", separated: true, items: pages.map(page => ({ label: t(`nav.${page}`), icon: page, run: () => router.go({ page }) })) },
		{ label: t("stories.new"), icon: "plus", separated: true, run: () => app.newStory() },
		{ label: t("menu.search"), icon: "search", separated: true, run: () => app.search(story.id) },
		{ label: t("menu.read"), icon: "book", checked: reading, run: () => void (reading ? app.reading.delete(story.id) : app.reading.add(story.id)) },
		{ label: t("stories.rename"), icon: "edit", separated: true, run: () => (asking = "rename") },
		{ label: t(pinned ? "menu.unpin" : "menu.pin"), icon: "pin", run: () => app.patchStoryMeta(story.id, { pinned: pinned ? undefined : true }) },
		{ label: t(assetsOf(story).background ? "menu.noCover" : "menu.cover"), icon: "image", run: cover },
		...(parent ? [] : [{ label: t("stories.folder"), icon: "folder" as const, run: () => void (asking = "folder") }]),
		{ label: t("menu.startAgain"), icon: "plus", separated: true, run: () => void app.startAgain(story.id) },
		{ label: t("menu.copy"), icon: "copy", run: () => app.split(story.id, "copy") },
		{ label: t("menu.branch"), icon: "branch", run: () => app.split(story.id, "branch") },
		...(parent ? [{ label: t("menu.toParent"), icon: "back" as const, run: () => router.go({ page: "story", id: parent.id }) }] : []),
		...(branches.length ? [{ label: t("menu.branches"), icon: "branch" as const, items: branches.map(b => ({ label: b.title, run: () => router.go({ page: "story", id: b.id }) })) }] : []),
		...(story.personaId && app.castOf(story.id).length ? [{ label: t("tell.title"), icon: "phone" as const, separated: true, run: () => void (asking = "tell") }] : []),
		{ label: t("menu.export"), icon: "download", separated: true, run: () => (asking = "export") },
		{ label: t("stories.delete"), icon: "trash", danger: true, run: () => (asking = "delete") },
	]);
</script>

<Menu icon="dots" label={t("stories.menu", { title: story.title })} {items} />
{#if asking === "rename"}<RenameStoryDialog {story} onclose={() => (asking = null)} />{/if}
{#if asking === "folder"}<FolderDialog {story} onclose={() => (asking = null)} />{/if}
{#if asking === "tell"}<TellDialog {story} onclose={() => (asking = null)} />{/if}
{#if asking === "delete"}<DeleteStoryDialog {story} onclose={() => (asking = null)} />{/if}
{#if asking === "export"}<Dialog title={t("export.title")} onclose={() => (asking = null)}><ExportStory {story} /></Dialog>{/if}
