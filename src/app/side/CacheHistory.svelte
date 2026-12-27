<script lang="ts">
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { hitRate, type Turn } from "./cache";

	let { turns }: { turns: Turn[] } = $props();
	const last = $derived(turns.at(-1)!);
	const most = $derived(Math.max(...turns.map(turn => turn.input)));
	const n = (value: number) => value.toLocaleString(language());
	const percent = (of: Turn[]) => `${Math.round(hitRate(of) * 100)}%`;
</script>

<details>
	<summary><span class="caret"><Icon name="forward" small /></span>{t("cache.recent")}<span class="rate"><b>{percent(turns)}</b> {t("cache.average", { count: String(turns.length) })}</span></summary>
	<div class="bars">
		{#each turns as turn (turn.id)}
			<div class="bar" role="img" aria-label={t("cache.turn", { input: n(turn.input), cached: n(turn.cached), rate: percent([turn]), fresh: n(turn.fresh) })} style:height="{Math.max(12, (turn.input / most) * 100)}%">
				<i class="cached" style:height="{turn.input ? (turn.cached / turn.input) * 100 : 0}%"></i>
			</div>
		{/each}
	</div>
	<ul>
		<li><i class="cached"></i>{t("cache.read")}</li>
		<li><i class="fresh"></i>{t("cache.fresh")}</li>
	</ul>
	<p>{t("cache.last")} {t("cache.turn", { input: n(last.input), cached: n(last.cached), rate: percent([last]), fresh: n(last.fresh) })}</p>
</details>

<style>
	details {
		margin-top: var(--space-8);
		padding-top: var(--space-8);
		border-top: var(--stroke-thin) solid var(--color-line);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-control-small);
		list-style: none;
		cursor: pointer;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	.caret {
		display: inline-flex;
	}
	details[open] .caret {
		transform: rotate(90deg);
	}
	.rate {
		margin-left: auto;
	}
	b {
		color: var(--color-text);
		font: var(--text-body-strong);
	}
	.bars {
		display: flex;
		align-items: flex-end;
		gap: var(--space-4);
		height: 2.75rem;
		margin: var(--space-8) 0;
	}
	.bar {
		display: flex;
		flex: 0 1 1.5rem;
		align-items: flex-end;
		overflow: hidden;
		border-radius: var(--radius-small);
		background: var(--color-line);
	}
	.bar .cached {
		width: 100%;
	}
	.cached {
		background: var(--color-green-fill);
	}
	.fresh {
		background: var(--color-line);
	}
	ul {
		display: flex;
		gap: var(--space-12);
		margin: 0 0 var(--space-4);
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: 0.3125rem;
	}
	li i {
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 0.125rem;
	}
</style>
