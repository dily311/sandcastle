<script lang="ts">
	// 폰 일정 앱 (M57): 스케줄 기능에서 적은 약속을 달력으로. 페르소나 폰은 그 페르소나의 약속, 캐릭터 폰은 그 캐릭터의 약속.
	// 날짜를 누르면 그날 약속, 아래는 다가오는 약속. 끝냄 표시만 여기서 바꾸고 적기·지우기는 대화의 약속 칸에서
	import { _, locale } from "svelte-i18n";
	import { onMount } from "svelte";
	import { ChevronLeft, ChevronRight } from "@lucide/svelte";
	import type { Appointment } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { Avatar } from "$shared/ui";
	import { lookup, type Who } from "./phone.svelte";

	interface Props {
		owner: Who;
		onback: () => void;
	}
	let { owner, onback }: Props = $props();

	let list = $state<Appointment[]>([]);
	let loading = $state(true);
	async function load() {
		list = await call(commands.listOwnerAppointments(owner.kind, owner.id), { source: "schedule", silent: true }).catch(() => []);
		loading = false;
	}
	onMount(load);

	const dayKey = (d: Date) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
	const today = new Date();
	let month = $state(new Date(today.getFullYear(), today.getMonth(), 1));
	let picked = $state(dayKey(today));

	/** 날짜 → 그날 약속 */
	const byDay = $derived.by(() => {
		const m = new Map<string, Appointment[]>();
		for (const a of list) {
			const k = dayKey(new Date(a.at));
			m.set(k, [...(m.get(k) ?? []), a]);
		}
		return m;
	});
	/** 달력 칸: 그 달 1일이 있는 주의 일요일부터 6주 */
	const cells = $derived.by(() => {
		const start = new Date(month);
		start.setDate(1 - start.getDay());
		return Array.from({ length: 42 }, (_, i) => {
			const d = new Date(start.getFullYear(), start.getMonth(), start.getDate() + i);
			return { d, key: dayKey(d), inMonth: d.getMonth() === month.getMonth() };
		});
	});
	const weekdays = $derived(Array.from({ length: 7 }, (_, i) => new Date(2024, 0, 7 + i).toLocaleDateString($locale ?? undefined, { weekday: "narrow" })));
	const monthLabel = $derived(month.toLocaleDateString($locale ?? undefined, { year: "numeric", month: "long" }));
	const pickedList = $derived(byDay.get(picked) ?? []);
	const pickedLabel = $derived.by(() => {
		const [y, m, d] = picked.split("-").map(Number);
		return new Date(y, m, d).toLocaleDateString($locale ?? undefined, { month: "long", day: "numeric", weekday: "short" });
	});
	const now = Date.now();
	const upcoming = $derived(list.filter((a) => a.status === "planned" && a.at >= now).slice(0, 8));

	function shift(n: number) {
		month = new Date(month.getFullYear(), month.getMonth() + n, 1);
	}
	function goToday() {
		month = new Date(today.getFullYear(), today.getMonth(), 1);
		picked = dayKey(today);
	}
	/** 약속 상대: 페르소나 폰이면 캐릭터, 캐릭터 폰이면 페르소나 */
	const partner = (a: Appointment) => lookup(owner.kind === "character" ? { kind: "persona", id: a.personaId } : { kind: "character", id: a.characterId });
	const time = (ms: number) => new Date(ms).toLocaleTimeString($locale ?? undefined, { hour: "2-digit", minute: "2-digit" });
	const dateTime = (ms: number) => new Date(ms).toLocaleString($locale ?? undefined, { month: "numeric", day: "numeric", weekday: "short", hour: "2-digit", minute: "2-digit" });

	async function toggle(a: Appointment) {
		await call(commands.saveAppointment({ ...a, conversationId: a.conversationId ?? null, status: a.status === "done" ? "planned" : "done" }), { source: "schedule" });
		await load();
	}
</script>

{#snippet row(a: Appointment, withDate: boolean)}
	{@const p = partner(a)}
	<li class:done={a.status !== "planned"} class:past={a.status === "planned" && a.at < now}>
		<input type="checkbox" checked={a.status === "done"} aria-label={$_("appointments.doneAria", { values: { title: a.title } })} onchange={() => void toggle(a)} />
		<span class="when">{withDate ? dateTime(a.at) : time(a.at)}</span>
		<span class="what">
			<span class="title">{a.title}</span>
			{#if p}
				<span class="who"><Avatar name={p.name} src={p.avatar} fit={p.avatarFit} color={p.color} size={16} />{p.name}{#if a.source === "ai"}<small>{$_("appointments.byAi")}</small>{/if}</span>
			{/if}
		</span>
	</li>
{/snippet}

<div class="app-bar">
	<button class="plain" aria-label={$_("phoneExtra.backAria")} onclick={onback}><ChevronLeft /></button>
	<h2 class="grow">{$_("phoneCalendar.title")}</h2>
	<button class="link" onclick={goToday}>{$_("phoneCalendar.today")}</button>
</div>
<div class="cal sc-phone-calendar">
	<div class="month">
		<button class="plain" aria-label={$_("phoneCalendar.prevMonth")} onclick={() => shift(-1)}><ChevronLeft /></button>
		<b>{monthLabel}</b>
		<button class="plain" aria-label={$_("phoneCalendar.nextMonth")} onclick={() => shift(1)}><ChevronRight /></button>
	</div>
	<div class="grid" role="grid" aria-label={monthLabel}>
		{#each weekdays as w, i (i)}<span class="wd" class:sun={i === 0} class:sat={i === 6}>{w}</span>{/each}
		{#each cells as c (c.key)}
			{@const n = byDay.get(c.key)?.filter((a) => a.status === "planned").length ?? 0}
			{@const any = byDay.has(c.key)}
			<button
				class="day"
				class:out={!c.inMonth}
				class:today={c.key === dayKey(today)}
				class:on={c.key === picked}
				class:sun={c.d.getDay() === 0}
				class:sat={c.d.getDay() === 6}
				aria-pressed={c.key === picked}
				aria-label={c.d.toLocaleDateString($locale ?? undefined, { month: "long", day: "numeric" }) + (any ? ` · ${$_("phoneCalendar.countAria", { values: { count: byDay.get(c.key)?.length ?? 0 } })}` : "")}
				onclick={() => (picked = c.key)}
			>
				<span class="num">{c.d.getDate()}</span>
				{#if any}<i class="dot" class:faint={!n}></i>{/if}
			</button>
		{/each}
	</div>
	<section>
		<h3>{pickedLabel}</h3>
		{#if pickedList.length}
			<ul>{#each pickedList as a (a.id)}{@render row(a, false)}{/each}</ul>
		{:else}
			<p class="none">{loading ? $_("phoneExtra.loading") : $_("phoneCalendar.emptyDay")}</p>
		{/if}
	</section>
	<section>
		<h3>{$_("phoneCalendar.upcoming")}</h3>
		{#if upcoming.length}
			<ul>{#each upcoming as a (a.id)}{@render row(a, true)}{/each}</ul>
		{:else if !loading}
			<p class="none">{$_("phoneCalendar.emptyUpcoming")}</p>
		{/if}
	</section>
	<p class="hint">{$_("phoneCalendar.hint")}</p>
</div>

<style>
	.app-bar {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 18px 12px;
	}
	.app-bar h2 {
		margin: 0;
		font-size: 22px;
	}
	.grow {
		flex: 1;
	}
	.plain {
		display: grid;
		place-items: center;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		cursor: pointer;
	}
	.plain :global(svg) {
		width: 22px;
		height: 22px;
	}
	.link {
		padding: 0;
		border: none;
		background: none;
		color: var(--accent);
		font: inherit;
		font-size: 14px;
		cursor: pointer;
	}
	.cal {
		flex: 1;
		min-height: 0;
		overflow: auto;
		padding: 0 14px 16px;
	}
	.month {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 0 4px 8px;
		font-size: 15px;
	}
	.month .plain :global(svg) {
		width: 18px;
		height: 18px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(7, 1fr);
		gap: 2px;
	}
	.wd {
		padding: 2px 0 6px;
		text-align: center;
		font-size: 11px;
		color: var(--text-faint);
	}
	.sun {
		color: #e5484d;
	}
	.sat {
		color: #3e7bd6;
	}
	.day {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 3px;
		height: 40px;
		padding: 6px 0 0;
		border: none;
		border-radius: 10px;
		background: none;
		font: inherit;
		font-size: 13px;
		cursor: pointer;
	}
	.day:not(.sun, .sat) {
		color: inherit;
	}
	.day:hover {
		background: var(--surface-hover);
	}
	.day.out {
		opacity: 0.35;
	}
	.day.today .num {
		display: grid;
		place-items: center;
		width: 22px;
		height: 22px;
		margin-top: -2px;
		border-radius: 50%;
		background: var(--accent);
		color: var(--accent-contrast, #fff);
		font-weight: 600;
	}
	.day.on {
		background: color-mix(in oklab, var(--accent) 16%, transparent);
	}
	.dot {
		width: 5px;
		height: 5px;
		border-radius: 50%;
		background: var(--accent);
	}
	.dot.faint {
		background: var(--text-faint);
	}
	section {
		margin-top: 14px;
	}
	h3 {
		margin: 0 4px 6px;
		font-size: 13px;
		color: var(--text-muted);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: 6px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: grid;
		grid-template-columns: auto auto minmax(0, 1fr);
		align-items: start;
		gap: 8px;
		padding: 8px 10px;
		border-radius: 12px;
		background: var(--bg-sunken);
		font-size: 13px;
	}
	li input {
		margin: 2px 0 0;
	}
	.when {
		color: var(--text-muted);
		font-size: 12px;
		white-space: nowrap;
		padding-top: 1px;
	}
	.what {
		display: flex;
		flex-direction: column;
		gap: 3px;
		min-width: 0;
	}
	.title {
		overflow-wrap: anywhere;
	}
	.who {
		display: flex;
		align-items: center;
		gap: 4px;
		color: var(--text-faint);
		font-size: 11px;
	}
	.who small {
		margin-left: 4px;
	}
	.done .title {
		text-decoration: line-through;
		color: var(--text-faint);
	}
	.past .when {
		color: var(--warning);
	}
	.none {
		margin: 0;
		padding: 10px 4px;
		color: var(--text-faint);
		font-size: 13px;
	}
	.hint {
		margin: 16px 4px 0;
		color: var(--text-faint);
		font-size: 11px;
		line-height: 1.5;
	}
</style>
