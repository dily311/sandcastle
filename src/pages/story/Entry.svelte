<script lang="ts">
	import { tick, untrack } from "svelte";
	import type { CardNodeV1 as Node, EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
	import type { Bookmark } from "$/app/marks.svelte";
	import { CAUGHT_UP, PRESENCE } from "$/app/people";
	import { stripTags } from "$/app/side/moments";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Button from "$/ui/Button.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { attachmentsOf, thoughtOf } from "./timeline.svelte";
	import { paint, rangeOf } from "./passages";
	import Rendered from "./Rendered.svelte";
	import Speaker from "./Speaker.svelte";
	import Thoughts from "./Thoughts.svelte";
	import TimeMark from "./TimeMark.svelte";
	import { moment, since } from "$/ui/time";

	/** `addition` is more of the same entry, still being written. */
	let { event, mine, time, number = null, tokens = null, now = Date.now(), marked = false, addition = null, items = [], nodes, drawn = [], translation = null, answer = null, onchoose = null, bookmarks = [], editing = false, onedit, oncancel }: { event: StoryEvent; mine: boolean; time: boolean; number?: number | null; tokens?: number | null; now?: number; marked?: boolean; addition?: string | null; items?: MenuItem[]; nodes?: Node[]; drawn?: { seq: string; sha256: string }[]; translation?: string | null; answer?: string | null; onchoose?: ((text: string) => void) | null; bookmarks?: Bookmark[]; editing?: boolean; onedit?: (body: string) => void; oncancel?: () => void } = $props();
	const app = useApp();
	const actor = $derived(app.person(event.actorId));
	const name = $derived(actor?.name ?? event.actorName);
	const pictures = $derived(attachmentsOf(event));
	const thought = $derived(app.settings?.reasoning.view === "hidden" ? null : thoughtOf(event));
	let draft = $state("");
	$effect(() => {
		if (editing) draft = untrack(() => event.body);
	});
	const kept = $derived(bookmarks.length > 0);
	/** Paints the bookmarked words in the text. */
	const highlight = (element: HTMLElement) => {
		void event.rev;
		const words = bookmarks.flatMap(b => b.text || []);
		const owner = event.seq;
		// The words are drawn first.
		void tick().then(() => element.isConnected && paint(owner, words.flatMap(text => rangeOf(element, text) ?? [])));
		return () => paint(owner, []);
	};
	const written = $derived(Number(event.realAtMs));
	let menu = $state<ReturnType<typeof Menu>>();
	const oncontextmenu = (e: MouseEvent) => menu?.onContext(e);
</script>

{#snippet more()}
	{#if items.length && !editing}<span class="menu"><Menu bind:this={menu} label={t("entry.menu", { name: name ?? t("entry.narration") })} {items} /></span>{/if}
{/snippet}
{#snippet editor()}
	<form onsubmit={e => (e.preventDefault(), onedit?.(draft))}>
		<!-- svelte-ignore a11y_autofocus -->
		<textarea autofocus bind:value={draft} aria-label={t("entry.edit")} onkeydown={e => e.key === "Escape" && (e.stopPropagation(), oncancel?.())}></textarea>
		<div><Button look="primary" type="submit" disabled={!draft.trim()}>{t("common.save")}</Button><Button onclick={() => oncancel?.()}>{t("common.cancel")}</Button></div>
	</form>
{/snippet}
{#if time}<TimeMark atMs={event.atMs} place={event.place} />{/if}
{#if event.kind === "transition" || event.kind === PRESENCE}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="transition" class:marked data-seq={event.seq} {oncontextmenu}>{#if editing}{@render editor()}{:else}<p>{event.body}</p>{@render more()}{/if}</div>
{:else if event.kind === CAUGHT_UP}
	<p class="told" class:marked data-seq={event.seq}>{t("cast.caughtUpLine", { name: name ?? "" })}</p>
{:else}
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<section class:mine class:marked data-seq={event.seq} {oncontextmenu}>
		<Speaker person={actor} {name} {number}>
			{#snippet tools()}
				{#if app.settings?.messageLook.showTime}<time datetime={new Date(written).toISOString()} title={moment(written, language())}>{since(written, language(), now)}</time>{/if}
				{#if tokens !== null}<small title={t("entry.tokensHelp")}>{t("entry.tokens", { count: tokens.toLocaleString(language()) })}</small>{/if}
				{#if kept}<span class="mark" title={t("entry.bookmarked")}><Icon name="bookmark" small /><span class="sr-only">{t("entry.bookmarked")}</span></span>{/if}
				{@render more()}
			{/snippet}
			{#if editing}{@render editor()}
			{:else}
				{#if thought}<Thoughts {...thought} />{/if}
				<div class="body" {@attach highlight}>{#if translation !== null}<Markdown text={translation} />{:else if nodes && !addition}<Rendered {nodes} actorId={event.actorId} {answer} {onchoose} />{:else}<Markdown text={stripTags(addition ? `${event.body} ${addition}` : event.body)} />{/if}</div>
			{/if}
			{#if translation !== null}<p class="translated">{t("entry.translated")}</p>{/if}
			{#if pictures.length || drawn.length}<div class="pictures">{#each pictures as sha, i (i)}<Picture sha256={sha} />{/each}{#each drawn as one (one.seq)}<Picture sha256={one.sha256} />{/each}</div>{/if}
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
			outline-offset: 0.5rem;
		}
		100% {
			outline: 2px solid transparent;
			outline-offset: 0.5rem;
		}
	}
	.menu,
	.mark {
		display: inline-flex;
		align-items: center;
		color: var(--text-secondary);
	}
	.mark {
		color: var(--accent);
	}
	.menu :global(button[aria-haspopup]) {
		width: 1.625rem;
		height: 1.625rem;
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
	@media (hover: hover) {
		.menu {
			opacity: 0;
		}
		section:hover .menu,
		.transition:hover .menu,
		.menu:focus-within,
		.menu:has(:global([aria-expanded="true"])) {
			opacity: 1;
		}
	}
	time,
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.mine .body {
		width: fit-content;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--accent-soft);
	}
	:global([data-messages="card"]) .body {
		width: auto;
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	:global([data-messages="card"]) .mine .body {
		background: var(--accent-soft);
	}
	:global([data-messages="bubble"]) .body {
		width: fit-content;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	/* These themes have a ground of their own behind the bubbles. */
	:global([data-bubbles][data-messages="bubble"]) .body {
		background: var(--bg-main);
	}
	:global([data-messages="bubble"]) .mine {
		max-width: 85%;
		margin-left: auto;
	}
	:global([data-messages="bubble"]) .mine .body {
		margin-left: auto;
		background: var(--accent);
		color: var(--accent-contrast);
	}
	:global([data-messages="bubble"]) .mine :global(:is(.line, .head)) {
		flex-direction: row-reverse;
	}
	.translated {
		margin-top: var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.pictures {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-top: var(--space-2);
	}
	.pictures :global(img) {
		max-width: min(100%, 16rem);
		max-height: 16rem;
		border-radius: var(--radius-sm);
	}
	.told {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-align: center;
	}
	.transition {
		position: relative;
		padding: var(--space-3) var(--space-8);
		font-weight: var(--fw-bold);
		text-align: center;
	}
	.transition .menu {
		position: absolute;
		top: 50%;
		right: 0;
		transform: translateY(-50%);
	}
</style>
