<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Dialog, Spinner } from "$shared/ui";
	import type { UsedMemoryRow } from "./types";

	interface Props {
		open: boolean;
		seq: number | null;
		loading?: boolean;
		rows: UsedMemoryRow[];
		error?: string | null;
		onjump?: (seq: number) => void;
		onclose: () => void;
	}

	let {
		open,
		seq,
		loading = false,
		rows,
		error = null,
		onjump,
		onclose,
	}: Props = $props();

	let openMap = $state<Record<number, boolean>>({});
	$effect(() => {
		if (!open) {
			openMap = {};
			return;
		}
		const next: Record<number, boolean> = {};
		for (let i = 0; i < rows.length; i++) {
			next[i] = true;
		}
		openMap = next;
	});

	function parseSeqId(id: string): number | null {
		if (!/^\d+$/.test(id)) return null;
		const n = Number(id);
		return Number.isInteger(n) && n > 0 ? n : null;
	}
</script>

<Dialog
	{open}
	title={$_("memory.used.title")}
	description={seq !== null ? $_("memory.used.desc", { values: { seq } }) : undefined}
	size="lg"
	{onclose}
>
	{#if loading}
		<div class="loading"><Spinner /></div>
	{:else if error}
		<p class="ptotal is-error" role="alert">{error}</p>
	{:else if rows.length > 0}
		<p class="ptotal">{$_("memory.used.summary", { values: { count: rows.length } })}</p>
		<ol class="plist">
			{#each rows as row, i (`${row.id}:${i}`)}
				{@const jumpSeq = parseSeqId(row.id)}
				<li>
					<details
						class="prole"
						open={!!openMap[i]}
						ontoggle={(e) => {
							const isOpen = e.currentTarget.open;
							if (!!openMap[i] !== isOpen) openMap[i] = isOpen;
						}}
					>
						<summary>
							<b>{row.label}</b>
							<span class="psrc">{row.reason}</span>
							{#if jumpSeq !== null && onjump}
								<button
									type="button"
									class="pjump"
									aria-label={$_("memory.used.jumpAria", { values: { seq: jumpSeq } })}
									onclick={(e) => {
										e.preventDefault();
										e.stopPropagation();
										onjump(jumpSeq);
										onclose();
									}}
								>
									#{jumpSeq}
								</button>
							{/if}
						</summary>
						{#if openMap[i]}
							<pre>{row.text}</pre>
						{/if}
					</details>
				</li>
			{/each}
		</ol>
	{:else if open}
		<p class="ptotal">{$_("memory.used.empty")}</p>
	{/if}
</Dialog>

<style>
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-8) 0;
	}
	.ptotal {
		font-size: var(--text-sm);
		color: var(--text-muted);
		margin-bottom: var(--space-3);
	}
	.ptotal.is-error {
		color: var(--danger);
	}
	.plist {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.plist > li {
		min-width: 0;
	}
	.prole {
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.prole summary {
		cursor: pointer;
	}
	.prole summary > b {
		margin-right: var(--space-2);
		color: var(--text);
	}
	.psrc {
		display: inline-block;
		padding: 1px 6px;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		border: 1px solid var(--border);
		color: var(--text-muted);
		font-size: 11px;
		line-height: 1.4;
	}
	.pjump {
		margin-left: var(--space-2);
		padding: 1px 6px;
		border: none;
		border-radius: var(--radius-xs);
		background: var(--accent-soft);
		color: var(--accent-text);
		font: inherit;
		font-size: 11px;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	.pjump:hover {
		background: var(--accent-soft-hover);
	}
	.plist pre {
		margin: var(--space-1) 0 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-family: var(--font-mono);
		font-size: 12px;
		color: var(--text);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		max-height: 320px;
		overflow: auto;
	}
</style>
