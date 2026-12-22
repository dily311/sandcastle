<script lang="ts">
	import type { GlobalSearchHitV1_Serialize as Hit } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError } from "$/ui/notices.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { moment as when } from "$/ui/time";
	import { isNote } from "./people";
	import { plain } from "./side/moments";
	import { useApp } from "./state.svelte";

	/** Finds words in what the reader has seen, in one story or in all. */
	let { storyId, onclose }: { storyId: string | null; onclose: () => void } = $props();
	const app = useApp();
	const PAUSE = 250;
	const MOST = 200;
	let query = $state("");
	// svelte-ignore state_referenced_locally
	let here = $state(storyId !== null);
	let hits = $state.raw<Hit[]>([]);
	let done = $state("");
	let turn = 0;

	$effect(() => {
		const words = query.trim();
		const mine = ++turn;
		if (!words) {
			hits = [];
			done = "";
			return;
		}
		const timer = setTimeout(() => void find(words, mine), PAUSE);
		return () => clearTimeout(timer);
	});
	async function find(words: string, mine: number) {
		const readers = [...new Set(app.everyStory.map(s => app.readerOf(s.id)).filter(id => id !== null))];
		try {
			const found = (await Promise.all(readers.map(async id => (await app.commands.storySearchGlobalV1({ query: words, viewerIds: [id], limit: MOST })).filter(h => app.readerOf(h.storyId) === id)))).flat();
			if (mine !== turn) return;
			hits = found.filter(h => !isNote(h.event.kind)).sort((a, b) => Number(BigInt(b.event.realAtMs) - BigInt(a.event.realAtMs)));
			done = words;
		} catch (error) {
			if (mine === turn) showError(t("error.load"), error);
		}
	}
	/** Every branch holds what came before it. Once is enough, in the story where it was written. */
	const shown = $derived(here ? hits.filter(h => h.storyId === storyId) : hits.filter(h => h.event.ownerStoryId === h.storyId));
	/** Stories by their title. */
	const titled = $derived(done && !here ? app.stories.filter(s => s.title.toLocaleLowerCase().includes(done.toLocaleLowerCase())) : []);
	/** The words with a little around them. */
	function around(body: string): [string, string, string] {
		const text = plain(body);
		const at = text.toLocaleLowerCase().indexOf(done.toLocaleLowerCase());
		if (at < 0) return [text.slice(0, 120), "", ""];
		const from = Math.max(0, at - 40);
		return [(from ? "…" : "") + text.slice(from, at), text.slice(at, at + done.length), text.slice(at + done.length, at + done.length + 90)];
	}
</script>

<Dialog title={t("search.title")} {onclose}>
	<!-- svelte-ignore a11y_autofocus -->
	<TextField label={t("search.words")} bare type="search" autofocus placeholder={t("search.words")} bind:value={query} />
	{#if storyId}<RadioGroup label={t("search.where")} value={here ? "here" : "all"} options={[{ value: "here", label: t("side.thisStory") }, { value: "all", label: t("search.all") }]} onchange={value => (here = value === "here")} />{/if}
	{#if titled.length}
		<ul aria-label={t("search.stories")}>
			{#each titled as story (story.id)}<li><button type="button" onclick={() => (app.router.go({ page: "story", id: story.id }), onclose())}><b>{story.title}</b></button></li>{/each}
		</ul>
	{/if}
	<ul aria-label={t("search.found")}>
		{#each shown as hit (`${hit.storyId}:${hit.event.seq}`)}
			{@const [before, match, after] = around(hit.event.body)}
			<li>
				<button type="button" onclick={() => (app.show(hit.storyId, hit.event.seq, match, hit.event.channel), onclose())}>
					<small><b>{hit.event.actorName ?? t("entry.narration")}</b><span>{here ? "" : `${hit.storyTitle} · `}{when(Number(hit.event.atMs), language())}</span></small>
					<span>{before}<mark>{match}</mark>{after}</span>
				</button>
			</li>
		{:else}
			{#if done && !titled.length}<li class="none">{t("common.noMatch")}</li>{/if}
		{/each}
	</ul>
</Dialog>

<style>
	ul {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		height: 50vh;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	button {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		width: 100%;
		padding: var(--space-2) var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--fs-secondary);
		overflow-wrap: anywhere;
		text-align: left;
	}
	button:hover {
		background: var(--bg-hover);
	}
	small {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	mark {
		border-radius: 0.1875rem;
		background: var(--accent-soft);
		color: inherit;
	}
	.none {
		padding: var(--space-6);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-align: center;
	}
</style>
