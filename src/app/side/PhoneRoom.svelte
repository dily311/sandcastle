<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Picture from "$/ui/Picture.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { stickersOf } from "$/pages/story/rendered";
	import Rendered from "$/pages/story/Rendered.svelte";
	import { createTimeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { moment as when } from "$/ui/time";
	import { isDaily } from "../people";
	import { useApp } from "../state.svelte";

	let { story, thread, onback }: { story: Story; thread: Thread; onback: () => void } = $props();
	const app = useApp();
	const others = untrack(() => thread.participantIds.filter(id => id !== story.personaId));
	const room = createTimeline(app, untrack(() => story.id), { channel: untrack(() => thread.channel), others });
	const GAP = 10 * 60_000;
	const KEY = untrack(() => `${story.id}/${thread.channel}`);
	const draft = $derived(app.unsent.get(KEY));
	const setDraft = (next: string) => app.unsent.set(KEY, next);
	let list = $state<HTMLElement>();
	const latest = $derived(room.events.at(-1)?.seq);
	const people = $derived(others.flatMap(id => app.person(id) ?? []));

	$effect(() => {
		void [latest, room.live, room.stopped];
		if (list) list.scrollTop = list.scrollHeight;
	});
	$effect(() => {
		if (latest && story.personaId) app.commands.surfaceMarkThreadReadV1({ storyId: story.id, threadId: thread.id, viewerId: story.personaId, lastReadSeq: latest }).catch(error => showError(t("error.save"), error));
	});
	/** The story on the page shows these messages too. */
	let wrote = false;
	$effect(() => {
		if (room.writing) wrote = true;
		else if (wrote) {
			wrote = false;
			untrack(() => app.touch());
		}
	});
	const daily = $derived(isDaily(story));
	let meeting = $state(false);
	let place = $state("");
	let note = $state("");
	/** Goes on in the scene, with what was said here in mind. */
	async function meet(e: SubmitEvent) {
		e.preventDefault();
		meeting = false;
		const audienceIds = [story.personaId, ...others].filter(id => id !== null);
		const body = note.trim() || (place.trim() ? t("phone.metAt", { place: place.trim() }) : t("phone.met", { names: people.map(p => p.name).join(", ") }));
		if (daily) return app.meetFrom(story, thread.channel, others, place.trim(), body);
		try {
			const { bridgeEvent } = await app.commands.surfaceHandoffToSceneV1({ storyId: story.id, fromChannel: thread.channel, speakerIds: others, audienceIds, targetPlace: place.trim() || null, summaryNote: body, confirm: true });
			app.touch();
			if (bridgeEvent) app.show(story.id, bridgeEvent.seq);
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
	const packs = $derived(app.library.all("sticker_pack").filter(p => p.enabled && (p.scope === "global" || (p.scope === "story" ? p.scopeId === story.id : others.includes(p.scopeId ?? "")))));
	let sticking = $state(false);
	function stick(pack: string, label: string) {
		sticking = false;
		setDraft(`${draft.trim()}\n<sticker>${pack}/${label}</sticker>`.trim());
		void send();
	}
	async function send(e?: Event) {
		e?.preventDefault();
		const text = draft.trim();
		if (!text || room.writing) return;
		setDraft("");
		if (!(await room.send(text, null)) && !draft) setDraft(text);
	}
</script>

<header>
	<IconButton icon="back" label={t("phone.back")} onclick={onback} />
	{#if people[0]}<Face person={people[0]} size="1.75rem" />{/if}
	<b>{thread.title}</b>
	<span class="end"><IconButton icon="stories" label={t(daily ? "phone.meetNew" : "phone.meet")} disabled={!room.events.length || room.writing} onclick={() => (meeting = true)} /></span>
</header>
<div class="messages" bind:this={list}>
	{#each room.events as event, i (event.seq)}
		{@const mine = room.mine(event)}
		{@const at = Number(event.atMs)}
		{#if i === 0 || at - Number(room.events[i - 1].atMs) >= GAP}<time>{when(at, language())}</time>{/if}
		<div class="message" class:mine>
			{#if people.length > 1 && !mine}<small>{event.actorName}</small>{/if}
			<div class="bubble">{#if room.nodesOf(event)}<Rendered nodes={room.nodesOf(event)!} actorId={event.actorId} />{:else}<Markdown text={event.body} />{/if}</div>
		</div>
	{:else}
		{#if room.loaded && room.live === null}<p class="note">{t("phone.nothing")}</p>{/if}
	{/each}
	{#if room.live !== null}
		<div class="message" role="group" aria-label={t("story.writing")} aria-busy="true"><div class="bubble">{#if room.live}<Markdown text={room.live} />{:else}<span class="typing" role="status" aria-label={t("story.writing")}><i></i><i></i><i></i></span>{/if}</div></div>
	{:else if room.stopped}
		<div class="problem" role="alert">
			<p>{room.stopped.status === "failed" ? `${t("story.failed")} ${explain(room.stopped.error)}` : t("story.stopped")}</p>
			<div>
				{#if room.stopped.text}<Button onclick={() => room.keep(null)}>{t("story.keep")}</Button>{/if}
				<Button onclick={() => room.send("", null)}>{t("story.again")}</Button>
				<Button onclick={() => room.dismiss()}>{t("common.close")}</Button>
			</div>
		</div>
	{/if}
	{#each room.drafts as held (held.id)}
		<div class="problem">
			<Markdown text={held.content} />
			<p>{t("story.heldBody")}</p>
			<div><Button onclick={() => room.resolve(held, true)}>{t("story.useHeld")}</Button><Button onclick={() => room.resolve(held, false)}>{t("story.discard")}</Button></div>
		</div>
	{/each}
</div>
{#if sticking}
	<div class="stickers" role="group" aria-label={t("phone.stickers")}>
		{#each packs as pack (pack.id)}
			{#each stickersOf(pack) as sticker (sticker.label)}
				<button type="button" aria-label={sticker.label} title={sticker.description || sticker.label} onclick={() => stick(pack.name, sticker.label)}><Picture sha256={sticker.blobSha256} /></button>
			{/each}
		{/each}
	</div>
{/if}
<form onsubmit={send}>
	{#if packs.length}<IconButton icon="smile" label={t("phone.stickers")} aria-expanded={sticking} onclick={() => (sticking = !sticking)} />{/if}
	<textarea rows="1" aria-label={t("phone.message")} placeholder={t("phone.message")} bind:value={() => draft, setDraft} onkeydown={e => e.key === "Enter" && !e.shiftKey && !e.isComposing && void send(e)}></textarea>
	{#if room.writing}<IconButton icon="stop" label={t("story.stop")} onclick={() => room.stop()} />
	{:else}<IconButton icon="send" label={t("phone.send")} type="submit" disabled={!draft.trim() || !app.generation(story.id)} />{/if}
</form>
{#if !app.generation(story.id)}<p class="note">{t("story.noProvider")}</p>{/if}

{#if meeting}
	<Dialog title={t(daily ? "phone.meetNew" : "phone.meet")} onclose={() => (meeting = false)}>
		<form class="meet" onsubmit={meet}>
			<TextField label={t("life.place")} placeholder={t("phone.placeExample")} bind:value={place} />
			<TextField label={t("phone.note")} placeholder={t("phone.noteExample")} bind:value={note} />
			<p class="note">{t(daily ? "phone.meetNewHelp" : "phone.meetHelp")}</p>
			<Button look="primary" type="submit">{t(daily ? "people.start" : "phone.goMeet")}</Button>
		</form>
	</Dialog>
{/if}

<style>
	.end {
		margin-left: auto;
	}
	.stickers {
		display: grid;
		flex-shrink: 0;
		grid-template-columns: repeat(auto-fill, minmax(3.5rem, 1fr));
		gap: var(--space-1);
		max-height: 10rem;
		overflow-y: auto;
	}
	.stickers button {
		padding: 0.25rem;
		border: 0;
		border-radius: 0.375rem;
		background: transparent;
	}
	.stickers button:hover {
		background: var(--bg-hover);
	}
	.stickers :global(img) {
		width: 100%;
		aspect-ratio: 1;
		object-fit: contain;
	}
	.meet {
		flex-direction: column;
		align-items: stretch;
		padding: 0;
		background: none;
	}
	.meet .note {
		margin: 0;
	}
	header,
	form {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
	b {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.messages {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-2);
		min-height: 0;
		overflow-y: auto;
		--fs-story: var(--fs-secondary);
		--lh-story: 1.5;
	}
	time,
	small,
	.note {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	time {
		align-self: center;
	}
	.note {
		margin: auto;
	}
	.message {
		align-self: flex-start;
		max-width: 85%;
	}
	.mine {
		align-self: flex-end;
	}
	.bubble {
		padding: 0.375rem var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		overflow-wrap: anywhere;
	}
	.mine .bubble {
		background: var(--accent-soft);
	}
	.typing {
		display: inline-flex;
		gap: 0.25rem;
		padding: 0.375rem 0;
	}
	.typing i {
		width: 0.3125rem;
		height: 0.3125rem;
		border-radius: 50%;
		background: var(--text-secondary);
		animation: blink 1s ease-in-out infinite;
	}
	.typing i:nth-child(2) {
		animation-delay: 0.15s;
	}
	.typing i:nth-child(3) {
		animation-delay: 0.3s;
	}
	@keyframes blink {
		50% {
			opacity: 0.25;
		}
	}
	.problem {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-hover);
		font-size: var(--fs-caption);
	}
	.problem > div:last-child {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	form {
		padding: 0.25rem 0.25rem 0.25rem var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	textarea {
		flex: 1;
		min-width: 0;
		max-height: 7rem;
		padding: 0.375rem 0;
		border: 0;
		outline: 0;
		background: transparent;
		font-size: var(--fs-secondary);
		resize: none;
		field-sizing: content;
	}
</style>
