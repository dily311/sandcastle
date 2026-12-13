<script lang="ts">
	import { _ } from "svelte-i18n";
	import { getAppLocale } from "$/lib/utils/i18n";
	import { onMount } from "svelte";
	import { ChevronRight, Eye, Folder, FolderInput, FolderPlus, FolderTree, LayoutGrid, MessageSquare, Pencil, Plus, Tag, Trash2, Upload } from "@lucide/svelte";
	import type { GeneratedImage_Serialize as GeneratedImage } from "$/ipc/bindings";
	import { Badge, Button, ContextMenu, EmptyState, IconButton, ItemCard, ListToolbar, SelectBar, Spinner, type MenuItem } from "$shared/ui";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { browseFolder, splitFolderPath } from "$shared/utils/assetFolders";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { pickFiles } from "$shared/ipc/dialog";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { drops, isImage, storeFile } from "$/app/drop.svelte";
	import { nav } from "$/app/nav.svelte";
	import { library } from "$/features/character/library.svelte";
	import { theme } from "$/app/theme.svelte";

	const src = { source: "images" };

	let images = $state<GeneratedImage[]>([]);
	let loading = $state(true);

	async function load() {
		loading = true;
		const list = await call(commands.listAllImages(), { ...src, silent: true }).catch(() => []);
		images = Array.isArray(list) ? list : [];
		loading = false;
	}
	onMount(() => {
		void load();
		if (!library.loaded) void library.load();
	});

	interface MetaItem {
		key: string;
		value: string;
	}
	function parseMeta(raw: unknown[]): MetaItem[] {
		if (!Array.isArray(raw)) return [];
		return raw.filter(
			(m): m is MetaItem =>
				typeof m === "object" && m !== null && typeof (m as MetaItem).key === "string" && typeof (m as MetaItem).value === "string",
		);
	}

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
	const TAGS = $derived<{ id: string; label: string }[]>([
		{ id: "upload", label: $_("imagesPage.tagUpload") },
	]);
	const tagLabel = (id: string) => TAGS.find((t) => t.id === id)?.label ?? id;
	const allTags = $derived([...new Set([...TAGS.map((t) => t.id), ...images.flatMap((i) => i.tags)])]);
	const FILTERS = $derived([
		{ value: "all", label: $_("imagesPage.filterAll", { values: { count: images.length } }) },
		...allTags
			.map((t) => ({ value: `tag:${t}`, label: `#${tagLabel(t)} ${images.filter((i) => i.tags.includes(t)).length}` }))
			.filter((o) => !o.label.endsWith(" 0")),
		...Object.entries(SOURCE)
			.map(([value, label]) => ({ value, label: `${label} ${images.filter((i) => i.source === value).length}` }))
			.filter((o) => !o.label.endsWith(" 0")),
	]);

	let query = $state("");
	let sort = $state<string>("new");
	let selectedFilters = $state<string[]>([]);
	let viewMode = $state<"folder" | "flat">("folder");
	let folderPath = $state<string[]>([]);

	const CUSTOM_FOLDERS_KEY = "sc.images.customFolders";
	const CUSTOM_MAP_KEY = "sc.images.customFolderMap";
	function loadJson<T>(key: string, fallback: T): T {
		try {
			const raw = localStorage.getItem(key);
			return raw ? (JSON.parse(raw) as T) : fallback;
		} catch {
			return fallback;
		}
	}
	let customFolders = $state<string[]>(loadJson<string[]>(CUSTOM_FOLDERS_KEY, []));
	let customFolderMap = $state<Record<string, string>>(loadJson<Record<string, string>>(CUSTOM_MAP_KEY, {}));
	function saveCustomFolders(next: string[]) {
		customFolders = next;
		try {
			localStorage.setItem(CUSTOM_FOLDERS_KEY, JSON.stringify(next));
		} catch {
			// ignore storage failure
		}
	}
	function saveCustomMap(next: Record<string, string>) {
		customFolderMap = next;
		try {
			localStorage.setItem(CUSTOM_MAP_KEY, JSON.stringify(next));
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
		const full = folderPath.length ? `${folderPath.join("/")}/${clean}` : clean;
		if (!customFolders.includes(full)) saveCustomFolders([...customFolders, full]);
		viewMode = "folder";
	}
	function moveToFolder(img: GeneratedImage, folder: string | null) {
		const next = { ...customFolderMap };
		if (folder) next[img.path] = folder;
		else delete next[img.path];
		saveCustomMap(next);
	}

	const SORTS = $derived([
		{ value: "new", label: $_("imagesPage.sortNew") },
		{ value: "old", label: $_("imagesPage.sortOld") },
		{ value: "name", label: $_("imagesPage.sortName") },
	]);
	const filtered = $derived.by(() => {
		if (!selectedFilters.length) return images;
		return images.filter((i) =>
			selectedFilters.some((f) => (f.startsWith("tag:") ? i.tags.includes(f.slice(4)) : i.source === f)),
		);
	});
	const shown = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const list = q
			? filtered.filter(
					(i) =>
						title(i).toLowerCase().includes(q) ||
						(i.description ?? "").toLowerCase().includes(q) ||
						(i.folder ?? "").toLowerCase().includes(q) ||
						(customFolderMap[i.path] ?? "").toLowerCase().includes(q) ||
						i.tags.some((t) => t.includes(q)),
				)
			: filtered;
		const by =
			sort === "name"
				? (a: GeneratedImage, b: GeneratedImage) => title(a).localeCompare(title(b), "ko")
				: sort === "old"
					? (a: GeneratedImage, b: GeneratedImage) => (a.createdAt ?? 0) - (b.createdAt ?? 0)
					: (a: GeneratedImage, b: GeneratedImage) => (b.createdAt ?? 0) - (a.createdAt ?? 0);
		return [...list].sort(by);
	});
	const sourceGrouped = $derived(selectedFilters.length !== 1 || selectedFilters[0].startsWith("tag:"));
	const useFolderView = $derived(viewMode === "folder" && !query.trim());
	function imageFolderSegments(img: GeneratedImage): string[] {
		const assigned = customFolderMap[img.path];
		if (assigned) return splitFolderPath(assigned);
		const sub = splitFolderPath(img.folder);
		return sourceGrouped ? [img.source, ...sub] : sub;
	}
	function folderLabel(seg: string, depth: number): string {
		if (depth === 0 && sourceGrouped) return SOURCE[seg] ?? seg;
		return seg;
	}
	const browsed = $derived.by(() => {
		const base = browseFolder(shown, imageFolderSegments, folderPath);
		const existing = new Set(base.subfolders.map((f) => f.name.toLowerCase()));
		const extra = [...base.subfolders];
		const prefix = folderPath.map((s) => s.toLowerCase());
		for (const cf of customFolders) {
			const segs = splitFolderPath(cf);
			if (segs.length <= prefix.length) continue;
			if (!prefix.every((p, i) => segs[i].toLowerCase() === p)) continue;
			const child = segs[prefix.length];
			if (!existing.has(child.toLowerCase())) {
				existing.add(child.toLowerCase());
				extra.push({ name: child, path: [...folderPath, child], count: 0 });
			}
		}
		extra.sort((a, b) => a.name.localeCompare(b.name, "ko", { numeric: true }));
		return { subfolders: extra, directItems: base.directItems };
	});
	const activeList = $derived(useFolderView ? browsed.directItems : shown);

	const BATCH = 120;
	let limit = $state(BATCH);
	const rendered = $derived(activeList.slice(0, limit));
	$effect(() => {
		void selectedFilters;
		folderPath = [];
	});
	$effect(() => {
		void selectedFilters;
		void sort;
		void query;
		void viewMode;
		void folderPath;
		limit = BATCH;
	});
	function more(node: HTMLElement) {
		if (typeof IntersectionObserver === "undefined") return;
		const io = new IntersectionObserver(
			(es) => {
				if (es.some((e) => e.isIntersecting)) limit += BATCH;
			},
			{ rootMargin: "600px" },
		);
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}

	let menu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[]; label: string } | null>(null);
	const below = (e: MouseEvent) => {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		return { x: r.right, y: r.bottom + 4, align: "end" as const };
	};

	function imageMenu(e: MouseEvent, img: GeneratedImage) {
		e.preventDefault();
		const mine = owned(img);
		const canTag = taggable(img);
		menu = {
			at: { x: e.clientX, y: e.clientY },
			label: $_("imagesPage.imgMenuAria"),
			items: [
				{ label: $_("imagesPage.viewLarge"), icon: Eye, onselect: () => openViewer(img) },
				...(mine ? [{ label: $_("imagesPage.rename"), icon: Pencil, onselect: () => void rename(img) }] : []),
				...(img.conversationId ? [{ label: $_("imagesPage.goConv"), icon: MessageSquare, onselect: () => openSource(img) }] : []),
				...(canTag
					? [
							{
								label: $_("imagesPage.tagsMenu"),
								icon: Tag,
								separator: true,
								children: [
									...allTags.map((t) => ({
										label: `#${tagLabel(t)}`,
										checked: img.tags.includes(t),
										onselect: () => void toggleTag(img, t),
									})),
									{ label: $_("imagesPage.newTagMenu"), icon: Plus, separator: true, onselect: () => void addCustomTag(img) },
								],
							},
						]
					: []),
				...(customFolders.length
					? [
							{
								label: $_("imagesPage.moveFolderMenu"),
								icon: FolderInput,
								children: [
									...(customFolderMap[img.path] ? [{ label: $_("imagesPage.resetFolderMenu"), onselect: () => moveToFolder(img, null) }] : []),
									...customFolders.map((cf) => ({
										label: cf,
										checked: customFolderMap[img.path] === cf,
										onselect: () => moveToFolder(img, customFolderMap[img.path] === cf ? null : cf),
									})),
								],
							},
						]
					: []),
				...(mine ? [{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void remove(img) }] : []),
			],
		};
	}

	function imageInfoRows(img: GeneratedImage) {
		const meta = parseMeta(img.meta);
		return [
			{ label: $_("imagesPage.infoSource"), value: SOURCE[img.source] ?? img.source },
			...(img.createdAt ? [{ label: $_("imagesPage.infoDate"), value: when(img.createdAt) }] : []),
			...(img.tags.length ? [{ label: $_("imagesPage.infoTags"), value: img.tags.map((t) => `#${tagLabel(t)}`).join(" ") }] : []),
			...meta.map((m) => ({ label: m.key, value: m.value })),
		];
	}
	function openViewer(img: GeneratedImage) {
		const srcUrl = fileSrc(img.path);
		if (!srcUrl) return;
		const latest = () => images.find((x) => x.path === img.path) ?? img;
		imageViewer.open({
			src: srcUrl,
			name: title(img),
			info: imageInfoRows(img),
			rename: owned(img) ? () => rename(latest()) : undefined,
			remove: owned(img) ? () => remove(latest()) : undefined,
			extraItems: () => {
				const cur = latest();
				const canTag = taggable(cur);
				return [
					...(cur.conversationId ? [{ label: $_("imagesPage.goConv"), icon: MessageSquare, onselect: () => (imageViewer.close(), openSource(cur)) }] : []),
					...(canTag
						? [
								{
									label: $_("imagesPage.tagsMenu"),
									icon: Tag,
									children: [
										...allTags.map((t) => ({
											label: `#${tagLabel(t)}`,
											checked: cur.tags.includes(t),
											onselect: () => void toggleTag(cur, t),
										})),
										{ label: $_("imagesPage.newTagMenu"), icon: Plus, separator: true, onselect: () => void addCustomTag(cur) },
									],
								},
							]
						: []),
				];
			},
		});
	}
	async function rename(img: GeneratedImage) {
		const name = await promptText({
			title: $_("imagesPage.rename"),
			message: $_("imagesPage.renameMsg"),
			input: { value: title(img), placeholder: $_("imagesPage.namePlaceholder") },
			confirmLabel: $_("imagesPage.renameConfirm"),
		});
		if (!name?.trim()) return;
		const saved = await call(commands.renameGalleryImage(img.path, name), src);
		images = images.map((i) => (i.path === img.path ? { ...i, name: saved.name } : i));
		const updated = images.find((i) => i.path === img.path);
		if (updated && imageViewer.current?.src === fileSrc(img.path)) {
			imageViewer.patch({ name: title(updated), info: imageInfoRows(updated) });
		}
	}

	const title = (img: GeneratedImage) => img.name || img.description || img.path.split(/[\\/]/).pop() || "";
	const owned = (img: GeneratedImage) => !img.readonly;
	const taggable = (img: GeneratedImage) => !img.readonly && img.source !== "background" && img.source !== "asset";

	async function setTags(img: GeneratedImage, tags: string[]) {
		const saved = await call(commands.setImageTags(img.path, tags), src);
		images = images.map((i) => (i.path === img.path ? { ...i, tags: saved.tags } : i));
		const updated = images.find((i) => i.path === img.path);
		if (updated && imageViewer.current?.src === fileSrc(img.path)) {
			imageViewer.patch({ info: imageInfoRows(updated) });
		}
	}
	async function addCustomTag(img: GeneratedImage) {
		const t = await promptText({
			title: $_("imagesPage.addTagTitle"),
			message: $_("imagesPage.addTagMsg"),
			input: { value: "", placeholder: $_("imagesPage.addTagPlaceholder") },
			confirmLabel: $_("imagesPage.addBtn"),
		});
		const tag = t?.trim().replace(/^#/, "");
		if (!tag || img.tags.includes(tag)) return;
		await setTags(img, [...img.tags, tag]);
	}
	async function toggleTag(img: GeneratedImage, tag: string) {
		if (!taggable(img)) return;
		const tags = img.tags.includes(tag) ? img.tags.filter((t) => t !== tag) : [...img.tags, tag];
		await setTags(img, tags);
	}

	function bulkTagMenu(e: MouseEvent) {
		const targets = () => images.filter((i) => picked.has(i.path) && taggable(i));
		const apply = async (tag: string) => {
			const list = targets().filter((i) => !i.tags.includes(tag));
			for (const i of list) await setTags(i, [...i.tags, tag]);
			toasts.success(
				list.length
					? $_("imagesPage.bulkTaggedToast", { values: { count: list.length, tag: tagLabel(tag) } })
					: $_("imagesPage.bulkTagNoneToast"),
			);
		};
		menu = {
			at: below(e),
			label: $_("imagesPage.bulkTagLabel"),
			items: [
				...allTags.map((t) => ({ label: `#${tagLabel(t)}`, icon: Tag, onselect: () => void apply(t) })),
				{
					label: $_("imagesPage.newTagMenu"),
					icon: Plus,
					separator: true,
					onselect: async () => {
						const t = await promptText({
							title: $_("imagesPage.newTagTitle"),
							message: $_("imagesPage.newTagMsg"),
							input: { value: "", placeholder: $_("imagesPage.newTagPlaceholder") },
							confirmLabel: $_("imagesPage.applyTagBtn"),
						});
						const tag = t?.trim().replace(/^#/, "");
						if (tag) await apply(tag);
					},
				},
			],
		};
	}

	let selecting = $state(false);
	$effect(() => {
		if (!selecting) picked = new Set();
	});
	let picked = $state<Set<string>>(new Set());
	function pick(img: GeneratedImage) {
		if (!owned(img)) return toasts.info($_("imagesPage.readonlyToast"));
		const next = new Set(picked);
		if (next.has(img.path)) next.delete(img.path);
		else next.add(img.path);
		picked = next;
	}
	function stopSelecting() {
		selecting = false;
		picked = new Set();
	}
	function syncDeletedPaths(paths: string[]) {
		if (!paths.length) return;
		library.dropImagePaths(paths);
		const norm = (p: string) => p.replace(/\\/g, "/").toLowerCase();
		const gone = new Set(paths.map(norm));
		const bgs = theme.setting.backgrounds ?? [];
		const nextBgs = bgs.filter((b) => !gone.has(norm(b)));
		const bgGone = !!theme.setting.backgroundImage && gone.has(norm(theme.setting.backgroundImage));
		if (nextBgs.length !== bgs.length || bgGone) {
			theme.setting = {
				...theme.setting,
				backgrounds: nextBgs,
				backgroundImage: bgGone ? null : theme.setting.backgroundImage,
			};
			theme.apply();
		}
	}

	async function removePicked() {
		const list = images.filter((i) => picked.has(i.path));
		if (!list.length) return;
		if (
			!(await confirmAction({
				title: $_("imagesPage.deleteTitle"),
				message: $_("imagesPage.deleteManyMsg", { values: { count: list.length } }),
				confirmLabel: $_("imagesPage.deleteManyBtn", { values: { count: list.length } }),
				danger: true,
			}))
		)
			return;
		const bgs = list.filter((i) => i.source === "background");
		const gallery = list.filter((i) => i.source !== "background");
		let n = gallery.length ? await call(commands.deleteGalleryImages(gallery.map((i) => i.path)), src) : 0;
		for (const b of bgs) {
			await theme.removeBackground(b.path);
			n++;
		}
		syncDeletedPaths(list.map((i) => i.path));
		toasts.success($_("imagesPage.deletedCountToast", { values: { count: n } }));
		stopSelecting();
		await load();
	}

	async function importPaths(paths: string[]) {
		if (!paths.length) return;
		const added = await call(commands.importGalleryImages(paths), src);
		if (!added.length) return;
		images = [...added, ...images];
		toasts.success($_("imagesPage.uploadedToast", { values: { count: added.length } }));
	}

	async function upload() {
		const paths = await pickFiles([{ name: $_("imagesPage.imageFileLabel"), extensions: ["png", "jpg", "jpeg", "webp", "gif"] }], true);
		await importPaths(paths);
	}

	async function importFiles(files: File[]) {
		const paths = await Promise.all(files.filter(isImage).map((f) => storeFile(f)));
		await importPaths(paths);
	}
	$effect(() => drops.register({ label: $_("imagesPage.dropLabel"), hint: $_("imagesPage.dropHint"), accept: isImage, ondrop: importFiles }));

	async function remove(img: GeneratedImage) {
		if (
			!(await confirmAction({
				title: $_("imagesPage.deleteTitle"),
				message: $_("imagesPage.deleteOneMsg"),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		)
			return;
		if (img.source === "background") {
			await theme.removeBackground(img.path);
		} else {
			await call(commands.deleteGeneratedImage(img.path), src);
		}
		syncDeletedPaths([img.path]);
		images = images.filter((i) => i.path !== img.path);
		if (imageViewer.current?.src === fileSrc(img.path)) imageViewer.close();
	}

	function openSource(img: GeneratedImage) {
		if (!img.conversationId) return toasts.info($_("imagesPage.sourceConvNotFound"));
		void nav.go({ page: "scene", storyId: img.conversationId });
	}
	const when = (t: number) => new Date(t).toLocaleString(getAppLocale() === "en" ? "en-US" : "ko-KR");
</script>

<div class="page">
	<div class="inner">
		<header class="head">
			<div class="title-wrap">
				<h1>{$_("nav.images")}</h1>
			</div>
			<ListToolbar bind:query multiFilter bind:selectedFilters bind:sort bind:selecting placeholder={$_("imagesPage.searchPlaceholder")} filters={FILTERS} sorts={SORTS} canSelect={images.some(owned)}>
				<IconButton size="sm" label={viewMode === "folder" ? $_("imagesPage.viewAll") : $_("imagesPage.viewFolders")} active={viewMode === "folder"} onclick={() => (viewMode = viewMode === "folder" ? "flat" : "folder")}>
					{#if viewMode === "folder"}<FolderTree />{:else}<LayoutGrid />{/if}
				</IconButton>
				<IconButton size="sm" label={$_("imagesPage.newFolderTitle")} onclick={createFolder}><FolderPlus /></IconButton>
				<Button variant="primary" aria-label={$_("common.import")} title={$_("common.import")} onclick={upload}>{#snippet icon()}<Upload />{/snippet}<span class="upload-label">{$_("common.import")}</span></Button>
			</ListToolbar>
		</header>

		{#if loading}
			<div class="making"><Spinner /></div>
		{:else if !shown.length}
			<EmptyState title={$_("imagesPage.emptyTitle")} description={$_("imagesPage.emptyDesc")}>
				{#snippet action()}<Button onclick={upload}>{#snippet icon()}<Upload />{/snippet}{$_("imagesPage.uploadBtn")}</Button>{/snippet}
			</EmptyState>
		{:else}
			{#if selecting}
				<SelectBar count={picked.size} unit={$_("common.unitImage")} onall={() => (picked = new Set(activeList.filter(owned).map((i) => i.path)))} onclear={() => (picked = new Set())} ondelete={removePicked} onclose={stopSelecting}>
					<Button size="sm" variant="secondary" disabled={!picked.size} onclick={bulkTagMenu}>{#snippet icon()}<Tag />{/snippet}{$_("imagesPage.bulkTagLabel")}</Button>
				</SelectBar>
			{/if}
			{#if useFolderView && folderPath.length}
				<nav class="crumb-bar" aria-label={$_("imagesPage.viewFolders")}>
					<button type="button" class="crumb" onclick={() => (folderPath = [])}>{sourceGrouped ? $_("imagesPage.rootFolderLabel") : (SOURCE[selectedFilters[0]] ?? selectedFilters[0])}</button>
					{#each folderPath as seg, i (i)}
						<ChevronRight class="csep" />
						<button type="button" class="crumb" class:cur={i === folderPath.length - 1} onclick={() => (folderPath = folderPath.slice(0, i + 1))}>{folderLabel(seg, i)}</button>
					{/each}
				</nav>
			{/if}
			{#if useFolderView && browsed.subfolders.length}
				<div class="folder-grid">
					{#each browsed.subfolders as f (f.name)}
						<button type="button" class="folder-card" onclick={() => (folderPath = f.path)}>
							<div class="folder-thumb">
								{#if f.preview}
									<img src={fileSrc(f.preview.path)} alt="" loading="lazy" />
								{:else}
									<Folder />
								{/if}
							</div>
							<div class="folder-meta">
								<b title={folderLabel(f.name, folderPath.length)}><Folder />{folderLabel(f.name, folderPath.length)}</b>
								<small>{f.count}{$_("common.unitImage")}</small>
							</div>
						</button>
					{/each}
				</div>
			{/if}
			{#if rendered.length}
				<div class="grid">
					{#each rendered as img (img.path)}
						<ItemCard
							title={title(img)}
							image={fileSrc(img.path)}
							ratio="3 / 4"
							{selecting}
							selected={picked.has(img.path)}
							locked={!owned(img)}
							onclick={() => (selecting ? pick(img) : openViewer(img))}
							oncontextmenu={(e) => imageMenu(e, img)}
						>
							{#snippet badges()}
								<Badge>{SOURCE[img.source] ?? img.source}</Badge>
								{#each img.tags.filter((t) => t !== "upload" || img.source !== "upload") as t (t)}<Badge tone="accent">#{tagLabel(t)}</Badge>{/each}
							{/snippet}
						</ItemCard>
					{/each}
				</div>
				{#if rendered.length < activeList.length}
					<button type="button" class="more" use:more onclick={() => (limit += BATCH)}>{$_("imagesPage.showMore")} <small>{$_("imagesPage.remainingCount", { values: { count: activeList.length - rendered.length } })}</small></button>
				{/if}
			{:else if useFolderView && !browsed.subfolders.length}
				<EmptyState title={$_("imagesPage.folderEmptyHint")} description={$_("imagesPage.emptyDesc")} />
			{/if}
		{/if}
	</div>
</div>

{#if menu}<ContextMenu at={menu.at} label={menu.label} items={menu.items} sheet onclose={() => (menu = null)} />{/if}

<style>
	.more {
		display: block;
		margin: var(--space-5) auto;
		padding: var(--space-2) var(--space-5);
		border: 1px solid var(--border);
		border-radius: var(--radius-full, 999px);
		background: var(--surface);
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.more small {
		color: var(--text-faint);
	}
	.page {
		--selectbar-max: var(--page-wide);
		height: 100%;
		overflow: auto;
		padding: var(--space-6) var(--space-8);
	}
	.inner {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		max-width: var(--page-wide);
		margin: 0 auto;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-4);
		flex-wrap: wrap;
	}
	.title-wrap {
		display: flex;
		align-items: baseline;
		gap: var(--space-2);
	}
	.head h1 {
		white-space: nowrap;
	}
	.making {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(180px, 45%), 1fr));
		gap: var(--space-3);
	}
	.crumb-bar {
		display: flex;
		align-items: center;
		gap: 4px;
		flex-wrap: wrap;
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.crumb-bar :global(.csep) {
		width: 14px;
		height: 14px;
		color: var(--text-faint);
	}
	.crumb {
		border: none;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		padding: 2px 6px;
		border-radius: var(--radius-sm);
		cursor: pointer;
	}
	.crumb:hover {
		background: var(--bg-sunken);
		color: var(--text);
	}
	.crumb.cur {
		color: var(--text);
		font-weight: 600;
	}
	.folder-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(180px, 45%), 1fr));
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
		gap: 2px;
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
	@media (max-width: 900px) {
		.head .title-wrap {
			display: none;
		}
		.head {
			justify-content: flex-end;
		}
		.upload-label {
			display: none;
		}
	}
	@media (max-width: 720px) {
		.page {
			padding: var(--space-4);
		}
	}
</style>
