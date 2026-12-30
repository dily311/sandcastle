<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { GameMeta } from "../meta/gameMeta";
	import { diagnose, mild } from "../rules/diagnose";

	/** What would keep someone from playing this through. */
	let { game, music }: { game: GameMeta; music: string[] } = $props();
	const found = $derived(diagnose(game, music).toSorted((a, b) => Number(mild.includes(a.kind)) - Number(mild.includes(b.kind))));
</script>

{#if found.length}
	<ul>{#each found as one (`${one.kind}:${one.name}:${one.about}`)}<li class:mild={mild.includes(one.kind)}><Icon name={mild.includes(one.kind) ? "help" : "close"} small /><span><b>{one.name}</b> {t(`game.trouble.${one.kind}`, { about: one.about })}</span></li>{/each}</ul>
{:else}
	<p><Icon name="check" small />{t("game.troubleNone")}</p>
{/if}

<style>
	ul {
		display: grid;
		gap: var(--space-8);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		--ink: var(--color-danger-text);
		display: grid;
		grid-template-columns: auto 1fr;
		align-items: baseline;
		gap: var(--space-8);
	}
	.mild {
		--ink: var(--color-text-soft);
	}
	li > :global(:first-child) {
		color: var(--ink);
	}
	b {
		font: var(--text-body-strong);
	}
	p {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		margin: 0;
	}
</style>
