<script lang="ts">
	import { untrack } from "svelte";
	import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Picture from "$/ui/Picture.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { stickersOf, transfersIn, transferText, type Transfer } from "$/pages/story/rendered";
	import Rendered from "$/pages/story/Rendered.svelte";
	import { attachmentsOf, createTimeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { moment as when } from "$/ui/time";
	import { pick } from "../files";
	import { isDaily } from "../people";
	import { isSlash, quickButtons, suggest, type QuickButton } from "../slash/commands";
	import { createRunner } from "../slash/runner.svelte";
	import SlashMenu from "../slash/SlashMenu.svelte";
	import { useApp } from "../state.svelte";

	let { story, thread, onback, oncall = null }: { story: Story; thread: Thread; onback: () => void; oncall?: (() => void) | null } = $props();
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
	/** Goes out at once. `as` decides whose words it is and whether a reply is asked for. */
	async function deliver(body: string, attachments: string[] = []) {
		if (as) {
			const done = await room.append(as === "me" ? story.personaId : as, body, attachments);
			if (done) app.touch();
			return done;
		}
		return room.send(body, null, attachments);
	}
	function stick(pack: string, label: string) {
		sticking = false;
		if (!room.writing) void deliver(`<sticker>${pack}/${label}</sticker>`);
	}
	async function send(e?: Event) {
		e?.preventDefault();
		const [text, shown] = [draft.trim(), pictures];
		if ((!text && !shown.length) || room.writing || runner.running) return;
		setDraft("");
		if (isSlash(text) && !shown.length) return runner.run(text);
		app.unsent.attach(KEY, []);
		if (await deliver(text || t("phone.photo"), shown)) return;
		if (!app.unsent.get(KEY)) setDraft(text);
		if (!app.unsent.pictures(KEY).length) app.unsent.attach(KEY, shown);
	}

	/** Someone else whose words are being written, or the person without wanting an answer. */
	let as = $state<string | null>(null);
	const pictures = $derived(app.unsent.pictures(KEY));
	const MOST = 4;
	async function attach(files: File[]) {
		for (const file of files.filter(f => f.type.startsWith("image/")).slice(0, MOST - pictures.length)) {
			const sha = await app.savePicture(file);
			if (sha) app.unsent.attach(KEY, [...app.unsent.pictures(KEY), sha]);
		}
	}
	const runner = createRunner(() => ({ app, storyId: story.id, channel: thread.channel, timeline: room, input: { get: () => app.unsent.get(KEY), set: setDraft } }));
	const suggestions = $derived(suggest(draft, thread.channel));
	const buttons = $derived(quickButtons(app, story.id));
	function press({ message, send: now }: QuickButton) {
		if (isSlash(message)) return void runner.run(message);
		if (now) return void deliver(message);
		setDraft(draft.trim() ? `${draft}\n${message}` : message);
	}
	let paying = $state(false);
	let amount = $state<number | null>(null);
	let memo = $state("");
	function pay(e: SubmitEvent) {
		e.preventDefault();
		if (!amount || room.writing) return;
		paying = false;
		void deliver(transferText({ amount: Math.round(amount), memo: memo.trim(), status: null }));
		[amount, memo] = [null, ""];
	}
	/** Money is answered by a later message of the other side about the same amount. */
	const outcome = (event: StoryEvent) => (sent: Transfer) =>
		room.events
			.filter(e => BigInt(e.seq) > BigInt(event.seq) && e.actorId !== event.actorId)
			.flatMap(e => transfersIn(e.body))
			.find(x => x.status && x.amount === sent.amount)?.status ?? null;
	const answer = async (sent: Transfer, status: "accepted" | "returned") => {
		if (await room.append(story.personaId, transferText({ ...sent, memo: "", status }))) app.touch();
	};
	const ready = $derived(!!app.generation(story.id) && !room.writing);
	const items = $derived<MenuItem[]>([
		{ label: t("phone.addPicture"), icon: "image", disabled: pictures.length >= MOST, run: async () => attach(await pick("image/*", true)) },
		...(packs.length ? [{ label: t("phone.stickers"), icon: "smile" as const, run: () => (sticking = !sticking) }] : []),
		{ label: t("money.title"), icon: "won", run: () => (paying = true) },
		...(buttons.length ? [{ label: t("quick.bar"), icon: "bolt" as const, items: buttons.map(b => ({ label: b.label, disabled: room.writing, run: () => press(b) })) }] : []),
		{ label: t("phone.draft"), icon: "edit", separated: true, disabled: !ready, run: () => void room.act("ghostwrite", draft.trim()) },
		{ label: t("phone.more"), icon: "chat", disabled: !ready || !room.events.length, run: () => void room.send("", null) },
		{ label: t("phone.again"), icon: "refresh", disabled: !ready || !room.lastReply, run: () => void room.act("regenerate") },
		{ label: t("phone.quiet"), icon: "mute", separated: true, checked: as === "me", run: () => (as = as === "me" ? null : "me") },
		...people.map(p => ({ label: t("phone.as", { name: p.name }), icon: "person" as const, checked: as === p.id, run: () => (as = as === p.id ? null : p.id) })),
	]);
</script>

<header>
	<IconButton icon="back" label={t("phone.back")} onclick={onback} />
	{#if people[0]}<Face person={people[0]} size="1.75rem" />{/if}
	<b>{thread.title}</b>
	<span class="end">{#if oncall}<IconButton icon="call" label={t("call.start")} disabled={!ready} onclick={oncall} />{/if}<IconButton icon="characters" label={t(daily ? "phone.meetNew" : "phone.meet")} disabled={!room.events.length || room.writing} onclick={() => (meeting = true)} /></span>
</header>
<div class="messages" bind:this={list}>
	{#each room.events as event, i (event.seq)}
		{@const mine = room.mine(event)}
		{@const at = Number(event.atMs)}
		{#if i === 0 || at - Number(room.events[i - 1].atMs) >= GAP}<time>{when(at, language())}</time>{/if}
		<div class="message" class:mine>
			{#if people.length > 1 && !mine}<small>{event.actorName}</small>{/if}
			{#each attachmentsOf(event) as sha, a (a)}<div class="photo"><Picture sha256={sha} /></div>{/each}
			<div class="bubble">{#if room.nodesOf(event)}<Rendered nodes={room.nodesOf(event)!} actorId={event.actorId} money={{ outcome: outcome(event), reply: mine ? undefined : answer }} />{:else}<Markdown text={event.body} />{/if}</div>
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
{#if as}<div class="mode">{as === "me" ? t("phone.quietOn") : t("phone.asOn", { name: app.person(as)?.name ?? "" })}<IconButton icon="close" label={t("phone.modeOff")} onclick={() => (as = null)} /></div>{/if}
{#if pictures.length}
	<ul>
		{#each pictures as sha, i (sha)}<li><button type="button" aria-label={t("compose.removePicture")} onclick={() => app.unsent.attach(KEY, pictures.filter((_, at) => at !== i))}><Picture sha256={sha} /><Icon name="close" small /></button></li>{/each}
	</ul>
{/if}
{#if suggestions.length && draft.length > 1}<SlashMenu options={suggestions} at={-1} onpick={name => setDraft(`/${name} `)} />{/if}
<form onsubmit={send}>
	<Menu icon="plus" label={t("story.add")} {items} />
	<textarea rows="1" aria-label={t("phone.message")} placeholder={t("phone.message")} bind:value={() => draft, setDraft} onkeydown={e => e.key === "Enter" && !e.shiftKey && !e.isComposing && void send(e)}></textarea>
	{#if runner.running}<IconButton icon="stop" label={t("slash.stop")} onclick={runner.stop} />
	{:else if room.writing}<IconButton icon="stop" label={t("story.stop")} onclick={() => room.stop()} />
	{:else}<IconButton icon="send" label={t("phone.send")} type="submit" disabled={(!draft.trim() && !pictures.length) || (!as && !app.generation(story.id))} />{/if}
</form>
{#if !app.generation(story.id)}<p class="note">{t("story.noProvider")}</p>{/if}

{#if paying}
	<Dialog title={t("money.title")} onclose={() => (paying = false)}>
		<form class="meet" onsubmit={pay}>
			<label>{t("money.how")}<input type="number" min="1" step="1" required inputmode="numeric" bind:value={amount} /></label>
			<TextField label={t("money.memo")} bind:value={memo} />
			<Button look="primary" type="submit" disabled={!amount || (!as && !ready)}>{t("money.send")}</Button>
		</form>
	</Dialog>
{/if}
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
		display: flex;
		margin-left: auto;
	}
	.mode {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: space-between;
		padding-left: var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--accent-soft);
		font-size: var(--fs-caption);
	}
	.photo {
		margin-bottom: var(--space-1);
	}
	.photo :global(img) {
		max-width: 100%;
		max-height: 14rem;
		border-radius: var(--radius-sm);
	}
	ul {
		display: flex;
		flex-shrink: 0;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		overflow-x: auto;
		list-style: none;
	}
	li button {
		position: relative;
		width: 3.5rem;
		height: 3.5rem;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-sm);
	}
	li :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	li :global(svg) {
		position: absolute;
		top: 0.125rem;
		right: 0.125rem;
		border-radius: 50%;
		background: var(--bg-main);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	label input {
		padding: var(--space-2) var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--field);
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
