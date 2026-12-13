<script lang="ts">
	// 단가표 (CLAUDE.md 1-A-3, ADR-007): 모델별 단가를 사용자가 적는다. 적은 값이 앱의 기본 단가(default_prices.json)보다 먼저다.
	// 사용량 × 단가 = "추정" 금액. 실행 기록 화면이 열려 있을 때만 불러온다.
	// 예산이 달러라 통화는 늘 `$`(고칠 수 없음). 적지 않은 칸에는 앱의 기본 단가를 흐리게 보여 준다
	import { onDestroy, onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Plus, Trash2 } from "@lucide/svelte";
	import type { ModelPrice, ModelPriceInfo } from "$ipc/bindings";
	import { Button, IconButton, Input } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";

	interface Props {
		/** 사용 기록에 나온 모델 (아직 단가가 없으면 빈 줄로 보여줌) */
		models: string[];
		onchanged?: () => void;
	}
	let { models, onchanged }: Props = $props();
	const src = { source: "pricing" };

	type Row = { model: string; input: string; output: string; chars: string; image: string; saved: boolean };
	const CURRENCY = "$";
	let saved = $state<ModelPrice[]>([]);
	let drafts = $state<Record<string, Row>>({});
	let newModel = $state("");

	const str = (v: number | null | undefined) => (v == null ? "" : String(v));
	const num = (v: string) => (v.trim() === "" || Number.isNaN(Number(v)) ? null : Number(v));
	function toRow(p: ModelPrice): Row {
		return { model: p.model, input: str(p.inputPerMtok), output: str(p.outputPerMtok), chars: str(p.per1kChars), image: str(p.perImage), saved: true };
	}
	const empty = (model: string): Row => ({ model, input: "", output: "", chars: "", image: "", saved: false });

	async function load() {
		saved = await call(commands.listModelPrices(), { ...src, silent: true }).catch(() => []);
		drafts = Object.fromEntries(saved.map((p) => [p.model, toRow(p)]));
	}
	onMount(load);

	// 앱의 기본 단가 (빈 칸의 placeholder). 모델마다 한 번만 묻는다
	let builtin = $state<Record<string, ModelPriceInfo | null>>({});
	$effect(() => {
		for (const r of rows) {
			if (r.model in builtin) continue;
			builtin[r.model] = null;
			void call(commands.getModelPrice(r.model), { ...src, silent: true })
				.then((p) => (builtin[r.model] = p?.builtin ? p : null))
				.catch(() => {});
		}
	});
	const hint = (model: string, key: "input" | "output") => {
		const p = builtin[model];
		return p ? String(p[key]) : "";
	};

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
		return o.input !== r.input || o.output !== r.output;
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
		const payload = { model: r.model, currency: CURRENCY, inputPerMtok: num(r.input), outputPerMtok: num(r.output), per1kChars: num(r.chars), perImage: num(r.image) };
		await call(commands.upsertModelPrice(payload), src);
		// 저장은 아무것도 돌려주지 않으므로 다시 읽어 맞춘다. 그새 고친 칸(drafts)은 그대로 둠 — 저장한 값이 칸에서 사라지지 않게
		saved = await call(commands.listModelPrices(), { ...src, silent: true }).catch(() => saved);
		const stored = saved.find((x) => x.model === r.model);
		const cur = drafts[r.model];
		if (stored && cur && !dirty(cur)) drafts[r.model] = toRow(stored);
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
			<span class="cur">{CURRENCY}</span>
			<Input type="number" min="0" step="any" value={r.input} placeholder={hint(r.model, "input")} aria-label={$_("settings.priceTable.inputAria")} oninput={(e) => field(r, "input", e.currentTarget.value)} onblur={() => void flushSave(r.model)} />
			<Input type="number" min="0" step="any" value={r.output} placeholder={hint(r.model, "output")} aria-label={$_("settings.priceTable.outputAria")} oninput={(e) => field(r, "output", e.currentTarget.value)} onblur={() => void flushSave(r.model)} />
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
	.cur {
		color: var(--text-muted);
		font-size: var(--text-sm);
		text-align: center;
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
