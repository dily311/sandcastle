<script lang="ts">
	import { effectiveMessageLook } from "$/app/appearance.svelte";
	import { tick, untrack } from "svelte";
	import type { CardNodeV1 as Node, EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
	import type { Bookmark } from "$/app/marks.svelte";
	import { CAUGHT_UP, PRESENCE } from "$/app/people";
	import { stripTags } from "$/app/side/moments";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { attachmentsOf, thoughtOf, writtenOf } from "./timeline.svelte";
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
	const thought = $derived(thoughtOf(event));
	/** A disguised story does not say that a model wrote it. */
	const written = $derived(mine || app.notify?.disguiseMode ? null : writtenOf(event));
	const took = $derived.by(() => {
		if (!written || written.ms === null) return null;
		const seconds = written.ms / 1000;
		if (seconds < 60) return t("entry.seconds", { count: seconds.toFixed(1) });
		const whole = Math.round(seconds);
		return t("entry.minutes", { minutes: String(Math.floor(whole / 60)), seconds: String(whole % 60) });
	});
	/** The same facts as below the text, in one line that only breaks between them. */
	const log = $derived(
		[written?.model.split("/").at(-1), effectiveMessageLook(app.settings)?.showTime && moment(Number(event.realAtMs), language()), tokens !== null && t("entry.tokens", { count: tokens.toLocaleString(language()) }), took]
			.filter(fact => typeof fact === "string")
			.map(fact => fact.replaceAll(" ", "\u00a0"))
			.join("\u00a0/ "),
	);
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
	/** What is done most often stands beside the menu. */
	const FIRST = ["copy", "edit", "translate"];
	const ahead = $derived(items.filter(item => item.icon && FIRST.includes(item.icon)));
	const writtenAt = $derived(Number(event.realAtMs));
	let menu = $state<ReturnType<typeof Menu>>();
	const oncontextmenu = (e: MouseEvent) => menu?.onContext(e);
</script>

{#snippet more()}
	{#if items.length && !editing}<span class="menu">{#each ahead as item (item.icon)}<IconButton icon={item.icon!} label={item.label} aria-pressed={item.icon === "translate" ? translation !== null : undefined} disabled={item.disabled} onclick={item.run} />{/each}<Menu bind:this={menu} label={t("entry.menu", { name: name ?? t("entry.narration") })} {items} /></span>{/if}
{/snippet}
{#snippet editor()}
	<form onsubmit={e => (e.preventDefault(), onedit?.(draft))}>
		<!-- svelte-ignore a11y_autofocus -->
		<textarea class="sc-edge sc-field" autofocus bind:value={draft} aria-label={t("entry.edit")} onkeydown={e => e.key === "Escape" && (e.stopPropagation(), oncancel?.())}></textarea>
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
	{#snippet marks()}{#if kept}<span class="mark" title={t("entry.bookmarked")}><Icon name="bookmark" small /><span class="sr-only">{t("entry.bookmarked")}</span></span>{/if}{/snippet}
	{#snippet foot()}
		{#if effectiveMessageLook(app.settings)?.showTime}<time data-part="message-time" datetime={new Date(writtenAt).toISOString()} title={moment(writtenAt, language())}>{since(writtenAt, language(), now)}</time>{/if}
		{#if written}<small class="model" data-part="message-facts" title={t("entry.model", { name: written.model })}><Icon name="model" small />{written.model.split("/").at(-1)}</small>{/if}
		{#if tokens !== null}<small data-part="message-facts" title={t("entry.tokensHelp")}>{t("entry.tokens", { count: tokens.toLocaleString(language()) })}</small>{/if}
		{#if took}<small data-part="message-facts" title={t("entry.tookHelp")}>{took}</small>{/if}
		{#if translation !== null}<span>{t("entry.translated")}</span>{/if}
	{/snippet}
	<Speaker person={actor} {name} {number} {mine} {log} {marks} tools={more} foot={effectiveMessageLook(app.settings)?.showTime || written || tokens !== null || translation !== null ? foot : undefined} class={marked ? "marked" : undefined} data-seq={event.seq} {oncontextmenu}>
		{#if editing}{@render editor()}
		{:else}
			{#if thought}<Thoughts {...thought} />{/if}
			<div data-part="prose" {@attach highlight}>{#if translation !== null}<Markdown text={translation} />{:else if nodes && !addition}<Rendered {nodes} actorId={event.actorId} {answer} {onchoose} />{:else}<Markdown text={stripTags(addition ? `${event.body} ${addition}` : event.body)} />{/if}</div>
		{/if}
		{#if pictures.length || drawn.length}<div class="pictures" data-part="images">{#each pictures as sha, i (i)}<span><Picture sha256={sha} storyId={event.storyId} channel={event.channel} /></span>{/each}{#each drawn as one (one.seq)}<span><Picture sha256={one.sha256} storyId={event.storyId} channel={event.channel} /></span>{/each}</div>{/if}
	</Speaker>
{/if}

<style>
	.marked,
	:global(article.marked) {
		border-radius: var(--radius-control);
		animation: found calc(var(--motion-auto) * 1.25) var(--ease-out);
	}
	@keyframes -global-found {
		0%,
		50% {
			outline: var(--stroke-focus) solid var(--color-focus);
			outline-offset: var(--space-8);
		}
		100% {
			outline: var(--stroke-focus) solid transparent;
			outline-offset: var(--space-8);
		}
	}
	.menu,
	.mark {
		display: inline-flex;
		align-items: center;
	}
	.mark {
		color: var(--color-yellow-text);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	form div {
		display: flex;
		gap: var(--space-8);
	}
	textarea {
		width: 100%;
		min-height: 6rem;
		max-height: 60vh;
		padding: var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-input);
		color: var(--color-text);
		font: var(--text-story);
		resize: vertical;
		field-sizing: content;
	}
	@media (hover: hover) {
		.transition .menu {
			opacity: 0;
		}
		.transition:hover .menu,
		.transition .menu:focus-within,
		.transition .menu:has(:global([aria-expanded="true"])) {
			opacity: 1;
		}
	}
	small {
		font: inherit;
	}
	.model {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
	}
	.pictures {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
		margin-top: var(--space-10);
	}
	.pictures > span {
		display: inline-flex;
		max-width: 100%;
	}
	.pictures :global(img) {
		max-width: min(100%, 16rem);
		max-height: 16rem;
		border-radius: var(--radius-control);
		filter: var(--art-image-filter);
	}
	.told {
		color: var(--color-text-faint);
		font: var(--text-caption);
		text-align: center;
	}
	.transition {
		position: relative;
		padding: var(--space-12) var(--space-32);
		font: var(--text-story);
		text-align: center;
	}
	.transition .menu {
		position: absolute;
		top: 50%;
		right: 0;
		translate: 0 -50%;
	}
</style>
