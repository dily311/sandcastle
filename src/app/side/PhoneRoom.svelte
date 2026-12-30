<script lang="ts">
	import { drop } from "$/app/drop";
	import { tick, untrack } from "svelte";
	import { SvelteMap, SvelteSet } from "svelte/reactivity";
	import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Picture from "$/ui/Picture.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { stickersOf, transfersIn, transferText, type Transfer } from "$/pages/story/rendered";
	import Rendered from "$/pages/story/Rendered.svelte";
	import { attachmentsOf, createTimeline, thoughtOf } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Face from "$/ui/Face.svelte";
	import { hueOf } from "$/ui/seed";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import { opened } from "$/ui/overlays";
	import { ask } from "$/ui/asking.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import { moment as when } from "$/ui/time";
	import { pick } from "../files";
	import { laterOf, ownedHere } from "../later.svelte";
	import { EMPTY } from "../unsent.svelte";
	import { isDaily, othersIn, roomLook, withRoom } from "../people";
	import { isSlash, quickButtons, type QuickButton } from "../slash/commands";
	import { createRunner } from "../slash/runner.svelte";
	import QuickReplyBar from "../slash/QuickReplyBar.svelte";
	import { createSuggesting } from "../slash/suggesting.svelte";
	import SlashMenu from "../slash/SlashMenu.svelte";
	import GroupDialog from "./GroupDialog.svelte";
	import LaterDialog from "./LaterDialog.svelte";
	import PhoneTray, { type Tile } from "./PhoneTray.svelte";
	import RoomCapture from "./RoomCapture.svelte";
	import RoomLookDialog from "./RoomLookDialog.svelte";
	import { stripTags } from "./moments";
	import { useApp } from "../state.svelte";

	interface Props {
		story: Story;
		thread: Thread;
		/** Null where the list of rooms stands beside it. */
		onback: (() => void) | null;
		oncall?: (() => void) | null;
		/** Something about the room itself changed. */
		onchanged: () => void;
		/** Shows when people are free. */
		onlife: () => void;
		onopen: (thread: Thread | null) => void;
		onprofile: (person: string) => void;
	}
	let { story, thread, onback, oncall = null, onchanged, onlife, onopen, onprofile }: Props = $props();
	const app = useApp();
	const others = untrack(() => othersIn(story, thread));
	const room = createTimeline(app, untrack(() => story.id), { channel: untrack(() => thread.channel), others });
	const GAP = 10 * 60_000;
	/** Where what is typed here is kept: this room, as the persona of now writes in it. */
	const key = $derived(app.draftKey(story.id, thread.channel, others));
	const draft = $derived(app.unsent.get(key));
	const setDraft = (next: string) => app.unsent.set(key, next);
	let list = $state<HTMLElement>();
	const latest = $derived(room.events.at(-1)?.seq);
	const people = $derived(others.flatMap(id => app.person(id) ?? []));

	let atEnd = true;
	let paging = $state(false);
	async function earlier() {
		if (!list || paging || !room.hasMore) return;
		const el = list;
		const height = el.scrollHeight;
		paging = true;
		try {
			if (!(await room.older())) return;
			await tick();
			if (el === list) el.scrollTop += el.scrollHeight - height;
		} finally {
			paging = false;
		}
	}
	function onscroll() {
		if (!list) return;
		atEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 80;
		if (list.scrollTop < 150 && !atEnd) void earlier();
	}
	$effect(() => {
		void [latest, room.live, room.stopped, tray, waiting.length];
		if (list && atEnd) list.scrollTop = list.scrollHeight;
	});
	$effect(() => {
		if (latest && story.personaId) app.commands.surfaceMarkThreadReadV1({ storyId: story.id, threadId: thread.id, viewerId: story.personaId, lastReadSeq: latest, ...app.fence() }).catch(error => showError(t("error.save"), error));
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
			const { bridgeEvent } = await app.commands.surfaceHandoffToSceneV1({ storyId: story.id, fromChannel: thread.channel, speakerIds: others, audienceIds, targetPlace: place.trim() || null, summaryNote: body, confirm: true, ...app.fence() });
			app.touch();
			if (bridgeEvent) app.show(story.id, bridgeEvent.seq);
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
	const packs = $derived(app.library.all("sticker_pack").filter(p => p.enabled && (p.scope === "global" || (p.scope === "story" ? p.scopeId === story.id : others.includes(p.scopeId ?? "")))));
	/** What lies open under the field. */
	let tray = $state<"plus" | "stickers" | "quick" | null>(null);
	$effect(() => {
		if (tray) return opened(() => (tray = null));
	});
	/** Goes out at once. `as` decides whose words it is and whether a reply is asked for. `literal` words are only words. */
	async function deliver(body: string, attachments: string[] = [], literal = false) {
		if (as) {
			const done = await room.append(as === "me" ? story.personaId : as, body, attachments, literal);
			if (done) app.touch();
			return done;
		}
		return room.send(body, null, attachments, literal);
	}
	function stick(pack: string, label: string) {
		tray = null;
		if (!room.writing) void deliver(`<sticker>${pack}/${label}</sticker>`);
	}
	async function send(e?: Event) {
		e?.preventDefault();
		const at = key;
		const [text, shown] = [draft.trim(), pictures];
		if ((!text && !shown.length) || room.writing || runner.running) return;
		if (!app.unsent.draft(at).literalDraft && isSlash(text) && !shown.length) {
			setDraft("");
			return runner.run(text);
		}
		if (!(await app.releasePrivate(at, thread.channel))) return;
		const kept = app.unsent.draft(at);
		const body = text || t("phone.photo");
		if (!(await app.beforeSend(story.id, thread.channel, body, at))) return;
		const since = app.personaEpoch;
		app.unsent.restore(at, EMPTY);
		if (await deliver(body, shown, kept.literalDraft)) return;
		if (since === app.personaEpoch && !app.unsent.get(at) && !app.unsent.pictures(at).length) app.unsent.restore(at, kept);
	}

	/** Someone else whose words are being written, or the person without wanting an answer. */
	let as = $state<string | null>(null);
	const pictures = $derived(app.unsent.pictures(key));
	const MOST = 4;
	async function attach(files: File[]) {
		const at = key;
		for (const file of files.filter(f => f.type.startsWith("image/")).slice(0, MOST - pictures.length)) {
			const sha = await app.savePicture(file, { storyId: story.id, channel: thread.channel, audience: [story.personaId, ...others].filter(id => id !== null) });
			if (sha) app.unsent.attach(at, [...app.unsent.pictures(at), sha]);
		}
	}
	const runner = createRunner(() => ({ app, storyId: story.id, channel: thread.channel, timeline: room, field: () => key }));
	const suggesting = createSuggesting(() => draft, () => thread.channel, name => setDraft(`/${name} `));
	const buttons = $derived(quickButtons(app, story.id));
	function press({ message, send: now }: QuickButton) {
		if (isSlash(message)) return void runner.run(message);
		if (now) return void deliver(message);
		const next = draft.trim() ? `${draft}\n${message}` : message;
		// Words that were only words stay so with a button's text beside them.
		if (app.unsent.draft(key).literalDraft) app.unsent.write(key, next, { literalDraft: true });
		else setDraft(next);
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
	const menus = new SvelteMap<string, Menu>();
	/** The wall. Its address is only known once the picture is read. */
	const paper = (element: HTMLElement) => {
		let gone = false;
		const lease = picture ? app.pictures.acquire(picture) : null;
		void lease?.url.then(url => !gone && (element.style.backgroundImage = url ? `url("${url}")` : ""));
		return () => {
			gone = true;
			element.style.backgroundImage = "";
			lease?.release();
		};
	};
	const ready = $derived(!!app.generation(story.id) && !room.writing);
	/** Runs what a tile stands for and gives the place back to the messages. */
	const then = (run: () => unknown) => () => ((tray = null), void run());
	/** Writes in someone else's place. In a group it asks whose. */
	async function impersonate() {
		if (as && as !== "me") return void (as = null);
		if (people.length === 1) return void (as = people[0].id);
		const name = await ask({ kind: "choose", title: t("phone.as"), choices: people.map(p => p.name) });
		as = people.find(p => p.name === name)?.id ?? null;
	}
	let planning = $state(false);
	const heldLabel = { commit_anyway: "story.useHeld", switch_to_original_swipe_and_continue: "story.heldSwitch", commit_as_new_reply: "story.heldNew", discard: "story.discard" } as const;
	const waiting = $derived(laterOf(story).filter(l => l.channel === thread.channel).toSorted((a, b) => a.at - b.at));
	const tiles = $derived<Tile[]>([
		{ label: t("phone.photoTile"), icon: "image", tone: "green", disabled: pictures.length >= MOST, run: then(async () => attach(await pick("image/*", true))) },
		{ label: t("phone.stickers"), icon: "smile", tone: "pink", run: () => (tray = "stickers") },
		{ label: t("money.title"), icon: "won", tone: "yellow", run: then(() => (paying = true)) },
		{ label: t("later.tile"), icon: "clock", tone: "sky", run: then(() => (planning = true)) },
		{ label: t("phone.draft"), icon: "edit", tone: "purple", disabled: !ready, run: then(() => room.act("ghostwrite", draft.trim())) },
		{ label: t("phone.more"), icon: "chat", tone: "blue", disabled: !ready || !room.events.length, run: then(() => room.send("", null)) },
		{ label: t("phone.quiet"), icon: "hidden", tone: "gray", on: as === "me", run: then(() => (as = as === "me" ? null : "me")) },
		{ label: t("phone.as"), icon: "person", tone: "orange", on: !!as && as !== "me", run: then(impersonate) },
		{ label: t("quick.bar"), icon: "bolt", tone: "yellow", run: () => (tray = "quick") },
		{ label: t(daily ? "phone.meetNew" : "phone.meet"), icon: "characters", tone: "red", disabled: !room.events.length || room.writing, run: then(() => (meeting = true)) },
	]);

	const look = $derived(roomLook(story, thread.channel));
	const picture = $derived(look.image ?? (look.ground ? null : app.phoneLook(story.personaId).room));
	let inviting = $state(false);
	let walling = $state(false);
	/** Messages marked for a picture, while they are being marked. */
	let picked = $state.raw<SvelteSet<string> | null>(null);
	const newTime = (i: number) => i === 0 || Number(room.events[i].atMs) - Number(room.events[i - 1].atMs) >= GAP;
	/** Whether a time stands over something marked. */
	const marksUnder = (i: number) => {
		const next = room.events.findIndex((_, at) => at > i && newTime(at));
		return room.events.slice(i, next < 0 ? undefined : next).some(e => picked?.has(e.seq));
	};
	let anonymous = $state(false);
	let shooting = $state(false);
	async function mute() {
		const { id, storyId, channel, surfaceKind, title, participantIds, muted } = thread;
		try {
			await app.commands.surfaceUpsertThreadV1({ id, storyId, channel, surfaceKind, title, participantIds, muted: !muted, ...app.fence() });
			onchanged();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
	/** Takes the messages out of the story too. What people remember stays. */
	async function clear() {
		if ((await ask({ kind: "confirm", title: t("room.clearTitle"), body: t("room.clearBody"), yes: t("stories.deleteConfirm"), no: t("common.cancel") })) === null) return;
		if (room.writing) await room.stop();
		if (await app.clearRooms(story.id, [thread.channel])) onback ? onback() : (onopen(null), onchanged());
	}
	const roomItems = $derived<MenuItem[]>([
		{ label: t("room.members"), icon: "userPlus", run: () => (inviting = true) },
		{ label: t("room.peek"), icon: "eye", disabled: !ready || !!draft.trim() || runner.running, run: () => void runner.run("/impersonate | /send || /setinput || /trigger") },
		{ label: t("phone.again"), icon: "refresh", disabled: !ready || !room.lastReply, run: () => void room.act("regenerate") },
		{ label: t("room.wall"), icon: "theme", separated: true, run: () => (walling = true) },
		{ label: t("capture.title"), icon: "scissors", disabled: !room.events.length || room.writing, run: () => ((tray = null), (picked = new SvelteSet())) },
		{ label: t(look.pinned ? "room.unpin" : "room.pin"), icon: "pin", run: () => void app.patchStoryMeta(story.id, withRoom(story, thread.channel, { pinned: look.pinned ? undefined : true })) },
		{ label: t("room.life"), icon: "clock", run: onlife },
		{ label: t("room.clear"), icon: "trash", danger: true, separated: true, run: clear },
	]);

	let editing = $state.raw<StoryEvent | null>(null);
	/** What was thought for one message, being read. */
	let thinking = $state<string | null>(null);
	let edited = $state("");
	const translated = new SvelteMap<string, string>();
	const media = $derived(app.settings?.media);
	async function translate(event: StoryEvent) {
		const key = `${event.seq}:${event.rev}`;
		if (translated.delete(key)) return;
		try {
			const [text] = await app.commands.translateV1({ texts: [stripTags(event.body)], language: null, refresh: false, storyId: story.id, ...app.fence() });
			translated.set(key, text);
		} catch (error) {
			showError(t("error.translate"), error);
		}
	}
	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			showInfo(t("entry.copied"));
		} catch (error) {
			showError(t("error.copy"), error);
		}
	}
	function menuOf(event: StoryEvent): MenuItem[] {
		const key = `${event.seq}:${event.rev}`;
		const playback = `${story.id}:${key}`;
		const speaking = app.speech.speaking === playback;
		const thought = thoughtOf(event);
		return [
			{ label: t("entry.copy"), icon: "copy", run: () => copy(stripTags(event.body)) },
			{ label: t("entry.edit"), icon: "edit", disabled: room.writing, run: () => ((edited = event.body), (editing = event)) },
			...(room.lastReply?.seq === event.seq ? [{ label: t("phone.again"), icon: "refresh" as const, disabled: !ready, run: () => void room.act("regenerate") }] : []),
			...(thought ? [{ label: t("thoughts.title"), icon: "book" as const, run: () => (thinking = thought.text) }] : []),
			...(media?.translation.enabled ? [{ label: t(translated.has(key) ? "entry.original" : "entry.translate"), icon: "translate" as const, run: () => translate(event) }] : []),
			...(media?.speech.enabled ? [{ label: t(speaking ? "entry.quiet" : "entry.speak"), icon: "speaker" as const, run: () => (speaking ? app.speech.stop() : void app.speech.say(playback, translated.get(key) ?? stripTags(event.body), event.actorId, { storyId: story.id, channel: thread.channel })) }] : []),
			{ label: t("entry.delete"), icon: "trash", danger: true, separated: true, disabled: room.writing, run: async () => (await room.remove([event.seq]), app.touch()) },
		];
	}
</script>

<header>
	{#if onback}<IconButton icon="back" label={t("phone.back")} onclick={onback} />{/if}
	{#if people.length === 1}<button type="button" class="who" title={t("profile.open")} onclick={() => onprofile(people[0].id)}><Face person={people[0]} size="var(--size-avatar-header)" shape="circle" /><b>{thread.title}</b></button>
	{:else}{#if people[0]}<Face person={people[0]} size="1.75rem" />{/if}<b>{thread.title}</b>{/if}
	<span class="end">
		<IconButton icon="search" label={t("search.title")} onclick={() => app.search(story.id)} />
		<IconButton icon={thread.muted ? "bellOff" : "bell"} label={t(thread.muted ? "room.unmute" : "room.mute")} onclick={mute} />
		{#if oncall}<IconButton icon="call" label={t("call.start")} disabled={!ready} onclick={oncall} />{/if}
		<Menu icon="menu" label={t("room.menu")} items={roomItems} />
	</span>
</header>
{#snippet message(event: StoryEvent, mine: boolean)}
	{#if people.length > 1 && !mine}<small class="name">{anonymous && picked ? "" : event.actorName}</small>{/if}
	{#each attachmentsOf(event) as sha, a (a)}<div class="photo"><Picture sha256={sha} storyId={story.id} channel={thread.channel} /></div>{/each}
	<div class="bubble" data-part="bubble" data-own={mine || undefined} style:--character="var(--color-{hueOf(event.actorId ?? "")}-text)">
		{#if translated.has(`${event.seq}:${event.rev}`)}<Markdown text={translated.get(`${event.seq}:${event.rev}`)!} />
		{:else if room.nodesOf(event)}<Rendered nodes={room.nodesOf(event)!} actorId={event.actorId} money={{ outcome: outcome(event), reply: mine || picked ? undefined : answer }} />
		{:else}<Markdown text={stripTags(event.body)} />{/if}
	</div>
{/snippet}
<div class="messages" data-part="room" data-walled={picture ? "" : undefined} class:shooting class:walled={!!picture} bind:this={list} {onscroll} style:background-color={look.ground && !look.image ? `var(--color-${look.ground}-soft)` : null} {@attach paper}>
	{#if room.hasMore && !picked}<Button disabled={paging} onclick={earlier}>{t("phone.earlier")}</Button>{/if}
	{#each room.events as event, i (event.seq)}
		{@const mine = room.mine(event)}
		{@const at = Number(event.atMs)}
		{#if newTime(i)}<time class:away={picked && !marksUnder(i)}>{when(at, language())}</time>{/if}
		{#if picked}
			{@const marks = picked}
			<label class="pick" class:mine class:away={!marks.has(event.seq)}>
				<input type="checkbox" aria-label={t("capture.mark")} checked={marks.has(event.seq)} onchange={e => (e.currentTarget.checked ? marks.add(event.seq) : marks.delete(event.seq))} />
				<div class="message" class:mine inert>{@render message(event, mine)}</div>
			</label>
		{:else}
			{@const menu = menus.get(event.seq)}
			<!-- svelte-ignore a11y_no_static_element_interactions -->
			<div class="message" class:mine oncontextmenu={e => menu?.onContext(e)}>
				{@render message(event, mine)}
				<span class="more"><Menu bind:this={() => menus.get(event.seq), one => void (one ? menus.set(event.seq, one) : menus.delete(event.seq))} icon="more" label={t("entry.menu", { name: event.actorName ?? "" })} items={menuOf(event)} /></span>
			</div>
		{/if}
	{:else}
		{#if room.loaded && room.live === null}<p class="note">{t("phone.nothing")}</p>{/if}
	{/each}
	{#if room.live !== null}
		<div class="message" role="group" aria-label={t("story.writing")} aria-busy="true"><div class="bubble" data-part="bubble">{#if room.live}<Markdown text={room.live} />{:else}<span class="typing" role="status" aria-label={t("story.writing")}><i></i><i></i><i></i></span>{/if}</div></div>
	{:else if room.stopped}
		<div class="problem" role="alert">
			<p>{room.stopped.status === "failed" ? `${t("story.failed")} ${explain(room.stopped.error)}` : t("story.stopped")}</p>
			<div>
				{#if room.stopped.text && room.stopped.keep}<Button onclick={() => room.keep()}>{t("story.keep")}</Button>{/if}
				<Button onclick={() => room.again()}>{t("story.again")}</Button>
				<Button onclick={() => room.dismiss()}>{t("common.close")}</Button>
			</div>
		</div>
	{/if}
	{#each room.drafts as held (held.id)}
		<div class="problem">
			<Markdown text={stripTags(held.content)} />
			<p>{t("story.heldBody")}</p>
			<div>{#each room.heldActions(held) as action (action)}<Button onclick={() => room.resolve(held, action)}>{t(heldLabel[action])}</Button>{/each}</div>
		</div>
	{/each}
	{#each room.pending as waiting (waiting.requestId)}
		<div class="problem">
			<p>{t("compose.recovered")}</p>
			<Markdown text={waiting.text} />
			<div><Button onclick={() => room.takeDraft(waiting, true)}>{t("compose.recoveredUse")}</Button><Button onclick={() => room.takeDraft(waiting, false)}>{t("story.discard")}</Button></div>
		</div>
	{/each}
	{#if !picked}
		{#each waiting as one (one.id)}
			<div class="message mine later" role="group" aria-label={t("later.waiting")}>
				<div class="bubble" data-part="bubble" data-own><Markdown text={one.body} /></div>
				<span><Icon name="clock" small /><small>{one.failed ? t("later.failed") : when(one.at, language())}</small><Button disabled={room.writing || app.later.sending(one) || !ownedHere(one, app.deviceId)} onclick={() => app.later.send(one)}>{t("later.now")}</Button><IconButton icon="close" label={t("later.cancel")} onclick={() => app.later.remove(one)} /></span>
			</div>
		{/each}
	{/if}
</div>
{#if picked && list}<RoomCapture {list} count={picked.size} bind:anonymous bind:shooting onclose={() => (picked = null)} />
{:else}
{#if as}<div class="mode">{as === "me" ? t("phone.quietOn") : t("phone.asOn", { name: app.person(as)?.name ?? "" })}<IconButton icon="close" label={t("phone.modeOff")} onclick={() => (as = null)} /></div>{/if}
{#if pictures.length}
	<ul>
		{#each pictures as sha, i (sha)}<li><button type="button" aria-label={t("compose.removePicture")} onclick={() => app.unsent.attach(key, pictures.filter((_, at) => at !== i))}><Picture sha256={sha} storyId={story.id} channel={thread.channel} /><Icon name="close" small /></button></li>{/each}
	</ul>
{/if}
<form class="write" onsubmit={send} {@attach drop("image/*", attach, { over: "[role=tabpanel]" })}>
	{#if suggesting.options.length}<div class="commands"><SlashMenu options={suggesting.options} at={suggesting.at} onpick={name => setDraft(`/${name} `)} /></div>{/if}
	<span class="plus" class:turned={tray !== null}><IconButton icon="plus" label={t("story.add")} aria-expanded={tray !== null} onclick={() => ((document.activeElement as HTMLElement | null)?.blur(), (tray = tray ? null : "plus"))} /></span>
	<textarea rows="1" aria-label={t("phone.message")} placeholder={t("phone.message")} bind:value={() => draft, setDraft} onfocus={() => (tray = null)} onkeydown={e => !suggesting.onkeydown(e) && e.key === "Enter" && !e.shiftKey && !e.isComposing && void send(e)}></textarea>
	{#if runner.running}<IconButton icon="stop" label={t("slash.stop")} onclick={runner.stop} />
	{:else if room.writing}<IconButton icon="stop" label={t("story.stop")} onclick={() => room.stop()} />
	{:else}<IconButton icon="send" label={t("phone.send")} type="submit" disabled={(!draft.trim() && !pictures.length) || (!as && !app.generation(story.id))} />{/if}
</form>
{#if !app.generation(story.id)}<p class="note">{t("story.noProvider")}</p>{/if}
{#if tray === "plus"}<PhoneTray {tiles} />
{:else if tray === "stickers"}
	<div class="stickers" role="group" aria-label={t("phone.stickers")}>
		{#each packs as pack (pack.id)}
			{#each stickersOf(pack) as sticker (sticker.label)}
				<button type="button" aria-label={sticker.label} title={sticker.description || sticker.label} onclick={() => stick(pack.name, sticker.label)}><Picture sha256={sticker.blobSha256} /></button>
			{/each}
		{:else}
			<p class="note empty">{t("phone.noStickers")} <Button onclick={() => app.router.go({ page: "library" })}>{t("nav.library")}</Button></p>
		{/each}
	</div>
{:else if tray === "quick"}
	{#if buttons.length}<QuickReplyBar {buttons} disabled={room.writing || runner.running} onpress={button => ((tray = null), press(button))} />
	{:else}<p class="note empty">{t("phone.noQuick")} <Button onclick={() => app.router.go({ page: "library" })}>{t("nav.library")}</Button></p>{/if}
{/if}
{/if}

{#if planning}<LaterDialog {story} channel={thread.channel} to={others} text={draft} literal={app.unsent.draft(key).literalDraft} attachments={pictures} onsaved={() => app.unsent.restore(key, EMPTY)} onclose={() => (planning = false)} />{/if}
{#if inviting}<GroupDialog {story} from={thread} onmade={made => (onchanged(), made.id !== thread.id && onopen(made))} onclose={() => (inviting = false)} />{/if}
{#if walling}<RoomLookDialog {story} channel={thread.channel} people={others} onclose={() => (walling = false)} />{/if}
{#if thinking !== null}
	<Dialog title={t("thoughts.title")} onclose={() => (thinking = null)}><p class="thought">{thinking}</p></Dialog>
{/if}
{#if editing}
	{@const event = editing}
	<Dialog title={t("room.edit")} onclose={() => (editing = null)}>
		<form class="meet" onsubmit={async e => (e.preventDefault(), (editing = null), edited.trim() && (await room.edit(event, edited.trim())), app.touch())}>
			<textarea class="edit" rows="4" aria-label={t("phone.message")} bind:value={edited}></textarea>
			<Button look="primary" type="submit" disabled={!edited.trim()}>{t("common.save")}</Button>
		</form>
	</Dialog>
{/if}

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
	.thought {
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		user-select: text;
	}
	.who {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
		padding: 0;
		border: 0;
		background: transparent;
	}
	.end {
		display: flex;
		margin-left: auto;
	}
	.mode {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: space-between;
		padding-left: var(--space-12);
		border-radius: var(--radius-control);
		background: var(--color-accent-soft);
		font: var(--text-caption);
	}
	.photo {
		margin-bottom: var(--space-4);
	}
	.photo :global(img) {
		max-width: 100%;
		max-height: 14rem;
		border-radius: var(--radius-control);
	}
	ul {
		display: flex;
		flex-shrink: 0;
		gap: var(--space-8);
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
		border-radius: var(--radius-control);
	}
	li :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	li :global(.icon) {
		position: absolute;
		top: var(--space-2);
		right: var(--space-2);
		border-radius: 50%;
		background: var(--color-main);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	label input {
		padding: var(--space-8) var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
	}
	.stickers {
		display: grid;
		flex-shrink: 0;
		grid-template-columns: repeat(auto-fill, minmax(3.5rem, 1fr));
		gap: var(--space-4);
		max-height: 10rem;
		overflow-y: auto;
	}
	.stickers button {
		padding: var(--space-4);
		border: 0;
		border-radius: var(--radius-small);
		background: transparent;
	}
	.stickers button:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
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
		gap: var(--space-8);
		font: var(--text-body);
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
		gap: var(--space-8);
		min-height: 0;
		padding: var(--space-8);
		overflow-y: auto;
		overflow-anchor: none;
		border-radius: var(--radius-control);
		--text-story: var(--text-body);
	}
	time,
	small,
	.note {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	time {
		align-self: center;
	}
	.note {
		margin: auto;
	}
	.message {
		position: relative;
		align-self: flex-start;
		max-width: 80%;
	}
	.more {
		position: absolute;
		right: -2rem;
		bottom: 0;
		opacity: var(--opacity-off);
	}
	.mine > .more {
		right: auto;
		left: -2rem;
	}
	.more:hover,
	.more:focus-within {
		opacity: 1;
	}
	.more :global(button) {
		width: 1.75rem;
		min-width: 0;
		height: var(--height-pill);
		min-height: 0;
	}
	.pick {
		flex-direction: row;
		align-items: center;
		gap: var(--space-12);
	}
	.pick.mine {
		align-self: stretch;
		justify-content: space-between;
	}
	.pick input {
		flex-shrink: 0;
		padding: 0;
	}
	.later .bubble {
		opacity: var(--opacity-off);
	}
	.later > span {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: var(--space-4);
	}
	.walled {
		background-position: center;
		background-size: cover;
	}
	.walled time,
	.walled .name {
		align-self: center;
		padding: 0 var(--space-6);
		border-radius: var(--radius-small);
		background: var(--color-main);
	}
	.shooting {
		flex: none;
		width: 24rem;
		height: auto;
		overflow: visible;
	}
	/* The picture is drawn with the fonts of the system, so the lines have to break for them too. */
	.shooting,
	.shooting :global(*) {
		font-family: sans-serif !important;
	}
	.shooting .pick.mine {
		justify-content: flex-end;
	}
	.shooting .away,
	.shooting .pick input {
		display: none;
	}
	.plus {
		transition: rotate var(--motion-hover) var(--ease-in-out);
	}
	.turned {
		rotate: 45deg;
	}
	.empty {
		grid-column: 1 / -1;
		padding: var(--space-12);
		text-align: center;
	}
	.meet .edit {
		max-height: 50vh;
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background: var(--color-input);
		resize: vertical;
	}
	.mine {
		align-self: flex-end;
	}
	.bubble {
		padding: var(--space-8) var(--space-12);
		border-radius: var(--bubble) var(--bubble) var(--bubble) var(--radius-small);
		background-color: var(--color-bubble, var(--color-sunken));
		overflow-wrap: anywhere;
	}
	.mine .bubble {
		--color-text-soft: currentColor;
		border-radius: var(--bubble) var(--bubble) var(--radius-small) var(--bubble);
		background-color: var(--own, var(--color-accent));
		color: var(--own-ink, var(--color-on-accent));
	}
	.typing {
		display: inline-flex;
		gap: var(--space-4);
		padding: var(--space-6) 0;
	}
	.typing i {
		width: 0.3125rem;
		height: 0.3125rem;
		border-radius: 50%;
		background: var(--color-text-soft);
		animation: blink var(--motion-writing) var(--ease-in-out) infinite;
	}
	.typing i:nth-child(2) {
		animation-delay: calc(var(--motion-writing) / 6);
	}
	.typing i:nth-child(3) {
		animation-delay: calc(var(--motion-writing) / 3);
	}
	@keyframes blink {
		50% {
			opacity: var(--opacity-away);
		}
	}
	.problem {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12);
		border-radius: var(--radius-control);
		background-image: linear-gradient(var(--color-hover) 0 0);
		font: var(--text-caption);
	}
	.problem > div:last-child {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
	}
	.write {
		position: relative;
	}
	.commands {
		position: absolute;
		z-index: var(--layer-content);
		inset: auto 0 calc(100% + var(--space-8));
	}
	form {
		padding: var(--space-4) var(--space-4) var(--space-4) var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-input);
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
</style>
