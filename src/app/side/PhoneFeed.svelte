<script lang="ts">
	import { untrack } from "svelte";
	import type { SnsFeedPostV1_Serialize as Post, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import { moment as when } from "$/ui/time";
	import { useApp } from "../state.svelte";

	/** Posts everyone in the story can see. Nothing here calls a model: the person writes for whoever they pick. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const { commands } = app;
	const CHANNEL = "feed";
	const LIKE = "like";
	const people = $derived([story.personaId, ...app.contactsOf(story.id)].flatMap(id => app.person(id) ?? []));
	const everyone = $derived(people.map(p => p.id));
	let posts = $state.raw<Post[]>([]);
	let loaded = $state(false);
	let author = $state(untrack(() => story.personaId ?? ""));
	let text = $state("");
	/** The post a comment is written under. */
	let under = $state<string | null>(null);
	let comment = $state("");

	const stamp = $derived(`${app.changes}:${story.updatedAtMs}:${app.personaEpoch}`);
	let shown = untrack(() => app.personaEpoch);
	$effect(() => {
		void stamp;
		untrack(() => {
			if (shown !== app.personaEpoch) {
				shown = app.personaEpoch;
				posts = [];
				loaded = false;
			}
			void load();
		});
	});
	async function load() {
		if (!story.personaId) return;
		const epoch = app.personaEpoch;
		try {
			const found = await commands.surfaceSnsListFeedV1({ storyId: story.id, channel: CHANNEL, viewerIds: [story.personaId], limit: 50 });
			if (epoch !== app.personaEpoch) return;
			posts = found;
			loaded = true;
		} catch (error) {
			if (epoch === app.personaEpoch) showError(t("error.load"), error);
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
		await write(() => commands.surfaceSnsPostV1({ ...app.fence(), storyId: story.id, channel: CHANNEL, actorId: author, audienceIds: everyone, body }));
	}
	async function reply(e: SubmitEvent, parentEventSeq: string) {
		e.preventDefault();
		const body = comment.trim();
		if (!body) return;
		comment = "";
		under = null;
		await write(() => commands.surfaceSnsCommentV1({ ...app.fence(), storyId: story.id, channel: CHANNEL, parentEventSeq, actorId: author, audienceIds: everyone, body }));
	}
	const likes = (p: Post) => p.reactions.find(r => r.reaction === LIKE)?.actorIds ?? [];
</script>

<div class="feed">
	<form onsubmit={post}>
		<Picker label={t("feed.as")} value={author} options={people.map(p => ({ value: p.id, label: p.name, person: p }))} onchange={id => (author = id)} />
		<textarea rows="2" aria-label={t("feed.write")} placeholder={t("feed.write")} bind:value={text}></textarea>
		<Button type="submit" disabled={!text.trim()}>{t("feed.post")}</Button>
	</form>
	{#each posts as one (one.event.seq)}
		{@const person = app.person(one.event.actorId)}
		<article>
			<header>{#if person}<Face {person} size="1.75rem" />{/if}<b>{person?.name ?? one.event.actorName}</b><time>{when(Number(one.event.atMs), language())}</time></header>
			<p>{one.event.body}</p>
			<div class="tools">
				<button type="button" aria-pressed={likes(one).includes(author)} onclick={() => write(() => commands.surfaceSnsReactV1({ ...app.fence(), storyId: story.id, postSeq: one.event.seq, actorId: author, reaction: LIKE }))}><Icon name="heart" small />{t("feed.like")}{likes(one).length ? ` ${likes(one).length}` : ""}</button>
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
		gap: var(--space-12);
		min-height: 0;
		overflow-y: auto;
		font: var(--text-body);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.reply {
		flex-direction: row;
	}
	textarea,
	input {
		width: 100%;
		min-width: 0;
		padding: var(--space-6) var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
		resize: vertical;
	}
	article {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
		overflow-wrap: anywhere;
	}
	header,
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	time {
		margin-left: auto;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	article p {
		white-space: pre-line;
	}
	.tools button {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-pill);
		padding: 0 var(--space-8);
		border: 0;
		border-radius: var(--radius-small);
		background: transparent;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.tools button:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.tools [aria-pressed="true"] {
		color: var(--color-red-text);
	}
	.none {
		margin: auto;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
