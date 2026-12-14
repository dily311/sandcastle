<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ArrowUpDown, Check, Eye, EyeOff, FileArchive, Folder, ImagePlus, Pencil, Trash2 } from "@lucide/svelte";
	import { drops, extOf, isImage, storeFile } from "$/app/drop.svelte";
	import { splitAssetKey } from "$/features/character/castLook";
	import { castStore } from "$/features/character/castStore.svelte";
	import { library, type CharacterImage } from "$/features/character/library.svelte";
	import { IMAGE_FILES, pickFiles, ZIP_FILES } from "$shared/ipc/dialog";
	import { imageSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Button, ContextMenu, IconButton, Select, Spinner, type MenuItem } from "$shared/ui";
	import { browseFolder, matchesAssetVersion, splitFolderPath } from "$shared/utils/assetFolders";

	let { characterId, storyId = null }: { characterId: string | null; storyId?: string | null } = $props();

	$effect(() => {
		if (characterId && !library.images[characterId]) {
			void library.loadImages(characterId).catch(() => {});
		}
	});
	$effect(() => {
		if (storyId) castStore.ensure(storyId, characterId);
	});

	const assets = $derived(characterId ? (library.images[characterId] ?? []) : []);
	const mainName = $derived(library.character(characterId)?.name ?? "");
	const castNames = $derived((storyId ? (castStore.byStory[storyId] ?? []) : []).map((m) => m.name));

	function personOf(a: CharacterImage): string | null {
		const names = [mainName, ...castNames];
		const s = splitAssetKey(a.key, names);
		return s && s.index > 0 ? names[s.index] : null;
	}

	const people = $derived(castNames.filter((n) => assets.some((a) => personOf(a) === n)));
	let person = $state("*");
	$effect(() => {
		void characterId;
		person = "*";
	});
	const personAssets = $derived(person === "*" ? assets : assets.filter((a) => (personOf(a) ?? "") === person));
	const folders = $derived(
		[...new Set(assets.map((a) => a.folder).filter(Boolean))].sort((a, b) =>
			a.localeCompare(b, "ko", { numeric: true }),
		),
	);
	const version = $derived(characterId ? (library.assetVersion[characterId] ?? null) : null);
	const inUse = (a: CharacterImage) => matchesAssetVersion(a.folder, version);

	let assetPath = $state<string[]>([]);
	$effect(() => {
		void characterId;
		assetPath = [];
	});

	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	let menuItems: MenuItem[] = $state([]);

	const assetInfo = (a: CharacterImage) => [
		{ label: $_("chatPanel.infoKey"), value: `<cg>${a.key}</cg>` },
		{ label: $_("chatPanel.infoToAi"), value: a.enabled ? $_("chatPanel.infoSend") : $_("chatPanel.infoNoSend") },
		{ label: $_("chatPanel.infoVersion"), value: a.folder || $_("chatPanel.infoCommon") },
	];

	async function moveAsset(a: CharacterImage) {
		const f = await promptText({
			title: $_("chatPanel.folderPromptTitle"),
			message: $_("chatPanel.folderPromptMsg"),
			input: { value: a.folder, placeholder: $_("chatPanel.folderPlaceholder") },
			confirmLabel: $_("chatPanel.moveConfirm"),
		});
		if (f === null || f === undefined || f.trim() === a.folder) return;
		await library.updateImage(a, { folder: f.trim() });
	}

	async function renameAsset(a: CharacterImage) {
		const key = await promptText({
			title: $_("chatPanel.renameKeyTitle"),
			message: $_("chatPanel.renameKeyMsg"),
			input: { value: a.key },
			confirmLabel: $_("chatPanel.renameConfirm"),
		});
		if (!key || key === a.key) return;
		await library.updateImage(a, { key });
		const now = assets.find((x) => x.id === a.id);
		if (now && imageViewer.current?.src === imageSrc(a)) {
			imageViewer.patch({ name: now.key, info: assetInfo(now) });
		}
	}

	async function deleteAsset(a: CharacterImage) {
		if (
			!(await confirmAction({
				title: $_("chatPanel.deleteAssetTitle"),
				message: $_("chatPanel.deleteAssetMsg", { values: { key: a.key } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		) {
			return;
		}
		await library.removeImage(a);
		imageViewer.close();
	}

	function openAsset(a: CharacterImage) {
		const src = imageSrc(a);
		if (src) {
			imageViewer.open({
				src,
				name: a.key,
				rename: () => renameAsset(a),
				remove: () => deleteAsset(a),
				info: assetInfo(a),
			});
		}
	}

	function assetMenu(e: MouseEvent, a: CharacterImage) {
		e.preventDefault();
		menuItems = [
			{
				label: a.enabled ? $_("chatPanel.hideFromAi") : $_("chatPanel.sendToAi"),
				icon: a.enabled ? EyeOff : Eye,
				onselect: () => void library.updateImage(a, { enabled: !a.enabled }),
			},
			{ label: $_("chatPanel.renameKeyTitle"), icon: Pencil, onselect: () => void renameAsset(a) },
			{
				label: a.folder ? $_("chatPanel.moveVersion", { values: { folder: a.folder } }) : $_("chatPanel.setVersion"),
				icon: Folder,
				onselect: () => void moveAsset(a),
			},
			{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void deleteAsset(a) },
		];
		menu = { x: e.clientX, y: e.clientY };
	}

	let busy = $state<string | null>(null);
	const zipJob = $derived(characterId ? (library.zipProgress[characterId] ?? null) : null);
	const zipDone = (res: { added: number; cancelled: boolean }) => {
		if (res.cancelled) {
			toasts.info(
				res.added
					? `ZIP 가져오기를 취소했습니다 (${res.added}장 저장됨)`
					: "ZIP 가져오기를 취소했습니다",
			);
			return;
		}
		toasts.success(res.added ? $_("chatPanel.zipDone", { values: { count: res.added } }) : $_("chatPanel.zipEmpty"));
	};

	async function addImages() {
		if (!characterId) return;
		const paths = await pickFiles([IMAGE_FILES]);
		if (!paths.length) return;
		busy = $_("chatPanel.addingImages", { values: { count: paths.length } });
		try {
			await library.addImages(characterId, paths);
		} finally {
			busy = null;
		}
	}

	async function addZip() {
		if (!characterId || zipJob) return;
		const [zip] = await pickFiles([ZIP_FILES], false);
		if (!zip) return;
		busy = $_("chatPanel.convertingZip");
		try {
			zipDone(await library.addImagesZip(characterId, zip));
		} finally {
			busy = null;
		}
	}

	const panelZone = () => document.querySelector(".side-panel, .sheet");
	$effect(() => {
		const charId = characterId;
		if (!charId) return;
		return drops.register({
			priority: 2,
			zone: panelZone,
			label: $_("chatPanel.dropAssetLabel"),
			hint: $_("chatPanel.dropAssetHint"),
			accept: (f) => isImage(f) || extOf(f) === "zip",
			ondrop: async (files) => {
				busy = $_("chatPanel.movingFiles");
				try {
					const imgs = files.filter(isImage);
					if (imgs.length) {
						const paths = await Promise.all(imgs.map((f) => storeFile(f)));
						busy = $_("chatPanel.addingImages", { values: { count: paths.length } });
						await library.addImages(charId, paths);
					}
					for (const z of files.filter((f) => extOf(f) === "zip")) {
						busy = $_("chatPanel.movingZip", { values: { name: z.name } });
						const path = await storeFile(z);
						busy = $_("chatPanel.convertingZip");
						zipDone(await library.addImagesZip(charId, path));
					}
				} finally {
					busy = null;
				}
			},
		});
	});

	let assetSort = $state<"order" | "name" | "new">("order");
	const sortedAssets = $derived(
		assetSort === "name"
			? [...personAssets].sort((a, b) => a.key.localeCompare(b.key, "ko"))
			: assetSort === "new"
				? [...personAssets].sort((a, b) => (b.createdAt ?? 0) - (a.createdAt ?? 0))
				: personAssets,
	);
	const browsedAssets = $derived(browseFolder(sortedAssets, (a) => splitFolderPath(a.folder), assetPath));

	let assetPicking = $state(false);
	let assetPicked = $state<Set<string>>(new Set());

	function pickAsset(a: CharacterImage) {
		const next = new Set(assetPicked);
		if (next.has(a.id)) next.delete(a.id);
		else next.add(a.id);
		assetPicked = next;
	}

	async function removePickedAssets() {
		const list = assets.filter((a) => assetPicked.has(a.id));
		if (!list.length) return;
		if (
			!(await confirmAction({
				title: $_("chatPanel.deleteAssetTitle"),
				message: $_("chatPanel.deleteAssetsMsg", { values: { count: list.length } }),
				confirmLabel: $_("chatPanel.deleteCountBtn", { values: { count: list.length } }),
				danger: true,
			}))
		) {
			return;
		}
		for (const a of list) await library.removeImage(a);
		assetPicked = new Set();
		assetPicking = false;
	}

	function assetSortMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const opts = [
			{ v: "order", l: $_("chatPanel.sortOrder") },
			{ v: "new", l: $_("chatPanel.sortNew") },
			{ v: "name", l: $_("chatPanel.sortName") },
		] as const;
		menuItems = opts.map((o) => ({
			label: o.l,
			icon: assetSort === o.v ? Check : undefined,
			onselect: () => (assetSort = o.v),
		}));
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}
</script>

<div class="panel-body">
	{#if zipJob && characterId}
		<div class="abusy" role="status">
			<Spinner />
			<span>{zipJob.total > 0 ? `ZIP ${zipJob.done}/${zipJob.total}` : $_("chatPanel.convertingZip")}</span>
			<Button size="sm" variant="ghost" onclick={() => void library.cancelImagesZip(characterId)}>취소</Button>
		</div>
	{:else if busy}
		<p class="abusy" role="status"><Spinner />{busy}</p>
	{/if}
	{#if folders.length && characterId}
		<label class="row">
			<span>{$_("chatPanel.assetVersionLabel")}</span>
			<Select
				value={version ?? ""}
				options={[{ value: "", label: $_("chatPanel.defaultFolderOption") }, ...folders.map((f) => ({ value: f, label: f }))]}
				aria-label={$_("chatPanel.assetVersionAria")}
				onchange={(e) => {
					const next = e.currentTarget.value || null;
					void library.setAssetVersion(characterId, next);
					assetPath = splitFolderPath(next);
				}}
			/>
		</label>
	{/if}
	{#if people.length}
		<div class="people" role="group" aria-label={$_("chatPanel.personAria")}>
			{#each [{ v: "*", l: $_("chatPanel.personAll") }, { v: "", l: mainName }, ...people.map((n) => ({ v: n, l: n }))] as o (o.v)}
				<button type="button" class="chip" class:on={person === o.v} aria-pressed={person === o.v} onclick={() => (person = o.v)}>{o.l}</button>
			{/each}
		</div>
	{/if}
	<div class="atools">
		<span class="faint">{$_("chatPanel.assetsCountHint", { values: { count: browsedAssets.directItems.length } })}</span>
		<IconButton label={$_("chatPanel.sortAria")} size="sm" onclick={assetSortMenu}><ArrowUpDown /></IconButton>
		<IconButton
			label={$_("chatPanel.multiDeleteAria")}
			size="sm"
			active={assetPicking}
			disabled={!browsedAssets.directItems.length}
			onclick={() => {
				assetPicking = !assetPicking;
				assetPicked = new Set();
			}}
		>
			<Trash2 />
		</IconButton>
		<IconButton label={$_("chatPanel.importImagesAria")} size="sm" disabled={!characterId} onclick={() => void addImages()}><ImagePlus /></IconButton>
		<IconButton label={$_("chatPanel.importZipAria")} size="sm" disabled={!characterId || Boolean(zipJob)} onclick={() => void addZip()}><FileArchive /></IconButton>
	</div>
	{#if assetPicking}
		<div class="apick">
			<button type="button" class="link" onclick={() => (assetPicked = new Set(browsedAssets.directItems.map((a) => a.id)))}>
				{$_("chatPanel.selectAll")}
			</button>
			{#if assetPicked.size}
				<button type="button" class="link" onclick={() => (assetPicked = new Set())}>
					{$_("settings.dataSec.deselectAll")}
				</button>
			{/if}
			<span class="sp"></span>
			<Button size="sm" variant="danger" disabled={!assetPicked.size} onclick={() => void removePickedAssets()}>
				{#snippet icon()}<Trash2 />{/snippet}
				{$_("chatPanel.deleteCountBtn", { values: { count: assetPicked.size } })}
			</Button>
		</div>
	{/if}
	{#if assets.length}
		{#if browsedAssets.directItems.length}
			<div class="agrid">
				{#each browsedAssets.directItems as a (a.id)}
					<button
						type="button"
						class="tile"
						class:off={!a.enabled || !inUse(a)}
						class:picked={assetPicked.has(a.id)}
						title={a.enabled ? a.key : $_("chatPanel.assetHiddenTitle", { values: { key: a.key } })}
						onclick={() => (assetPicking ? pickAsset(a) : openAsset(a))}
						oncontextmenu={(e) => assetMenu(e, a)}
					>
						<span class="thumb">
							<img src={imageSrc(a, true)} alt="" loading="lazy" />
							{#if !a.enabled}<EyeOff />{/if}
						</span>
						{#if personOf(a)}<span class="who">{personOf(a)}</span>{/if}
						<span class="key">{a.key}</span>
					</button>
				{/each}
			</div>
		{:else if !browsedAssets.subfolders.length}
			<p class="none">{$_("chatPanel.folderEmptyHint")}</p>
		{/if}
	{:else}
		<p class="none">{$_("chatPanel.noAssetsHint")}</p>
	{/if}
	<ContextMenu at={menu} items={menuItems} label={$_("chatPanel.assetMenuAria")} onclose={() => (menu = null)} />
</div>

<style>
	.people {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.chip {
		padding: 2px var(--space-2);
		border: 1px solid var(--border);
		border-radius: 999px;
		background: none;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.chip.on {
		border-color: var(--accent);
		color: var(--accent);
	}
	.who {
		position: absolute;
		top: 4px;
		left: 4px;
		max-width: calc(100% - 8px);
		overflow: hidden;
		padding: 0 4px;
		border-radius: var(--radius-sm);
		background: rgb(0 0 0 / 0.6);
		color: white;
		font-size: 10px;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.panel-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		padding: var(--space-3) var(--space-4) var(--space-4);
		overflow: auto;
	}
	.abusy {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.row {
		display: grid;
		grid-template-columns: 64px minmax(0, 1fr);
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.atools {
		display: flex;
		align-items: center;
		gap: 2px;
		margin-bottom: calc(var(--space-2) * -1);
	}
	.atools span {
		margin-right: auto;
		font-size: var(--text-xs);
	}
	.apick {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.apick .sp {
		flex: 1;
	}
	.apick .link {
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-text);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.tile.picked {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.agrid {
		display: grid;
		grid-template-columns: repeat(3, 1fr);
		gap: var(--space-2);
	}
	.tile {
		position: relative;
		display: flex;
		flex-direction: column;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		overflow: hidden;
		cursor: zoom-in;
	}
	.tile:hover {
		border-color: var(--border-strong);
	}
	.thumb {
		position: relative;
		display: grid;
		place-items: center;
		aspect-ratio: 1;
		background: linear-gradient(135deg, var(--accent-soft-hover), var(--bg-sunken));
		color: var(--text-muted);
	}
	.thumb img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.thumb :global(svg) {
		position: relative;
	}
	.tile.off .thumb img {
		opacity: 0.4;
		filter: grayscale(1);
	}
	.key {
		padding: 3px 6px;
		font-size: 11px;
		font-family: var(--font-mono);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		text-align: left;
	}
	.tile.off .key {
		color: var(--text-faint);
	}
	.none {
		padding: var(--space-4);
		text-align: center;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
</style>
