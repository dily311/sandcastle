<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryLengthV1 as Length, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { ago } from "$/ui/time";
	import { useApp } from "../state.svelte";
	import { type Lane, lanesOf, rowsOf } from "./branches";
	import Panel from "./Panel.svelte";

	/** The family of a story as a graph: entries go down, and every story has a lane. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const ROW = 34;
	const LANE = 16;
	/** Room for the numbers. */
	const NUMBERS = 40;
	const rem = (px: number) => `${px / 16}rem`;

	const root = $derived(app.mainStory(story.id) ?? story);
	const family = $derived.by(() => {
		const under = (one: Story): Story[] => [one, ...app.branchesOf(one.id).flatMap(under)];
		return under(root);
	});
	let lengths = $state.raw(new Map<string, Length>());
	const stamp = $derived(`${app.changes}:${family.map(s => `${s.id}@${s.updatedAtMs}`).join()}`);
	let asked = 0;
	$effect(() => {
		void stamp;
		untrack(() => void measure());
	});
	async function measure() {
		const mine = ++asked;
		try {
			const found = await app.commands.storyLengthsV1(family.map(s => s.id).slice(0, 500));
			if (mine === asked) lengths = new Map(found.map(l => [l.storyId, l]));
		} catch (error) {
			if (mine === asked) showError(t("error.load"), error);
		}
	}

	const lanes = $derived(lengths.size ? lanesOf(root, app.branchesOf, lengths) : []);
	const rows = $derived(rowsOf(lanes));
	const y = (n: number) => rows.indexOf(n) * ROW + ROW / 2;
	const x = (lane: number) => lane * LANE + LANE / 2;
	const width = $derived(lanes.length * LANE);
	/** From the original down to this story. */
	const path = $derived.by(() => {
		const ids = new Set<string>();
		for (let one: Story | undefined = story; one; one = app.parentOf(one)) ids.add(one.id);
		return ids;
	});
	const tone = (l: Lane) => (l.story.id === story.id ? "current" : path.has(l.story.id) ? "path" : "other");
	function line(l: Lane) {
		const [top, bottom] = [y(l.start), y(l.end)];
		if (l.parent === null) return `M ${x(l.lane)} ${top} V ${bottom}`;
		const [from, to] = [x(l.parent), x(l.lane)];
		const bend = Math.min(ROW * 0.6, bottom - top);
		return `M ${from} ${top} C ${from} ${top + bend * 0.75}, ${to} ${top + bend * 0.25}, ${to} ${top + bend} V ${bottom}`;
	}
	const open = (one: Story) => (one.id === story.id ? undefined : app.router.go({ page: "story", id: one.id }));
	/** To the entry a branch left its parent at. */
	const jump = (l: Lane) => l.parent !== null && app.show(lanes[l.parent].story.id, l.story.forkSeq!);

	interface Card {
		left: number;
		top: number;
		heading: string;
		items: { story: Story; run: () => void }[];
	}
	let card = $state.raw<Card | null>(null);
	let lit = $state<string | null>(null);
	let hiding: ReturnType<typeof setTimeout>;
	const stay = () => clearTimeout(hiding);
	const leave = () => {
		clearTimeout(hiding);
		hiding = setTimeout(() => ((card = null), (lit = null)), 180);
	};
	$effect(() => () => clearTimeout(hiding));
	function overEnd(l: Lane) {
		stay();
		lit = l.story.id;
		card = { left: NUMBERS + x(l.lane), top: y(l.end), heading: t("branches.entry", { number: String(l.entries) }), items: [{ story: l.story, run: () => open(l.story) }] };
	}
	function overFork(l: Lane) {
		stay();
		const parent = lanes[l.parent!];
		const same = lanes.filter(one => one.parent === l.parent && one.start === l.start);
		lit = parent.story.id;
		card = {
			left: NUMBERS + x(parent.lane),
			top: y(l.start),
			heading: t("branches.fork", { number: String(l.start), count: String(same.length) }),
			items: [{ story: parent.story, run: () => jump(l) }, ...same.map(one => ({ story: one.story, run: () => open(one.story) }))],
		};
	}
	const said = (one: Story) => t("branches.length", { count: String(lengths.get(one.id)?.entries ?? 0), time: ago(Number(one.updatedAtMs), language()) });
</script>

<Panel>
	{#if family.length < 2}
		<EmptyState title={t("branches.none")} />
	{:else}
		<section aria-label={t("side.timeline")}>
			<h2>{t("side.timeline")}<small>{t("branches.count", { count: String(family.length) })}</small></h2>
			<p class="note">{t("branches.hint")}</p>
			<div class="scroll">
				<div class="graph">
					<!-- The names beside it do the same for the keyboard. -->
					<svg aria-hidden="true" style:left={rem(NUMBERS)} style:width={rem(width)} style:height={rem(rows.length * ROW)} viewBox="0 0 {width} {rows.length * ROW}">
						{#each lanes as l (l.story.id)}<path d={line(l)} class={tone(l)} class:lit={lit === l.story.id} />{/each}
						{#each lanes as l (l.story.id)}
							<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
							{#if l.parent !== null}<circle cx={x(l.parent)} cy={y(l.start)} r="4" class={tone(lanes[l.parent])} class:past={true} onpointerenter={e => e.pointerType === "mouse" && overFork(l)} onpointerleave={leave} onclick={() => jump(l)} />{/if}
							<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
							<circle cx={x(l.lane)} cy={y(l.end)} r={l.story.id === story.id ? 5.5 : 4.5} class={tone(l)} class:lit={lit === l.story.id} onpointerenter={e => e.pointerType === "mouse" && overEnd(l)} onpointerleave={leave} onclick={() => open(l.story)} />
						{/each}
					</svg>
					<ol>
						{#each rows as row (row)}
							{@const ends = lanes.filter(l => l.end === row)}
							{@const forks = lanes.filter(l => l.parent !== null && l.start === row)}
							{@const whole = Number.isInteger(row)}
							<li style:height={rem(ROW)} title={whole ? undefined : t("branches.empty")}>
								<span class="number" class:fork={forks.length} style:width={rem(NUMBERS)}>{whole ? `#${row}` : ""}</span>
								<span class="gap" style:width={rem(width + 8)}></span>
								<span class="names">
									{#each ends as l (l.story.id)}
										<button type="button" class={tone(l)} class:lit={lit === l.story.id} aria-current={l.story.id === story.id ? "page" : undefined} title={`${l.story.title} · ${said(l.story)}`} onpointerenter={() => (lit = l.story.id)} onpointerleave={() => (lit = null)} onclick={() => open(l.story)}>
											<b>{l.story.title}</b>{#if l.story.id === story.id}<em>{t("times.current")}</em>{/if}
										</button>
									{/each}
									{#if forks.length && !ends.length}<button type="button" class="forks" title={t("branches.jump")} onclick={() => jump(forks[0])}><Icon name="branch" small />{t("branches.forks", { count: String(forks.length) })}</button>{/if}
								</span>
							</li>
						{/each}
					</ol>
					{#if card}
						<!-- svelte-ignore a11y_no_static_element_interactions -->
						<div class="card" style:left={rem(card.left)} style:top={rem(card.top + 12)} onpointerenter={stay} onpointerleave={leave}>
							<p>{card.heading}</p>
							{#each card.items as item (item.story.id)}
								<button type="button" class:current={item.story.id === story.id} onclick={() => ((card = null), item.run())}>
									<span><b>{item.story.title}</b><small>{said(item.story)}</small></span>{#if item.story.id === story.id}<em>{t("times.current")}</em>{:else}<Icon name="forward" small />{/if}
								</button>
							{/each}
						</div>
					{/if}
				</div>
			</div>
		</section>
	{/if}
</Panel>

<style>
	h2 small {
		margin-left: var(--space-8);
		color: var(--color-text-soft);
		font-weight: var(--weight-regular);
	}
	.scroll {
		/* The card below the last row needs a place to be. */
		padding-bottom: 8rem;
		overflow-x: auto;
	}
	.graph {
		position: relative;
		width: max-content;
		min-width: 100%;
	}
	svg {
		position: absolute;
		z-index: var(--layer-bar);
		top: 0;
		overflow: visible;
		pointer-events: none;
	}
	path,
	circle {
		fill: none;
		stroke: var(--color-text-soft);
		stroke-width: 2;
	}
	path.other {
		stroke: color-mix(in srgb, var(--color-text-soft) 45%, var(--color-panel));
	}
	path.path {
		stroke: color-mix(in srgb, var(--color-accent) 60%, var(--color-text-soft));
	}
	path.current,
	path.lit {
		stroke: var(--color-accent);
		stroke-width: 2.5;
	}
	circle {
		fill: var(--color-panel);
		cursor: pointer;
		pointer-events: all;
	}
	circle.path,
	circle.current {
		stroke: var(--color-accent);
	}
	circle.current:not(.past) {
		fill: var(--color-accent);
	}
	circle:hover,
	circle.lit {
		stroke: var(--color-accent);
		stroke-width: 3;
	}
	ol {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		min-width: 0;
	}
	.number {
		flex: none;
		padding-right: var(--space-6);
		color: var(--color-text-soft);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
		text-align: right;
	}
	.fork {
		color: var(--color-text);
		font-weight: var(--weight-medium);
	}
	.gap {
		flex: none;
	}
	.names {
		display: flex;
		flex: 1;
		gap: var(--space-2);
		min-width: 9.25rem;
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-6);
		min-width: 0;
		max-width: 15rem;
		padding: var(--space-2) var(--space-6);
		border: 0;
		border-radius: var(--radius-small);
		background: transparent;
		color: var(--color-text-soft);
		font: var(--text-body);
		text-align: left;
	}
	button:hover,
	button.lit {
		background-image: linear-gradient(var(--color-hover) 0 0);
		color: var(--color-text);
	}
	button.path {
		color: var(--color-text);
	}
	button.current {
		background: var(--color-accent-soft);
		color: var(--color-text);
	}
	b {
		overflow: hidden;
		font-weight: var(--weight-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	em {
		flex: none;
		font: var(--text-caption-strong);
		font-style: normal;
	}
	.forks {
		font: var(--text-caption);
		white-space: nowrap;
	}
	.card {
		position: absolute;
		z-index: var(--layer-drawer);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 11rem;
		max-width: 15rem;
		padding: var(--space-6);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		box-shadow: var(--shadow-popover);
	}
	.card p {
		padding: 0 var(--space-6);
		color: var(--color-text-soft);
		font: var(--text-caption-strong);
	}
	.card span {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.card small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
