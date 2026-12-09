<script lang="ts">
	import { _ } from "svelte-i18n";
	// 캐릭터 상세 > 갤러리 탭: 캐릭터 에셋 관리 + 이 캐릭터 대화에서 생성된 이미지 관리
	import { onMount } from "svelte";
	import { ChevronRight, Folder, FolderArchive, FolderInput, FolderPlus, FolderTree, ImagePlus, LayoutGrid, MessageSquare, Pencil, Trash2 } from "@lucide/svelte";
	import type { GeneratedImage_Serialize as GeneratedImage } from "$ipc/bindings";
	import { Badge, Button, EmptyState, IconButton, ListToolbar, Segmented, Select, SelectBar, Spinner, Switch, ShowMore, Pager } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { relative } from "$shared/time";
	import { nav } from "$app/nav.svelte";
	import { browseFolder, joinFolderPath, matchesAssetVersion, splitFolderPath } from "$shared/utils/assetFolders";
	import { library, type CharacterImage } from "./library.svelte";
	import CharacterPhotos from "./CharacterPhotos.svelte";

	let { charId }: { charId: string } = $props();

	// 캐릭터 이미지가 먼저 (M50-6)
	let sub = $state<"assets" | "photos" | "generated">("photos");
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
	let genSort = $state("new");
	let genImages = $state<GeneratedImage[]>([]);
	let genLoading = $state(false);
	let genLoadedFor = "";

	$effect(() => {
		if (!selecting) picked = new Set();
	});

	// 관리용 빈 폴더 보관 (에셋이 들어가기 전에도 폴더가 보이도록)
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
		} catch {}
	}
	async function createFolder() {
		const name = await promptText({ title: $_("imagesPage.newFolderTitle"), message: $_("imagesPage.newFolderMsg"), input: { value: "", placeholder: $_("imagesPage.newFolderPlaceholder") }, confirmLabel: $_("common.create") });
		const clean = name?.trim().replace(/[\\/]+/g, "/").replace(/^\/+|\/+$/g, "");
		if (!clean) return;
		const full = assetPath.length ? `${assetPath.join("/")}/${clean}` : clean;
		if (!customFolders.includes(full)) saveCustomFolders([...customFolders, full]);
		viewMode = "folder";
	}
	async function moveAssetFolder(img: CharacterImage) {
		const f = await promptText({ title: $_("chatPanel.folderPromptTitle"), message: $_("chatPanel.folderPromptMsg"), input: { value: img.folder, placeholder: $_("chatPanel.folderPlaceholder") }, confirmLabel: $_("chatPanel.moveConfirm") });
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
		if (!(await confirmAction({ title: $_("charGallery.deleteAssetTitle"), message: $_("chatPanel.deleteAssetsMsg", { values: { count: list.length } }), confirmLabel: $_("common.delete"), danger: true }))) return;
		for (const a of list) await library.removeImage(a);
		picked = new Set();
		selecting = false;
	}

	const assets = $derived(library.images[charId] ?? []);
	const convIds = $derived(new Set(library.conversations.filter((c) => c.characterId === charId).map((c) => c.id)));
	const folders = $derived([...new Set([...assets.map((a) => a.folder).filter(Boolean), ...customFolders])].sort((a, b) => a.localeCompare(b, "ko", { numeric: true })));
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
	const GEN_SORTS = $derived([
		{ value: "new", label: $_("charGallery.genSortNew") },
		{ value: "old", label: $_("charGallery.genSortOld") },
		{ value: "name", label: $_("charGallery.genSortName") },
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
		if (assetSort === "new") return [...list].sort((a, b) => b.createdAt - a.createdAt);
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

	const charGenImages = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const list = genImages
			.filter((i) => !i.readonly && ((i.conversationId && convIds.has(i.conversationId)) || i.album === `character:${charId}`))
			.filter((i) => !q || (i.name ?? "").toLowerCase().includes(q) || i.prompt.toLowerCase().includes(q));
		if (genSort === "old") return [...list].sort((a, b) => a.createdAt - b.createdAt);
		if (genSort === "name") return [...list].sort((a, b) => (a.name || a.prompt || "").localeCompare(b.name || b.prompt || "", "ko"));
		return [...list].sort((a, b) => b.createdAt - a.createdAt);
	});

	async function loadGenerated() {
		genLoading = true;
		try {
			genImages = await call(commands.listAllImages(), { source: "character", silent: true }).catch(() => []);
			genLoadedFor = charId;
		} finally {
			genLoading = false;
		}
	}

	onMount(() => {
		if (!library.images[charId]) void library.loadImages(charId);
		void loadGenerated();
	});

	$effect(() => {
		if (charId && genLoadedFor !== charId) {
			assetPath = [];
			if (!library.images[charId]) void library.loadImages(charId);
			void loadGenerated();
		}
	});

	async function uploadAssets() {
		const paths = await pickFiles([IMAGE_FILES], true);
		if (!paths.length) return;
		await library.addImages(charId, paths);
		toasts.success($_("charGallery.uploadedToast", { values: { count: paths.length } }));
	}
	async function uploadZip() {
		const [path] = await pickFiles([{ name: $_("charGallery.zipFileLabel"), extensions: ["zip"] }], false);
		if (!path) return;
		const n = await library.addImagesZip(charId, path);
		toasts.success($_("charGallery.zipImportedToast", { values: { count: n } }));
	}
	async function renameAsset(img: CharacterImage) {
		const next = await promptText({ title: $_("charGallery.renameTitle"), message: $_("charGallery.renameMsg"), input: { value: img.key, placeholder: $_("charGallery.renamePlaceholder") }, confirmLabel: $_("common.save") });
		if (next?.trim() && next.trim() !== img.key) {
			await library.updateImage(img, { key: next.trim() });
		}
	}
	async function removeAsset(img: CharacterImage) {
		if (!(await confirmAction({ title: $_("charGallery.deleteAssetTitle"), message: $_("charGallery.deleteAssetMsg", { values: { key: img.key } }), confirmLabel: $_("common.delete"), danger: true }))) return;
		await library.removeImage(img);
	}
	async function removeGenerated(img: GeneratedImage) {
		if (!(await confirmAction({ title: $_("charGallery.deleteGenTitle"), message: $_("charGallery.deleteGenMsg"), confirmLabel: $_("common.delete"), danger: true }))) return;
		await call(commands.deleteGeneratedImage(img.path), { source: "character" });
		genImages = genImages.filter((x) => x.path !== img.path);
		toasts.success($_("charGallery.deletedImgToast"));
	}
	// 나눠 그리기 (1-K-4, Q7): 처음 몇 개만 그리고 끝에서 더. 거르기·찾기가 바뀌면 처음부터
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
	const genPager = new Pager();
	$effect(() => {
		void charId;
		genPager.reset();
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
				{ value: "generated", label: $_("charGallery.tabGenerated", { values: { count: charGenImages.length } }) },
			]}
		/>
		<div class="right">
			{#if sub === "assets"}
				<ListToolbar bind:query multiFilter bind:selectedFilters bind:sort={assetSort} bind:selecting placeholder={$_("charGallery.searchAssetPlaceholder")} filters={ASSET_FILTERS} sorts={ASSET_SORTS} canSelect={!!assets.length}>
					<IconButton size="sm" label={viewMode === "folder" ? $_("imagesPage.viewAll") : $_("imagesPage.viewFolders")} active={viewMode === "folder"} onclick={() => (viewMode = viewMode === "folder" ? "flat" : "folder")}>
						{#if viewMode === "folder"}<FolderTree />{:else}<LayoutGrid />{/if}
					</IconButton>
					<IconButton size="sm" label={$_("imagesPage.newFolderTitle")} onclick={createFolder}><FolderPlus /></IconButton>
					<Button size="sm" variant="secondary" onclick={uploadZip}>{#snippet icon()}<FolderArchive />{/snippet}ZIP</Button>
					<Button size="sm" variant="primary" onclick={uploadAssets}>{#snippet icon()}<ImagePlus />{/snippet}{$_("charGallery.addAssetBtn")}</Button>
				</ListToolbar>
			{:else if sub === "photos"}
				<Button size="sm" variant="primary" onclick={() => photosView?.addPhotos()}>{#snippet icon()}<ImagePlus />{/snippet}{$_("characterPage.addPhotos")}</Button>
			{:else}
				<ListToolbar bind:query bind:sort={genSort} placeholder={$_("charGallery.searchGenPlaceholder")} sorts={GEN_SORTS} />
			{/if}
		</div>
	</div>

	{#if sub === "assets"}
		{#if selecting}
			<SelectBar count={picked.size} unit={$_("common.unitImage")} onall={() => (picked = new Set(visibleAssets.map((a) => a.id)))} onclear={() => (picked = new Set())} ondelete={removePickedAssets} />
		{/if}
		{#if folders.length && useFolderTree}
			<div class="folder-toolbar">
				<nav class="crumb-nav" aria-label={$_("charGallery.assetVersionLabel")}>
					<button class="crumb-btn" class:cur={!assetPath.length} onclick={() => (assetPath = [])}>{$_("charGallery.defaultFolderOption")}</button>
					{#each assetPath as seg, i (i)}
						<ChevronRight class="crumb-sep" />
						<button class="crumb-btn" class:cur={i === assetPath.length - 1} onclick={() => (assetPath = assetPath.slice(0, i + 1))}>{seg}</button>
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
					<button class="folder-card" class:active={isActive} onclick={() => (assetPath = f.path)}>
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
					<div class="card" class:off={!img.enabled || !matchesAssetVersion(img.folder, activeVersion)} class:picked={selecting && picked.has(img.id)} onclick={() => selecting && pickAsset(img.id)}>
						<div class="thumb">
							{#if imageSrc(img)}
								<img src={imageSrc(img)} alt={img.key} loading="lazy" />
							{/if}
						</div>
						<div class="meta">
							<div class="top-row">
								<b title={img.key}>{img.key}</b>
								<Switch checked={img.enabled} label={$_("charGallery.enableAria", { values: { key: img.key } })} hideLabel onchange={(v) => library.updateImage(img, { enabled: v })} />
							</div>
							<div class="bot-row">
								{#if img.folder && !useFolderTree}<Badge>{img.folder}</Badge>{:else}<span></span>{/if}
								<div class="acts">
									<IconButton size="sm" label={$_("chatPanel.folderPromptTitle")} onclick={() => moveAssetFolder(img)}><FolderInput /></IconButton>
									<IconButton size="sm" label={$_("charGallery.renameKeyAria")} onclick={() => renameAsset(img)}><Pencil /></IconButton>
									<IconButton size="sm" variant="danger" label={$_("common.delete")} onclick={() => removeAsset(img)}><Trash2 /></IconButton>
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
	{:else if sub === "photos"}
		{#if character}
			<CharacterPhotos bind:this={photosView} {character} hideHeader />
		{/if}
	{:else if genLoading && !genImages.length}
		<div class="center"><Spinner /></div>
	{:else if charGenImages.length}
		<div class="grid">
			{#each genPager.take(charGenImages) as img (img.path)}
				<div class="card">
					<div class="thumb">
						<img src={fileSrc(img.path)} alt={img.name || img.prompt || $_("charGallery.genAlt")} loading="lazy" />
					</div>
					<div class="meta">
						<b title={img.name || img.prompt}>{img.name || img.prompt || $_("charGallery.genAlt")}</b>
						<div class="bot-row">
							<small>{relative(img.createdAt)}</small>
							<div class="acts">
								{#if img.conversationId}
									<IconButton size="sm" label={$_("charGallery.goConvAria")} onclick={() => nav.go({ page: "character", charId, convId: img.conversationId ?? undefined })}><MessageSquare /></IconButton>
								{/if}
								<IconButton size="sm" variant="danger" label={$_("common.delete")} onclick={() => removeGenerated(img)}><Trash2 /></IconButton>
							</div>
						</div>
					</div>
				</div>
			{/each}
			<ShowMore pager={genPager} total={charGenImages.length} />
		</div>
	{:else}
		<EmptyState title={query.trim() ? $_("charGallery.noResults") : $_("charGallery.noGenTitle")} description={$_("charGallery.noGenDesc")} />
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
	.center {
		display: grid;
		place-items: center;
		padding: var(--space-8);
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
	.meta small {
		font-size: var(--text-xs);
		color: var(--text-faint);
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
</style>
