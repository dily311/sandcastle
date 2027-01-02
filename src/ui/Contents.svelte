<script lang="ts">
	import type { Snippet } from "svelte";

	/** Parts that go on in one line, and beside them their names to jump by. `titles` are the labels of the sections inside. */
	let { label, titles, start = false, index, children }: { label: string; titles: string[]; start?: boolean; index?: Snippet; children: Snippet } = $props();
	let body = $state<HTMLElement>();
	let now = $state("");
	/** On the way to a pressed name, what passes by is not the place. */
	let going = false;
	const sectionOf = (title: string) => [...(body?.querySelectorAll("section") ?? [])].find(one => one.getAttribute("aria-label") === title);
	const scroller = () => body?.closest<HTMLElement>("[data-scroll]");
	function look() {
		const box = scroller();
		if (going || !box) return;
		const line = box.getBoundingClientRect().top + box.clientHeight / 4;
		const passed = titles.filter(title => (sectionOf(title)?.getBoundingClientRect().top ?? Infinity) <= line);
		now = (box.scrollTop > 0 && box.scrollTop + box.clientHeight >= box.scrollHeight - 2 ? titles.at(-1) : passed.at(-1)) ?? titles[0] ?? "";
	}
	$effect(() => {
		void titles;
		const box = scroller();
		if (!box) return;
		look();
		const free = () => (going = false);
		const own = ["wheel", "touchmove", "keydown", "pointerdown"];
		box.addEventListener("scroll", look, { passive: true });
		for (const type of own) box.addEventListener(type, free, { passive: true });
		return () => {
			box.removeEventListener("scroll", look);
			for (const type of own) box.removeEventListener(type, free);
		};
	});
	function go(title: string) {
		[going, now] = [true, title];
		sectionOf(title)?.scrollIntoView?.({ block: "start" });
	}
</script>

<div class="layout" class:start>
	<nav aria-label={label}>
		{@render index?.()}
		{#each titles as title (title)}<button type="button" class="sc-press" aria-current={title === now ? "location" : undefined} onclick={() => go(title)}>{title}</button>{/each}
	</nav>
	<div class="body" bind:this={body}>{@render children()}</div>
</div>

<style>
	.layout {
		display: grid;
		grid-template-columns: minmax(0, var(--width-story)) var(--width-tile);
		justify-content: space-between;
		gap: var(--space-48);
	}
	.start {
		grid-template-columns: var(--width-side) minmax(0, var(--width-story));
		justify-content: center;
	}
	nav {
		position: sticky;
		top: var(--space-16);
		display: flex;
		order: 1;
		flex-direction: column;
		align-self: start;
		gap: var(--space-2);
	}
	.start > nav {
		order: 0;
	}
	button {
		--press-ink: var(--color-text-faint);
		min-height: var(--height-pill);
		padding: 0 var(--space-10);
		border-radius: var(--radius-small);
		font: var(--text-caption);
		text-align: start;
		white-space: nowrap;
	}
	button[aria-current] {
		--press-ink: var(--color-text);
		font: var(--text-caption-medium);
	}
	.start button {
		--press-ink: var(--color-text);
		min-height: var(--height-row);
		border-radius: var(--radius-control);
		font: var(--text-body);
	}
	.start button[aria-current] {
		--press-rest: var(--color-selected);
		--press-ink: var(--color-on-selected);
		font: var(--text-body-medium);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-section);
		min-width: 0;
	}
	.body > :global(section) {
		scroll-margin-top: var(--space-16);
	}
	:global(:root:is([data-size="small"], [data-size="medium"], [data-size="large"])) .layout {
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-16);
	}
	:global(:root:is([data-size="small"], [data-size="medium"], [data-size="large"])) nav {
		z-index: var(--layer-bar);
		top: 0;
		flex-flow: row wrap;
		order: 0;
		margin: 0 calc(-1 * var(--space-page));
		padding: var(--space-4) calc(var(--space-page) - var(--space-10));
		background-color: var(--color-background);
	}
</style>
