<script lang="ts">
	import { untrack } from "svelte";
	import type { ScheduledEventV1_Serialize as Scheduled, StoryRecordV1_Serialize as Story, WorldFactV1 as Fact } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { moment as when } from "$/ui/time";
	import { useApp } from "../state.svelte";
	import { createChronicle } from "./chronicle.svelte";
	import Filters from "./Filters.svelte";
	import MomentRow from "./MomentRow.svelte";
	import { isEntry, plain } from "./moments";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const { commands, router } = app;
	const chronicle = createChronicle(app, () => story);
	/** Rows drawn before "more" is pressed. */
	const PAGE = 60;
	let filter = $state<"all" | "open">("all");
	let shown = $state(PAGE);
	const moments = $derived(chronicle.moments.toReversed());

	let scheduled = $state.raw<Scheduled[]>([]);
	let promises = $state.raw<Fact[]>([]);
	const stamp = $derived(`${app.changes}:${story.updatedAtMs}`);
	$effect(() => {
		void stamp;
		untrack(() => void look());
	});
	async function look() {
		try {
			const viewerIds = story.personaId ? [story.personaId] : null;
			const [plans, known] = await Promise.all([commands.scheduleListEventsV1(story.id, false), commands.memoryListV1({ storyId: story.id, viewerIds, groupSecretFilter: false, includeInactive: false })]);
			scheduled = plans;
			promises = known.worldFacts.filter(f => f.kind === "promise" && f.status === "ongoing");
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	async function cancel(plan: Scheduled) {
		try {
			await commands.scheduleCancelEventV1(plan.id);
		} catch (error) {
			showError(t("error.delete"), error);
		}
		await look();
	}

	const root = $derived(app.mainStory(story.id) ?? story);
	const family = $derived.by(() => {
		const under = (s: Story, depth: number): { story: Story; depth: number }[] => [{ story: s, depth }, ...app.branchesOf(s.id).flatMap(b => under(b, depth + 1))];
		return under(root, 0);
	});
	let asking = $state(false);
	let title = $state("");
	let from = $state("");
	let query = $state("");
	/** Where a branch can start: after any line of the scene. */
	const places = $derived(
		chronicle.events
			.filter(e => e.channel === "scene" && isEntry(e))
			.map(e => ({ seq: e.seq, text: plain(e.body), name: e.actorName }))
			.filter(e => e.text.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()))
			.toReversed(),
	);
	function ask() {
		title = "";
		query = "";
		from = chronicle.events.at(-1)?.seq ?? "";
		asking = true;
	}
	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!from) return;
		asking = false;
		void app.split(story.id, "branch", { seq: from, title });
	}
</script>

<Panel>
	<RadioGroup label={t("side.timeline")} value={app.branching ? "branches" : "timeline"} options={[{ value: "timeline", label: t("times.timeline") }, { value: "branches", label: t("times.branches") }]} onchange={value => (app.branching = value === "branches")} />
	{#if !app.branching}
		<Filters label={t("times.show")} value={filter} options={[{ value: "all", label: t("times.all") }, { value: "open", label: t("times.open") }]} onchange={value => (filter = value)} />
		<div class="list">
			{#each scheduled as plan (plan.id)}
				<div class="plan"><Icon name="clock" small /><span><b>{t(`plan.${plan.kind}`)}</b><small>{app.person(plan.actorId)?.name} · {when(Number(plan.dueAtMs), language())}</small></span><IconButton icon="close" label={t("plan.cancel")} onclick={() => cancel(plan)} /></div>
			{/each}
			{#if filter === "open"}
				{#each promises as promise (promise.id)}
					<button type="button" class="plan" onclick={() => app.show(story.id, promise.originSeq)}><Icon name="pin" small /><span><b>{promise.title}</b><small>{[t("plan.promise"), promise.storyDate].filter(Boolean).join(" · ")}</small></span></button>
				{/each}
				{#if !scheduled.length && !promises.length}<p class="note">{t("times.nothingOpen")}</p>{/if}
			{:else}
				{#each moments.slice(0, shown) as moment (moment.seq)}
					<MomentRow {moment} onclick={() => app.show(story.id, moment.seq)} />
				{:else}
					{#if chronicle.loaded}<p class="note">{t("story.empty")}</p>{/if}
				{/each}
				{#if moments.length > shown}<Button onclick={() => (shown += PAGE)}>{t("times.more")}</Button>{/if}
			{/if}
		</div>
	{:else}
		{#if story.id !== root.id}<Button onclick={() => router.go({ page: "story", id: root.id })}><Icon name="undo" small />{t("menu.toParent")}</Button>{/if}
		<div class="list">
			{#each family as one (one.story.id)}
				{@const current = one.story.id === story.id}
				<button type="button" class="branch" class:current aria-current={current} style:margin-left="{Math.max(0, one.depth - 1) * 0.75}rem" onclick={() => current || router.go({ page: "story", id: one.story.id })}>
					<span class="mark"><Icon name={one.depth ? "branch" : "stories"} small /></span>
					<span class="text"><b>{one.story.title}</b><small>{one.depth ? t("times.branched", { time: when(Number(one.story.createdAtMs), language()) }) : t("times.original")}</small></span>
					{#if current}<span class="tag">{t("times.current")}</span>{/if}
				</button>
			{/each}
		</div>
		<Button disabled={!chronicle.events.length} onclick={ask}><Icon name="plus" small />{t("times.newBranch")}</Button>
	{/if}
</Panel>

{#if asking}
	<Dialog title={t("times.newBranch")} onclose={() => (asking = false)}>
		<form onsubmit={submit}>
			<TextField label={t("times.name")} placeholder={t("stories.branchOf", { title: story.title })} bind:value={title} />
			<TextField label={t("times.from")} type="search" placeholder={t("times.find")} bind:value={query} />
			<div class="places" role="radiogroup" aria-label={t("times.from")}>
				{#each places.slice(0, PAGE) as place (place.seq)}
					<label class:on={from === place.seq}><input class="sr-only" type="radio" name="from" checked={from === place.seq} onchange={() => (from = place.seq)} />{#if place.name}<b>{place.name}</b>{/if} {place.text}</label>
				{:else}
					<p class="none">{t("common.noMatch")}</p>
				{/each}
			</div>
			<Button look="primary" type="submit" disabled={!from}>{t("times.make")}</Button>
		</form>
	</Dialog>
{/if}

<style>
	.list {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
	}
	.plan,
	.branch {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: auto;
		padding: var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		font-size: var(--fs-secondary);
		text-align: left;
	}
	.branch {
		background: transparent;
	}
	button.plan:hover,
	.branch:hover {
		background: var(--bg-hover);
	}
	.plan > :global(svg) {
		flex-shrink: 0;
		color: var(--text-secondary);
	}
	.plan > span,
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	b,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.mark {
		display: grid;
		flex-shrink: 0;
		place-items: center;
		width: 1.75rem;
		height: 1.75rem;
		border-radius: var(--radius-sm);
		background: var(--bg-active);
	}
	.current {
		background: var(--bg-main);
	}
	.current .mark {
		background: var(--accent);
		color: var(--accent-contrast);
	}
	.tag {
		flex-shrink: 0;
		padding: 0.0625rem 0.375rem;
		border-radius: 0.375rem;
		background: var(--accent-soft);
		font-size: var(--fs-caption);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.places {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		max-height: 38vh;
		overflow-y: auto;
	}
	.places label {
		position: relative;
		flex-shrink: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		overflow: hidden;
		font-size: var(--fs-secondary);
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
	}
	.places label:hover {
		background: var(--bg-hover);
	}
	.places label.on {
		background: var(--accent-soft);
	}
	.places label:focus-within:has(:focus-visible) {
		outline: 2px solid var(--focus-ring);
		outline-offset: -2px;
	}
	.none {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
