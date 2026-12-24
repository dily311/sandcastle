<script lang="ts">
	import { untrack } from "svelte";
	import type { SnsFeedPostV1_Serialize as Post, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Select from "$/ui/Select.svelte";
	import { moment as when } from "$/ui/time";
	import { useApp } from "../state.svelte";

	/** Posts everyone in the story can see. Nothing here calls a model: the person writes for whoever they pick. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const { commands } = app;
	const CHANNEL = "feed";
	const LIKE = "like";
	const people = $derived([story.personaId, ...app.castOf(story.id)].flatMap(id => app.person(id) ?? []));
	const everyone = $derived(people.map(p => p.id));
	let posts = $state.raw<Post[]>([]);
	let loaded = $state(false);
	let author = $state(untrack(() => story.personaId ?? ""));
	let text = $state("");
	/** The post a comment is written under. */
	let under = $state<string | null>(null);
	let comment = $state("");

	const stamp = $derived(`${app.changes}:${story.updatedAtMs}`);
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	async function load() {
		if (!story.personaId) return;
		try {
			posts = await commands.surfaceSnsListFeedV1({ storyId: story.id, channel: CHANNEL, viewerIds: [story.personaId], limit: 50 });
			loaded = true;
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	async function write(work: () => Promise<unknown>) {
		try {
			await work();
			app.touch();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
	async function post(e: SubmitEvent) {
		e.preventDefault();
		const body = text.trim();
		if (!body) return;
		text = "";
		await write(() => commands.surfaceSnsPostV1({ storyId: story.id, channel: CHANNEL, actorId: author, audienceIds: everyone, body }));
	}
	async function reply(e: SubmitEvent, parentEventSeq: string) {
		e.preventDefault();
		const body = comment.trim();
		if (!body) return;
		comment = "";
		under = null;
		await write(() => commands.surfaceSnsCommentV1({ storyId: story.id, channel: CHANNEL, parentEventSeq, actorId: author, audienceIds: everyone, body }));
	}
	const likes = (p: Post) => p.reactions.find(r => r.reaction === LIKE)?.actorIds ?? [];
</script>

<div class="feed">
	<form onsubmit={post}>
		<Select fill label={t("feed.as")} value={author} options={people.map(p => ({ value: p.id, label: p.name, person: p }))} onchange={id => (author = id)} />
		<textarea rows="2" aria-label={t("feed.write")} placeholder={t("feed.write")} bind:value={text}></textarea>
		<Button type="submit" disabled={!text.trim()}>{t("feed.post")}</Button>
	</form>
	{#each posts as one (one.event.seq)}
		{@const person = app.person(one.event.actorId)}
		<article>
			<header>{#if person}<Thumb {person} size="1.75rem" />{/if}<b>{person?.name ?? one.event.actorName}</b><time>{when(Number(one.event.atMs), language())}</time></header>
			<p>{one.event.body}</p>
			<div class="tools">
				<button type="button" aria-pressed={likes(one).includes(author)} onclick={() => write(() => commands.surfaceSnsReactV1({ storyId: story.id, postSeq: one.event.seq, actorId: author, reaction: LIKE }))}><Icon name="heart" small />{t("feed.like")}{likes(one).length ? ` ${likes(one).length}` : ""}</button>
				<button type="button" onclick={() => (under = under === one.event.seq ? null : one.event.seq)}>{t("feed.comment")}{one.comments.length ? ` ${one.comments.length}` : ""}</button>
			</div>
			{#each one.comments as c (c.event.seq)}<p class="comment"><b>{app.person(c.event.actorId)?.name ?? c.event.actorName}</b> {c.event.body}</p>{/each}
			{#if under === one.event.seq}
				<form class="reply" onsubmit={e => reply(e, one.event.seq)}><input aria-label={t("feed.comment")} placeholder={t("feed.comment")} bind:value={comment} /><Button type="submit" disabled={!comment.trim()}>{t("feed.post")}</Button></form>
			{/if}
		</article>
	{:else}
		{#if loaded}<p class="none">{t("feed.none")}</p>{/if}
	{/each}
</div>

<style>
	.feed {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-3);
		min-height: 0;
		overflow-y: auto;
		font-size: var(--fs-secondary);
		--field: var(--bg-sunken);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.reply {
		flex-direction: row;
	}
	textarea,
	input {
		width: 100%;
		min-width: 0;
		padding: 0.375rem var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		resize: vertical;
	}
	article {
		--field: var(--bg-main);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		overflow-wrap: anywhere;
	}
	header,
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	time {
		margin-left: auto;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	article p {
		white-space: pre-line;
	}
	.tools button {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		min-height: 1.75rem;
		padding: 0 var(--space-2);
		border: 0;
		border-radius: 0.375rem;
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.tools button:hover {
		background: var(--bg-hover);
	}
	.tools [aria-pressed="true"] {
		color: var(--red);
	}
	.none {
		margin: auto;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
