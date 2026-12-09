<script lang="ts">
	// 앱 안의 그림 고르기 창 (BackgroundPicker에서 떼어 냄, M48-8): 저장한 이미지·에셋·생성 이미지 + 추가 탭.
	// 배경 고르기와 아바타 편집기가 같이 쓴다
	import { _ } from "svelte-i18n";
	import { ChevronRight, Folder, FolderTree, LayoutGrid, Search, Upload, X } from "@lucide/svelte";
	import type { GeneratedImage_Serialize as GeneratedImage } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { browseFolder, splitFolderPath } from "$shared/utils/assetFolders";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";
	import IconButton from "./IconButton.svelte";
	import Input from "./Input.svelte";
	import Segmented from "./Segmented.svelte";
	import Spinner from "./Spinner.svelte";

	export interface PickerImageTab {
		id: string;
		label: string;
		images: { path: string; label?: string }[];
	}

	interface Props {
		open: boolean;
		value: string | null;
		/** 올려 둔 이미지 경로들 (지울 수 있는 목록) */
		images?: string[];
		extraTabs?: PickerImageTab[];
		onpick: (value: string | null) => void;
		onclose: () => void;
		onupload?: () => void;
		onremove?: (path: string) => void;
		/** "없음"으로 되돌리기 버튼 */
		allowNone?: boolean;
		noneLabel?: string;
		title?: string;
	}
	let { open, value, images = [], extraTabs = [], onpick, onclose, onupload, onremove, allowNone = false, noneLabel, title }: Props = $props();

	let loading = $state(false);
	let savedImages = $state<GeneratedImage[]>([]);
	let query = $state("");
	let tagFilter = $state<string>("all");
	let activeTab = $state("saved");
	let modalView = $state<"folder" | "flat">("folder");
	let folderPath = $state<string[]>([]);
	const removableSet = $derived(new Set(images));
	const SOURCE = $derived<Record<string, string>>({
		message: $_("imagesPage.source.message"),
		manual: $_("imagesPage.source.manual"),
		game: $_("imagesPage.source.game"),
		phone: $_("imagesPage.source.phone"),
		upload: $_("imagesPage.source.upload"),
		background: $_("imagesPage.source.background"),
		asset: $_("imagesPage.source.asset"),
		avatar: $_("imagesPage.source.avatar"),
		cover: $_("imagesPage.source.cover"),
		persona: $_("imagesPage.source.persona"),
		unknown: $_("imagesPage.source.unknown"),
	});
	const allTags = $derived(
		[...new Set(savedImages.flatMap((i) => i.tags))].sort((a, b) => a.localeCompare(b, "ko")),
	);
	const TAG_LABELS = $derived<Record<string, string>>({ preset: $_("settings.dataSec.counts.promptPresets"), upload: $_("settings.sharedUi.tagUpload") });
	const tagLabel = (t: string) => TAG_LABELS[t] ?? t;

	async function load() {
		query = "";
		tagFilter = "all";
		folderPath = [];
		if (extraTabs.length && !extraTabs.some((t) => t.id === activeTab) && activeTab !== "saved") {
			activeTab = extraTabs[0].id;
		}
		loading = true;
		try {
			savedImages = await call(commands.listAllImages(), { source: "bg-picker", silent: true }).catch(() => []);
		} finally {
			loading = false;
		}
	}

	const allTabs = $derived<{ id: string; label: string; items: { path: string; label: string; tags: string[]; removable: boolean; source: string; folder: string | null }[] }[]>([
		...extraTabs.map((t) => ({
			id: t.id,
			label: `${t.label} ${t.images.length}`,
			items: t.images.map((x) => ({ path: x.path, label: x.label ?? x.path.split(/[\\/]/).pop() ?? "", tags: [], removable: removableSet.has(x.path), source: t.id, folder: null })),
		})),
		{
			id: "saved",
			label: $_("settings.sharedUi.savedImagesTab"),
			items: (() => {
				const seen = new Set<string>();
				const out: { path: string; label: string; tags: string[]; removable: boolean; source: string; folder: string | null }[] = [];
				for (const img of savedImages) {
					if (seen.has(img.path)) continue;
					seen.add(img.path);
					out.push({ path: img.path, label: img.name || img.prompt || img.path.split(/[\\/]/).pop() || "", tags: img.tags ?? [], removable: removableSet.has(img.path), source: img.source, folder: img.folder ?? null });
				}
				for (const p of [...images].reverse()) {
					if (seen.has(p)) continue;
					seen.add(p);
					out.push({ path: p, label: p.split(/[\\/]/).pop() ?? $_("settings.sharedUi.bgLabel"), tags: [], removable: true, source: "background", folder: null });
				}
				return out;
			})(),
		},
	]);

	const currentTab = $derived(allTabs.find((t) => t.id === activeTab) ?? allTabs[allTabs.length - 1]);
	const shownItems = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const list = currentTab?.items ?? [];
		return list.filter((i) => {
			if (currentTab?.id === "saved" && tagFilter !== "all" && !i.tags.includes(tagFilter)) return false;
			return !q || i.label.toLowerCase().includes(q) || (i.folder ?? "").toLowerCase().includes(q) || i.tags.some((t) => t.toLowerCase().includes(q));
		});
	});
	const useModalFolders = $derived(currentTab?.id === "saved" && modalView === "folder" && !query.trim());
	const browsedModal = $derived(browseFolder(shownItems, (i) => [i.source, ...splitFolderPath(i.folder)], folderPath));
	const visibleModalItems = $derived(useModalFolders ? browsedModal.directItems : shownItems);
	const modalFolderLabel = (seg: string, depth: number) => (depth === 0 ? (SOURCE[seg] ?? seg) : seg);

	function choose(path: string) {
		onpick(path);
		onclose();
	}

	$effect(() => {
		if (open) void load();
	});
</script>

<Dialog {open} title={title ?? $_("settings.sharedUi.pickUserImgTitle")} size="lg" {onclose}>
	<div class="modal-head">
		{#if allTabs.length > 1}
			<Segmented label={$_("settings.sharedUi.imgSourceAria")} bind:value={activeTab} options={allTabs.map((t) => ({ value: t.id, label: t.label }))} />
		{/if}
		<div class="modal-tools">
			<div class="modal-search">
				<Input bind:value={query} placeholder={$_("settings.sharedUi.searchImgPlaceholder")} aria-label={$_("settings.sharedUi.searchImgAria")} type="search">
					{#snippet leading()}<Search />{/snippet}
				</Input>
			</div>
			{#if currentTab?.id === "saved"}
				<IconButton size="sm" label={modalView === "folder" ? $_("imagesPage.viewAll") : $_("imagesPage.viewFolders")} active={modalView === "folder"} onclick={() => (modalView = modalView === "folder" ? "flat" : "folder")}>
					{#if modalView === "folder"}<FolderTree />{:else}<LayoutGrid />{/if}
				</IconButton>
			{/if}
			{#if onupload}
				<Button size="sm" variant="secondary" onclick={onupload}>{#snippet icon()}<Upload />{/snippet}{$_("settings.sharedUi.uploadNewImg")}</Button>
			{/if}
		</div>
	</div>

	{#if currentTab?.id === "saved" && allTags.length}
		<div class="tag-chips" role="tablist" aria-label={$_("settings.sharedUi.tagFilterAria")}>
			<button type="button" class="tag-chip" class:on={tagFilter === "all"} onclick={() => (tagFilter = "all")}>{$_("common.all")}</button>
			{#each allTags as t (t)}
				<button type="button" class="tag-chip" class:on={tagFilter === t} onclick={() => (tagFilter = tagFilter === t ? "all" : t)}>#{tagLabel(t)}</button>
			{/each}
		</div>
	{/if}

	{#if useModalFolders && folderPath.length}
		<nav class="modal-crumb" aria-label={$_("imagesPage.viewFolders")}>
			<button type="button" class="mcrumb" onclick={() => (folderPath = [])}>{$_("imagesPage.rootFolderLabel")}</button>
			{#each folderPath as seg, i (i)}
				<ChevronRight class="mcsep" />
				<button type="button" class="mcrumb" class:cur={i === folderPath.length - 1} onclick={() => (folderPath = folderPath.slice(0, i + 1))}>{modalFolderLabel(seg, i)}</button>
			{/each}
		</nav>
	{/if}

	{#if loading && !shownItems.length}
		<div class="modal-center"><Spinner /></div>
	{:else if shownItems.length}
		{#if useModalFolders && browsedModal.subfolders.length}
			<div class="modal-folders">
				{#each browsedModal.subfolders as f (f.name)}
					<button type="button" class="mfolder" onclick={() => (folderPath = f.path)}>
						<span class="mf-thumb">
							{#if f.preview}
								<img src={fileSrc(f.preview.path)} alt="" loading="lazy" />
							{:else}
								<Folder />
							{/if}
						</span>
						<span class="mf-meta">
							<b><Folder />{modalFolderLabel(f.name, folderPath.length)}</b>
							<small>{f.count}</small>
						</span>
					</button>
				{/each}
			</div>
		{/if}
		{#if visibleModalItems.length}
			<div class="modal-grid">
				{#each visibleModalItems.slice(0, 180) as item (item.path)}
					<div class="modal-item" class:on={value === item.path}>
						<button type="button" class="modal-thumb" title={item.label} onclick={() => choose(item.path)}>
							<img src={fileSrc(item.path)} alt={item.label} loading="lazy" />
							{#if item.label}<span class="modal-cap">{item.label}</span>{/if}
						</button>
						{#if onremove && item.removable}
							<button type="button" class="del" aria-label={$_("settings.sharedUi.deleteBgAria")} title={$_("common.delete")} onclick={() => onremove(item.path)}><X /></button>
						{/if}
					</div>
				{/each}
			</div>
		{/if}
	{:else}
		<p class="modal-empty">{$_("settings.sharedUi.noSelectableImg")}</p>
	{/if}

	{#snippet footer()}
		{#if allowNone && value}
			<Button variant="ghost" onclick={() => (onpick(null), onclose())}>{noneLabel ?? $_("common.none")}</Button>
		{/if}
		<Button variant="secondary" onclick={onclose}>{$_("common.close")}</Button>
	{/snippet}
</Dialog>

<style>
	.del {
		position: absolute;
		top: 4px;
		right: 4px;
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		padding: 0;
		border: none;
		border-radius: 50%;
		background: rgb(0 0 0 / 0.65);
		color: #fff;
		cursor: pointer;
	}
	.del :global(svg) {
		width: 11px;
		height: 11px;
	}
	.modal-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		flex-wrap: wrap;
		margin-bottom: var(--space-3);
	}
	.modal-tools {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		justify-content: flex-end;
		min-width: 200px;
	}
	.modal-search {
		width: min(240px, 100%);
	}
	.modal-center {
		display: grid;
		place-items: center;
		padding: var(--space-8);
	}
	.modal-empty {
		padding: var(--space-8);
		text-align: center;
		color: var(--text-faint);
		font-size: var(--text-sm);
	}
	.modal-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
		gap: var(--space-2);
		max-height: 55vh;
		overflow-y: auto;
		padding: var(--space-1);
	}
	.modal-item {
		position: relative;
		border-radius: var(--radius-md);
		overflow: hidden;
		border: 2px solid transparent;
	}
	.modal-item.on {
		border-color: var(--accent);
	}
	.modal-thumb {
		position: relative;
		display: block;
		width: 100%;
		aspect-ratio: 1;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		overflow: hidden;
		cursor: pointer;
	}
	.modal-thumb:focus-visible {
		outline-offset: -2px;
	}
	.modal-thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	.modal-cap {
		position: absolute;
		inset: auto 0 0 0;
		padding: 3px 6px;
		background: linear-gradient(to top, rgb(0 0 0 / 0.72), transparent);
		color: #fff;
		font-size: 11px;
		text-align: left;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.tag-chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin-bottom: var(--space-3);
	}
	.tag-chip {
		padding: 3px 10px;
		border: 1px solid var(--border);
		border-radius: var(--radius-full);
		background: var(--surface);
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.tag-chip:hover {
		border-color: var(--border-strong);
		color: var(--text);
	}
	.tag-chip.on {
		border-color: var(--accent);
		background: var(--accent-soft);
		color: var(--accent-text);
		font-weight: 600;
	}
	.modal-crumb {
		display: flex;
		align-items: center;
		gap: 4px;
		flex-wrap: wrap;
		margin-bottom: var(--space-2);
	}
	.modal-crumb :global(.mcsep) {
		width: 13px;
		height: 13px;
		color: var(--text-faint);
	}
	.mcrumb {
		border: none;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		padding: 2px 6px;
		border-radius: var(--radius-sm);
		cursor: pointer;
	}
	.mcrumb:hover {
		background: var(--bg-sunken);
		color: var(--text);
	}
	.mcrumb.cur {
		color: var(--text);
		font-weight: 600;
	}
	.modal-folders {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
		gap: var(--space-2);
		margin-bottom: var(--space-3);
	}
	.mfolder {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: 6px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
		min-width: 0;
	}
	.mfolder:hover {
		border-color: var(--accent);
	}
	.mf-thumb {
		width: 36px;
		height: 36px;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		display: grid;
		place-items: center;
		overflow: hidden;
		flex: none;
		color: var(--text-faint);
	}
	.mf-thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	.mf-meta {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.mf-meta b {
		display: flex;
		align-items: center;
		gap: 4px;
		font-size: var(--text-xs);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.mf-meta b :global(svg) {
		width: 13px;
		height: 13px;
		flex: none;
		color: var(--accent);
	}
	.mf-meta small {
		font-size: 11px;
		color: var(--text-faint);
	}
</style>
