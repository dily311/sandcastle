<script lang="ts">
	import { drop } from "$/app/drop";
	import type { PersonRecordV1_Serialize as Person, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Picture from "$/ui/Picture.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { pick } from "../files";
	import { assetsOf, phoneProfileOf } from "../people";
	import { useApp } from "../state.svelte";

	/** What someone shows of themselves on the phone. The persona has one too, and writes to nobody there. */
	let { story, person, onback, onmessage }: { story: Story; person: Person; onback: () => void; onmessage: (() => void) | null } = $props();
	const app = useApp();
	const profile = $derived(phoneProfileOf(story, person));
	const cover = $derived(profile.cover ?? assetsOf(person).background);
	let editing = $state<{ status: string; note: string; title: string; artist: string } | null>(null);
	let decorating = $state(false);

	const edit = () => (editing = { status: profile.status, note: profile.note, title: profile.song.title, artist: profile.song.artist });
	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!editing) return;
		const { status, note, title, artist } = editing;
		editing = null;
		await app.savePhoneProfile(story.id, person.id, { status: status.trim(), note: note.trim(), song: { title: title.trim(), artist: artist.trim() } });
	}
	async function decorate() {
		decorating = true;
		await app.decorateProfile(story.id, person.id);
		decorating = false;
	}
	async function changeCover(given?: File[]) {
		const [file] = given ?? (await pick("image/*", false));
		const sha = file && (await app.savePicture(file));
		if (sha) await app.savePhoneProfile(story.id, person.id, { cover: sha });
	}
</script>

<section aria-label={t("profile.of", { name: person.name })} aria-busy={decorating} {@attach drop("image/*", changeCover, { over: "[role=tabpanel]", one: true })}>
	{#if cover}<div class="cover"><Picture sha256={cover} /></div>{/if}
	<header>
		<IconButton icon="close" label={t("common.close")} onclick={onback} />
		<span>
			<IconButton icon="image" label={t("profile.cover")} onclick={() => changeCover()} />
			{#if profile.cover}<IconButton icon="undo" label={t("profile.coverBack")} onclick={() => app.savePhoneProfile(story.id, person.id, { cover: null })} />{/if}
		</span>
	</header>
	<div class="middle">
		{#if profile.note}<p class="note">{profile.note}</p>{/if}
		{#if profile.song.title}
			<div class="song">
				<span><b>{profile.song.title}</b><small>{profile.song.artist}</small></span>
				<IconButton icon="heart" label={t(profile.liked ? "profile.unlike" : "profile.like")} aria-pressed={profile.liked} onclick={() => app.savePhoneProfile(story.id, person.id, { liked: !profile.liked })} />
			</div>
		{/if}
	</div>
	<div class="who">
		<Face {person} size="5.5rem" />
		<h2>{person.name}</h2>
		{#if profile.status}<p>{profile.status}</p>{/if}
	</div>
	<nav>
		{#if onmessage}<button type="button" onclick={onmessage}><Icon name="chat" />{t("profile.message")}</button>{/if}
		<button type="button" onclick={edit}><Icon name="edit" />{t("profile.edit")}</button>
		<button type="button" disabled={decorating || !app.generation(story.id)} onclick={decorate}><Icon name="bolt" />{t(decorating ? "profile.decorating" : "profile.decorate")}</button>
	</nav>
</section>

{#if editing}
	<Dialog title={t("profile.edit")} onclose={() => (editing = null)}>
		<form onsubmit={submit}>
			<TextField label={t("profile.status")} maxlength={60} bind:value={editing.status} />
			<TextField label={t("profile.note")} rows={2} bind:value={editing.note} />
			<TextField label={t("profile.song")} maxlength={80} bind:value={editing.title} />
			<TextField label={t("profile.artist")} maxlength={80} bind:value={editing.artist} />
			<Button look="primary" type="submit">{t("common.save")}</Button>
		</form>
	</Dialog>
{/if}

<style>
	section {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
		padding: 0 var(--space-12) var(--space-12);
		overflow-y: auto;
	}
	section > :not(.cover) {
		position: relative;
	}
	.cover,
	.cover::after {
		position: absolute;
		inset: 0;
	}
	.cover::after {
		background: color-mix(in srgb, var(--color-main) 55%, transparent);
		content: "";
	}
	.cover :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	header,
	.song {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.middle {
		display: flex;
		flex: 1;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-16);
		padding: var(--space-16) 0;
	}
	.note {
		max-width: 20rem;
		text-align: center;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.song {
		gap: var(--space-12);
		width: min(20rem, 100%);
		padding: var(--space-8) var(--space-8) var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background: color-mix(in srgb, var(--color-main) 75%, transparent);
		font: var(--text-body);
	}
	.song span {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.song b,
	.song small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.song :global([aria-pressed="true"]) {
		color: var(--color-red-text);
	}
	.who {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-8);
		text-align: center;
	}
	h2 {
		font: var(--text-section);
	}
	.who p {
		font: var(--text-body);
		overflow-wrap: anywhere;
	}
	nav {
		display: flex;
		justify-content: center;
		gap: var(--space-8);
		padding-top: var(--space-20);
	}
	nav button {
		display: flex;
		flex: 1;
		flex-direction: column;
		align-items: center;
		gap: var(--space-6);
		max-width: 8rem;
		padding: var(--space-8);
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		font: var(--text-caption-medium);
	}
	nav button:hover:enabled {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	nav button:disabled {
		opacity: var(--opacity-disabled);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
</style>
