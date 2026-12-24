<script lang="ts">
	import { tick, untrack, type Snippet } from "svelte";
	import type { CardNodeV1 as Node, EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
	import type { Bookmark } from "$/app/marks.svelte";
	import { CAUGHT_UP, lookOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import type { Shown } from "$/ui/viewing.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { attachmentsOf } from "./timeline.svelte";
	import { paint, rangeOf } from "./passages";
	import Rendered from "./Rendered.svelte";
	import Speaker from "./Speaker.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import { besideLines } from "$/ui/lines";

	interface Props {
		event: StoryEvent;
		mine: boolean;
		time: boolean;
		number?: number | null;
		/** How long it took to write, in milliseconds. */
		took?: number | null;
		marked?: boolean;
		/** More of the same entry, still being written. */
		addition?: string | null;
		/** The first ones are always in sight, the others when asked for. */
		items?: MenuItem[];
		nodes?: Node[];
		drawn?: { seq: string; sha256: string }[];
		/** Every picture of the story, to leaf through. */
		gallery?: Shown[];
		translation?: string | null;
		answer?: string | null;
		onchoose?: ((text: string) => void) | null;
		bookmarks?: Bookmark[];
		editing?: boolean;
		onedit?: (body: string) => void;
		oncancel?: () => void;
		/** At the end of the last line. */
		tries?: Snippet;
	}
	let { event, mine, time, number = null, took = null, marked = false, addition = null, items = [], nodes, drawn = [], gallery = [], translation = null, answer = null, onchoose = null, bookmarks = [], editing = false, onedit, oncancel, tries }: Props = $props();
	const ALWAYS = 3;
	const app = useApp();
	const actor = $derived(app.person(event.actorId));
	const name = $derived(actor?.name ?? event.actorName);
	const pictures = $derived(attachmentsOf(event));
	const look = $derived(lookOf(app.story(event.storyId) ?? { metaJson: "{}" }));
	besideLines(() => (look.faces && actor && !mine && event.channel === "scene" ? face : null));
	let draft = $state("");
	$effect(() => {
		if (editing) draft = untrack(() => event.body);
	});
	const kept = $derived(bookmarks.some(b => !b.text));
	/** Everyone speaks in a color of their own. The person reading has the third. */
	const voice = $derived(mine ? 3 : actor ? (Math.max(0, app.castOf(event.storyId).indexOf(actor.id)) % 2) + 1 : null);
	const first = $derived(items.filter(i => i.always).slice(0, ALWAYS));
	const others = $derived(items.filter(i => !first.includes(i)));
	let unfolded = $state(false);
	/** Paints the bookmarked words in the text. */
	const highlight = (element: HTMLElement) => {
		void event.rev;
		const words = look.marks ? bookmarks.filter(b => b.text) : [];
		const owner = event.seq;
		// The words are drawn first.
		void tick().then(() => {
			if (!element.isConnected) return;
			const ranges: Record<string, Range[]> = {};
			for (const { text, color } of words) {
				const range = rangeOf(element, text);
				if (range) (ranges[`mark-${color}`] ??= []).push(range);
			}
			paint(owner, ranges);
		});
		return () => paint(owner, {});
	};
	const at = $derived(new Date(Number(event.atMs)));
	let menu = $state<ReturnType<typeof Menu>>();
	const oncontextmenu = (e: MouseEvent) => menu?.onContext(e);
</script>

{#snippet face()}<Thumb person={actor!} size="var(--line-face, 2.5rem)" />{/snippet}
{#snippet more()}
	{#if items.length && !editing}
		<span class="tools" role="toolbar" aria-label={t("entry.menu", { name: name ?? t("entry.narration") })}>
			{#each first as item (item.label)}{@render tool(item)}{/each}
			{#if others.length}
				{#if app.layout.narrow}
					<Menu look="small" label={t("entry.more")} items={others} />
				{:else if unfolded}
					{#each others as item (item.label)}{@render tool(item)}{/each}
					<IconButton look="small" icon="forward" label={t("entry.less")} aria-expanded="true" onclick={() => (unfolded = false)} />
				{:else}
					<IconButton look="small" icon="more" label={t("entry.more")} aria-expanded="false" onclick={() => (unfolded = true)} />
				{/if}
			{/if}
		</span>
		<Menu hidden bind:this={menu} label={t("entry.menu", { name: name ?? t("entry.narration") })} {items} />
	{/if}
{/snippet}
{#snippet tool(item: MenuItem)}<IconButton look="small" icon={item.icon!} label={item.label} disabled={item.disabled} onclick={() => item.run?.()} />{/snippet}
{#snippet editor()}
	<form onsubmit={e => (e.preventDefault(), onedit?.(draft))}>
		<!-- svelte-ignore a11y_autofocus -->
		<textarea autofocus bind:value={draft} aria-label={t("entry.edit")} onkeydown={e => e.key === "Escape" && (e.stopPropagation(), oncancel?.())}></textarea>
		<div><Button look="primary" type="submit" disabled={!draft.trim()}>{t("common.save")}</Button><Button look="text" onclick={() => oncancel?.()}>{t("common.cancel")}</Button></div>
	</form>
{/snippet}
{#if time}
	<p class="time"><span><time datetime={at.toISOString()}>{at.toLocaleString(language(), { dateStyle: "long", timeStyle: "short" })}</time>{#if event.place} · {event.place}{/if}</span></p>
{/if}
{#if event.kind === "transition"}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="transition" class:marked data-seq={event.seq} {oncontextmenu}>{#if editing}{@render editor()}{:else}<p>{event.body}</p>{@render more()}{/if}</div>
{:else if event.kind === CAUGHT_UP}
	<p class="told" class:marked data-seq={event.seq}>{t("cast.caughtUpLine", { name: name ?? "" })}</p>
{:else if event.channel !== "scene"}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<section class="phone" class:marked data-seq={event.seq} {oncontextmenu}>
		<Icon name={event.channel.startsWith("call:") ? "call" : "phone"} />
		<div><span class="who"><b>{name ?? t("nav.phone")}</b>{@render more()}</span>{#if editing}{@render editor()}{:else if nodes}<Rendered {nodes} actorId={event.actorId} />{:else}<Markdown text={event.body} />{/if}</div>
	</section>
{:else}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<section class:mine class:marked data-seq={event.seq} style:--voice={voice && `var(--voice-${voice})`} {oncontextmenu}>
		<Speaker person={actor} {name} {number}>
			{#snippet tools()}
				{#if kept}<span class="mark" title={t("entry.bookmarked")}><Icon name="bookmark" small /><span class="sr-only">{t("entry.bookmarked")}</span></span>{/if}
				{@render more()}
			{/snippet}
			{#if look.pictures && pictures.length}<div class="attached">{#each pictures as sha, i (i)}<Picture sha256={sha} among={gallery} />{/each}</div>{/if}
			{#if editing}{@render editor()}
			{:else}
				<div class="body" {@attach highlight}>{#if translation !== null}<Markdown text={translation} />{:else if nodes && !addition}<Rendered {nodes} actorId={event.actorId} {answer} {onchoose} />{:else}<Markdown text={addition ? `${event.body} ${addition}` : event.body} />{/if}</div>
			{/if}
			{#if translation !== null}<p class="translated">{t("entry.translated")}</p>{/if}
			{#if look.pictures && drawn.length}<div class="pictures">{#each drawn as one (one.seq)}<Picture sha256={one.sha256} among={gallery} />{/each}</div>{/if}
			{#if !editing}
				<footer><time datetime={at.toISOString()}>{at.toLocaleString(language(), { month: "long", day: "numeric", hour: "numeric", minute: "2-digit" })}</time>{#if took !== null}<span>{t("entry.took", { seconds: (took / 1000).toLocaleString(language(), { maximumFractionDigits: 1 }) })}</span>{/if}{@render tries?.()}</footer>
			{/if}
		</Speaker>
	</section>
{/if}

<style>
	.marked {
		border-radius: var(--radius-sm);
		animation: found 2s ease-out;
	}
	@keyframes found {
		0%,
		50% {
			outline: 2px solid var(--focus-ring);
			outline-offset: var(--space-2);
		}
		100% {
			outline: 2px solid transparent;
			outline-offset: var(--space-2);
		}
	}
	.tools,
	.mark {
		display: inline-flex;
		align-items: center;
		color: var(--text-secondary);
	}
	.tools {
		flex-wrap: wrap;
		justify-content: flex-end;
	}
	footer {
		display: flex;
		align-items: center;
		min-height: 2rem;
		margin-top: var(--space-2);
		color: var(--text-tertiary);
		font-size: var(--fs-caption);
	}
	footer span::before {
		margin: 0 var(--space-15);
		content: "·";
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	form div {
		display: flex;
		gap: var(--space-2);
	}
	textarea {
		width: 100%;
		min-height: 6rem;
		max-height: 60vh;
		padding: var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-family: var(--font-story);
		font-size: var(--fs-story);
		line-height: var(--lh-story);
		resize: vertical;
		field-sizing: content;
	}
	.time {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.time::before,
	.time::after {
		flex: 1;
		height: 1px;
		background: var(--line);
		content: "";
	}
	:global([data-bubbles]) .body {
		width: fit-content;
		padding: var(--space-2) var(--space-4);
		border-radius: 1.125rem;
		background: var(--bg-raised);
	}
	:global([data-bubbles]) .mine .body {
		background: var(--accent);
		color: var(--accent-contrast);
		--voice: inherit;
	}
	:global([data-style="bubble"]) .body {
		width: fit-content;
		max-width: 100%;
		padding: var(--space-3) var(--space-4);
		border-radius: 1.125rem;
		background: var(--bg-sunken);
	}
	:global([data-style="bubble"]) .mine .body {
		background: var(--bg-hover);
	}
	:global([data-style="messenger"]) .body :global(.line) {
		position: relative;
	}
	/* The face stands where the speaker's does. */
	:global([data-style="messenger"]) .body :global(.line > :not(:last-child)) {
		position: absolute;
		top: 0;
		left: -3.125rem;
	}
	:global([data-style="messenger"]) .body :global(.line > :last-child) {
		padding: 0.5625rem 1rem;
		border-radius: 1.125rem;
		background: var(--bg-sunken);
	}
	:global([data-style="messenger"]) .mine .body :global(.line > :last-child) {
		background: var(--bg-hover);
	}
	:global([data-skin="gaehwa"]) :is(.pictures, .attached) :global(img) {
		border-radius: 0;
		filter: sepia(0.35) saturate(0.8);
	}
	:global([data-skin="joseon"]) .pictures :global(img) {
		border-radius: 0;
		mask-image: linear-gradient(90deg, transparent, black 14%, black 86%, transparent);
	}
	:global([data-skin="medieval"]) .pictures :global(img) {
		border-radius: 11.25rem 11.25rem 0 0;
	}
	:global([data-skin="future"]) .pictures :global(img) {
		border-radius: 1.125rem;
	}
	.translated {
		margin-top: var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.pictures {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--space-2);
		margin-top: var(--space-4);
	}
	.pictures :global(img) {
		max-width: 100%;
		max-height: 32.5rem;
		border-radius: var(--radius-sm);
	}
	.attached {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-bottom: var(--space-25);
	}
	.attached :global(img) {
		width: 8rem;
		height: 8rem;
		border-radius: var(--radius-sm);
		object-fit: cover;
	}
	.phone {
		display: flex;
		gap: var(--space-3);
		width: fit-content;
		max-width: 27rem;
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		font-size: var(--fs-secondary);
	}
	.phone > :global(svg) {
		margin-top: 0.375rem;
	}
	.who {
		min-height: 2rem;
	}
	.told {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-align: center;
	}
	.who {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-1);
	}
	.transition {
		position: relative;
		padding: var(--space-3) var(--space-8);
		font-weight: var(--fw-bold);
		text-align: center;
	}
	.transition .tools {
		position: absolute;
		top: 50%;
		right: 0;
		transform: translateY(-50%);
		background: var(--bg-chat);
	}
</style>
