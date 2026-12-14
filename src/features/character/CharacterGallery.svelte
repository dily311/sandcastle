<script lang="ts">
	import { _ } from "svelte-i18n";
	import { onMount } from "svelte";
	import { ChevronRight, Folder, FolderArchive, FolderInput, FolderPlus, FolderTree, ImagePlus, LayoutGrid, Pencil, Trash2 } from "@lucide/svelte";
	import { dropPaths, drops, extOf, isImage, storeFile } from "$/app/drop.svelte";
	import { Badge, Button, EmptyState, IconButton, ListToolbar, Pager, Segmented, Select, SelectBar, ShowMore, Switch } from "$shared/ui";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { imageSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { browseFolder, joinFolderPath, matchesAssetVersion, splitFolderPath } from "$shared/utils/assetFolders";
	import { library, type CharacterImage } from "./library.svelte";
	import CharacterPhotos from "./CharacterPhotos.svelte";

	let { charId }: { charId: string } = $props();

	let sub = $state<"assets" | "photos">("photos");
	let photosView: ReturnType<typeof CharacterPhotos> | undefined = $state();
	const character = $derived(library.character(charId));
	const photoCount = $derived.by(() => {
		if (!character) return 0;
		const set = new Set<string>();
		if (character.avatar) set.add(character.avatar);
		for (const p of character.profileImages ?? []) if (p) set.add(p);
		return set.size;
	});
	let query = $state("");
	let selectedFilters = $state<string[]>([]);
	let assetSort = $state("order");
	let viewMode = $state<"folder" | "flat">("folder");
	let assetPath = $state<string[]>([]);
	let selecting = $state(false);
	let picked = $state<Set<string>>(new Set());

	$effect(() => {
		if (!selecting) picked = new Set();
	});

	const CHAR_FOLDERS_KEY = "sc.charAssets.customFolders";
	function loadCharFolders(): Record<string, string[]> {
		try {
			const raw = localStorage.getItem(CHAR_FOLDERS_KEY);
			return raw ? (JSON.parse(raw) as Record<string, string[]>) : {};
		} catch {
			return {};
		}
	}
	let customFoldersByChar = $state<Record<string, string[]>>(loadCharFolders());
	const customFolders = $derived(customFoldersByChar[charId] ?? []);
	function saveCustomFolders(next: string[]) {
		customFoldersByChar = { ...customFoldersByChar, [charId]: next };
		try {
			localStorage.setItem(CHAR_FOLDERS_KEY, JSON.stringify(customFoldersByChar));
		} catch {
			// ignore storage failure
		}
	}
	async function createFolder() {
		const name = await promptText({
			title: $_("imagesPage.newFolderTitle"),
			message: $_("imagesPage.newFolderMsg"),
			input: { value: "", placeholder: $_("imagesPage.newFolderPlaceholder") },
			confirmLabel: $_("common.create"),
		});
		const clean = name?.trim().replace(/[\\/]+/g, "/").replace(/^\/+|\/+$/g, "");
		if (!clean) return;
		const full = assetPath.length ? `${assetPath.join("/")}/${clean}` : clean;
		if (!customFolders.includes(full)) saveCustomFolders([...customFolders, full]);
		viewMode = "folder";
	}
	async function moveAssetFolder(img: CharacterImage) {
		const f = await promptText({
			title: $_("chatPanel.folderPromptTitle"),
			message: $_("chatPanel.folderPromptMsg"),
			input: { value: img.folder, placeholder: $_("chatPanel.folderPlaceholder") },
			confirmLabel: $_("chatPanel.moveConfirm"),
		});
		if (f === null || f === undefined || f.trim() === img.folder) return;
		await library.updateImage(img, { folder: f.trim() });
	}
	function pickAsset(id: string) {
		const next = new Set(picked);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		picked = next;
	}
	async function removePickedAssets() {
		const list = assets.filter((a) => picked.has(a.id));
		if (!list.length) return;
		if (
			!(await confirmAction({
				title: $_("charGallery.deleteAssetTitle"),
				message: $_("chatPanel.deleteAssetsMsg", { values: { count: list.length } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		)
			return;
		for (const a of list) await library.removeImage(a);
		picked = new Set();
		selecting = false;
	}

	const assets = $derived(library.images[charId] ?? []);
	const zipJob = $derived(library.zipProgress[charId] ?? null);
	const zipPercent = $derived(zipJob && zipJob.total > 0 ? Math.min(100, Math.round((zipJob.done / zipJob.total) * 100)) : 0);
	const folders = $derived(
		[...new Set([...assets.map((a) => a.folder).filter(Boolean), ...customFolders])].sort((a, b) =>
			a.localeCompare(b, "ko", { numeric: true }),
		),
	);
	const activeVersion = $derived(library.assetVersion[charId] ?? null);
	const currentFolderKey = $derived(joinFolderPath(assetPath));
	const currentFolderActive = $derived(matchesAssetVersion(currentFolderKey, activeVersion));
	const ASSET_FILTERS = $derived([
		{ value: "all", label: $_("charGallery.filterAll", { values: { count: assets.length } }) },
		{ value: "on", label: $_("charGallery.filterOn") },
		{ value: "off", label: $_("charGallery.filterOff") },
		...(folders.length ? [{ value: "folder:", label: $_("charGallery.filterCommon") }, ...folders.map((f) => ({ value: `folder:${f}`, label: f }))] : []),
	]);
	const ASSET_SORTS = $derived([
		{ value: "order", label: $_("charGallery.sortOrder") },
		{ value: "name", label: $_("charGallery.sortKey") },
		{ value: "new", label: $_("charGallery.sortRecent") },
	]);

	const filteredAssets = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const stateFilters = selectedFilters.filter((f) => f === "on" || f === "off");
		const folderFilters = selectedFilters.filter((f) => f.startsWith("folder:"));
		const list = assets.filter((a) => {
			if (stateFilters.length && !stateFilters.some((f) => (f === "on" ? a.enabled : !a.enabled))) return false;
			if (folderFilters.length && !folderFilters.some((f) => (a.folder ?? "") === f.slice(7))) return false;
			return !q || a.key.toLowerCase().includes(q) || (a.folder ?? "").toLowerCase().includes(q);
		});
		if (assetSort === "name") return [...list].sort((a, b) => a.key.localeCompare(b.key, "ko"));
		if (assetSort === "new") return [...list].sort((a, b) => (b.createdAt ?? 0) - (a.createdAt ?? 0));
		return list;
	});

	const useFolderTree = $derived(viewMode === "folder" && !query.trim() && !selectedFilters.some((f) => f.startsWith("folder:")));
	const browsedAssets = $derived.by(() => {
		const base = browseFolder(filteredAssets, (a) => splitFolderPath(a.folder), assetPath);
		const existing = new Set(base.subfolders.map((f) => f.name.toLowerCase()));
		const extra = [...base.subfolders];
		const prefix = assetPath.map((s) => s.toLowerCase());
		for (const cf of customFolders) {
			const segs = splitFolderPath(cf);
			if (segs.length <= prefix.length) continue;
			if (!prefix.every((p, i) => segs[i].toLowerCase() === p)) continue;
			const child = segs[prefix.length];
			if (!existing.has(child.toLowerCase())) {
				existing.add(child.toLowerCase());
				extra.push({ name: child, path: [...assetPath, child], count: 0 });
			}
		}
		extra.sort((a, b) => a.name.localeCompare(b.name, "ko", { numeric: true }));
		return { subfolders: extra, directItems: base.directItems };
	});
	const visibleAssets = $derived(useFolderTree ? browsedAssets.directItems : filteredAssets);

	onMount(() => {
		if (!library.images[charId]) void library.loadImages(charId);
	});

	let lastCharId = "";
	$effect(() => {
		if (charId && lastCharId !== charId) {
			lastCharId = charId;
			assetPath = [];
			if (!library.images[charId]) void library.loadImages(charId);
		}
	});

	async function uploadAssets() {
		const paths = await pickFiles([IMAGE_FILES], true);
		if (!paths.length) return;
		await library.addImages(charId, paths);
		toasts.success($_("charGallery.uploadedToast", { values: { count: paths.length } }));
	}
	function notifyZipResult(res: { added: number; cancelled: boolean }) {
		if (res.cancelled) {
			toasts.info(
				res.added
					? `ZIP 가져오기를 취소했습니다 (${res.added}장 저장됨)`
					: "ZIP 가져오기를 취소했습니다",
			);
			return;
		}
		toasts.success(res.added ? $_("charGallery.zipImportedToast", { values: { count: res.added } }) : $_("chatPanel.zipEmpty"));
	}
	async function uploadZip() {
		if (zipJob) return;
		const [path] = await pickFiles([{ name: $_("charGallery.zipFileLabel"), extensions: ["zip"] }], false);
		if (!path) return;
		const res = await library.addImagesZip(charId, path);
		notifyZipResult(res);
	}
	$effect(() => {
		const cid = charId;
		if (sub === "assets") {
			return drops.register({
				priority: 3,
				label: $_("chatPanel.dropAssetLabel"),
				hint: $_("chatPanel.dropAssetHint"),
				accept: (f) => isImage(f) || extOf(f) === "zip",
				ondrop: async (files) => {
					const imgs = files.filter(isImage);
					const zips = files.filter((f) => extOf(f) === "zip");
					if (imgs.length) {
						const paths = await Promise.all(imgs.map((f) => storeFile(f)));
						await library.addImages(cid, paths);
						toasts.success($_("charGallery.uploadedToast", { values: { count: paths.length } }));
					}
					for (const z of zips) {
						const path = await storeFile(z);
						const res = await library.addImagesZip(cid, path);
						notifyZipResult(res);
					}
				},
			});
		}
		return dropPaths({
			priority: 3,
			label: $_("characterPage.dropPhotosLabel"),
			hint: $_("characterPage.dropPhotosHint"),
			onpaths: (paths) => photosView?.addPhotoPaths(paths),
		});
	});
	async function renameAsset(img: CharacterImage) {
		const next = await promptText({
			title: $_("charGallery.renameTitle"),
			message: $_("charGallery.renameMsg"),
			input: { value: img.key, placeholder: $_("charGallery.renamePlaceholder") },
			confirmLabel: $_("common.save"),
		});
		if (next?.trim() && next.trim() !== img.key) {
			await library.updateImage(img, { key: next.trim() });
		}
	}
	async function removeAsset(img: CharacterImage) {
		if (
			!(await confirmAction({
				title: $_("charGallery.deleteAssetTitle"),
				message: $_("charGallery.deleteAssetMsg", { values: { key: img.key } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		)
			return;
		await library.removeImage(img);
	}

	const assetPager = new Pager();
	$effect(() => {
		void charId;
		void query;
		void selectedFilters;
		void assetSort;
		void viewMode;
		void assetPath;
		assetPager.reset();
	});
</script>

<div class="gallery-wrap">
	<div class="bar">
		<Segmented
			label={$_("charGallery.kindAria")}
			bind:value={sub}
			options={[
				{ value: "photos", label: $_("charGallery.tabPhotos", { values: { count: photoCount } }) },
				{ value: "assets", label: $_("charGallery.tabAssets", { values: { count: assets.length } }) },
			]}
		/>
		<div class="right">
			{#if sub === "assets"}
				<ListToolbar bind:query multiFilter bind:selectedFilters bind:sort={assetSort} bind:selecting placeholder={$_("charGallery.searchAssetPlaceholder")} filters={ASSET_FILTERS} sorts={ASSET_SORTS} canSelect={!!assets.length}>
					<IconButton size="sm" label={viewMode === "folder" ? $_("imagesPage.viewAll") : $_("imagesPage.viewFolders")} active={viewMode === "folder"} onclick={() => (viewMode = viewMode === "folder" ? "flat" : "folder")}>
						{#if viewMode === "folder"}<FolderTree />{:else}<LayoutGrid />{/if}
					</IconButton>
					<IconButton size="sm" label={$_("imagesPage.newFolderTitle")} onclick={createFolder}><FolderPlus /></IconButton>
					<Button size="sm" variant="secondary" disabled={Boolean(zipJob)} onclick={uploadZip}>{#snippet icon()}<FolderArchive />{/snippet}ZIP</Button>
					<Button size="sm" variant="primary" onclick={uploadAssets}>{#snippet icon()}<ImagePlus />{/snippet}{$_("charGallery.addAssetBtn")}</Button>
				</ListToolbar>
			{:else}
				<Button size="sm" variant="primary" onclick={() => void photosView?.addPhotos()}>{#snippet icon()}<ImagePlus />{/snippet}{$_("characterPage.addPhotos")}</Button>
			{/if}
		</div>
	</div>

	{#if sub === "assets"}
		{#if zipJob}
			<div class="zip-progress" role="status" aria-live="polite">
				<div class="zip-progress-head">
					<span>
						{#if zipJob.total > 0}
							ZIP 가져오는 중 · {zipJob.done} / {zipJob.total} ({zipPercent}%)
						{:else}
							ZIP 파일 분석 중...
						{/if}
					</span>
					<Button size="sm" variant="ghost" onclick={() => void library.cancelImagesZip(charId)}>취소</Button>
				</div>
				<div class="zip-progress-track">
					<div class="zip-progress-fill" style:width={`${zipJob.total > 0 ? zipPercent : 15}%`}></div>
				</div>
			</div>
		{/if}
		{#if selecting}
			<SelectBar count={picked.size} unit={$_("common.unitImage")} onall={() => (picked = new Set(visibleAssets.map((a) => a.id)))} onclear={() => (picked = new Set())} ondelete={removePickedAssets} />
		{/if}
		{#if folders.length && useFolderTree}
			<div class="folder-toolbar">
				<nav class="crumb-nav" aria-label={$_("charGallery.assetVersionLabel")}>
					<button type="button" class="crumb-btn" class:cur={!assetPath.length} onclick={() => (assetPath = [])}>{$_("charGallery.defaultFolderOption")}</button>
					{#each assetPath as seg, i (i)}
						<ChevronRight class="crumb-sep" />
						<button type="button" class="crumb-btn" class:cur={i === assetPath.length - 1} onclick={() => (assetPath = assetPath.slice(0, i + 1))}>{seg}</button>
					{/each}
				</nav>
				<div class="ver-ctrl">
					{#if currentFolderActive}
						<Badge tone="accent">{$_("charGallery.activeFolderBadge")}</Badge>
					{:else}
						<Button size="sm" variant="secondary" onclick={() => void library.setAssetVersion(charId, currentFolderKey || null)}>{$_("charGallery.useThisFolderBtn")}</Button>
					{/if}
					<label class="ver-select">
						<span>{$_("charGallery.assetVersionLabel")}</span>
						<Select
							value={activeVersion ?? ""}
							options={[{ value: "", label: $_("charGallery.defaultFolderOption") }, ...folders.map((f) => ({ value: f, label: f }))]}
							aria-label={$_("charGallery.assetVersionLabel")}
							onchange={(e) => {
								const next = e.currentTarget.value || null;
								void library.setAssetVersion(charId, next);
								assetPath = splitFolderPath(next);
							}}
						/>
					</label>
				</div>
			</div>
		{/if}
		{#if useFolderTree && browsedAssets.subfolders.length}
			<div class="folder-grid">
				{#each browsedAssets.subfolders as f (f.name)}
					{@const fKey = joinFolderPath(f.path)}
					{@const isActive = matchesAssetVersion(fKey, activeVersion)}
					<button type="button" class="folder-card" class:active={isActive} onclick={() => (assetPath = f.path)}>
						<div class="folder-thumb">
							{#if f.preview && imageSrc(f.preview, true)}
								<img src={imageSrc(f.preview, true)} alt="" loading="lazy" />
							{:else}
								<Folder />
							{/if}
						</div>
						<div class="folder-meta">
							<b title={f.name}><Folder />{f.name}</b>
							<div class="bot-row">
								<small>{f.count}</small>
								{#if isActive}<Badge tone="accent">{$_("charGallery.activeFolderBadge")}</Badge>{/if}
							</div>
						</div>
					</button>
				{/each}
			</div>
		{/if}
		{#if visibleAssets.length}
			<div class="grid">
				{#each assetPager.take(visibleAssets) as img (img.id)}
					<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
					<div class="card" class:off={!img.enabled || !matchesAssetVersion(img.folder, activeVersion)} class:picked={selecting && picked.has(img.id)} onclick={() => selecting && pickAsset(img.id)}>
						<div class="thumb">
							{#if imageSrc(img)}
								<img src={imageSrc(img)} alt={img.key} loading="lazy" />
							{/if}
						</div>
						<div class="meta">
							<div class="top-row">
								<b title={img.key}>{img.key}</b>
								<Switch checked={img.enabled} label={$_("charGallery.enableAria", { values: { key: img.key } })} hideLabel onchange={(v) => void library.updateImage(img, { enabled: v })} />
							</div>
							<div class="bot-row">
								{#if img.folder && !useFolderTree}<Badge>{img.folder}</Badge>{:else}<span></span>{/if}
								<div class="acts">
									<IconButton size="sm" label={$_("chatPanel.folderPromptTitle")} onclick={() => void moveAssetFolder(img)}><FolderInput /></IconButton>
									<IconButton size="sm" label={$_("charGallery.renameKeyAria")} onclick={() => void renameAsset(img)}><Pencil /></IconButton>
									<IconButton size="sm" variant="danger" label={$_("common.delete")} onclick={() => void removeAsset(img)}><Trash2 /></IconButton>
								</div>
							</div>
						</div>
					</div>
				{/each}
				<ShowMore pager={assetPager} total={visibleAssets.length} />
			</div>
		{:else if !(useFolderTree && browsedAssets.subfolders.length)}
			<EmptyState title={assets.length ? (useFolderTree ? $_("charGallery.folderEmptyHint") : $_("charGallery.noResults")) : $_("charGallery.noAssetsTitle")} description={$_("charGallery.noAssetsDesc")} />
		{/if}
	{:else if character}
		<CharacterPhotos bind:this={photosView} {character} hideHeader />
	{/if}
</div>

<style>
	.gallery-wrap {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		margin-top: var(--space-4);
	}
	.bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		flex-wrap: wrap;
	}
	.right {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
		gap: var(--space-3);
	}
	.card {
		display: flex;
		flex-direction: column;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		overflow: hidden;
	}
	.card.off {
		opacity: 0.55;
	}
	.card.picked {
		border-color: var(--accent);
		box-shadow: 0 0 0 2px var(--accent);
	}
	.thumb {
		aspect-ratio: 3 / 4;
		background: var(--bg-sunken);
		overflow: hidden;
	}
	.thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	.meta {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: var(--space-2) var(--space-3);
		min-width: 0;
	}
	.top-row,
	.bot-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-1);
		min-width: 0;
	}
	.meta b {
		font-size: var(--text-sm);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.acts {
		display: flex;
		align-items: center;
		gap: 2px;
		flex: none;
	}
	.folder-toolbar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		flex-wrap: wrap;
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.crumb-nav {
		display: flex;
		align-items: center;
		gap: 4px;
		flex-wrap: wrap;
		min-width: 0;
	}
	.crumb-nav :global(.crumb-sep) {
		width: 14px;
		height: 14px;
		color: var(--text-faint);
	}
	.crumb-btn {
		border: none;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		padding: 2px 6px;
		border-radius: var(--radius-sm);
		cursor: pointer;
	}
	.crumb-btn:hover {
		background: var(--bg-sunken);
		color: var(--text);
	}
	.crumb-btn.cur {
		color: var(--text);
		font-weight: 600;
	}
	.ver-ctrl {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.ver-select {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.folder-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
		gap: var(--space-3);
	}
	.folder-card {
		display: flex;
		flex-direction: column;
		padding: 0;
		text-align: left;
		font: inherit;
		color: inherit;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		overflow: hidden;
		cursor: pointer;
		transition: border-color 0.15s ease;
	}
	.folder-card:hover {
		border-color: var(--accent);
	}
	.folder-card.active {
		border-color: var(--accent);
		box-shadow: 0 0 0 1px var(--accent-soft);
	}
	.folder-thumb {
		aspect-ratio: 16 / 10;
		background: var(--bg-sunken);
		display: grid;
		place-items: center;
		overflow: hidden;
		color: var(--text-faint);
	}
	.folder-thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	.folder-meta {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: var(--space-2) var(--space-3);
		min-width: 0;
	}
	.folder-meta b {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--text-sm);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.folder-meta b :global(svg) {
		width: 15px;
		height: 15px;
		flex: none;
		color: var(--accent);
	}
	.folder-meta small {
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.zip-progress {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.zip-progress-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		font-size: var(--text-sm);
		color: var(--text);
	}
	.zip-progress-track {
		height: 6px;
		border-radius: var(--radius-pill, 999px);
		background: var(--bg-sunken);
		overflow: hidden;
	}
	.zip-progress-fill {
		height: 100%;
		background: var(--accent);
		transition: width 0.2s ease;
	}
</style>
