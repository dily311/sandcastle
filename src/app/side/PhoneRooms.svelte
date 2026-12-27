<script lang="ts">
	import { untrack } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { PhoneOwnerV1 as Owner, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { ask } from "$/ui/asking.svelte";
	import Button from "$/ui/Button.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";

	/** Every talk on the phone of one persona, to be opened, saved, or deleted. */
	let { owner }: { owner: Owner } = $props();
	const app = useApp();
	let rooms = $state.raw<Thread[]>([]);
	let query = $state("");
	const picked = new SvelteSet<string>();
	const nameOf = (room: Thread) => room.title || room.participantIds.filter(id => id !== owner.personaId).map(id => app.person(id)?.name ?? "").join(", ");
	const found = $derived(rooms.filter(room => nameOf(room).toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));
	const formats = ["txt", "md", "jsonl"] as const;

	$effect(() => {
		void app.changes;
		untrack(() => void load());
	});
	async function load() {
		try {
			rooms = (await app.commands.surfaceListThreadsV1(owner.storyId!, owner.personaId)).filter(x => x.surfaceKind === "dm" || x.surfaceKind === "group");
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	async function clear(channels: string[]) {
		if ((await ask({ kind: "confirm", title: t("rooms.clearTitle", { count: String(channels.length) }), body: t("room.clearBody"), yes: t("stories.deleteConfirm"), no: t("common.cancel") })) === null) return;
		if (await app.clearRooms(owner.storyId!, channels)) picked.clear();
	}
</script>

<div class="rooms">
	<TextField label={t("rooms.find")} type="search" bind:value={query} />
	{#if picked.size}<div class="line"><span>{t("rooms.picked", { count: String(picked.size) })}</span><Button look="danger" onclick={() => clear([...picked])}>{t("room.clear")}</Button></div>{/if}
	<ul aria-label={t("rooms.title")}>
		{#each found as room (room.channel)}
			<li>
				<input type="checkbox" aria-label={t("rooms.pick", { name: nameOf(room) })} checked={picked.has(room.channel)} onchange={e => (e.currentTarget.checked ? picked.add(room.channel) : picked.delete(room.channel))} />
				<button type="button" onclick={() => app.openPhone(owner.storyId!, room.channel)}>{nameOf(room)}</button>
				<Menu
					icon="more"
					label={t("rooms.menu", { name: nameOf(room) })}
					items={[
						...formats.map(format => ({ label: t(`rooms.save.${format}`), icon: "download" as const, run: () => void app.exportRoom(owner.storyId!, room.channel, format) })),
						{ label: t("room.clear"), icon: "trash", danger: true, separated: true, run: () => void clear([room.channel]) },
					]}
				/>
			</li>
		{:else}<li><small>{t("rooms.none")}</small></li>{/each}
	</ul>
</div>

<style>
	.rooms {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-12);
		min-height: 0;
		font: var(--text-body);
	}
	.line,
	li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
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
		flex: 1;
		min-width: 0;
		min-height: 2.75rem;
		padding: 0 var(--space-8);
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		text-align: left;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	li button:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	input {
		width: 1.125rem;
		height: 1.125rem;
		accent-color: var(--color-accent);
	}
	small {
		color: var(--color-text-soft);
	}
</style>
