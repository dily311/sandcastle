<script lang="ts">
	import { untrack } from "svelte";
	import type {
		StoryRecordV1_Serialize as Story,
		VariableStepSourceV1,
		VariableStepV1_Serialize as Step,
	} from "$/lib/bindings";
	import { language, t, type TextKey } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { moment } from "$/ui/time";
	import { useApp } from "../state.svelte";
	import Filters from "./Filters.svelte";

	/** Turn-grouped variable change history, newest turn first. */
	let {
		story,
		name = null,
		limit = 50,
		steps: provided = undefined,
	}: {
		story: Story;
		name?: string | null;
		limit?: number;
		steps?: Step[] | null;
	} = $props();
	const app = useApp();

	const SOURCE_KEYS: Record<VariableStepSourceV1, TextKey> = {
		message: "status.source.message",
		manual: "status.source.manual",
		script: "status.source.script",
		regex_bridge: "status.source.regex_bridge",
	};

	interface TurnGroup {
		seq: string;
		atMs: string;
		actorName: string | null;
		excerpt: string | null;
		jumpable: boolean;
		steps: Step[];
	}

	let loaded = $state.raw<Step[] | null>(null);
	let selectedKey = $state("");
	let shownLimit = $state(untrack(() => limit));
	let reqId = 0;
	let lastContext = untrack(() => `${story.id}:${app.personaEpoch}`);
	let lastLimit = untrack(() => limit);
	let lastName = untrack(() => name);

	$effect(() => {
		if (limit !== lastLimit || name !== lastName) {
			lastLimit = limit;
			lastName = name;
			shownLimit = limit;
			selectedKey = "";
		}
	});

	const stamp = $derived(`${story.id}:${app.changes}:${story.updatedAtMs}:${app.personaEpoch}`);
	$effect(() => {
		if (provided !== undefined) return;
		void stamp;
		const storyId = story.id;
		const epoch = app.personaEpoch;
		const context = `${storyId}:${epoch}`;
		untrack(() => {
			if (context !== lastContext) {
				lastContext = context;
				loaded = null;
				selectedKey = "";
				shownLimit = limit;
			}
			const id = ++reqId;
			void (async () => {
				try {
					const all = await app.commands.storyVariableHistoryV1(storyId, "scene");
					if (id === reqId && story.id === storyId && app.personaEpoch === epoch) {
						loaded = all;
					}
				} catch (error) {
					if (id === reqId && story.id === storyId && app.personaEpoch === epoch) {
						showError(t("error.load"), error);
					}
				}
			})();
		});
		return () => {
			reqId++;
		};
	});

	const allSteps = $derived(provided !== undefined ? provided : loaded);
	const distinctKeys = $derived.by(() => {
		if (name || !allSteps) return [];
		const seen = new Set<string>();
		for (const step of allSteps) seen.add(step.key);
		return [...seen];
	});
	const activeKey = $derived(name ? name : selectedKey && distinctKeys.includes(selectedKey) ? selectedKey : null);
	const groups = $derived.by<TurnGroup[] | null>(() => {
		if (allSteps === null) return null;
		const filtered = activeKey ? allSteps.filter(s => s.key === activeKey) : allSteps;
		const bySeq = new Map<string, Step[]>();
		for (const step of filtered) {
			const list = bySeq.get(step.seq);
			if (list) list.push(step);
			else bySeq.set(step.seq, [step]);
		}
		const result: TurnGroup[] = [];
		for (const [seq, list] of bySeq) {
			const ordered = list.toSorted((a, b) => a.ordinal - b.ordinal);
			const actorName = ordered.find(s => s.actorName && s.actorName.trim())?.actorName ?? null;
			const excerpt = ordered.find(s => s.excerpt && s.excerpt.trim())?.excerpt ?? null;
			const jumpable = ordered.some(
				s => s.source === "message" || s.source === "regex_bridge" || (s.source === "script" && s.excerpt !== null),
			);
			result.push({
				seq,
				atMs: ordered[0].atMs,
				actorName,
				excerpt,
				jumpable,
				steps: ordered,
			});
		}
		result.sort((a, b) => {
			const seqA = BigInt(a.seq);
			const seqB = BigInt(b.seq);
			return seqA > seqB ? -1 : seqA < seqB ? 1 : 0;
		});
		return result;
	});
	const singleSteps = $derived.by<Step[] | null>(() => {
		if (!name || allSteps === null) return null;
		return allSteps
			.filter(s => s.key === name)
			.toSorted((a, b) => {
				const seqA = BigInt(a.seq);
				const seqB = BigInt(b.seq);
				if (seqA !== seqB) return seqA > seqB ? -1 : 1;
				return b.ordinal - a.ordinal;
			});
	});
	const visibleSingleSteps = $derived(singleSteps ? singleSteps.slice(0, shownLimit) : null);
	const visibleGroups = $derived(groups ? groups.slice(0, shownLimit) : null);
	const remaining = $derived(
		name
			? singleSteps
				? Math.max(0, singleSteps.length - shownLimit)
				: 0
			: groups
				? Math.max(0, groups.length - shownLimit)
				: 0,
	);

	const parseJson = (json: string | null): { ok: boolean; value: unknown } => {
		if (json === null) return { ok: false, value: null };
		try {
			return { ok: true, value: JSON.parse(json) };
		} catch {
			return { ok: false, value: json };
		}
	};
	const words = (json: string | null): string => {
		if (json === null) return "–";
		const parsed = parseJson(json);
		if (!parsed.ok) return json;
		return parsed.value === null ? "–" : typeof parsed.value === "string" ? parsed.value : JSON.stringify(parsed.value);
	};
	/** Numeric delta only when both parsed JSON values are finite numbers. */
	function by({ fromJson, toJson }: Step): string {
		const from = parseJson(fromJson);
		const to = parseJson(toJson);
		if (
			!from.ok ||
			!to.ok ||
			typeof from.value !== "number" ||
			typeof to.value !== "number" ||
			!Number.isFinite(from.value) ||
			!Number.isFinite(to.value) ||
			from.value === to.value
		) {
			return "";
		}
		const diff = Number((to.value - from.value).toFixed(4));
		return ` (${diff > 0 ? "+" : ""}${diff})`;
	}
</script>

{#snippet turnBody(group: TurnGroup)}
	<span class="head">
		{#if group.actorName}<span class="actor">{group.actorName}</span>{/if}
		<time title={t("status.storyTime")}>{moment(Number(group.atMs), language())}</time>
	</span>
	{#if group.excerpt}
		<span class="excerpt">{group.excerpt}</span>
	{/if}
	<span class="changes">
		{#each group.steps as step (`${step.seq}:${step.ordinal}`)}
			<span class="change">
				{#if !name}<span class="key">{step.key}</span>{/if}
				<span class="val">{words(step.fromJson)} → {words(step.toJson)}{by(step)}</span>
				<span class="source" data-source={step.source}>{t(SOURCE_KEYS[step.source])}</span>
			</span>
		{/each}
	</span>
{/snippet}

{#if name && visibleSingleSteps}
	<div class="wrap">
		<ol aria-label={t("status.history", { name })}>
			{#each visibleSingleSteps as step (`${step.seq}:${step.ordinal}`)}
				<li>
					<button type="button" class="turn single sc-press" title={t("moment.open")} onclick={() => app.show(story.id, step.seq)}>
						<span class="val">{words(step.fromJson)} → {words(step.toJson)}{by(step)}</span>
						<span class="source" data-source={step.source}>{t(SOURCE_KEYS[step.source])}</span>
						<time title={t("status.storyTime")}>{moment(Number(step.atMs), language())}</time>
						{#if step.actorName}<span class="actor">{step.actorName}</span>{/if}
						{#if step.excerpt && step.excerpt.trim()}<span class="excerpt">{step.excerpt}</span>{/if}
					</button>
				</li>
			{:else}
				<li class="none">{t("status.noHistory")}</li>
			{/each}
		</ol>
		{#if remaining > 0}
			<div class="more">
				<Button onclick={() => (shownLimit += limit)}>{t("status.showMoreHistory", { count: String(remaining) })}</Button>
			</div>
		{/if}
	</div>
{:else if !name && visibleGroups}
	<div class="wrap">
		{#if distinctKeys.length >= 2}
			<Filters
				label={t("status.values")}
				value={activeKey ?? ""}
				options={[{ value: "", label: t("status.allVariables") }, ...distinctKeys.map(k => ({ value: k, label: k }))]}
				onchange={v => {
					selectedKey = v;
					shownLimit = limit;
				}}
			/>
		{/if}
		<ol aria-label={t("status.tabHistory")}>
			{#each visibleGroups as group (group.seq)}
				<li>
					{#if group.jumpable}
						<button type="button" class="turn sc-press" title={t("moment.open")} onclick={() => app.show(story.id, group.seq)}>
							{@render turnBody(group)}
						</button>
					{:else}
						<div class="turn static">
							{@render turnBody(group)}
						</div>
					{/if}
				</li>
			{:else}
				<li class="none">{t("status.noHistory")}</li>
			{/each}
		</ol>
		{#if remaining > 0}
			<div class="more">
				<Button onclick={() => (shownLimit += limit)}>{t("status.showMoreHistory", { count: String(remaining) })}</Button>
			</div>
		{/if}
	</div>
{/if}

<style>
	.wrap {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	ol {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.turn {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		width: 100%;
		padding: var(--space-8) var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		font: var(--text-caption);
		text-align: left;
	}
	.turn.static {
		border: var(--stroke-thin) solid var(--color-line);
	}
	.turn.single {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto auto;
		align-items: baseline;
		column-gap: var(--space-6);
		row-gap: var(--space-4);
	}
	.turn.single .actor,
	.turn.single .excerpt {
		grid-column: 1 / -1;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		width: 100%;
	}
	.actor {
		min-width: 0;
		overflow: hidden;
		color: var(--color-text);
		font: var(--text-caption-strong);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	time,
	.none {
		flex: none;
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	time {
		margin-left: auto;
	}
	.excerpt {
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		overflow: hidden;
		color: var(--color-text-soft);
		font: var(--text-caption);
		overflow-wrap: anywhere;
	}
	.changes {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		width: 100%;
	}
	.change {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-6);
		width: 100%;
	}
	.key {
		flex: none;
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	.val {
		flex: 1;
		min-width: 0;
		color: var(--color-text);
		overflow-wrap: anywhere;
	}
	.source {
		flex: none;
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-selected);
		color: var(--color-on-selected);
		font: var(--text-caption);
	}
	.source[data-source="regex_bridge"] {
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
	}
	.source[data-source="script"] {
		background-color: var(--color-purple-soft);
		color: var(--color-purple-text);
	}
	.none {
		padding: var(--space-4) var(--space-8);
	}
	.more {
		display: flex;
		justify-content: center;
	}
</style>
