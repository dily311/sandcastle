<script lang="ts">
	import { untrack } from "svelte";
	import type { PersonRecordV1_Serialize as Person, StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { moment as when } from "$/ui/time";
	import { isNote } from "../people";
	import { useApp } from "../state.svelte";
	import { createChronicle } from "./chronicle.svelte";
	import { plain } from "./moments";
	import GroupDialog from "./GroupDialog.svelte";
	import PhoneFeed from "./PhoneFeed.svelte";
	import PhoneLife from "./PhoneLife.svelte";
	import PhoneRoom from "./PhoneRoom.svelte";

	/** This story's phone: the persona's messages with everyone in it. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const { commands } = app;
	const chronicle = createChronicle(app, () => story);
	const apps = [
		{ id: "messages", icon: "phone" },
		{ id: "feed", icon: "image" },
		{ id: "life", icon: "clock" },
	] as const;
	const persona = $derived(app.person(story.personaId));
	let threads = $state.raw<Thread[]>([]);
	const open = $derived(app.room?.story === story.id ? threads.find(x => x.channel === app.room!.channel) : undefined);
	const enter = (thread: Thread | null) => app.setRoom(story.id, thread?.channel ?? null);
	let page = $state<"messages" | "feed" | "life">("messages");
	let gathering = $state(false);

	const stamp = $derived(`${app.changes}:${story.updatedAtMs}:${story.personaId}`);
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	async function load() {
		if (!story.personaId) return;
		try {
			threads = (await commands.surfaceListThreadsV1(story.id, story.personaId)).filter(thread => thread.surfaceKind === "dm" || thread.surfaceKind === "group");
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	const last = (thread: Thread | undefined) => thread && chronicle.events.findLast(e => e.channel === thread.channel && !isNote(e.kind));
	const contacts = $derived.by(() => {
		const others = (thread: Thread) => thread.participantIds.filter(id => id !== story.personaId);
		// Messages stay when the other one is no longer in the cast.
		const wrote = threads.filter(x => x.surfaceKind === "dm").flatMap(others);
		const direct = [...new Set([...app.castOf(story.id), ...wrote])].flatMap(id => app.person(id) ?? []).map(person => ({ person: person as Person | undefined, name: person.name, thread: threads.find(x => x.surfaceKind === "dm" && others(x).includes(person.id)) }));
		const groups = threads.filter(x => x.surfaceKind === "group").map(thread => ({ person: app.person(others(thread)[0]), name: thread.title, thread }));
		const at = (c: { thread: Thread | undefined }) => BigInt(last(c.thread)?.seq ?? 0);
		return [...direct, ...groups].sort((a, b) => Number(at(b) - at(a)));
	});
	async function call(contact: (typeof contacts)[number]) {
		if (contact.thread) return enter(contact.thread);
		if (!contact.person || !story.personaId) return;
		try {
			const made = await commands.surfaceUpsertThreadV1({ storyId: story.id, channel: "dm:new", surfaceKind: "dm", title: contact.name, participantIds: [story.personaId, contact.person.id], muted: false });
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
	<div class="device">
		<p class="status"><time>{when(Number(story.clock.effectiveClockAtMs), language())}</time><Icon name="phone" small /></p>
		{#if open}
			{#key open.id}<PhoneRoom {story} thread={open} onback={() => (enter(null), void load())} />{/key}
		{:else if page === "feed"}
			<PhoneFeed {story} />
		{:else if page === "life"}
			<PhoneLife {story} />
		{:else}
			<ul aria-label={t("phone.contacts")}>
				{#each contacts as contact (contact.thread?.id ?? contact.person?.id)}
					{@const words = last(contact.thread)}
					{@const unread = contact.thread?.unreadCount ?? 0}
					<li>
						<button type="button" onclick={() => call(contact)}>
							{#if contact.person}<Face person={contact.person} size="2.25rem" />{/if}
							<span class="text"><b>{contact.name}</b><small>{words ? plain(words.body) : t("phone.nothing")}</small></span>
							{#if unread}<span class="unread" aria-label={t("phone.unread", { count: String(unread) })}>{unread}</span>{/if}
						</button>
					</li>
				{:else}
					<li class="none">{t("cast.nobody")}</li>
				{/each}
				{#if contacts.length > 1}<li><button type="button" class="more" onclick={() => (gathering = true)}><Icon name="plus" small />{t("phone.newGroup")}</button></li>{/if}
			</ul>
		{/if}
		{#if !open}
			<nav aria-label={t("phone.apps")}>
				{#each apps as one (one.id)}<button type="button" aria-current={page === one.id ? "page" : undefined} onclick={() => (page = one.id)}><Icon name={one.icon} />{t(`phone.${one.id}`)}</button>{/each}
			</nav>
		{/if}
	</div>
{/if}

{#if gathering}<GroupDialog {story} onmade={thread => ((threads = [thread, ...threads]), enter(thread))} onclose={() => (gathering = false)} />{/if}

<style>
	.device {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		height: calc(100% - var(--space-3));
		margin: 0 var(--space-3) var(--space-3);
		padding: var(--space-3);
		border-radius: var(--radius-md);
		background: var(--bg-main);
	}
	.status {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		justify-content: space-between;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	ul {
		flex: 1;
		min-height: 0;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		list-style: none;
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		width: 100%;
		min-height: 3.25rem;
		padding: var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		text-align: left;
	}
	button:hover {
		background: var(--bg-hover);
	}
	.more {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	nav {
		display: flex;
		flex-shrink: 0;
	}
	nav button {
		flex: 1;
		flex-direction: column;
		gap: 0.125rem;
		min-height: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-align: center;
	}
	nav [aria-current] {
		color: var(--text-primary);
		font-weight: var(--fw-bold);
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		font-size: var(--fs-secondary);
	}
	b,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small,
	.none {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.none {
		padding: var(--space-6) 0;
		text-align: center;
	}
	.unread {
		display: grid;
		place-items: center;
		min-width: 1.25rem;
		height: 1.25rem;
		padding: 0 0.375rem;
		border-radius: 0.375rem;
		background: var(--accent);
		color: var(--accent-contrast);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
	}
</style>
