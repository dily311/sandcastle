<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Face from "$/ui/Face.svelte";
	import ListRow from "$/ui/ListRow.svelte";
	import Menu from "$/ui/Menu.svelte";
	import StorySticker from "$/ui/StorySticker.svelte";
	import FolderDialog from "./FolderDialog.svelte";
	import { isPinned } from "./people";
	import { useApp } from "./state.svelte";
	import { href } from "./router.svelte";

	interface Props {
		story: Story;
		onopen: (e: MouseEvent) => void;
		onrename: () => void;
		ondelete: () => void;
	}
	let { story, onopen, onrename, ondelete }: Props = $props();
	const app = useApp();
	let filing = $state(false);
	let menu = $state<ReturnType<typeof Menu>>();
	const first = $derived(app.person(app.castOf(story.id)[0] ?? null));
	const active = $derived(app.router.route.page === "story" && app.mainStory(app.router.route.id)?.id === story.id);
</script>

<li oncontextmenu={e => menu?.onContext(e, true)}>
	<ListRow title={story.title} href={href({ page: "story", id: story.id })} current={active} onclick={onopen}>
		{#snippet picture()}{#if first}<Face person={first} size="1.375rem" />{:else}<StorySticker id={story.id} />{/if}{/snippet}
		{#snippet mark()}{#if isPinned(story)}<Icon name="pin" small />{/if}{/snippet}
		{#snippet tools()}
			<Menu
				bind:this={menu}
				look="small"
				label={t("stories.menu", { title: story.title })}
				items={[
					{ label: t("stories.rename"), icon: "edit", run: onrename },
					{ label: t(isPinned(story) ? "menu.unpin" : "menu.pin"), icon: "pin", run: () => app.patchStoryMeta(story.id, { pinned: isPinned(story) ? undefined : true }) },
					{ label: t("stories.folder"), icon: "folder", run: () => (filing = true) },
					{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: ondelete },
				]}
			/>
		{/snippet}
	</ListRow>
	{#if filing}<FolderDialog {story} onclose={() => (filing = false)} />{/if}
</li>
