<script lang="ts">
	import type { Snippet } from "svelte";
	import type { BlobRecordV1 as Kept } from "$/lib/bindings";
	import { saveFile } from "$/app/files";
	import Filters from "$/app/side/Filters.svelte";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { assetsOf, chapterNotesOf } from "$/app/people";
	import { stickersOf } from "$/pages/story/rendered";
	import Picture from "$/ui/Picture.svelte";

	/** Every picture kept in the app, and who uses it. `children` stand between the search and the pictures. */
	let { children }: { children: Snippet } = $props();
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
		const found = new Map<string, { where: Where; name: string }[]>();
		const note = (sha: string | null, where: Where, name: string) => sha && found.set(sha, [...(found.get(sha) ?? []), { where, name }]);
		for (const p of app.people) {
			const { avatar, background, expressions } = assetsOf(p);
			note(avatar, "people", p.name);
			note(background, "people", t("pictures.background", { name: p.name }));
			for (const e of expressions) note(e.blobSha256, "people", `${p.name} · ${e.label}`);
		}
		for (const pack of app.library.all("sticker_pack")) for (const s of stickersOf(pack)) note(s.blobSha256, "items", `${pack.name} · ${s.label}`);
		for (const s of app.everyStory) {
			note(assetsOf(s).background, "stories", s.title);
			for (const sha of Object.values(chapterNotesOf(s).banners)) note(sha, "stories", s.title);
		}
		return found;
	});
	const nameOf = (k: Kept) => [...new Set(uses.get(k.sha256)?.map(u => u.name))].join(", ") || new Date(Number(k.createdAt)).toLocaleDateString(language());
	const matching = $derived((kept ?? []).filter(k => (where === "all" || (where === "rest" ? !uses.has(k.sha256) : uses.get(k.sha256)?.some(u => u.where === where))) && nameOf(k).toLocaleLowerCase().includes(words)));
	async function save({ sha256, mimeType }: Kept) {
		try {
			const { dataB64 } = await app.commands.blobGetV1({ sha256 });
			await saveFile(`${sha256.slice(0, 12)}.${mimeType.split("/")[1]?.split("+")[0] ?? "img"}`, new Blob([Uint8Array.from(atob(dataB64), c => c.charCodeAt(0))], { type: mimeType }));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
</script>

<TextField label={t("library.searchImages")} bare type="search" placeholder={t("library.searchImages")} bind:value={query} />
{@render children()}
<Filters label={t("pictures.show")} value={where} options={wheres.map(value => ({ value, label: t(`library.imageOf.${value}`) }))} onchange={value => ((where = value), (most = PAGE))} />
{#if matching.length}
	<ul aria-label={t("library.image")}>
		{#each matching.slice(0, most) as k (k.sha256)}
			<li><button type="button" aria-label={t("pictures.open", { name: nameOf(k) })} onclick={() => (open = k)}><Picture sha256={k.sha256} /></button><span>{nameOf(k)}</span></li>
		{/each}
	</ul>
	{#if matching.length > most}<div><Button onclick={() => (most += PAGE)}>{t("library.moreImages")}</Button></div>{/if}
{:else if kept}
	<EmptyState title={t(kept.length ? "common.noMatch" : "library.noImages")} />
{/if}
{#if open}
	{@const shot = open}
	<Dialog title={nameOf(shot)} onclose={() => (open = null)}>
		<div class="big"><Picture sha256={shot.sha256} /></div>
		<div><Button onclick={() => save(shot)}><Icon name="download" small />{t("common.save")}</Button></div>
	</Dialog>
{/if}

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(7.5rem, 1fr));
		gap: var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	li > span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	li button {
		width: 100%;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-card);
		aspect-ratio: 1;
	}
	li button :global(img) {
		width: 100%;
		height: 100%;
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
