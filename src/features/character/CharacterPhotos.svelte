<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Plus, Star, Trash2 } from "@lucide/svelte";
	import { Button, IconButton } from "$shared/ui";
	import { dropPaths } from "$/app/drop.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { library, type Character } from "./library.svelte";

	let { character, compact = false, hideHeader = false }: { character: Character; compact?: boolean; hideHeader?: boolean } = $props();

	let busy = $state(false);
	let sectionEl: HTMLElement | undefined = $state();

	const photos = $derived.by(() => {
		const out: string[] = [];
		if (character.avatar) out.push(character.avatar);
		for (const p of character.profileImages ?? []) {
			if (p && !out.includes(p)) out.push(p);
		}
		return out;
	});

	function applySaved(saved: Character) {
		const c = library.character(saved.id);
		if (c) {
			c.avatar = saved.avatar;
			c.avatarFit = saved.avatarFit;
			c.profileImages = saved.profileImages;
		}
	}

	export async function addPhotoPaths(paths: string[]) {
		if (!paths.length) return;
		busy = true;
		try {
			const saved = await call(commands.addCharacterProfileImages(character.id, paths), { source: "character" });
			applySaved(saved);
		} finally {
			busy = false;
		}
	}

	export async function addPhotos() {
		const paths = await pickFiles([IMAGE_FILES], true);
		await addPhotoPaths(paths);
	}

	$effect(() => {
		if (!compact) return;
		return dropPaths({
			priority: 6,
			zone: () => sectionEl,
			label: $_("characterPage.dropPhotosLabel"),
			hint: $_("characterPage.dropPhotosHint"),
			onpaths: (paths) => addPhotoPaths(paths),
		});
	});

	async function makeMain(path: string) {
		const saved = await call(commands.setCharacterAvatarFromProfileImage(character.id, path), { source: "character" });
		applySaved(saved);
	}

	async function removePhoto(path: string) {
		const ok = await confirmAction({
			title: $_("characterPage.removePhotoTitle"),
			message: $_("characterPage.removePhotoMsg"),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		const inList = (character.profileImages ?? []).includes(path);
		const saved = inList
			? await call(commands.removeCharacterProfileImage(character.id, path), { source: "character" })
			: await call(commands.setCharacterAvatar(character.id, null), { source: "character" });
		applySaved(saved);
		if (imageViewer.current?.src === (fileSrc(path) ?? path)) {
			imageViewer.close();
		}
	}

	function openPhoto(path: string, index: number) {
		const isMain = character.avatar === path;
		imageViewer.open({
			src: fileSrc(path) ?? path,
			name: `${character.name} #${index + 1}`,
			extraItems: isMain
				? []
				: [{ label: $_("characterPage.setMainAvatar"), icon: Star, onselect: () => void makeMain(path) }],
			remove: () => removePhoto(path),
		});
	}
</script>

<section class="photos" class:compact bind:this={sectionEl} aria-label={$_("characterPage.photosTitle")}>
	{#if !hideHeader}
		<div class="photos-head">
			<div class="photos-title">
				<h2>{$_("characterPage.photosTitle")}</h2>
				{#if photos.length}<span class="count">{photos.length}</span>{/if}
			</div>
			{#if photos.length}
				<Button size="sm" variant="secondary" loading={busy} onclick={addPhotos}>
					{#snippet icon()}<Plus />{/snippet}
					{$_("characterPage.addPhotos")}
				</Button>
			{/if}
		</div>
	{/if}

	<div class="photo-grid">
		{#each photos as path, i (path)}
			{@const isMain = character.avatar === path}
			<div class="photo-card" class:main={isMain}>
				<button
					type="button"
					class="photo-thumb"
					onclick={() => openPhoto(path, i)}
					aria-label={$_("characterPage.viewPhotoAria", { values: { index: i + 1 } })}
				>
					<img src={fileSrc(path)} alt="" loading="lazy" />
				</button>
				{#if isMain}
					<span class="main-badge">{$_("characterPage.mainAvatarBadge")}</span>
				{/if}
				<div class="photo-acts">
					{#if !isMain}
						<IconButton size="sm" label={$_("characterPage.setMainAvatar")} onclick={() => void makeMain(path)}>
							<Star />
						</IconButton>
					{/if}
					<IconButton size="sm" variant="danger" label={$_("characterPage.removePhotoAria")} onclick={() => void removePhoto(path)}>
						<Trash2 />
					</IconButton>
				</div>
			</div>
		{/each}
		<button type="button" class="photo-add" disabled={busy} onclick={addPhotos} aria-label={$_("characterPage.addPhotos")}>
			<Plus />
			<span>{$_("characterPage.addPhotosShort")}</span>
		</button>
	</div>
</section>

<style>
	.photos {
		margin-bottom: var(--space-5);
	}
	.photos.compact {
		margin-top: var(--space-3);
		margin-bottom: 0;
	}
	.photos-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		margin-bottom: var(--space-3);
	}
	.photos-title {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.photos-title h2 {
		margin: 0;
		font-size: var(--text-sm);
		font-weight: 600;
		color: var(--text-muted);
	}
	.count {
		padding: 1px var(--space-2);
		border-radius: var(--radius-full);
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: var(--text-xs);
		font-weight: 500;
	}
	.photo-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
		gap: var(--space-3);
	}
	.photos.compact .photo-grid {
		grid-template-columns: repeat(auto-fill, minmax(88px, 1fr));
		gap: var(--space-2);
	}
	.photo-card {
		position: relative;
		aspect-ratio: 1 / 1;
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		background: var(--surface-2);
		overflow: hidden;
	}
	.photo-card.main {
		border-color: var(--accent);
	}
	.photo-thumb {
		display: block;
		width: 100%;
		height: 100%;
		padding: 0;
		border: none;
		background: none;
		cursor: pointer;
	}
	.photo-thumb:focus-visible {
		outline-offset: -2px;
		border-radius: var(--radius-md);
	}
	.photo-thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
		transition: transform var(--duration-fast) var(--ease);
	}
	.photo-card:hover .photo-thumb img {
		transform: scale(1.03);
	}
	.main-badge {
		position: absolute;
		top: var(--space-1);
		left: var(--space-1);
		padding: 2px 6px;
		border-radius: var(--radius-sm);
		background: var(--accent);
		color: var(--text-on-accent);
		font-size: var(--text-xs);
		font-weight: 600;
		line-height: 1.2;
		pointer-events: none;
	}
	.photo-acts {
		position: absolute;
		right: var(--space-1);
		bottom: var(--space-1);
		display: flex;
		gap: 2px;
		padding: 2px;
		border-radius: var(--radius-md);
		background: color-mix(in srgb, var(--surface) 88%, transparent);
		backdrop-filter: blur(4px);
		opacity: 0;
		transition: opacity var(--duration-fast) var(--ease);
	}
	.photo-card:hover .photo-acts,
	.photo-card:focus-within .photo-acts {
		opacity: 1;
	}
	@media (hover: none) {
		.photo-acts {
			opacity: 1;
		}
	}
	.photo-add {
		aspect-ratio: 1 / 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-1);
		border: 1px dashed var(--border-strong);
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--text-muted);
		font-size: var(--text-xs);
		cursor: pointer;
		transition: border-color var(--duration-fast) var(--ease), color var(--duration-fast) var(--ease), background var(--duration-fast) var(--ease);
	}
	.photo-add:hover:not(:disabled) {
		border-color: var(--accent);
		color: var(--accent);
		background: var(--surface-hover);
	}
	.photo-add:disabled {
		opacity: 0.6;
		cursor: wait;
	}
</style>
