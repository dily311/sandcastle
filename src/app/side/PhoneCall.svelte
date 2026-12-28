<script lang="ts">
	import { onDestroy, onMount, untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import { createTimeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { useApp } from "../state.svelte";

	/** A call from a room of two. What is said stays in the story, and the room keeps how long it was. */
	let { story, thread, onend }: { story: Story; thread: Thread; onend: () => void } = $props();
	const app = useApp();
	const { id, personaId } = untrack(() => story);
	const { channel, participantIds, title } = untrack(() => thread);
	const others = participantIds.filter(one => one !== personaId);
	const line = createTimeline(app, id, { channel: channel.replace(/^dm:/, "call:"), others });
	const person = $derived(app.person(others[0]));
	const rings = t("call.rings");

	/** Calls before this one are not shown. */
	let before = $state<bigint | null>(null);
	const said = $derived(before === null ? [] : line.events.filter(e => BigInt(e.seq) > before! && e.body !== rings));
	const answered = $derived(said.some(e => !line.mine(e)));
	let since = $state<number | null>(null);
	let now = $state(Date.now());
	const lasted = $derived.by(() => {
		if (since === null) return "";
		const seconds = Math.max(0, Math.floor((now - since) / 1000));
		return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
	});
	let gone = false;
	onMount(async () => {
		try {
			// The room for calls has to be known before anything is said in it.
			await app.commands.surfaceUpsertThreadV1({ storyId: id, channel: channel.replace(/^dm:/, "call:"), surfaceKind: "call", title, participantIds, muted: false, ...app.fence() });
			await line.refresh();
			if (gone) return;
			before = BigInt(line.events.at(-1)?.seq ?? 0);
			await line.send(rings, null);
		} catch (error) {
			showError(t("error.create"), error);
			onend();
		}
	});
	$effect(() => {
		if (answered) since ??= Date.now();
	});
	$effect(() => {
		const timer = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(timer);
	});
	onDestroy(() => {
		gone = true;
		app.speech.stop();
		if (line.writing) void line.stop();
		if (before === null || !personaId) return;
		app.commands.storyAppendEventV1({ storyId: id, channel, kind: "user", actorId: personaId, audienceIds: [...participantIds], body: `<call>${lasted}</call>`, ...app.fence() }).then(
			() => app.touch(),
			error => showError(t("error.save"), error),
		);
	});

	const ALOUD = "sandcastle.callAloud";
	const canSpeak = $derived(!!app.settings?.media.speech.enabled);
	let aloud = $state(localStorage.getItem(ALOUD) === "1");
	function turnAloud() {
		aloud = !aloud;
		localStorage.setItem(ALOUD, aloud ? "1" : "0");
		if (!aloud) app.speech.stop();
	}
	const latest = $derived(said.at(-1));
	const spoken = new Set<string>();
	$effect(() => {
		if (!latest || line.mine(latest) || spoken.has(latest.seq)) return;
		const event = latest;
		spoken.add(event.seq);
		untrack(() => {
			const words = event.body.replace(/\([^)]*\)/g, " ").trim();
			if (canSpeak && aloud && words) void app.speech.say(`${id}:${event.seq}:${event.rev}`, words, event.actorId, { storyId: id, channel: line.channel });
		});
	});
	let text = $state("");
	async function speak(e: Event) {
		e.preventDefault();
		const words = text.trim();
		if (!words || line.writing) return;
		text = "";
		app.speech.stop();
		if (!(await line.send(words, null)) && !text) text = words;
	}
	let list = $state<HTMLElement>();
	$effect(() => {
		void [latest, line.live, line.stopped];
		if (list) list.scrollTop = list.scrollHeight;
	});
</script>

<section aria-label={t("call.with", { name: title })}>
	<div class="who">
		{#if person}<Face {person} size="6rem" />{/if}
		<b>{title}</b>
		<span role="timer">{lasted || t(line.stopped ? "call.noAnswer" : "call.calling")}</span>
	</div>
	<div class="lines" bind:this={list}>
		{#each said as event (event.seq)}
			<div class:mine={line.mine(event)}><Markdown text={event.body} /></div>
		{/each}
		{#if line.live !== null && (answered || line.live)}<div role="group" aria-busy="true" aria-label={t("story.writing")}><Markdown text={line.live || "…"} /></div>{/if}
		{#if line.stopped}
			<p role="alert">{line.stopped.status === "failed" ? explain(line.stopped.error) : t("story.stopped")} <Button onclick={() => line.again()}>{t("story.again")}</Button></p>
		{/if}
	</div>
	<form onsubmit={speak}>
		<textarea rows="1" aria-label={t("call.say")} placeholder={t("call.say")} disabled={!answered} bind:value={text} onkeydown={e => e.key === "Enter" && !e.shiftKey && !e.isComposing && void speak(e)}></textarea>
		<IconButton icon="send" label={t("call.speak")} type="submit" disabled={!text.trim() || line.writing} />
	</form>
	<div class="buttons">
		{#if canSpeak}<button type="button" class="round" aria-pressed={aloud} aria-label={t("call.aloud")} title={t("call.aloud")} onclick={turnAloud}><Icon name="speaker" /></button>{/if}
		<button type="button" class="round end" aria-label={t("call.end")} title={t("call.end")} onclick={onend}><Icon name="call" /></button>
	</div>
</section>

<style>
	section {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-16);
		min-height: 0;
		padding: var(--space-20) var(--space-4) var(--space-8);
	}
	.who {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-8);
	}
	.who b {
		font: var(--text-section);
	}
	.who span {
		color: var(--color-text-soft);
		font: var(--text-body);
		font-variant-numeric: tabular-nums;
	}
	.lines {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-8);
		min-height: 0;
		overflow-y: auto;
		--text-story: var(--text-body);
	}
	.lines > div {
		align-self: flex-start;
		max-width: 85%;
	}
	.lines > .mine {
		align-self: flex-end;
		color: var(--color-text-soft);
	}
	.lines p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	form {
		display: flex;
		align-items: center;
		padding: var(--space-4) var(--space-4) var(--space-4) var(--space-12);
		border-radius: var(--radius-control);
		background: var(--color-input);
	}
	textarea {
		flex: 1;
		min-width: 0;
		max-height: 7rem;
		padding: var(--space-6) 0;
		border: 0;
		outline: 0;
		background: transparent;
		font: var(--text-body);
		resize: none;
		field-sizing: content;
	}
	.buttons {
		display: flex;
		justify-content: center;
		gap: var(--space-24);
	}
	.round {
		display: grid;
		place-items: center;
		width: 3.5rem;
		height: 3.5rem;
		border: 0;
		border-radius: 50%;
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.round[aria-pressed="true"] {
		background: var(--color-text);
		color: var(--color-on-red);
	}
	.end {
		background: var(--color-red-fill);
		color: var(--color-on-red);
	}
	.end :global(.icon) {
		rotate: 135deg;
	}
</style>
