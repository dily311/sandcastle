<script lang="ts">
	import type { Snippet } from "svelte";
	import { useApp } from "$/app/state.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Face from "$/ui/Face.svelte";

	/** A face in its own column, and beside it the name with what they say. The number stands under the face, or before the name when there is none. */
	let { person, name = person?.name, number = null, tools, children }: { person: Person | undefined; name?: string | null; number?: number | null; tools?: Snippet; children: Snippet } = $props();
	const app = useApp();
	const look = $derived(app.settings?.messageLook);
	const shape = $derived((person?.kind === "persona" ? look?.personaFace : look?.characterFace) ?? "circle");
</script>

{#snippet count()}{#if number !== null}<span class="number" title={t("entry.number", { number: String(number) })}>#{number}</span>{/if}{/snippet}
<div class="line">
	{#if person && shape !== "none"}<div class="side"><Face {person} {shape} size="2.5rem" />{@render count()}</div>{/if}
	<div class="words">
		{#if name || tools}<div class="head">{#if !person || shape === "none"}{@render count()}{/if}{#if name}<b>{name}</b>{/if}{@render tools?.()}</div>{/if}
		{@render children()}
	</div>
</div>

<style>
	.line {
		display: flex;
		gap: var(--space-3);
	}
	.side {
		display: flex;
		flex-direction: column;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-1);
	}
	.number {
		padding: 0 0.375rem;
		border-radius: 0.375rem;
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-variant-numeric: tabular-nums;
	}
	.words {
		flex: 1;
		min-width: 0;
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 1.625rem;
		margin-bottom: var(--space-1);
	}
	b {
		font-size: var(--fs-secondary);
	}
</style>
