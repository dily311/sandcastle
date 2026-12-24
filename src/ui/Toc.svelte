<script lang="ts">
	/** Goes to a part of a long page and shows which one is in sight. Nothing is hidden by it. */
	let { label, items, scroller }: { label: string; items: { id: string; label: string; count?: number; /** A line above. */ separated?: boolean }[]; /** What scrolls. */ scroller: HTMLElement | undefined } = $props();
	let current = $state("");
	let bar = $state<HTMLElement>();
	const partOf = (id: string) => scroller?.querySelector<HTMLElement>(`[id="${id}"]`);

	function look() {
		if (!scroller) return;
		const top = scroller.getBoundingClientRect().top + scroller.clientHeight / 4;
		const end = scroller.scrollTop > 0 && scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2;
		const passed = items.filter(item => (partOf(item.id)?.getBoundingClientRect().top ?? Infinity) <= top);
		current = (end ? items.at(-1) : (passed.at(-1) ?? items[0]))?.id ?? "";
	}
	$effect(() => {
		if (!scroller) return;
		look();
		scroller.addEventListener("scroll", look, { passive: true });
		return () => scroller?.removeEventListener("scroll", look);
	});
	$effect(() => {
		const button = bar?.querySelector<HTMLElement>(`[data-part="${current}"]`);
		if (bar && button && bar.scrollWidth > bar.clientWidth) bar.scrollTo?.({ left: button.offsetLeft - bar.clientWidth / 2 + button.offsetWidth / 2, behavior: "smooth" });
	});
	const go = (id: string) => partOf(id)?.scrollIntoView({ block: "start", behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
</script>

<nav aria-label={label} bind:this={bar}>
	{#each items as item (item.id)}
		{#if item.separated}<hr />{/if}
		<button type="button" data-part={item.id} aria-current={item.id === current ? "true" : undefined} onclick={() => go(item.id)}><span>{item.label}</span>{#if item.count !== undefined}<small>{item.count}</small>{/if}</button>
	{/each}
</nav>

<style>
	nav {
		display: flex;
		flex-direction: column;
		gap: var(--space-05);
		width: var(--toc-width);
		max-width: 100%;
	}
	button {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		min-height: var(--row-height);
		padding: 0 var(--content-inset);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-align: left;
		white-space: nowrap;
		transition: background var(--motion-fast);
	}
	button:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	[aria-current] {
		background: var(--bg-active);
		color: var(--text-primary);
		font-weight: var(--fw-medium);
	}
	hr {
		height: 1px;
		margin: var(--space-2) var(--content-inset);
		border: 0;
		background: var(--line);
	}
	span {
		flex: 1;
	}
	small {
		font-size: var(--fs-caption);
		font-weight: var(--fw-regular);
	}
	@media (max-width: 900px) {
		hr {
			display: none;
		}
		nav {
			position: sticky;
			z-index: 2;
			top: 0;
			flex-direction: row;
			width: auto;
			padding: var(--space-15) 0;
			overflow-x: auto;
			background: var(--bg-main);
			scrollbar-width: none;
			touch-action: pan-x pan-y;
		}
	}
</style>
