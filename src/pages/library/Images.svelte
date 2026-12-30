<script lang="ts">
	import type { BlobRecordV1 as Kept } from "$/lib/bindings";
	import { saveFile } from "$/app/files";
	import { createShape } from "$/app/shape.svelte";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Folder from "$/ui/Folder.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ListTools from "$/ui/ListTools.svelte";
	import { byName } from "$/app/listing.svelte";
	import { opened } from "$/ui/overlays";
	import { assetsOf, chapterNotesOf } from "$/app/people";
	import { stickersOf } from "$/pages/story/rendered";
	import Picture from "$/ui/Picture.svelte";

	/** Every picture kept in the app, in a folder for each one who uses it. */
	const app = useApp();
	const PAGE = 60;
	const wheres = ["all", "people", "items", "stories", "rest"] as const;
	type Where = (typeof wheres)[number];
	let kept = $state.raw<Kept[] | null>(null);
	let where = $state<Where>("all");
	let most = $state(PAGE);
	let open = $state.raw<Kept | null>(null);

	$effect(() => {
		Promise.all([app.commands.blobListImagesV1(), app.library.load()]).then(
			([found]) => (kept = found),
			error => showError(t("error.load"), error),
		);
	});
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	/** Pictures are named by hash wherever they are used. */
	const uses = $derived.by(() => {
		const found = new Map<string, { where: Where; name: string; owner: string }[]>();
		let owner = "";
		const note = (sha: string | null, where: Where, name: string) => sha && found.set(sha, [...(found.get(sha) ?? []), { where, name, owner }]);
		for (const p of app.people) {
			owner = p.id;
			const { avatar, background, expressions } = assetsOf(p);
			note(avatar, "people", p.name);
			note(background, "people", t("pictures.background", { name: p.name }));
			for (const e of expressions) note(e.blobSha256, "people", `${p.name} · ${e.label}`);
		}
		for (const pack of app.library.all("sticker_pack")) {
			owner = pack.id;
			for (const s of stickersOf(pack)) note(s.blobSha256, "items", `${pack.name} · ${s.label}`);
		}
		for (const s of app.everyStory) {
			owner = s.id;
			note(assetsOf(s).background, "stories", s.title);
			for (const sha of Object.values(chapterNotesOf(s).banners)) note(sha, "stories", s.title);
		}
		return found;
	});
	const nameOf = (k: Kept) => [...new Set(uses.get(k.sha256)?.map(u => u.name))].join(", ") || new Date(Number(k.createdAt)).toLocaleDateString(language());
	const shape = createShape("images", "cards");
	interface Kin {
		id: string;
		where: Where;
		name: string;
		pictures: Kept[];
	}
	const REST = "rest";
	const folders = $derived.by(() => {
		const made = new Map<string, Kin>();
		const put = (id: string, where: Where, name: string, k: Kept) => {
			const at = made.get(id) ?? { id, where, name, pictures: [] };
			if (!at.pictures.includes(k)) at.pictures.push(k);
			made.set(id, at);
		};
		for (const k of kept ?? []) {
			const used = uses.get(k.sha256);
			if (!used) put(REST, "rest", t("library.imageOf.rest"), k);
			else for (const u of used) put(u.owner, u.where, app.person(u.owner)?.name ?? app.library.get(u.owner)?.name ?? app.story(u.owner)?.title ?? u.name, k);
		}
		return [...made.values()].sort((a, b) => Number(a.id === REST) - Number(b.id === REST) || byName(a.name, b.name));
	});
	const shown = $derived(folders.filter(f => (where === "all" || f.where === where) && f.name.toLocaleLowerCase().includes(words)));
	let inside = $state<string | null>(null);
	const folder = $derived(folders.find(f => f.id === inside));
	const matching = $derived((folder?.pictures ?? []).filter(k => nameOf(k).toLocaleLowerCase().includes(words)));
	const enter = (id: string | null) => ([inside, query, most] = [id, "", PAGE]);
	$effect(() => {
		if (folder) return opened(() => enter(null));
	});
	async function save({ sha256, mimeType }: Kept) {
		try {
			const { dataB64 } = await app.commands.blobGetV1({ sha256 });
			await saveFile(`${sha256.slice(0, 12)}.${mimeType.split("/")[1]?.split("+")[0] ?? "img"}`, new Blob([Uint8Array.from(atob(dataB64), c => c.charCodeAt(0))], { type: mimeType }));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
</script>

{#if folder}
	<ListTools search={t("library.searchImages")} bind:query>
		{#snippet title()}<IconButton icon="back" label={t("library.toFolders")} onclick={() => enter(null)} /><h2>{folder.name} <small>{folder.pictures.length}</small></h2>{/snippet}
	</ListTools>
	{#if matching.length}
		<ul class="cards" aria-label={folder.name}>
			{#each matching.slice(0, most) as k (k.sha256)}
				<li><button type="button" class="shot" aria-label={t("pictures.open", { name: nameOf(k) })} onclick={() => (open = k)}><Picture sha256={k.sha256} thumbnail lazy /></button><small>{nameOf(k)}</small></li>
			{/each}
		</ul>
		{#if matching.length > most}<div><Button onclick={() => (most += PAGE)}>{t("library.moreImages")}</Button></div>{/if}
	{:else}<EmptyState icon="search" title={t("common.noMatch")} />{/if}
{:else}
	<ListTools search={t("library.searchFolders")} bind:query {shape} changed={where !== "all"} settings={[{ id: "where", icon: "filter", label: t("stories.filter"), choices: wheres.map(value => ({ label: t(`library.imageOf.${value}`), checked: where === value, pick: () => (where = value) })) }]} />
	{#if shown.length}
		<ul class={shape.now.layout} class:sc-rows={shape.now.layout === "list"} style:--width-tile={shape.tile} aria-label={t("library.image")}>
			{#each shown as f (f.id)}
				<li>
					<button type="button" class="open" onclick={() => enter(f.id)}>{#if shape.now.layout === "cards"}<Folder pictures={f.pictures.map(k => k.sha256)} />{:else}<Icon name="folder" />{/if}<b>{f.name}</b><small>{f.pictures.length}</small></button>
				</li>
			{/each}
		</ul>
	{:else if kept}
		<EmptyState icon={kept.length ? "search" : "image"} title={t(kept.length ? "common.noMatch" : "library.noImages")} />
	{/if}
{/if}
{#if open}
	{@const shot = open}
	<Dialog title={nameOf(shot)} onclose={() => (open = null)}>
		<div class="big"><Picture sha256={shot.sha256} /></div>
		<div><Button onclick={() => save(shot)}><Icon name="download" small />{t("common.save")}</Button></div>
	</Dialog>
{/if}

<style>
	h2 {
		font: var(--text-body-strong);
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--width-tile)), 1fr));
		gap: var(--space-24) var(--space-16);
	}
	li {
		min-width: 0;
	}
	small {
		overflow: hidden;
		color: var(--color-text-faint);
		font: var(--text-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.open {
		display: flex;
		width: 100%;
		text-align: left;
	}
	.cards .open {
		flex-direction: column;
	}
	.cards .open:hover > :global(.folder) {
		opacity: var(--opacity-hover);
	}
	.cards b {
		margin-top: var(--space-8);
	}
	.list .open {
		align-items: center;
		gap: var(--space-10);
		min-height: var(--height-setting);
	}
	.list b {
		flex: 1;
	}
	b {
		overflow: hidden;
		max-width: 100%;
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.shot {
		display: block;
		width: 100%;
		overflow: hidden;
		border-radius: var(--radius-card);
		background-color: var(--color-tile, var(--color-card));
		aspect-ratio: 1;
	}
	.shot + small {
		display: block;
		padding-top: var(--space-6);
	}
	.shot :global(img) {
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: cover;
	}
	.big {
		display: flex;
		justify-content: center;
	}
	.big :global(img) {
		max-width: 100%;
		max-height: 60vh;
		border-radius: var(--radius-control);
	}
</style>
