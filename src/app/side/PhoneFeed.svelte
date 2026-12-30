<script lang="ts">
	import { untrack } from "svelte";
	import type { SnsFeedPostV1_Serialize as Post, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { moment as when } from "$/ui/time";
	import { useApp } from "../state.svelte";

	/** Posts everyone in the story can see. Refreshing asks the model for new posts, comments, and likes from contacts. */
	let { story, composing = $bindable(false), refreshing = false, onrefresh }: { story: Story; composing?: boolean; refreshing?: boolean; onrefresh?: () => void } = $props();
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

	$effect(() => {
		if (!people.some(p => p.id === author)) author = story.personaId ?? people[0]?.id ?? "";
	});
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
		composing = false;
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

<div class="scroll">
	<div class="feed" aria-busy={refreshing}>
		{#if refreshing}
			<p class="status" role="status">{t("feed.refreshing")}</p>
		{/if}
		{#each posts as one (one.event.seq)}
			{@const person = app.person(one.event.actorId)}
			<article>
				<header>{#if person}<Face {person} size="var(--size-avatar-large)" />{/if}<b>{person?.name ?? one.event.actorName}</b><time>{when(Number(one.event.atMs), language())}</time></header>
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
			{#if loaded && !refreshing}
				<div class="empty">
					<p class="none">{t("feed.none")}</p>
					<div class="actions">
						{#if onrefresh}<Button look="primary" onclick={onrefresh}>{t("feed.refresh")}</Button>{/if}
						<Button onclick={() => (composing = true)}>{t("feed.new")}</Button>
					</div>
				</div>
			{/if}
		{/each}
	</div>
</div>

{#if composing}
	<Dialog title={t("feed.new")} onclose={() => (composing = false)}>
		<form class="compose" onsubmit={post}>
			<Picker label={t("feed.as")} value={author} options={people.map(p => ({ value: p.id, label: p.name, person: p }))} onchange={id => (author = id)} />
			<TextField bare label={t("feed.write")} placeholder={t("feed.write")} rows={4} bind:value={text} />
			<Button look="primary" type="submit" disabled={!text.trim()}>{t("feed.post")}</Button>
		</form>
	</Dialog>
{/if}

<style>
	.scroll {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}
	.feed {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		width: 100%;
		max-width: var(--width-story);
		min-height: 100%;
		margin-inline: auto;
		padding-bottom: var(--space-16);
		font: var(--text-body);
	}
	.compose,
	.reply {
		display: flex;
		gap: var(--space-8);
	}
	.compose {
		flex-direction: column;
	}
	.reply {
		flex-direction: row;
	}
	input {
		width: 100%;
		min-width: 0;
		padding: var(--space-6) var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
	}
	.status {
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		color: var(--color-text-soft);
		font: var(--text-caption);
		text-align: center;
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
	.empty {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-12);
		margin: auto;
		padding: var(--space-32) 0;
		text-align: center;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--space-8);
	}
	.none {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
