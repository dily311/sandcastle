<script lang="ts">
	// 단가표 (CLAUDE.md 1-A-3, ADR-007): 모델별 단가를 사용자가 적는다. 앱은 가격을 넣어 두지 않는다(가격은 바뀐다).
	// 사용량 × 단가 = "추정" 금액. 실행 기록 화면이 열려 있을 때만 불러온다
	import { onDestroy, onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Plus, Trash2 } from "@lucide/svelte";
	import type { ModelPrice } from "$ipc/bindings";
	import { Button, IconButton, Input } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";

	interface Props {
		/** 사용 기록에 나온 모델 (아직 단가가 없으면 빈 줄로 보여줌) */
		models: string[];
		onchanged?: () => void;
	}
	let { models, onchanged }: Props = $props();
	const src = { source: "pricing" };

	type Row = { model: string; currency: string; input: string; output: string; chars: string; image: string; saved: boolean };
	let saved = $state<ModelPrice[]>([]);
	let drafts = $state<Record<string, Row>>({});
	let newModel = $state("");

	const str = (v: number | null | undefined) => (v == null ? "" : String(v));
	const num = (v: string) => (v.trim() === "" || Number.isNaN(Number(v)) ? null : Number(v));
	function toRow(p: ModelPrice): Row {
		return { model: p.model, currency: p.currency, input: str(p.inputPerMtok), output: str(p.outputPerMtok), chars: str(p.per1kChars), image: str(p.perImage), saved: true };
	}
	const empty = (model: string): Row => ({ model, currency: saved[0]?.currency ?? "$", input: "", output: "", chars: "", image: "", saved: false });

	async function load() {
		saved = await call(commands.listModelPrices(), { ...src, silent: true }).catch(() => []);
		drafts = Object.fromEntries(saved.map((p) => [p.model, toRow(p)]));
	}
	onMount(load);

	// 저장된 단가 + 사용 기록에만 있는 모델
	const rows = $derived.by(() => {
		const out = Object.values(drafts);
		for (const m of models) if (m && !drafts[m]) out.push(empty(m));
		return out.sort((a, b) => Number(b.saved) - Number(a.saved) || a.model.localeCompare(b.model));
	});
	const timers = new Map<string, ReturnType<typeof setTimeout>>();
	onDestroy(() => {
		for (const t of timers.values()) clearTimeout(t);
		timers.clear();
	});
	function field(r: Row, key: keyof Omit<Row, "model" | "saved">, v: string) {
		const next = { ...(drafts[r.model] ?? r), [key]: v };
		drafts[r.model] = next;
		scheduleSave(r.model);
	}
	function scheduleSave(model: string) {
		const prev = timers.get(model);
		if (prev) clearTimeout(prev);
		timers.set(
			model,
			setTimeout(() => {
				timers.delete(model);
				void flushSave(model);
			}, 700),
		);
	}
	function dirty(r: Row) {
		const p = saved.find((x) => x.model === r.model);
		if (!p) return [r.input, r.output].some((v) => v.trim() !== "");
		const o = toRow(p);
		return o.currency !== r.currency || o.input !== r.input || o.output !== r.output;
	}
	async function flushSave(model: string) {
		const prev = timers.get(model);
		if (prev) {
			clearTimeout(prev);
			timers.delete(model);
		}
		const r = drafts[model];
		if (!r || !dirty(r)) return;
		await save(r);
	}
	async function save(r: Row) {
		const payload = { model: r.model, currency: r.currency, inputPerMtok: num(r.input), outputPerMtok: num(r.output), per1kChars: num(r.chars), perImage: num(r.image) };
		const upserted = await call(commands.upsertModelPrice(payload), src);
		const idx = saved.findIndex((x) => x.model === r.model);
		if (upserted) {
			if (idx >= 0) saved[idx] = upserted;
			else saved = [...saved, upserted];
			if (drafts[r.model] === r) drafts[r.model] = toRow(upserted);
		} else {
			if (idx >= 0) saved = saved.filter((x) => x.model !== r.model);
			if (drafts[r.model] === r) delete drafts[r.model];
		}
		onchanged?.();
	}
	async function remove(r: Row) {
		const prev = timers.get(r.model);
		if (prev) {
			clearTimeout(prev);
			timers.delete(r.model);
		}
		if (r.saved) await call(commands.deleteModelPrice(r.model), src);
		await load();
		onchanged?.();
	}
	function add() {
		const m = newModel.trim();
		if (!m) return;
		if (!drafts[m]) drafts[m] = empty(m);
		newModel = "";
	}
</script>

<p class="lead">{$_("settings.priceTable.leadPrefix")}<b>{$_("settings.priceTable.leadBold")}</b>{$_("settings.priceTable.leadSuffix")}</p>
<div class="table" role="table" aria-label={$_("settings.priceTable.tableAria")}>
	<div class="head" role="row">
		<span role="columnheader">{$_("settings.priceTable.colModel")}</span>
		<span role="columnheader">{$_("settings.priceTable.colCurrency")}</span>
		<span role="columnheader">{$_("settings.priceTable.colInput")}</span>
		<span role="columnheader">{$_("settings.priceTable.colOutput")}</span>
		<span></span>
	</div>
	{#each rows as r (r.model)}
		<div class="row" role="row">
			<code class="model" title={r.model}>{r.model}</code>
			<Input class="cur" value={r.currency} maxlength={4} aria-label={$_("settings.priceTable.currencyAria")} oninput={(e) => field(r, "currency", e.currentTarget.value)} onblur={() => void flushSave(r.model)} />
			<Input type="number" min="0" step="any" value={r.input} aria-label={$_("settings.priceTable.inputAria")} oninput={(e) => field(r, "input", e.currentTarget.value)} onblur={() => void flushSave(r.model)} />
			<Input type="number" min="0" step="any" value={r.output} aria-label={$_("settings.priceTable.outputAria")} oninput={(e) => field(r, "output", e.currentTarget.value)} onblur={() => void flushSave(r.model)} />
			<span class="acts">
				{#if r.saved || drafts[r.model]}<IconButton label={$_("settings.priceTable.deleteAria")} size="sm" onclick={() => remove(r)}><Trash2 /></IconButton>{/if}
			</span>
		</div>
	{:else}
		<p class="empty">{$_("settings.priceTable.empty")}</p>
	{/each}
</div>
<form
	class="add"
	onsubmit={(e) => {
		e.preventDefault();
		add();
	}}
>
	<Input bind:value={newModel} placeholder={$_("settings.priceTable.addPlaceholder")} aria-label={$_("settings.priceTable.addAria")} />
	<Button size="sm" type="submit" disabled={!newModel.trim()}>{#snippet icon()}<Plus />{/snippet}{$_("settings.priceTable.addBtn")}</Button>
</form>

<style>
	.lead {
		margin: 0 0 var(--space-3);
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.table {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		overflow-x: auto;
	}
	.head,
	.row {
		display: grid;
		grid-template-columns: minmax(120px, 1.4fr) 56px repeat(2, minmax(84px, 1fr)) 32px;
		align-items: center;
		gap: var(--space-2);
		min-width: 440px;
	}
	.head {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.model {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-sm);
	}
	.acts {
		display: flex;
		align-items: center;
		gap: var(--space-1);
	}
	.empty {
		margin: 0;
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.add {
		display: flex;
		gap: var(--space-2);
		margin-top: var(--space-3);
		max-width: var(--page-narrow);
	}
	.add :global(.input) {
		flex: 1;
	}
</style>
