<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { useApp } from "./state.svelte";
	import type { Side } from "./router.svelte";

	interface Props {
		story: Story | undefined;
		leftOpen: boolean;
		rightOpen: boolean;
		toggle: (side: Side) => void;
	}
	let { story, leftOpen, rightOpen, toggle }: Props = $props();
	const { router, layout } = useApp();
	const title = $derived.by(() => {
		const { page } = router.route;
		if (page === "story") return story?.title ?? "";
		return page === "diagnostics" ? "" : t(`nav.${page}` satisfies TextKey);
	});
</script>

<header>
	<IconButton icon="left" label={t(leftOpen ? "side.leftClose" : "side.leftOpen")} aria-expanded={leftOpen} onclick={() => toggle("left")} />
	<!-- The sidebar already names the page when it is in view. -->
	<h1><span class:sr-only={!story && !layout.narrow}>{title}</span></h1>
	{#if story}
		<IconButton icon="right" label={t(rightOpen ? "side.rightClose" : "side.rightOpen")} aria-expanded={rightOpen} onclick={() => toggle("right")} />
	{/if}
</header>

<style>
	header {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		height: calc(var(--topbar-height) + var(--safe-top));
		padding: var(--safe-top) calc(var(--space-3) + var(--safe-right)) 0 calc(var(--space-3) + var(--safe-left));
	}
	h1 {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
