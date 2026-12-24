<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import ListRow from "$/ui/ListRow.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { held } from "$/ui/press";
	import Thumb from "$/ui/Thumb.svelte";
	import { href } from "./router.svelte";
	import { useApp } from "./state.svelte";
	import { type Asking, storyItems } from "./storyActions";

	let { story, onopen, onask }: { story: Story; onopen: (e: MouseEvent) => void; onask: (asking: Asking) => void } = $props();
	const app = useApp();
	let menu = $state<ReturnType<typeof Menu>>();
	const active = $derived(app.router.route.page === "story" && app.mainStory(app.router.route.id)?.id === story.id);
</script>

<li oncontextmenu={e => menu?.onContext(e, true)} {@attach held((x, y) => menu?.openAt(x, y))}>
	<ListRow title={story.title} href={href({ page: "story", id: story.id })} current={active} onclick={onopen}>
		{#snippet picture()}<Thumb name={story.title} sha256={app.coverOf(story)} size="var(--face-xs)" />{/snippet}
		{#snippet tools()}<Menu bind:this={menu} look="small" icon="dots" label={t("stories.menu", { title: story.title })} items={storyItems(app, story, onask)} />{/snippet}
	</ListRow>
</li>
