<script lang="ts">
	// 프로필의 일과·호감도 (5-A-3, ADR-036): 지금 상태(색 원), 한 주 일과 목록, 이 연락처의 호감도.
	// "스케줄·선톡" 기능이 꺼져 있거나 일과가 없으면 지금 상태·목록은 보이지 않는다.
	import { _ } from "svelte-i18n";
	import { Pencil, SkipForward, Undo2 } from "@lucide/svelte";
	import { Button, Switch } from "$shared/ui";
	import ScheduleEditor from "./ScheduleEditor.svelte";
	import { phoneSchedule } from "./schedule.svelte";
	import { phone, type Who } from "./phone.svelte";
	import type { ProactiveCheck, ScheduleSlot } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { plugins } from "$shared/stores/plugins.svelte";
	import ScheduleDot from "./ScheduleDot.svelte";
	import { bandOf, daysLabel, sortSlots } from "./scheduleView";
	import { phoneOptions } from "./phoneOptions.svelte";

	let {
		characterId,
		subjectName = "",
		who = null,
		proactive = false,
		onproactive,
	}: {
		characterId: string;
		subjectName?: string;
		who?: Who | null;
		proactive?: boolean;
		/** 대화방 폰(M52-1): 주인이 늘 대화방의 페르소나라 전역 폰 연락처 대신 이것으로 켜고 끈다 */
		onproactive?: (on: boolean) => void;
	} = $props();
	let editing = $state(false);

	let slots = $state<ScheduleSlot[]>([]);
	$effect(() => {
		if (!plugins.on("schedule")) return;
		const id = characterId;
		void phoneSchedule.refresh([id]);
		void call(commands.getPhoneSchedule(id), { source: "phone", silent: true })
			.then((s) => (slots = s))
			.catch(() => (slots = []));
		void call(commands.phoneScheduleHasPrev(id), { source: "phone", silent: true }).then((v) => (hasPrev = v));
	});
	// AI가 주간 일과를 고쳤으면 그 전 일과로 되돌리기 (5-J-5)
	let hasPrev = $state(false);
	async function restorePrev() {
		if (!(await call(commands.restorePhoneSchedule(characterId), { source: "phone" }))) return;
		slots = await call(commands.getPhoneSchedule(characterId), { source: "phone", silent: true });
		hasPrev = false;
		void phoneSchedule.refresh([characterId]);
	}

	// 선톡 (5-A-8, ADR-038): 폰 옵션 "선톡"이 켜져 있고 페르소나 폰의 연락처일 때 (일과는 없어도 됨). 다음 확인 시각과 "이번은 건너뛰기"
	const canProactive = $derived(phoneOptions.proactive && (!!onproactive || (!!who && phone.prefs.owner?.kind === "persona")));
	let check = $state<ProactiveCheck | null>(null);
	$effect(() => {
		if (!canProactive || !proactive) return;
		void call(commands.getProactiveCheck(), { source: "phone", silent: true }).then((c) => (check = c));
	});
	const clock = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
	async function toggleSkip() {
		if (!check) return;
		check = await call(commands.setProactiveSkip(!check.skip), { source: "phone" });
	}

	// 요일별로 보기 (5-J-4): 오늘 요일부터, 월~일 단추
	const WEEK = [1, 2, 3, 4, 5, 6, 0];
	let day = $state(new Date().getDay());
	const daySlots = $derived(sortSlots(slots.filter((s) => s.days.includes(day))));

	const names = $derived({
		everyday: $_("phoneSchedule.everyday"),
		weekdays: $_("phoneSchedule.weekdays"),
		weekend: $_("phoneSchedule.weekend"),
		day: (d: number) => $_(`phoneSchedule.day.${d}`),
	});
</script>

{#if plugins.on("schedule")}
	<ScheduleEditor
		bind:open={editing}
		{characterId}
		{subjectName}
		onsaved={(s) => {
			slots = s;
			void phoneSchedule.refresh([characterId]);
		}} />
{/if}
{#if plugins.on("schedule") || canProactive}
	<section class="sched-card sc-phone-schedule-card" aria-label={$_("phoneSchedule.cardAria")}>
		{#if plugins.on("schedule")}
		<div class="now"><ScheduleDot {characterId} /></div>
		{#if slots.length}
			<div class="week" role="tablist" aria-label={$_("phoneSchedule.dayPick")}>
				{#each WEEK as d (d)}
					<button type="button" role="tab" aria-selected={day === d} class:on={day === d} onclick={() => (day = d)}>{$_(`phoneSchedule.day.${d}`)}</button>
				{/each}
			</div>
			<ul>
				{#each daySlots as s, i (i)}
					<li data-band={bandOf(s.busy ?? 0, s.sleep ?? false)}>
						<i aria-hidden="true"></i>
						<span class="when">{daysLabel(s.days, names)} {s.start}–{s.end}</span>
						<span class="what">{s.activity || (s.sleep ? $_("phoneSchedule.sleeping") : "")}</span>
					</li>
				{:else}
					<li class="empty-day">{$_("phoneSchedule.dayEmpty")}</li>
				{/each}
			</ul>
		{/if}
		{#if !slots.length}<p class="none">{$_("phoneSchedule.noSchedule")}</p>{/if}
		<Button size="sm" variant="ghost" onclick={() => (editing = true)}>{#snippet icon()}<Pencil />{/snippet}{$_("phoneSchedule.editBtn")}</Button>
		{#if hasPrev}<Button size="sm" variant="ghost" onclick={restorePrev}>{#snippet icon()}<Undo2 />{/snippet}{$_("phoneSchedule.restorePrev")}</Button>{/if}
		{/if}
		{#if canProactive}
			<div class="pro">
				<Switch checked={proactive} label={$_("phoneSchedule.proactive")} onchange={(v) => (onproactive ? onproactive(v) : who && void phone.setProactive(who, v))} />
				{#if proactive && check?.nextAt}
					<span class="next" class:skip={check.skip}>{$_("phoneSchedule.nextCheck", { values: { time: clock(check.nextAt) } })}</span>
					<Button size="sm" variant="ghost" aria-pressed={check.skip} onclick={toggleSkip}>
						{#snippet icon()}<SkipForward />{/snippet}{check.skip ? $_("phoneSchedule.unskip") : $_("phoneSchedule.skip")}
					</Button>
				{/if}
			</div>
		{/if}
	</section>
{/if}

<style>
	.sched-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		width: min(100%, 320px);
		margin: var(--space-2) auto 0;
		padding: var(--space-3);
		border-radius: var(--radius-lg);
		background: color-mix(in oklab, var(--surface) 80%, transparent);
		text-align: left;
	}
	.now {
		display: flex;
		justify-content: center;
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 4px;
		margin: 0;
		padding: 0;
		list-style: none;
		font-size: var(--text-xs);
	}
	li {
		display: grid;
		grid-template-columns: 8px auto minmax(0, 1fr);
		align-items: center;
		gap: var(--space-2);
	}
	li i {
		width: 8px;
		height: 8px;
		border-radius: 999px;
		background: var(--text-faint);
	}
	li[data-band="busy"] i {
		background: var(--danger);
	}
	li[data-band="medium"] i {
		background: var(--warning);
	}
	li[data-band="free"] i {
		background: var(--success);
	}
	.week {
		display: flex;
		gap: 2px;
	}
	.week button {
		flex: 1;
		padding: 2px 0;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.week button.on {
		background: var(--accent-soft);
		color: var(--text);
		font-weight: 600;
	}
	.empty-day {
		display: block;
		color: var(--text-muted);
	}
	.when {
		color: var(--text-muted);
		white-space: nowrap;
	}
	.what {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.none {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
		text-align: center;
	}
	.pro {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-2);
		font-size: var(--text-xs);
	}
	.next {
		color: var(--text-muted);
	}
	.next.skip {
		text-decoration: line-through;
	}
</style>
