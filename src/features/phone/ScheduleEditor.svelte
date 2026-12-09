<script lang="ts">
	// 일과 고치기 (5-A-4, ADR-036 ②): 기본 틀에서 시작해 칸을 더하고 고친다. 칸 = 요일들 · 시작–끝 · 하는 일 · 바쁨(또는 자는 중).
	// 끝이 시작보다 이르면 다음 날로 넘어간다(23:00–07:00). 겹치면 아래에 적은 칸이 이긴다.
	import { _ } from "svelte-i18n";
	import { Plus, Sparkles, Trash2 } from "@lucide/svelte";
	import type { ScheduleSlot } from "$ipc/bindings";
	import { Button, Dialog, IconButton, Input, Select, Switch } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { bandOf } from "./scheduleView";

	let { open = $bindable(false), characterId, subjectName = "", onsaved }: { open?: boolean; characterId: string; subjectName?: string; onsaved?: (slots: ScheduleSlot[]) => void } = $props();

	type Draft = { days: number[]; start: string; end: string; activity: string; busy: number; sleep: boolean };
	let slots = $state<Draft[]>([]);
	let saving = $state(false);
	let making = $state(false);

	/** AI로 한 주 일과 만들기 (5-J-4): 편집 칸만 채우고 저장은 사용자가 */
	async function makeWithAi() {
		if (slots.length && !(await confirmAction({ title: $_("phoneSchedule.aiMakeTitle"), message: $_("phoneSchedule.aiMakeReplace"), confirmLabel: $_("phoneSchedule.aiMake") }))) return;
		making = true;
		try {
			const s = await call(commands.generatePhoneSchedule(characterId), { source: "phone" });
			slots = s.map((x) => ({ days: [...x.days], start: x.start, end: x.end, activity: x.activity ?? "", busy: x.busy ?? 0, sleep: x.sleep ?? false }));
		} finally {
			making = false;
		}
	}

	$effect(() => {
		if (!open) return;
		void call(commands.getPhoneSchedule(characterId), { source: "phone", silent: true })
			.then((s) => (slots = s.map((x) => ({ days: [...x.days], start: x.start, end: x.end, activity: x.activity ?? "", busy: x.busy ?? 0, sleep: x.sleep ?? false }))))
			.catch(() => (slots = []));
	});

	const WEEK = [1, 2, 3, 4, 5, 6, 0];
	const ALL = [0, 1, 2, 3, 4, 5, 6];
	const WEEKDAYS = [1, 2, 3, 4, 5];
	const WEEKEND = [0, 6];

	/** 기본 틀 (ADR-036 ②) — 하는 일은 지금 언어로 넣고, 그 뒤로는 사용자의 글 */
	const templates = $derived<Record<string, Draft[]>>({
		student: [
			{ days: ALL, start: "00:00", end: "07:00", activity: $_("phoneSchedule.tpl.sleep"), busy: 0, sleep: true },
			{ days: WEEKDAYS, start: "09:00", end: "15:00", activity: $_("phoneSchedule.tpl.class"), busy: 85, sleep: false },
			{ days: WEEKDAYS, start: "12:00", end: "13:00", activity: $_("phoneSchedule.tpl.lunch"), busy: 30, sleep: false },
			{ days: WEEKDAYS, start: "16:00", end: "18:00", activity: $_("phoneSchedule.tpl.club"), busy: 60, sleep: false },
			{ days: ALL, start: "20:00", end: "22:00", activity: $_("phoneSchedule.tpl.homework"), busy: 50, sleep: false },
		],
		worker: [
			{ days: ALL, start: "23:30", end: "07:00", activity: $_("phoneSchedule.tpl.sleep"), busy: 0, sleep: true },
			{ days: WEEKDAYS, start: "08:00", end: "09:00", activity: $_("phoneSchedule.tpl.commute"), busy: 40, sleep: false },
			{ days: WEEKDAYS, start: "09:00", end: "18:00", activity: $_("phoneSchedule.tpl.work"), busy: 85, sleep: false },
			{ days: WEEKDAYS, start: "12:00", end: "13:00", activity: $_("phoneSchedule.tpl.lunch"), busy: 30, sleep: false },
			{ days: WEEKEND, start: "10:00", end: "12:00", activity: $_("phoneSchedule.tpl.errands"), busy: 55, sleep: false },
		],
		night: [
			{ days: ALL, start: "05:00", end: "13:00", activity: $_("phoneSchedule.tpl.sleep"), busy: 0, sleep: true },
			{ days: ALL, start: "20:00", end: "02:00", activity: $_("phoneSchedule.tpl.nightWork"), busy: 80, sleep: false },
			{ days: ALL, start: "15:00", end: "17:00", activity: $_("phoneSchedule.tpl.gym"), busy: 60, sleep: false },
		],
	});
	const templateOptions = $derived([
		{ value: "", label: $_("phoneSchedule.templatePick") },
		{ value: "student", label: $_("phoneSchedule.tpl.student") },
		{ value: "worker", label: $_("phoneSchedule.tpl.worker") },
		{ value: "night", label: $_("phoneSchedule.tpl.nightOwl") },
	]);

	async function useTemplate(key: string) {
		if (!key) return;
		if (slots.length && !(await confirmAction({ title: $_("phoneSchedule.templateTitle"), message: $_("phoneSchedule.templateReplace"), confirmLabel: $_("phoneSchedule.templateUse") }))) return;
		slots = templates[key].map((s) => ({ ...s, days: [...s.days] }));
	}
	function add() {
		slots = [...slots, { days: [...WEEKDAYS], start: "09:00", end: "10:00", activity: "", busy: 50, sleep: false }];
	}
	function toggleDay(s: Draft, d: number) {
		s.days = s.days.includes(d) ? s.days.filter((x) => x !== d) : [...s.days, d];
	}
	async function save() {
		saving = true;
		try {
			const out: ScheduleSlot[] = slots
				.filter((s) => s.days.length && s.start && s.end && s.start !== s.end)
				.map((s) => ({ days: [...s.days].sort(), start: s.start, end: s.end, activity: s.activity.trim(), busy: s.sleep ? 0 : Math.max(1, Math.min(100, Math.round(s.busy))), sleep: s.sleep }));
			await call(commands.setPhoneSchedule(characterId, out), { source: "phone" });
			toasts.success($_("phoneSchedule.saved"));
			onsaved?.(out);
			open = false;
		} finally {
			saving = false;
		}
	}
</script>

<Dialog bind:open title={subjectName ? $_("phoneSchedule.editTitleOf", { values: { name: subjectName } }) : $_("phoneSchedule.editTitle")} size="lg">
	<div class="editor">
		<div class="top">
			<Select value="" options={templateOptions} aria-label={$_("phoneSchedule.templatePick")} onchange={(e) => void useTemplate(e.currentTarget.value)} />
			<Button size="sm" variant="secondary" onclick={add}>{#snippet icon()}<Plus />{/snippet}{$_("phoneSchedule.addSlot")}</Button>
			<Button size="sm" variant="secondary" loading={making} onclick={makeWithAi}>{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSchedule.aiMake")}</Button>
		</div>
		<p class="cost">{$_("phoneSchedule.aiMakeCost")}</p>
		{#each slots as s, i (i)}
			<div class="slot" data-band={bandOf(s.sleep ? 0 : s.busy, s.sleep)}>
				<div class="days" role="group" aria-label={$_("phoneSchedule.daysAria")}>
					{#each WEEK as d (d)}
						<button type="button" class:on={s.days.includes(d)} aria-pressed={s.days.includes(d)} onclick={() => toggleDay(s, d)}>{$_(`phoneSchedule.day.${d}`)}</button>
					{/each}
				</div>
				<div class="row">
					<Input type="time" bind:value={s.start} aria-label={$_("phoneSchedule.startAria")} />
					<span aria-hidden="true">–</span>
					<Input type="time" bind:value={s.end} aria-label={$_("phoneSchedule.endAria")} />
					<Input bind:value={s.activity} placeholder={$_("phoneSchedule.activityPlaceholder")} aria-label={$_("phoneSchedule.activityAria")} />
					<IconButton size="sm" label={$_("phoneSchedule.removeSlot")} onclick={() => (slots = slots.filter((_x, j) => j !== i))}><Trash2 /></IconButton>
				</div>
				<div class="row">
					<Switch checked={s.sleep} label={$_("phoneSchedule.sleeping")} onchange={(v) => (s.sleep = v)} />
					{#if !s.sleep}
						<label class="busy">
							<i aria-hidden="true"></i>
							<span>{$_("phoneSchedule.busyLabel")}</span>
							<input type="range" min="1" max="100" bind:value={s.busy} aria-label={$_("phoneSchedule.busyLabel")} />
							<b>{s.busy}</b>
						</label>
					{/if}
				</div>
			</div>
		{:else}
			<p class="empty">{$_("phoneSchedule.empty")}</p>
		{/each}
	</div>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>{$_("common.cancel")}</Button>
		<Button loading={saving} onclick={save}>{$_("common.save")}</Button>
	{/snippet}
</Dialog>

<style>
	.editor {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.top {
		display: flex;
		gap: var(--space-2);
		align-items: center;
		flex-wrap: wrap;
	}
	.cost {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.slot {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3);
		border: 1px solid var(--border);
		border-left-width: 4px;
		border-radius: var(--radius-md);
	}
	.slot[data-band="busy"] {
		border-left-color: var(--danger);
	}
	.slot[data-band="medium"] {
		border-left-color: var(--warning);
	}
	.slot[data-band="free"] {
		border-left-color: var(--success);
	}
	.slot[data-band="sleep"] {
		border-left-color: var(--text-faint);
	}
	.days {
		display: flex;
		gap: 4px;
		flex-wrap: wrap;
	}
	.days button {
		min-width: 2.2em;
		padding: 2px 6px;
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.days button.on {
		background: var(--accent-soft);
		border-color: var(--accent);
		color: var(--text);
	}
	.row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.row :global(input[type="time"]) {
		width: 7.5em;
	}
	.busy {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 12em;
		font-size: var(--text-sm);
	}
	.busy input {
		flex: 1;
	}
	.busy i {
		width: 8px;
		height: 8px;
		border-radius: 999px;
		background: var(--text-faint);
	}
	.slot[data-band="busy"] .busy i {
		background: var(--danger);
	}
	.slot[data-band="medium"] .busy i {
		background: var(--warning);
	}
	.slot[data-band="free"] .busy i {
		background: var(--success);
	}
	.empty {
		margin: 0;
		color: var(--text-muted);
	}
</style>
