<script lang="ts">
	import { type Snippet, untrack } from "svelte";
	import type { PersonRecordV1_Serialize as Person, StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { opened } from "$/ui/overlays";
	import Picture from "$/ui/Picture.svelte";
	import { dressed } from "../appearance.svelte";
	import { assetsOf, isDaily, isFromDaily, isNote, othersIn, phoneProfileOf, roomLook, softOf } from "../people";
	import { byName } from "../listing.svelte";
	import { useApp } from "../state.svelte";
	import { plain } from "./moments";
	import GroupDialog from "./GroupDialog.svelte";
	import PhoneCall from "./PhoneCall.svelte";
	import PhoneFeed from "./PhoneFeed.svelte";
	import PhoneLife from "./PhoneLife.svelte";
	import PhoneProfile from "./PhoneProfile.svelte";
	import PhoneRoom from "./PhoneRoom.svelte";
	import PhoneSettings from "./PhoneSettings.svelte";
	import ContactsDialog from "./ContactsDialog.svelte";
	import Memories from "./Memories.svelte";
	import Pictures from "./Pictures.svelte";

	/** This story's phone, with the persona's messages. `bare` fills its place, like a phone in the hand. `chooser` stands on the home screen. */
	let { story, bare = false, chooser }: { story: Story; bare?: boolean; chooser?: Snippet } = $props();
	const app = useApp();
	const { commands } = app;
	/** The phone outside of stories, where every character can be reached. */
	const daily = $derived(isDaily(story));
	const icons = { memory: "memory", messages: "chat", contacts: "characters", feed: "heart", pictures: "image", life: "clock", settings: "settings" } as const;
	type AppName = keyof typeof icons;
	const grid = $derived<AppName[]>(["messages", "contacts", "feed", "pictures", "life", ...(daily ? (["memory"] as const) : []), "settings"]);
	const persona = $derived(app.person(story.personaId));
	let threads = $state.raw<Thread[]>([]);
	let calls = $state.raw<string[]>([]);
	const open = $derived(app.room?.story === story.id ? threads.find(x => x.channel === app.room!.channel) : undefined);
	let calling = $state(false);
	const enter = (thread: Thread | null) => app.setRoom(story.id, thread?.channel ?? null);
	let page = $state<AppName | "home">("home");
	/** Whose profile lies over everything. */
	let viewing = $state<string | null>(null);
	const viewed = $derived(app.person(viewing));
	/** Whose talks the settings show. */
	let owner = $state<string | null>(null);
	let adding = $state(false);
	// The feed has no room of its own, but can be asked for like one.
	$effect(() => {
		if (app.room?.story !== story.id || app.room.channel !== "feed") return;
		untrack(() => {
			enter(null);
			calling = false;
			page = "feed";
		});
	});
	function back() {
		if (viewing) return void (viewing = null);
		if (calling) return void (calling = false);
		if (!open && page === "settings" && owner) return void (owner = null);
		if (!open) return void (page = "home");
		leave();
	}
	function leave() {
		enter(null);
		page = "messages";
		void load();
	}
	// Android's back button goes through the phone first, unless something lies over it.
	$effect(() => {
		if ((open || page !== "home" || calling || viewing) && app.router.drawer !== "left") return opened(back);
	});
	/** A story that follows the real time was read at some moment, and time went on. */
	let now = $state(Date.now());
	$effect(() => {
		const timer = setInterval(() => (now = Date.now()), 10_000);
		return () => clearInterval(timer);
	});
	const clock = $derived(new Date(daily ? now : Number(story.clock.effectiveClockAtMs)));
	const hour = $derived(clock.toLocaleTimeString(language(), { hour: "numeric", minute: "2-digit", hour12: false }));
	const look = $derived(app.phoneLook(story.personaId));
	const wallpaper = $derived(look.wall ?? (persona && assetsOf(persona).background));
	const worn = $derived((void app.settings, look.mode ? dressed(document.documentElement.dataset.theme!.replace(/-dark$/, ""), look.mode) : undefined));
	let gathering = $state(false);

	const stamp = $derived(`${app.changes}:${story.updatedAtMs}:${story.personaId}:${app.personaEpoch}`);
	/** What the rooms were read for. Another persona sees none of them until they are read again. */
	let shown = untrack(() => app.personaEpoch);
	$effect(() => {
		void stamp;
		untrack(() => {
			if (shown !== app.personaEpoch) {
				shown = app.personaEpoch;
				threads = [];
				calls = [];
			}
			void load();
		});
	});
	async function load() {
		if (!story.personaId) return;
		const epoch = app.personaEpoch;
		try {
			const all = await commands.surfaceListThreadsV1(story.id, story.personaId);
			// An answer for the persona before may come after the one for now.
			if (epoch !== app.personaEpoch) return;
			calls = all.filter(x => x.surfaceKind === "call").map(x => x.channel);
			threads = all.filter(x => x.surfaceKind === "dm" || x.surfaceKind === "group");
		} catch (error) {
			if (epoch === app.personaEpoch) showError(t("error.load"), error);
		}
	}
	const contacts = $derived.by(() => {
		const others = (thread: Thread) => thread.participantIds.filter(id => id !== story.personaId);
		const cast = app.contactsOf(story.id);
		// Messages stay when the other one is no longer in the cast.
		// A story that began on the own phone brought the talks with everyone else along.
		const here = isFromDaily(story) ? threads.filter(x => others(x).every(id => cast.includes(id))) : threads;
		const wrote = here.filter(x => x.surfaceKind === "dm").flatMap(others);
		const direct = [...new Set([...cast, ...wrote])].flatMap(id => app.person(id) ?? []).map(person => ({ person: person as Person | undefined, name: person.name, thread: threads.find(x => x.surfaceKind === "dm" && others(x).includes(person.id)) }));
		const groups = here.filter(x => x.surfaceKind === "group").map(thread => ({ person: app.person(others(thread)[0]), name: thread.title, thread }));
		const at = (c: { thread: Thread | undefined }) => BigInt(c.thread?.lastMessage?.seq ?? 0);
		const pinned = (c: { thread: Thread | undefined }) => Number(!!c.thread && roomLook(story, c.thread.channel).pinned === true);
		return [...direct, ...groups].sort((a, b) => pinned(b) - pinned(a) || Number(at(b) - at(a)));
	});
	const chats = $derived(contacts.filter(c => c.thread && (c.thread.surfaceKind === "group" || c.thread.lastMessage)));
	const book = $derived.by(() => {
		const known = app.contactsOf(story.id).flatMap(id => app.person(id) ?? []);
		return daily ? known.toSorted((a, b) => byName(a.name, b.name)) : known;
	});
	const unread = $derived(contacts.flatMap(c => c.thread ?? []).reduce((sum, thread) => sum + thread.unreadCount, 0));
	async function write(person: Person) {
		viewing = null;
		const known = threads.find(x => x.surfaceKind === "dm" && x.participantIds.includes(person.id));
		if (known) return enter(known);
		if (!story.personaId) return;
		const epoch = app.personaEpoch;
		try {
			const made = await commands.surfaceUpsertThreadV1({ storyId: story.id, channel: "dm:new", surfaceKind: "dm", title: person.name, participantIds: [story.personaId, person.id], muted: false, ...app.fence() });
			if (epoch !== app.personaEpoch) return;
			threads = [made, ...threads.filter(x => x.id !== made.id)];
			enter(made);
		} catch (error) {
			showError(t("error.create"), error);
		}
	}
</script>

{#if !persona}
	<EmptyState title={t("phone.noPersona")} body={t("phone.noPersonaHelp")} />
{:else}
	<div class="device" class:bare class:wall={!open && !viewed && page === "home"} class:plain={look.icons === "plain"} data-theme={worn} data-region="main" data-bubble={look.fill} data-tail={look.tail ? "on" : undefined} style:--own={look.color && softOf(look.color)} style:--own-ink={look.color && "var(--color-text)"} style:--bubble="var(--radius-{look.bubbles === "round" ? "bubble" : "control"})">
		{#if !open && !viewed && page === "home" && wallpaper}<div class="picture"><Picture sha256={wallpaper} /></div>{/if}
		<div class="status"><time>{hour}</time><span><Icon name="signal" small /><Icon name="battery" small /></span></div>
		{#if viewed}
			<PhoneProfile {story} person={viewed} onback={back} onmessage={viewed.id === story.personaId ? null : () => write(viewed)} />
		{:else if open}
			<div class="room">{#key `${open.id}:${othersIn(story, open)}`}{#if calling && open.surfaceKind === "dm"}<PhoneCall {story} thread={open} onend={() => ((calling = false), void load())} />{:else}<PhoneRoom {story} thread={open} onback={leave} onchanged={load} onlife={() => (enter(null), (page = "life"))} onopen={enter} onprofile={id => (viewing = id)} oncall={open.surfaceKind === "dm" ? () => (calling = true) : null} />{/if}{/key}</div>
		{:else if page === "home"}
			<div class="home">
				<div class="clock"><b>{hour}</b><span>{clock.toLocaleDateString(language(), { month: "long", day: "numeric", weekday: "long" })}</span><small>{t("phone.owner", { name: persona.name })}</small></div>
				{@render chooser?.()}
				<nav class="grid" aria-label={t("phone.apps")}>{#each grid as one (one)}{@render launcher(one)}{/each}</nav>
			</div>
		{:else}
			<header>
				<IconButton icon="back" label={t("nav.back")} onclick={back} />
				<h2>{page === "settings" && owner ? app.person(owner)?.name : t(`phone.${page}`)}</h2>
				{#if page === "contacts" && daily}<IconButton icon="plus" label={t("contacts.add")} onclick={() => (adding = true)} />{/if}
				{#if page === "messages" && contacts.length > 1}<IconButton icon="plus" label={t("phone.newGroup")} onclick={() => (gathering = true)} />{/if}
			</header>
			<div class="screen">
				{#if page === "feed"}
					<PhoneFeed {story} />
				{:else if page === "life"}
					<PhoneLife {story} />
				{:else if page === "memory"}
					<div class="pictures"><Memories {story} rooms={[...threads.map(x => x.channel), ...calls]} /></div>
				{:else if page === "pictures"}
					<div class="pictures"><Pictures {story} /></div>
				{:else if page === "settings"}
					<PhoneSettings {story} bind:owner />
				{:else if page === "contacts"}
					<ul aria-label={t("phone.contacts")}>
						{#each [persona, ...book] as person (person.id)}
							{@const { status } = phoneProfileOf(story, person)}
							<li><button type="button" onclick={() => (viewing = person.id)}><Face {person} size="2.5rem" /><span class="text"><b>{person.name}</b>{#if status}<small>{status}</small>{/if}</span>{#if person.id === persona.id}<small class="me">{t("contacts.me")}</small>{/if}</button></li>
						{/each}
						{#if !book.length}<li class="none">{#if daily}<p>{t("contacts.none")}</p><Button onclick={() => (adding = true)}>{t("contacts.add")}</Button>{:else}{t("cast.nobody")}{/if}</li>{/if}
					</ul>
				{:else}
					<ul aria-label={t("phone.messages")}>
						{#each chats as contact (contact.thread?.id)}
							{@const words = contact.thread?.lastMessage}
							{@const count = contact.thread?.unreadCount ?? 0}
							<li>
								<button type="button" onclick={() => contact.thread && enter(contact.thread)}>
									{#if contact.person}<Face person={contact.person} size="2.5rem" />{/if}
									<span class="text"><b>{contact.name}{#if contact.thread && roomLook(story, contact.thread.channel).pinned}<Icon name="pin" small />{/if}{#if contact.thread?.muted}<Icon name="bellOff" small />{/if}</b><small>{words ? plain(words.body) : t("phone.nothing")}</small></span>
									{#if count}<span class="unread" aria-label={t("phone.unread", { count: String(count) })}>{count}</span>{/if}
								</button>
							</li>
						{:else}
							<li class="none"><p>{t("phone.none")}</p><p>{t("phone.start")}</p><Button onclick={() => (page = "contacts")}>{t("phone.contacts")}</Button></li>
						{/each}
					</ul>
				{/if}
			</div>
		{/if}
		{#if open || viewed || page !== "home"}<button type="button" class="pill" aria-label={t("phone.home")} title={t("phone.home")} onclick={() => ((calling = false), (viewing = owner = null), enter(null), (page = "home"), void load())}><i></i></button>{/if}
	</div>
{/if}
{#snippet launcher(one: AppName)}
	{@const count = one === "messages" ? unread : 0}
	<button type="button" class="app {one}" aria-label={count ? t("phone.unreadAll", { name: t(`phone.${one}`), count: String(count) }) : undefined} onclick={() => (page = one)}><span class="icon"><Icon name={icons[one]} />{#if count}<i>{count}</i>{/if}</span>{t(`phone.${one}`)}</button>
{/snippet}

{#if adding}<ContactsDialog {story} onclose={() => (adding = false)} />{/if}
{#if gathering}<GroupDialog {story} onmade={thread => ((threads = [thread, ...threads]), enter(thread))} onclose={() => (gathering = false)} />{/if}

<style>
	.device {
		position: relative;
		display: flex;
		flex-direction: column;
		height: calc(100% - var(--space-12));
		margin: 0 var(--space-12) var(--space-12);
		overflow: hidden;
		border-radius: var(--radius-dialog);
		background-color: var(--color-main);
		color: var(--color-text);
	}
	.bare {
		height: 100%;
		margin: 0;
		border-radius: 0;
	}
	.wall {
		background: linear-gradient(160deg, var(--color-sky-soft), var(--color-purple-soft) 55%, var(--color-pink-soft));
	}
	.picture,
	.picture::after {
		position: absolute;
		inset: 0;
	}
	/* Words stay readable on any picture. */
	.picture::after {
		background: color-mix(in srgb, var(--color-main) 50%, transparent);
		content: "";
	}
	.picture :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.status {
		position: relative;
		display: flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: space-between;
		padding: var(--space-8) var(--space-20) var(--space-4);
		font: var(--text-caption-strong);
	}
	.status span {
		display: flex;
		gap: var(--space-4);
	}
	.home {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-20);
		min-height: 0;
		padding: var(--space-24) var(--space-20) var(--space-20);
		overflow-y: auto;
	}
	.clock {
		display: flex;
		flex-direction: column;
		align-items: center;
		font: var(--text-body);
	}
	.clock b {
		font: var(--text-clock);
		font-size: var(--size-app);
		font-variant-numeric: tabular-nums;
	}
	.clock small {
		margin-top: var(--space-4);
		font: var(--text-caption);
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
		gap: var(--space-16) var(--space-8);
	}
	.app {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-6);
		padding: 0;
		border: 0;
		background: none;
		font: var(--text-caption-medium);
	}
	.icon {
		position: relative;
		display: grid;
		place-items: center;
		width: var(--height-item);
		height: var(--height-item);
		border-radius: var(--radius-app);
		background-color: var(--color-popover);
		color: var(--ink);
	}
	.icon > :global(.icon) {
		--box: var(--size-icon-large);
		--glyph: calc(var(--size-icon-glyph) * 1.5);
	}
	.app:hover .icon {
		translate: 0 calc(-1 * var(--space-2));
	}
	.messages {
		--ink: var(--color-green-text);
	}
	.contacts {
		--ink: var(--color-blue-text);
	}
	.feed {
		--ink: var(--color-pink-text);
	}
	.app.pictures {
		--ink: var(--color-purple-text);
	}
	.app.memory {
		--ink: var(--color-sky-text);
	}
	.life {
		--ink: var(--color-orange-text);
	}
	.app.settings {
		--ink: var(--color-text-soft);
	}
	.plain .icon {
		background: color-mix(in srgb, var(--color-main) 70%, transparent);
		color: var(--color-text);
	}
	.icon i,
	.unread {
		display: grid;
		place-items: center;
		min-width: 1.25rem;
		height: 1.25rem;
		padding: 0 var(--space-6);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		color: var(--color-on-accent);
		font: var(--text-caption-strong);
		font-style: normal;
	}
	.icon i {
		position: absolute;
		top: -0.375rem;
		right: -0.375rem;
	}
	header {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-4);
		padding: var(--space-4) var(--space-12) var(--space-8);
	}
	h2 {
		flex: 1;
		font: var(--text-section);
	}
	.room,
	.screen {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-8);
		min-height: 0;
		padding: 0 var(--space-12);
	}
	.screen .pictures {
		flex: 1;
		min-height: 0;
		margin: 0 calc(-1 * var(--space-16));
		overflow-y: auto;
	}
	.pill {
		display: grid;
		flex-shrink: 0;
		place-items: center;
		height: var(--height-pill);
		padding: 0;
		border: 0;
		background: none;
	}
	.pill i {
		width: 7rem;
		height: var(--space-4);
		border-radius: var(--radius-round);
		background: var(--color-text);
	}
	ul {
		flex: 1;
		min-height: 0;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	li button {
		display: flex;
		align-items: center;
		gap: var(--space-12);
		width: 100%;
		min-height: 3.5rem;
		padding: var(--space-8);
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		text-align: left;
	}
	li button:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		font: var(--text-body);
	}
	.text b,
	.text small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.text small,
	.me,
	.none {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.none {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-8);
		padding: var(--space-32) 0;
		text-align: center;
	}
	.none :global(button) {
		width: auto;
		min-height: 0;
	}
</style>
