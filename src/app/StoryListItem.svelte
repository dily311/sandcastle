<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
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
	const active = $derived(app.router.route.page === "story" && app.mainStory(app.router.route.id)?.id === story.id);
</script>

<li class:active>
	<a href={href({ page: "story", id: story.id })} aria-current={active ? "page" : undefined} onclick={onopen}>
		<StorySticker id={story.id} /><span>{story.title}</span>{#if isPinned(story)}<Icon name="pin" small />{/if}
	</a>
	<Menu
		label={t("stories.menu", { title: story.title })}
		items={[
			{ label: t("stories.rename"), icon: "edit", run: onrename },
			{ label: t(isPinned(story) ? "menu.unpin" : "menu.pin"), icon: "pin", run: () => app.patchStoryMeta(story.id, { pinned: isPinned(story) ? undefined : true }) },
			{ label: t("stories.folder"), icon: "stories", run: () => (filing = true) },
			{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: ondelete },
		]}
	/>
	{#if filing}<FolderDialog {story} onclose={() => (filing = false)} />{/if}
</li>

<style>
	li {
		display: flex;
		align-items: center;
		border-radius: var(--radius-sm);
	}
	li:hover {
		background: var(--bg-hover);
	}
	li.active {
		background: var(--bg-main);
		font-weight: var(--fw-bold);
	}
	a {
		display: flex;
		flex: 1;
		align-items: center;
		gap: 0.625rem;
		min-width: 0;
		min-height: var(--row-height);
		padding: 0 0 0 var(--side-pad);
		font-size: var(--side-font);
	}
	a > :global(svg:last-child:not(:first-child)) {
		margin-left: auto;
		color: var(--text-secondary);
	}
	span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	@media (hover: hover) {
		li:not(:hover, :focus-within, .active) :global([aria-haspopup]) {
			opacity: 0;
		}
	}
	li > :global([aria-haspopup]) {
		height: var(--row-height);
	}
</style>
