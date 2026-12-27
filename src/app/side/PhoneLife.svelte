<script lang="ts">
	import { untrack } from "svelte";
	import type { CharacterRoutineV1 as Routine, ProactivePolicyV1 as Policy, ScheduledEventV1_Serialize as Plan, RoutineStatusV1 as Status, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Slider from "$/ui/Slider.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { moment as when } from "$/ui/time";
	import { parse } from "../people";
	import { useApp } from "../state.svelte";

	/** When people are free, and whether they may write first. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const { commands } = app;
	const people = $derived(app.contactsOf(story.id).flatMap(id => app.person(id) ?? []));
	let routines = $state.raw<Routine[]>([]);
	let policy = $state.raw<Policy | null>(null);
	let plans = $state.raw<Plan[]>([]);
	let editing = $state<{ id: string | null; personId: string; days: boolean[]; from: string; to: string; status: Status; place: string; label: string } | null>(null);

	const clock = (minute: number) => `${String(Math.floor(minute / 60) % 24).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
	const minutes = (time: string) => {
		const [hour, minute] = time.split(":").map(Number);
		return hour * 60 + minute;
	};
	/** Bit 0 is Monday. */
	const dayNames = $derived(Array.from({ length: 7 }, (_, i) => new Date(Date.UTC(2024, 0, 1 + i)).toLocaleDateString(language(), { weekday: "narrow", timeZone: "UTC" })));
	const daysOf = (r: Routine) => (r.weekdayMask === 127 ? t("life.everyDay") : dayNames.filter((_, i) => r.weekdayMask & (1 << i)).join(" "));

	async function load() {
		try {
			const [found, saved, planned] = await Promise.all([commands.scheduleListRoutinesV1(story.id, null), commands.scheduleGetProactivePolicyV1(story.id), commands.scheduleListEventsV1(story.id, false)]);
			plans = planned;
			routines = found.toSorted((a, b) => a.startMinute - b.startMinute);
			policy = saved;
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	$effect(() => {
		void app.changes;
		untrack(() => void load());
	});
	const without = $derived(people.filter(p => !routines.some(r => r.personId === p.id)));
	const tried = $derived(parse(story.metaJson).routinesAsked);
	/** Whose weeks are being written now. */
	const making = $derived(app.outreach.looking === story.id ? without.filter(p => !(Array.isArray(tried) && tried.includes(p.id))) : people.filter(p => p.id === app.outreach.writing));
	async function change(patch: Partial<Policy>) {
		if (!policy) return;
		const { updatedAtMs: _, failing: __, ...input } = { ...policy, ...patch };
		try {
			policy = await commands.scheduleSetProactivePolicyV1(input);
			if (patch.enabled) void app.outreach.look(story.id);
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
	function edit(r?: Routine) {
		editing = r
			? { id: r.id, personId: r.personId, days: dayNames.map((_, i) => !!(r.weekdayMask & (1 << i))), from: clock(r.startMinute), to: clock(r.endMinute % 1440), status: r.status, place: r.place, label: r.label }
			: { id: null, personId: people[0]?.id ?? "", days: dayNames.map(() => true), from: "09:00", to: "18:00", status: "busy", place: "", label: "" };
	}
	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!editing) return;
		const { id, personId, days, status, place, label } = editing;
		const weekdayMask = days.reduce((sum, on, i) => sum + (on ? 1 << i : 0), 0);
		const [startMinute, end] = [minutes(editing.from), minutes(editing.to)];
		const base = { storyId: story.id, personId, weekdayMask, status, place: place.trim(), label: label.trim() };
		editing = null;
		try {
			// A night goes over midnight, and the engine keeps days apart.
			if (end > startMinute || end === 0) await commands.scheduleUpsertRoutineV1({ ...base, id, startMinute, endMinute: end || 1440 });
			else {
				await commands.scheduleUpsertRoutineV1({ ...base, id, startMinute, endMinute: 1440 });
				await commands.scheduleUpsertRoutineV1({ ...base, weekdayMask: ((weekdayMask << 1) | (weekdayMask >> 6)) & 127, startMinute: 0, endMinute: end });
			}
		} catch (error) {
			showError(t("error.save"), error);
		}
		await load();
	}
	async function cancel(plan: Plan) {
		try {
			await commands.scheduleCancelEventV1(plan.id);
		} catch (error) {
			showError(t("error.delete"), error);
		}
		await load();
	}
	async function remove(r: Routine) {
		try {
			await commands.scheduleDeleteRoutineV1({ storyId: story.id, routineId: r.id });
		} catch (error) {
			showError(t("error.delete"), error);
		}
		await load();
	}
</script>

<div class="life">
	{#if policy}
		<section aria-label={t("life.first")}>
			<div class="line"><b>{t("life.first")}</b><Switch label={t("life.first")} checked={policy.enabled} onchange={enabled => change({ enabled })} /></div>
			<p>{t("life.firstHelp")}</p>
			{#if policy.enabled && policy.failing}<p role="alert">{t("life.failing")}</p><Button onclick={() => change({ enabled: true })}>{t("life.retry")}</Button>{/if}
			{#if policy.enabled}
				<Slider label={t("life.often")} bind:value={() => Math.round(policy!.chattinessMilli / 10), n => void change({ chattinessMilli: (n ?? 50) * 10 })} min={5} max={100} step={5} rest={50} />
				<Slider label={t("life.perDay")} bind:value={() => policy!.maxDailyProactive, n => void change({ maxDailyProactive: n ?? 5 })} min={1} max={20} step={1} rest={5} />
				<div class="line"><span>{t("life.quiet")}</span><span class="times"><input type="time" aria-label={t("life.quietFrom")} value={clock(policy.quietStartMinute)} onchange={e => e.currentTarget.value && change({ quietStartMinute: minutes(e.currentTarget.value) })} /> – <input type="time" aria-label={t("life.quietTo")} value={clock(policy.quietEndMinute)} onchange={e => e.currentTarget.value && change({ quietEndMinute: minutes(e.currentTarget.value) })} /></span></div>
			{/if}
		</section>
	{/if}
	{#if plans.length}
		<section aria-label={t("plan.title")}>
			<b>{t("plan.title")}</b>
			{#each plans as plan (plan.id)}
				<div class="routine"><span class="plan"><b>{app.person(plan.actorId)?.name}</b><small>{t(`plan.${plan.kind}`)} · {when(Number(plan.dueAtMs), language())}</small></span><IconButton icon="close" label={t("plan.cancel")} onclick={() => cancel(plan)} /></div>
			{/each}
		</section>
	{/if}
	<section aria-label={t("life.routines")}>
		<div class="line"><b>{t("life.routines")}</b><IconButton icon="plus" label={t("life.add")} disabled={!people.length} onclick={() => edit()} /></div>
		{#each routines as r (r.id)}
			<div class="routine">
				<button type="button" onclick={() => edit(r)}><b>{app.person(r.personId)?.name} · {r.label || t(`life.${r.status}`)}</b><small>{daysOf(r)} {clock(r.startMinute)}–{clock(r.endMinute)} · {t(`life.${r.status}`)}{r.place ? ` · ${r.place}` : ""}</small></button>
				<IconButton icon="close" label={t("side.delete", { name: r.label || t(`life.${r.status}`) })} onclick={() => remove(r)} />
			</div>
		{:else}
			<p>{t("life.none")}</p>
		{/each}
		{#if making.length}
			<p role="status">{t("life.making", { name: making.map(p => p.name).join(", ") })}</p>
		{:else if app.generation(story.id)}
			{#each without as person (person.id)}<div><Button onclick={() => app.outreach.writeWeek(story.id, person.id)}><Icon name="refresh" small />{t("life.make", { name: person.name })}</Button></div>{/each}
		{/if}
	</section>
</div>

{#if editing}
	{@const draft = editing}
	<Dialog title={t("life.routine")} onclose={() => (editing = null)}>
		<form onsubmit={submit}>
			<Picker label={t("nav.characters")} value={draft.personId} options={people.map(p => ({ value: p.id, label: p.name, person: p }))} onchange={id => (draft.personId = id)} />
			<TextField label={t("life.label")} placeholder={t("life.labelPlaceholder")} bind:value={draft.label} />
			<TextField label={t("life.place")} bind:value={draft.place} />
			<div class="days" role="group" aria-label={t("life.days")}>
				{#each dayNames as name, i (i)}<label class:on={draft.days[i]}><input class="sr-only" type="checkbox" bind:checked={draft.days[i]} />{name}</label>{/each}
			</div>
			<div class="line"><input type="time" aria-label={t("life.from")} required bind:value={draft.from} /> – <input type="time" aria-label={t("life.to")} required bind:value={draft.to} /></div>
			<RadioGroup label={t("life.status")} value={draft.status} options={(["free", "busy", "sleep"] as const).map(s => ({ value: s, label: t(`life.${s}`) }))} onchange={s => (draft.status = s)} />
			<Button look="primary" type="submit" disabled={!draft.days.some(Boolean) || !draft.personId}><Icon name="check" small />{t("common.save")}</Button>
		</form>
	</Dialog>
{/if}

<style>
	.life {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-20);
		min-height: 0;
		overflow-y: auto;
		font: var(--text-body);
	}
	section,
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	form {
		gap: var(--space-12);
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	p,
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.routine {
		display: flex;
		align-items: center;
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.plan,
	.routine button:first-child {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		padding: var(--space-8) var(--space-12);
		border: 0;
		background: transparent;
		text-align: left;
	}
	input[type="time"] {
		padding: var(--space-4) var(--space-8);
		border: 0;
		border-radius: var(--radius-small);
		background: var(--color-input);
	}
	.days {
		display: flex;
		gap: var(--space-4);
	}
	.days label {
		position: relative;
		display: grid;
		flex: 1;
		place-items: center;
		height: var(--height-property);
		border-radius: var(--radius-small);
		background: var(--color-input);
		cursor: pointer;
	}
	.days .on {
		background: var(--color-accent);
		color: var(--color-on-accent);
		font-weight: var(--weight-strong);
	}
	.days label:focus-within:has(:focus-visible) {
		outline: var(--stroke-thick) solid var(--color-focus);
	}
</style>
