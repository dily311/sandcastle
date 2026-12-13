<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Badge, Button, Dialog, Spinner } from "$shared/ui";
	import type { BackfillEstimateRow } from "./memorySettings";

	interface Props {
		open: boolean;
		loading?: boolean;
		rows: BackfillEstimateRow[];
		onrun: (selected: BackfillEstimateRow[]) => Promise<void>;
		onclose: () => void;
	}

	let { open, loading = false, rows, onrun, onclose }: Props = $props();

	let selectedIds = $state<Record<string, boolean>>({});
	let running = $state(false);

	$effect(() => {
		if (!open) {
			selectedIds = {};
			running = false;
			return;
		}
		void rows;
		selectedIds = {};
	});

	const grouped = $derived.by(() => {
		const map = new Map<string, { storyId: string; storyTitle: string; rows: BackfillEstimateRow[] }>();
		for (const row of rows) {
			let group = map.get(row.storyId);
			if (!group) {
				group = { storyId: row.storyId, storyTitle: row.storyTitle || row.storyId, rows: [] };
				map.set(row.storyId, group);
			}
			group.rows.push(row);
		}
		return Array.from(map.values());
	});

	const selectedRows = $derived(rows.filter((r) => selectedIds[r.id]));
	const totalCost = $derived(selectedRows.reduce((sum, r) => sum + r.estimatedCostUsd, 0));

	function kindLabel(kind: string): string {
		if (kind === "diary") return $_("settings.memoryBackfill.kindDiary");
		if (kind === "chapter") return $_("settings.memoryBackfill.kindChapter");
		return kind;
	}

	function formatCost(usd: number): string {
		if (!Number.isFinite(usd) || usd <= 0) return "$0.00";
		if (usd < 0.01) return `$${usd.toFixed(4)}`;
		return `$${usd.toFixed(2)}`;
	}

	function toggle(id: string, checked: boolean) {
		selectedIds = { ...selectedIds, [id]: checked };
	}

	async function handleRun() {
		if (running || selectedRows.length === 0) return;
		running = true;
		try {
			await onrun(selectedRows);
		} finally {
			running = false;
		}
	}

	function handleClose() {
		if (running) return;
		onclose();
	}
</script>

<Dialog
	{open}
	title={$_("settings.memoryBackfill.title")}
	description={$_("settings.memoryBackfill.desc")}
	size="lg"
	onclose={handleClose}
>
	{#if loading}
		<div class="loading"><Spinner /></div>
	{:else if rows.length === 0}
		<p class="empty">{$_("settings.memoryBackfill.empty")}</p>
	{:else}
		<div class="stories">
			{#each grouped as group (group.storyId)}
				<section class="story-group">
					<h3 class="story-title">{group.storyTitle}</h3>
					<ul class="row-list">
						{#each group.rows as row (row.id)}
							<li>
								<label class="bf-row">
									<input
										type="checkbox"
										checked={Boolean(selectedIds[row.id])}
										disabled={running}
										onchange={(e) => toggle(row.id, e.currentTarget.checked)}
									/>
									<Badge tone="neutral">{kindLabel(row.kind)}</Badge>
									<span class="bf-person">{row.personName || row.person || "-"}</span>
									<span class="bf-period">{row.period}</span>
									<span class="bf-cost">{formatCost(row.estimatedCostUsd)}</span>
								</label>
							</li>
						{/each}
					</ul>
				</section>
			{/each}
		</div>
	{/if}

	{#snippet footer()}
		<div class="foot">
			<span class="summary">
				{$_("settings.memoryBackfill.selectedSummary", {
					values: { count: selectedRows.length, cost: formatCost(totalCost) },
				})}
			</span>
			<div class="foot-btns">
				<Button variant="ghost" disabled={running} onclick={handleClose}>
					{$_("common.close")}
				</Button>
				<Button
					variant="primary"
					loading={running}
					disabled={running || selectedRows.length === 0}
					onclick={() => void handleRun()}
				>
					{$_("settings.memoryBackfill.runBtn", { values: { count: selectedRows.length } })}
				</Button>
			</div>
		</div>
	{/snippet}
</Dialog>

<style>
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-8) 0;
	}
	.empty {
		margin: 0;
		padding: var(--space-4) 0;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.stories {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.story-group {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.story-title {
		margin: 0;
		font-size: var(--text-sm);
		font-weight: 600;
		color: var(--text);
	}
	.row-list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.bf-row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.bf-row:hover {
		background: var(--surface-hover);
	}
	.bf-row input[type="checkbox"] {
		accent-color: var(--accent);
		flex: none;
		cursor: pointer;
	}
	.bf-person {
		color: var(--text);
		font-weight: 500;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.bf-period {
		flex: 1;
		min-width: 0;
		color: var(--text-muted);
		font-size: var(--text-xs);
		font-variant-numeric: tabular-nums;
	}
	.bf-cost {
		flex: none;
		color: var(--text);
		font-size: var(--text-xs);
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	.foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		width: 100%;
		flex-wrap: wrap;
	}
	.summary {
		font-size: var(--text-sm);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.foot-btns {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
</style>
