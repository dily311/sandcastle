<script lang="ts">
	// 대화 오른쪽 패널 > 에셋 탭 (감사 A-01: ChatPanel.svelte에서 책임 분리)
	import { _ } from "svelte-i18n";
	import { ArrowUpDown, Check, Eye, EyeOff, FileArchive, Folder, ImagePlus, Pencil, Trash2 } from "@lucide/svelte";
	import { Button, ContextMenu, IconButton, Select, Spinner, type MenuItem } from "$shared/ui";
	import { drops, extOf, isImage, storeFile } from "$app/drop.svelte";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { imageSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { browseFolder, matchesAssetVersion, splitFolderPath } from "$shared/utils/assetFolders";
	import { assetImport } from "./assetImport.svelte";
	import { library, type CharacterImage } from "./library.svelte";
	import UtilMacroNote from "./UtilMacroNote.svelte";
	import { castStore } from "./castStore.svelte";
	import { splitAssetKey } from "./castLook";

	let { characterId, shownPreset, convId = null }: { characterId: string; shownPreset: string | null; convId?: string | null } = $props();

	const assets = $derived(library.images[characterId] ?? []);

	// 출연진 에셋 (M47-4): 키가 `출연진이름_감정`이면 그 사람 것. 사람별로 골라 보고, 타일에 이름 표시
	$effect(() => {
		if (convId) castStore.ensure(convId, characterId);
	});
	const mainName = $derived(library.character(characterId)?.name ?? "");
	const castNames = $derived((convId ? (castStore.byConv[convId] ?? []) : []).map((m) => m.name));
	function personOf(a: CharacterImage): string | null {
		const names = [mainName, ...castNames];
		const s = splitAssetKey(a.key, names);
		return s && s.index > 0 ? names[s.index] : null;
	}
	const people = $derived(castNames.filter((n) => assets.some((a) => personOf(a) === n)));
	/** "*" = 모두, "" = 대화 캐릭터, 그 밖 = 출연진 이름 */
	let person = $state("*");
	$effect(() => {
		void characterId;
		person = "*";
	});
	const personAssets = $derived(person === "*" ? assets : assets.filter((a) => (personOf(a) ?? "") === person));
	// 에셋 폴더/버전: 미선택 시 기본(루트 폴더 ""만 AI 컨텍스트에 전송), 선택 시 해당 폴더만 전송
	const folders = $derived([...new Set(assets.map((a) => a.folder).filter(Boolean))].sort((a, b) => a.localeCompare(b, "ko", { numeric: true })));
	const version = $derived(library.assetVersion[characterId] ?? null);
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
		if (now && imageViewer.current?.src === imageSrc(a)) imageViewer.patch({ name: now.key, info: assetInfo(now) });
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

	/** 에셋 크게 보기: 앱 공통 그림 뷰어에 이름 바꾸기·삭제를 이어 줌 */
	function openAsset(a: CharacterImage) {
		const src = imageSrc(a);
		if (src) imageViewer.open({ src, name: a.key, rename: () => renameAsset(a), remove: () => deleteAsset(a), info: assetInfo(a) });
	}

	function assetMenu(e: MouseEvent, a: CharacterImage) {
		e.preventDefault();
		menuItems = [
			{ label: a.enabled ? $_("chatPanel.hideFromAi") : $_("chatPanel.sendToAi"), icon: a.enabled ? EyeOff : Eye, onselect: () => library.updateImage(a, { enabled: !a.enabled }) },
			{ label: $_("chatPanel.renameKeyTitle"), icon: Pencil, onselect: () => renameAsset(a) },
			{ label: a.folder ? $_("chatPanel.moveVersion", { values: { folder: a.folder } }) : $_("chatPanel.setVersion"), icon: Folder, onselect: () => moveAsset(a) },
			{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => deleteAsset(a) },
		];
		menu = { x: e.clientX, y: e.clientY };
	}

	const withBusy = assetImport.run.bind(assetImport);
	const zipDone = (n: number) => toasts.success(n ? $_("chatPanel.zipDone", { values: { count: n } }) : $_("chatPanel.zipEmpty"));

	async function addImages() {
		const paths = await pickFiles([IMAGE_FILES]);
		if (paths.length) await withBusy($_("chatPanel.addingImages", { values: { count: paths.length } }), () => library.addImages(characterId, paths));
	}

	async function addZip() {
		const [zip] = await pickFiles([{ name: "ZIP", extensions: ["zip"] }], false);
		if (zip) await withBusy($_("chatPanel.convertingZip"), async () => zipDone(await library.addImagesZip(characterId, zip)));
	}

	let assetSort = $state<"order" | "name" | "new">("order");
	const sortedAssets = $derived(
		assetSort === "name"
			? [...personAssets].sort((a, b) => a.key.localeCompare(b.key, "ko"))
			: assetSort === "new"
				? [...personAssets].sort((a, b) => b.createdAt - a.createdAt)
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
		menuItems = opts.map((o) => ({ label: o.l, icon: assetSort === o.v ? Check : undefined, onselect: () => (assetSort = o.v) }));
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}

	const panelZone = () => document.querySelector(".side-panel, .sheet");
	$effect(() => {
		if (!plugins.on("chat.images")) return;
		const charId = characterId;
		return drops.register({
			priority: 2,
			zone: panelZone,
			label: $_("chatPanel.dropAssetLabel"),
			hint: $_("chatPanel.dropAssetHint"),
			accept: (f) => isImage(f) || extOf(f) === "zip",
			ondrop: (files) =>
				withBusy($_("chatPanel.movingFiles"), async (set) => {
					const paths = await Promise.all(files.filter(isImage).map((f) => storeFile(f)));
					if (paths.length) {
						set($_("chatPanel.addingImages", { values: { count: paths.length } }));
						await library.addImages(charId, paths);
					}
					for (const z of files.filter((f) => extOf(f) === "zip")) {
						set($_("chatPanel.movingZip", { values: { name: z.name } }));
						const path = await storeFile(z);
						set($_("chatPanel.convertingZip"));
						zipDone(await library.addImagesZip(charId, path));
					}
				}),
		});
	});
</script>

<div class="panel-body">
	{#if plugins.on("chat.images")}
		<UtilMacroNote presetId={shownPreset} macro="img_inprompt" />
	{:else}
		<p class="faint">{$_("chatPanel.assetsDisabledHint")}</p>
	{/if}
	{#if assetImport.busy}<p class="abusy" role="status"><Spinner />{assetImport.busy}</p>{/if}
	{#if folders.length}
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
			onclick={() => ((assetPicking = !assetPicking), (assetPicked = new Set()))}
		>
			<Trash2 />
		</IconButton>
		<IconButton label={$_("chatPanel.importImagesAria")} size="sm" onclick={addImages}><ImagePlus /></IconButton>
		<IconButton label={$_("chatPanel.importZipAria")} size="sm" onclick={addZip}><FileArchive /></IconButton>
	</div>
	{#if assetPicking}
		<div class="apick">
			<button class="link" onclick={() => (assetPicked = new Set(browsedAssets.directItems.map((a) => a.id)))}>{$_("chatPanel.selectAll")}</button>
			{#if assetPicked.size}
				<button class="link" onclick={() => (assetPicked = new Set())}>{$_("settings.dataSec.deselectAll")}</button>
			{/if}
			<span class="sp"></span>
			<Button size="sm" variant="danger" disabled={!assetPicked.size} onclick={removePickedAssets}>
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
	.abusy {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		background: var(--accent-soft);
		font-size: var(--text-sm);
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
