<script lang="ts">
	// 명령 팔레트 (5-C-1-1): 단축키와 같은 동작 목록을 이름으로 찾아 실행. Ctrl+K (바꿀 수 있음)
	import { _ } from "svelte-i18n";
	import { tick } from "svelte";
	import { Search } from "@lucide/svelte";
	import { Dialog } from "$shared/ui";
	import { ACTIONS, displayKeys, palette, shortcuts } from "./shortcuts.svelte";

	let query = $state("");
	let index = $state(0);
	let input: HTMLInputElement | undefined = $state();

	const items = $derived(
		ACTIONS.filter((a) => a.id !== "app.palette" && (a.available?.() ?? true))
			.map((a) => ({ action: a, label: $_(a.labelKey), keys: shortcuts.keysOf(a.id) }))
			.filter((i) => i.label.toLowerCase().includes(query.trim().toLowerCase())),
	);

	$effect(() => {
		if (!palette.open) return;
		query = "";
		index = 0;
		void tick().then(() => input?.focus());
	});
	$effect(() => {
		void query;
		index = 0;
	});

	function run(i: number) {
		const it = items[i];
		if (!it) return;
		palette.open = false;
		it.action.run();
	}
	function onKey(e: KeyboardEvent) {
		if (e.key === "ArrowDown") index = Math.min(items.length - 1, index + 1);
		else if (e.key === "ArrowUp") index = Math.max(0, index - 1);
		else if (e.key === "Enter") run(index);
		else return;
		e.preventDefault();
	}
</script>

<Dialog bind:open={palette.open} title={$_("shortcuts.palette")} size="md">
	<div class="palette">
		<label class="search">
			<Search aria-hidden="true" />
			<input
				bind:this={input}
				bind:value={query}
				onkeydown={onKey}
				placeholder={$_("shortcuts.paletteSearch")}
				aria-label={$_("shortcuts.paletteSearch")}
				role="combobox"
				aria-expanded="true"
				aria-controls="palette-list"
				aria-activedescendant={items[index] ? `palette-${items[index].action.id}` : undefined} />
		</label>
		<ul id="palette-list" role="listbox" aria-label={$_("shortcuts.palette")}>
			{#each items as it, i (it.action.id)}
				<!-- svelte-ignore a11y_click_events_have_key_events (입력칸의 ↑↓·Enter로 고름) -->
				<li id="palette-{it.action.id}" role="option" aria-selected={i === index} class:on={i === index} onclick={() => run(i)} onmousemove={() => (index = i)}>
					<span>{it.label}</span>
					{#if it.keys[0]}<span class="keys">{#each displayKeys(it.keys[0]) as k (k)}<kbd>{k}</kbd>{/each}</span>{/if}
				</li>
			{:else}
				<li class="empty">{$_("shortcuts.paletteEmpty")}</li>
			{/each}
		</ul>
	</div>
</Dialog>

<style>
	.palette {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.search {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.search :global(svg) {
		width: 16px;
		height: 16px;
		color: var(--text-muted);
	}
	.search input {
		flex: 1;
		min-width: 0;
		border: 0;
		background: transparent;
		color: inherit;
		font: inherit;
		outline: none;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
		max-height: 50vh;
		overflow: auto;
	}
	li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		cursor: pointer;
	}
	li.on {
		background: var(--accent-soft);
	}
	li.empty {
		color: var(--text-muted);
		cursor: default;
	}
	.keys {
		display: inline-flex;
		gap: 4px;
	}
	kbd {
		min-width: 22px;
		padding: 1px 6px;
		border: 1px solid var(--border-strong);
		border-bottom-width: 2px;
		border-radius: 5px;
		font: inherit;
		font-size: var(--text-xs);
		text-align: center;
	}
</style>
