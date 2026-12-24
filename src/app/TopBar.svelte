<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { barTools } from "./bar.svelte";
	import StoryMenu from "./StoryMenu.svelte";
	import { useApp } from "./state.svelte";
	import type { Route, Side } from "./router.svelte";

	interface Props {
		story: Story | undefined;
		leftOpen: boolean;
		rightOpen: boolean;
		toggle: (side: Side) => void;
	}
	let { story, leftOpen, rightOpen, toggle }: Props = $props();
	const app = useApp();
	const { router, layout } = app;
	const reading = $derived(!!story && app.reading.has(story.id));
	const title = $derived.by(() => {
		const { page } = router.route;
		if (page === "story") return story?.title ?? "";
		if (router.route.page === "settings" && router.route.tab) return t(`settings.${router.route.tab}`);
		return page === "diagnostics" ? "" : t(`nav.${page}` satisfies TextKey);
	});
	/** The list this page came from, for the pages a phone shows one at a time. */
	const above = $derived.by((): Route | null => {
		const { route } = router;
		if ((route.page === "characters" || route.page === "library") && route.id) return route.edit ? { page: route.page, id: route.id } : { page: route.page };
		if (route.page !== "settings" || !route.tab) return null;
		return route.item ? { page: "settings", tab: route.tab } : { page: "settings" };
	});
	/** Settings keep their list in sight where there is room. */
	const back = $derived(above && (layout.narrow || router.route.page !== "settings") ? above : null);
</script>

<header>
	{#if !layout.narrow || !back}
		<IconButton icon="left" label={t(leftOpen ? "side.leftClose" : "side.leftOpen")} aria-expanded={leftOpen} onclick={() => toggle("left")} />
	{/if}
	{#if back}<IconButton icon="back" label={t("nav.back")} onclick={() => router.up(back)} />{/if}
	<!-- What is in sight says where one is. The name is for those who hear the page. -->
	<h1 class="sr-only">{title}</h1>
	<span></span>
	{#if story}
		<IconButton icon="book" label={t("menu.read")} aria-pressed={reading} onclick={() => (reading ? app.reading.delete(story.id) : app.reading.add(story.id))} />
		<StoryMenu {story} listOpen={leftOpen} toggleList={() => toggle("left")} />
		<IconButton icon="right" label={t(rightOpen ? "side.rightClose" : "side.rightOpen")} aria-expanded={rightOpen} onclick={() => toggle("right")} />
	{:else}{@render barTools()?.()}{/if}
</header>

<style>
	header {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-1);
		height: calc(var(--topbar-height) + var(--safe-top));
		padding: var(--safe-top) calc(var(--page-gutter) + var(--bare-shift) + var(--safe-right)) 0 calc(var(--page-gutter) + var(--bare-shift) + var(--safe-left));
	}
	/* What comes after it stands at the right. */
	span {
		flex: 1;
	}
</style>
