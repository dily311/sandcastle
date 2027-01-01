<script lang="ts">
	import { displayDate } from "$/ui/time";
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
	import { createToday } from "../today.svelte";
	import SearchField from "$/ui/SearchField.svelte";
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
	const icons = { memory: "memory", messages: "chat", contacts: "characters", feed: "card", pictures: "asset", life: "plan", settings: "settings" } as const;
	type AppName = keyof typeof icons;
	const grid = $derived<AppName[]>(["feed", "life", ...(daily ? (["memory"] as const) : []), "settings"]);
	const dock: AppName[] = ["messages", "contacts", "pictures"];
	/** Beside each other where there is room: the rooms, and the one that is open. */
	const beside = $derived(bare && !app.layout.narrow);
	const today = createToday(app, () => story);
	let query = $state("");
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
	let composingFeed = $state(false);
	let refreshingFeed = $state(false);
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
		composingFeed = false;
		if (!open) return void (page = "home");
		leave();
	}
	function goHome() {
		calling = false;
		composingFeed = false;
		viewing = owner = null;
		query = "";
		enter(null);
		page = "home";
		void load();
	}
	async function refreshFeed() {
		if (refreshingFeed) return;
		refreshingFeed = true;
		try {
			await app.refreshFeed(story.id);
		} finally {
			refreshingFeed = false;
		}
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
	const found = $derived(beside && query.trim() ? chats.filter(c => c.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())) : chats);
	const FEW = 2;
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
		{#if !bare}<div class="status"><time>{hour}</time><span><Icon name="signal" small /><Icon name="battery" small /></span></div>{/if}
		{#if viewed}
			<PhoneProfile {story} person={viewed} onback={back} onmessage={viewed.id === story.personaId ? null : () => write(viewed)} />
		{:else if open || (beside && page === "messages")}
			<div class="talks" class:beside>
			{#if beside}<section class="rooms">{@render rooms()}</section>{/if}
			{#if open}<div class="room">{#key `${open.id}:${othersIn(story, open)}`}{#if calling && open.surfaceKind === "dm"}<PhoneCall {story} thread={open} onend={() => ((calling = false), void load())} />{:else}<PhoneRoom {story} thread={open} onback={beside ? null : leave} onchanged={load} onlife={() => (enter(null), (page = "life"))} onopen={enter} onprofile={id => (viewing = id)} oncall={open.surfaceKind === "dm" ? () => (calling = true) : null} />{/if}{/key}</div>{:else}<EmptyState title={t("phone.pickRoom")} />{/if}
			</div>
		{:else if page === "home"}
			<div class="home" data-cover={bare ? "" : undefined}>
				{#if chooser}<div class="owner">{@render chooser()}</div>{/if}
				<div class="clock"><b>{hour}</b><span>{displayDate(clock, language(), { month: "long", day: "numeric", weekday: "long" })}</span><small class="sr-only">{t("phone.owner", { name: persona.name })}</small></div>
				<div class="widgets">
					{#if today.plans.length}
						<button type="button" class="widget" data-region="popover" onclick={() => (page = "life")}><b>{t("home.plans")}</b>{#each today.plans.slice(0, FEW) as plan (plan.id)}<span><time>{plan.time}</time><strong>{plan.what || t(`life.${plan.status}`)}</strong></span>{/each}</button>
					{/if}
					{#if today.texts.length}
						<button type="button" class="widget" data-region="popover" onclick={() => (page = "messages")}><b>{t("home.texts")}</b>{#each today.texts.slice(0, FEW) as text (text.channel)}<span>{#if text.person}<Face person={text.person} size="var(--size-avatar-medium)" shape="circle" />{/if}<strong>{text.name}</strong><i>{text.body}</i></span>{/each}</button>
					{/if}
				</div>
				<nav class="apps" aria-label={t("phone.apps")}>
					<div class="grid">{#each grid as one (one)}{@render launcher(one)}{/each}</div>
					<div class="grid dock">{#each dock as one (one)}{@render launcher(one)}{/each}</div>
				</nav>
			</div>
		{:else}
			<header>
				<IconButton icon="back" label={t("nav.back")} onclick={back} />
				<h2>{page === "settings" && owner ? app.person(owner)?.name : t(`phone.${page}`)}</h2>
				{#if page === "feed"}
					<IconButton icon="refresh" label={t(refreshingFeed ? "feed.refreshing" : "feed.refresh")} disabled={refreshingFeed} onclick={refreshFeed} />
					<IconButton icon="edit" label={t("feed.new")} onclick={() => (composingFeed = true)} />
				{/if}
				{#if page === "contacts" && daily}<IconButton icon="plus" label={t("contacts.add")} onclick={() => (adding = true)} />{/if}
				{#if page === "messages" && contacts.length > 1}<IconButton icon="plus" label={t("phone.newGroup")} onclick={() => (gathering = true)} />{/if}
			</header>
			<div class="screen">
				{#if page === "feed"}
					<PhoneFeed {story} bind:composing={composingFeed} refreshing={refreshingFeed} onrefresh={refreshFeed} />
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
							<li><button type="button" onclick={() => (viewing = person.id)}><Face {person} size="var(--size-avatar-item)" shape="circle" /><span class="text"><b>{person.name}</b>{#if status}<small>{status}</small>{/if}</span>{#if person.id === persona.id}<small class="me">{t("contacts.me")}</small>{/if}</button></li>
						{/each}
						{#if !book.length}<li class="none">{#if daily}<p>{t("contacts.none")}</p><Button onclick={() => (adding = true)}>{t("contacts.add")}</Button>{:else}{t("cast.nobody")}{/if}</li>{/if}
					</ul>
				{:else}
					{@render talks()}
				{/if}
			</div>
		{/if}
		{#if viewed || (page !== "home" || open) && !(beside && (open || page === "messages"))}<button type="button" class="pill" aria-label={t("phone.home")} title={t("phone.home")} onclick={goHome}><i></i></button>{/if}
	</div>
{/if}
{#snippet talks()}
	<ul aria-label={t("phone.messages")}>
		{#each found as contact (contact.thread?.id)}
			{@const words = contact.thread?.lastMessage}
			{@const count = contact.thread?.unreadCount ?? 0}
			<li>
				<button type="button" aria-current={open && contact.thread?.id === open.id ? "page" : undefined} onclick={() => contact.thread && enter(contact.thread)}>
					{#if contact.person}<Face person={contact.person} size="var(--size-avatar-item)" shape="circle" />{/if}
					<span class="text"><b>{contact.name}{#if contact.thread && roomLook(story, contact.thread.channel).pinned}<Icon name="pin" small />{/if}{#if contact.thread?.muted}<Icon name="bellOff" small />{/if}</b><small>{words ? plain(words.body) : t("phone.nothing")}</small></span>
					{#if count}<span class="unread" aria-label={t("phone.unread", { count: String(count) })}>{count}</span>{/if}
				</button>
			</li>
		{:else}
			<li class="none"><p>{t("phone.none")}</p><p>{t("phone.start")}</p><Button onclick={() => (page = "contacts")}>{t("phone.contacts")}</Button></li>
		{/each}
	</ul>
{/snippet}
{#snippet rooms()}
	<div class="find">
		<IconButton icon="back" label={t("phone.home")} onclick={goHome} />
		<SearchField label={t("phone.searchRooms", { count: String(chats.length) })} bind:value={query} />
		{#if contacts.length > 1}<IconButton icon="plus" label={t("phone.newGroup")} onclick={() => (gathering = true)} />{/if}
	</div>
	{@render talks()}
{/snippet}
{#snippet launcher(one: AppName)}
	{@const count = one === "messages" ? unread : 0}
	<button type="button" class="app {one}" aria-label={count ? t("phone.unreadAll", { name: t(`phone.${one}`), count: String(count) }) : t(`phone.${one}`)} onclick={() => (page = one)}><span class="icon" data-region="popover">{#if one === "life"}<small>{clock.toLocaleDateString(language(), { weekday: "short" })}</small><b>{clock.getDate()}</b>{:else}<Icon name={icons[one]} />{/if}{#if count}<i>{count}</i>{/if}</span>{t(`phone.${one}`)}</button>
{/snippet}

{#if adding}<ContactsDialog {story} onclose={() => (adding = false)} />{/if}
{#if gathering}<GroupDialog {story} onmade={thread => ((threads = [thread, ...threads]), enter(thread))} onclose={() => (gathering = false)} />{/if}

<style>
	.device {
		position: relative;
		display: flex;
		flex-direction: column;
		height: calc(100% - var(--space-20));
		margin: var(--space-8) var(--panel-end, var(--space-12)) var(--space-12) var(--space-12);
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
		background-color: var(--color-wall);
	}
	.picture,
	.picture::after {
		position: absolute;
		inset: 0;
	}
	/* Words stay readable on any picture. */
	.picture::after {
		background-color: var(--color-picture-tint);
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
		align-items: center;
		min-height: 0;
		padding: var(--space-24) var(--space-12) var(--space-16);
		overflow-y: auto;
		scrollbar-width: none;
	}
	.bare .home {
		padding: var(--space-64) var(--space-page) var(--space-24);
	}
	/* On a picture the words are white, and it is dimmed a little below them. */
	.picture ~ .home {
		color: var(--color-on-picture);
	}
	.owner {
		position: absolute;
		z-index: var(--layer-content);
		top: var(--space-8);
		right: calc(var(--space-12) + var(--window-buttons));
	}
	/* Only the face of whose phone it is. */
	.owner :global(button) {
		width: auto;
		background: transparent;
	}
	.owner :global(button > :is(.now, .icon)) {
		display: none;
	}
	.clock {
		display: flex;
		flex-direction: column;
		align-items: center;
	}
	.clock b {
		font: var(--text-clock);
		font-variant-numeric: tabular-nums;
	}
	.device:not(.bare) .clock b {
		font-size: var(--size-app);
	}
	.clock span {
		padding-top: var(--space-8);
		font: var(--text-section);
	}
	.widgets {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--width-options)), 1fr));
		gap: var(--space-12);
		width: 100%;
		max-width: calc(var(--width-story) - var(--space-48));
		margin: var(--space-32) 0;
	}
	.widget {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-dialog);
		background-color: var(--color-background);
		text-align: left;
	}
	.widget > b {
		color: var(--color-text-faint);
		font: var(--text-section);
	}
	.widget > span {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
		min-height: var(--space-32);
	}
	.widget strong {
		flex: none;
		font: var(--text-body-medium);
	}
	.widget time,
	.widget i {
		overflow: hidden;
		color: var(--color-text-soft);
		font-style: normal;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.apps {
		display: flex;
		flex-direction: column;
		align-items: center;
		margin-top: auto;
	}
	.grid {
		display: flex;
		justify-content: center;
		gap: var(--space-8);
		padding: 0 var(--space-12) var(--space-20);
	}
	.bare .grid {
		gap: var(--size-app-gap);
		padding: 0 var(--space-24) var(--space-20);
	}
	.grid.dock {
		padding: var(--space-12) var(--space-12);
		border-radius: calc(var(--radius-app) + var(--space-12));
		background-color: var(--color-picture-glass);
	}
	.bare .grid.dock {
		padding: var(--space-12) var(--space-24);
	}
	.app {
		display: grid;
		justify-items: center;
		gap: var(--space-6);
		width: var(--width-cell);
		font: var(--text-caption-medium);
	}
	.icon {
		position: relative;
		display: grid;
		place-content: center;
		justify-items: center;
		width: var(--size-app);
		height: var(--size-app);
		border-radius: var(--radius-app);
	}
	.icon > :global(.icon) {
		--box: var(--size-icon-large);
		--glyph: calc(var(--size-icon-glyph) * 1.5);
	}
	.icon small {
		color: var(--color-red-text);
		font: var(--text-caption-strong);
	}
	.icon b {
		font: var(--text-section);
	}
	.app:hover .icon {
		translate: 0 calc(-1 * var(--space-2));
	}
	.talks {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	.rooms {
		display: flex;
		flex: none;
		flex-direction: column;
		width: var(--width-list);
		min-height: 0;
		padding: 0 var(--space-10) var(--space-16);
		border-right: var(--stroke-thin) solid var(--color-line);
	}
	.find {
		display: flex;
		flex: none;
		align-items: center;
		gap: var(--space-4);
		min-height: var(--height-bar);
	}
	[aria-current="page"] {
		background-color: var(--color-selected);
	}
	/* The column of a talk, in the middle of its place. */
	.beside .room {
		padding: 0 0 var(--space-16);
	}
	.beside .room > :global(*) {
		box-sizing: border-box;
		width: calc(100% - var(--space-page) * 2);
		max-width: var(--width-story);
		margin-inline: auto;
	}
	.beside .room > :global(header) {
		width: 100%;
		max-width: none;
		min-height: var(--height-bar);
		padding: 0 var(--space-12);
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
		min-width: 0;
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
