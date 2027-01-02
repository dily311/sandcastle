<script lang="ts">
	import { displayDate } from "$/ui/time";
	import { styleOf, styleData } from "$/app/imageStyles";
	import Badge from "$/ui/Badge.svelte";
	import type { BlobRecordV1_Serialize as Kept, PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { pick, saveFile } from "$/app/files";
	import { createShape } from "$/app/shape.svelte";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import ImageViewer from "$/ui/ImageViewer.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { ask } from "$/ui/asking.svelte";
	import PickBar from "$/ui/PickBar.svelte";
	import { SvelteSet } from "svelte/reactivity";
	import { forgetPicture } from "$/app/side/chapters";
	import Folder from "$/ui/Folder.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ListTools from "$/ui/ListTools.svelte";
	import { byName } from "$/app/listing.svelte";
	import { opened } from "$/ui/overlays";
	import { assetsOf, chapterNotesOf, parse, phoneProfileOf } from "$/app/people";
	import { statusDisplaysOf } from "$/app/statusDisplays";
	import { stickersOf } from "$/pages/story/rendered";
	import Picture from "$/ui/Picture.svelte";

	/** Every picture kept in the app, in a folder for each one who uses it. */
	const app = useApp();
	const PAGE = 60;
	const wheres = ["all", "people", "items", "stories", "rest"] as const;
	type Where = (typeof wheres)[number];
	const peopleKinds = ["personas", "characters"] as const;
	type PeopleWhere = (typeof peopleKinds)[number];
	type FolderWhere = Exclude<Where, "all" | "people"> | PeopleWhere;
	const isPeople = (kind: FolderWhere): kind is PeopleWhere => kind === "personas" || kind === "characters";
	let kept = $state.raw<Kept[] | null>(null);
	let where = $state<Where>("all");
	let most = $state(PAGE);
	/** The one that is seen large. */
	let open = $state<string | null>(null);

	let trashed = $state.raw(new Map<string, Person>());
	let revision = 0;
	$effect(() => {
		void app.people;
		void load();
		return () => { revision++; };
	});
	async function load() {
		const request = ++revision;
		try {
			const [images, people] = await Promise.all([app.commands.blobListImagesV1(), app.commands.storyListPeopleV1(true), app.library.load()]);
			if (request !== revision) return;
			trashed = new Map(people.filter(p => p.deletedAtMs !== null && p.name !== "[Purged]").map(p => [p.id, p]));
			kept = images;
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	/** Pictures are named by hash wherever they are used. */
	const uses = $derived.by(() => {
		const found = new Map<string, { where: FolderWhere; name: string; owner: string }[]>();
		let owner = "";
		const note = (sha: string | null, where: FolderWhere, name: string) => sha && found.set(sha, [...(found.get(sha) ?? []), { where, name, owner }]);
		for (const p of [...app.people, ...trashed.values()]) {
			owner = p.id;
			const { avatar, background, expressions } = assetsOf(p);
			const kind = p.kind === "persona" ? "personas" : "characters";
			note(avatar, kind, p.name);
			note(phoneProfileOf({ metaJson: "{}" }, p).cover, kind, p.name);
			note(background, kind, t("pictures.background", { name: p.name }));
			for (const e of expressions) note(e.blobSha256, kind, `${p.name} · ${e.label}`);
			for (const d of statusDisplaysOf(p) ?? []) note(d.blobSha256 ?? null, kind, p.name);
		}
		for (const pack of app.library.all("sticker_pack")) {
			owner = pack.id;
			for (const s of stickersOf(pack)) note(s.blobSha256, "items", `${pack.name} · ${s.label}`);
		}
		for (const style of app.library.styles()) {
			owner = style.id;
			const own = styleOf(style);
			note(own.vibePicture ?? null, "items", style.name + " · Vibe Transfer");
		}
		for (const s of app.everyStory) {
			owner = s.id;
			note(assetsOf(s).background, "stories", s.title);
			for (const sha of Object.values(chapterNotesOf(s).banners)) note(sha, "stories", s.title);
			for (const d of statusDisplaysOf(s) ?? []) note(d.blobSha256 ?? null, "stories", s.title);
		}
		return found;
	});
	const nameOf = (k: Kept) => [...new Set(uses.get(k.sha256)?.map(u => u.name))].join(", ") || displayDate(Number(k.createdAt), language(), { year: "numeric", month: "numeric", day: "numeric" });
	const shape = createShape("images", "cards");
	// The trash owns these references until restore or permanent deletion.
	const protectedImage = (k: Kept) => k.inTrash || uses.get(k.sha256)?.some(u => trashed.has(u.owner));
	interface Kin {
		id: string;
		where: FolderWhere;
		name: string;
		pictures: Kept[];
	}
	const REST = "rest";
	const folders = $derived.by(() => {
		const made = new Map<string, Kin>();
		const put = (id: string, where: FolderWhere, name: string, k: Kept) => {
			const at = made.get(id) ?? { id, where, name, pictures: [] };
			if (!at.pictures.includes(k)) at.pictures.push(k);
			made.set(id, at);
		};
		for (const k of kept ?? []) {
			const used = uses.get(k.sha256);
			if (!used) put(REST, "rest", t("library.imageOf.rest"), k);
			else for (const u of used) put(u.owner, u.where, trashed.get(u.owner)?.name ?? app.person(u.owner)?.name ?? app.library.get(u.owner)?.name ?? app.story(u.owner)?.title ?? u.name, k);
		}
		return [...made.values()].sort((a, b) => Number(a.id === REST) - Number(b.id === REST) || byName(a.name, b.name));
	});
	/** A person still has their own folder, nested under the two kinds of people. */
	const groups = $derived.by(() => peopleKinds.flatMap(kind => {
		const members = folders.filter(f => f.where === kind);
		const pictures = [...new Map(members.flatMap(f => f.pictures).map(k => [k.sha256, k])).values()];
		return members.length ? [{ id: "group:" + kind, where: kind, name: t(kind === "personas" ? "nav.personas" : "nav.characters"), pictures }] : [];
	}));
	let group = $state<PeopleWhere | null>(null);
	const selectedGroup = $derived(groups.find(f => f.where === group));
	const shown = $derived((group ? folders.filter(f => f.where === group) : [...groups, ...folders.filter(f => !isPeople(f.where))])
		.filter(f => group !== null || where === "all" || f.where === where || (where === "people" && isPeople(f.where)))
		.filter(f => f.name.toLocaleLowerCase().includes(words) || (!group && isPeople(f.where) && folders.some(child => child.where === f.where && child.name.toLocaleLowerCase().includes(words)))));
	let inside = $state<string | null>(null);
	const folder = $derived(folders.find(f => f.id === inside));
	const matching = $derived((folder?.pictures ?? []).filter(k => nameOf(k).toLocaleLowerCase().includes(words)));
	const selectable = $derived(matching.filter(k => !protectedImage(k)));
	const at = $derived(matching.findIndex(k => k.sha256 === open));
	const enter = (id: string | null) => ([inside, query, most, picked] = [id, "", PAGE, null]);
	function enterGroup(kind: PeopleWhere | null) {
		group = kind;
		enter(null);
	}
	const back = () => folder ? enter(null) : enterGroup(null);
	$effect(() => {
		if (folder || selectedGroup) return opened(back);
	});

	let uploading = $state(false);
	async function upload() {
		if (uploading) return;
		uploading = true;
		try {
			const files = await pick("image/*", true);
			const saved = new Set<string>();
			// Read and save one at a time, and use the same validation and scope as other library pictures.
			for (const file of files) {
				const sha = await app.savePicture(file, { moving: true });
				if (sha) saved.add(sha);
			}
			if (!saved.size) return;
			await load();
			// A duplicate may already be someone's asset. Do not create another copy or move it.
			if (kept?.some(k => saved.has(k.sha256) && !uses.has(k.sha256))) {
				enterGroup(null);
				enter(REST);
			}
		} finally {
			uploading = false;
		}
	}

	/** Takes a picture away from everyone who wears it, and then deletes it. */
	async function remove(sha: string) {
		const without = (own: string | null) => (own === sha ? null : own);
		for (const person of app.people) {
			const { avatar, background, expressions } = assetsOf(person);
			const defaults = statusDisplaysOf(person);
			if (defaults?.some(d => d.blobSha256 === sha)) await app.savePerson(person.id, { metaJson: JSON.stringify({ ...parse((app.person(person.id) ?? person).metaJson), statusDisplays: defaults.map(d => d.blobSha256 === sha ? { ...d, blobSha256: undefined } : d) }) });
			if (![avatar, background, ...expressions.map(e => e.blobSha256)].includes(sha)) continue;
			await app.dress(person.id, { avatar: without(avatar), background: without(background), expressions: expressions.filter(e => e.blobSha256 !== sha) });
		}
		for (const pack of app.library.all("sticker_pack")) {
			const stickers = stickersOf(pack);
			if (stickers.some(s => s.blobSha256 === sha)) await app.library.save(pack, { dataJson: JSON.stringify({ stickers: stickers.filter(s => s.blobSha256 !== sha) }) });
		}
		for (const style of app.library.styles()) {
			const own = styleOf(style);
			if (own.vibePicture === sha) {
				const saved = await app.library.save(style, { dataJson: JSON.stringify(styleData({ ...own, vibePicture: null, pictures: own.pictures.filter(p => p !== sha) })) });
				if (!saved) throw new Error("Style reference could not be removed");
			}
		}
		for (const story of app.everyStory) {
			if (assetsOf(story).background === sha) await app.setCover(story.id, null);
			await forgetPicture(app, story, sha);
			const displays = statusDisplaysOf(app.story(story.id) ?? story);
			if (displays?.some(d => d.blobSha256 === sha)) await app.patchStoryMeta(story.id, { statusDisplays: displays.map(d => d.blobSha256 === sha ? { ...d, blobSha256: undefined } : d) });
		}
		await app.commands.blobDeleteV1(sha);
	}
	async function removeAll(shas: string[]) {
		try {
			for (const sha of shas) await remove(sha);
		} catch (error) {
			showError(t("error.delete"), error);
		}
		await load();
		if (folder === undefined) enter(null);
		if (group && !selectedGroup) enterGroup(null);
	}
	async function removeOne(k: Kept) {
		const names = [...new Set(uses.get(k.sha256)?.map(u => u.name))].join(", ");
		const sure = await ask({ kind: "confirm", title: t("library.deleteImage"), body: names ? t("library.deleteImageUsed", { names }) : t("library.deleteImageBody"), yes: t("stories.deleteConfirm"), no: t("common.cancel") });
		if (!sure) return;
		open = null;
		await removeAll([k.sha256]);
	}
	/** Pictures marked to be deleted together, while they are being picked. */
	let picked = $state.raw<SvelteSet<string> | null>(null);
	const press = (k: Kept) => (picked ? void (picked.has(k.sha256) ? picked.delete(k.sha256) : picked.add(k.sha256)) : void (open = k.sha256));
	async function save({ sha256, mimeType }: Kept) {
		try {
			const { dataB64 } = await app.commands.blobGetV1({ sha256 });
			await saveFile(`${sha256.slice(0, 12)}.${mimeType.split("/")[1]?.split("+")[0] ?? "img"}`, new Blob([Uint8Array.from(atob(dataB64), c => c.charCodeAt(0))], { type: mimeType }));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
</script>

{#snippet uploadControl()}<IconButton icon="plus" label={t(uploading ? "people.importing" : "card.upload")} disabled={uploading} onclick={() => upload()} />{/snippet}
{#snippet picking()}
	{@const marks = picked!}
	{@const all = selectable.length > 0 && selectable.every(k => marks.has(k.sha256))}
	<PickBar count={marks.size} {all} body={t("library.deleteImagesBody")} onall={() => (selectable.forEach(k => all ? marks.delete(k.sha256) : marks.add(k.sha256)))} ondelete={() => ((picked = null), void removeAll([...marks]))} onclose={() => (picked = null)} />
{/snippet}
{#if folder}
	<ListTools search={t("library.searchImages")} bind:query onpick={folder.pictures.every(protectedImage) ? undefined : () => (picked = new SvelteSet())} picking={picked ? picking : undefined} end={folder.id === REST ? uploadControl : undefined}>
		{#snippet title()}<IconButton icon="back" label={t("library.toFolders")} onclick={back} /><h2>{folder.name} <small>{folder.pictures.length}</small></h2>{#if trashed.has(folder.id)}<Badge tone="warn">{t("library.inTrash")}</Badge>{/if}{/snippet}
	</ListTools>
	{#if matching.length}
		<ul class="cards" aria-label={folder.name}>
			{#each matching.slice(0, most) as k (k.sha256)}
				<li><button type="button" class="shot" disabled={!!picked && !!protectedImage(k)} class:picked={picked?.has(k.sha256)} aria-pressed={picked ? picked.has(k.sha256) : undefined} aria-label={t("pictures.open", { name: nameOf(k) })} onclick={() => press(k)}><Picture sha256={k.sha256} thumbnail lazy /></button><small>{nameOf(k)}</small>{#if k.inTrash && !trashed.has(folder.id)}<Badge tone="warn">{t("library.inTrash")}</Badge>{/if}</li>
			{/each}
		</ul>
		{#if matching.length > most}<div><Button onclick={() => (most += PAGE)}>{t("library.moreImages")}</Button></div>{/if}
	{:else}<EmptyState icon="search" title={t("common.noMatch")} />{/if}
{:else}
	<ListTools search={t("library.searchFolders")} bind:query {shape} changed={!group && where !== "all"} settings={group ? [] : [{ id: "where", icon: "filter", label: t("stories.filter"), choices: wheres.map(value => ({ label: t(`library.imageOf.${value}`), checked: where === value, pick: () => (where = value) })) }]} end={group ? undefined : uploadControl}>
		{#snippet title()}{#if selectedGroup}<IconButton icon="back" label={t("library.toFolders")} onclick={back} /><h2>{selectedGroup.name}</h2>{/if}{/snippet}
	</ListTools>
	{#if shown.length}
		<ul class={shape.now.layout} class:sc-rows={shape.now.layout === "list"} style:--width-tile={shape.tile} aria-label={selectedGroup?.name ?? t("library.image")}>
			{#each shown as f (f.id)}
				<li>
					<button type="button" class="open" onclick={() => !group && isPeople(f.where) ? enterGroup(f.where) : enter(f.id)}>{#if shape.now.layout === "cards"}<Folder pictures={f.pictures.map(k => k.sha256)} />{:else}<Icon name="folder" />{/if}<b>{f.name}</b>{#if trashed.has(f.id)}<Badge tone="warn">{t("library.inTrash")}</Badge>{/if}<small>{f.pictures.length}</small></button>
				</li>
			{/each}
		</ul>
	{:else if kept}
		<EmptyState icon={kept.length ? "search" : "image"} title={t(kept.length ? "common.noMatch" : "library.noImages")} />
	{/if}
{/if}
{#if matching[at]}
	{@const shot = matching[at]}
	<ImageViewer shot={{ sha256: shot.sha256, label: nameOf(shot) }} {at} total={matching.length} onstep={by => (open = matching[(at + by + matching.length) % matching.length].sha256)} onclose={() => (open = null)}
		items={[
			{ label: t("common.save"), icon: "download", run: () => void save(shot) },
			...(protectedImage(shot) ? [] : [{ label: t("stories.deleteConfirm"), icon: "trash" as const, danger: true, separated: true, run: () => void removeOne(shot) }]),
		]}
	/>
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
	.picked {
		outline: var(--stroke-thick) solid var(--color-text);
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
</style>
