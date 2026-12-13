<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ArrowLeft, Check, Ellipsis, Eye, Image as ImageIcon, Images, Pencil, Trash2, Upload, X } from "@lucide/svelte";
	import type { GeneratedImage_Serialize as GeneratedImage } from "$ipc/bindings";
	import { Button, ContextMenu, EmptyState, IconButton, ItemCard, type MenuItem } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { dropPaths, extOf, isImage } from "$app/drop.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { jobs } from "$shared/stores/jobs.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { presetFromMeta, presetSummary } from "$features/images/presetFromImage";
	import { ensureLoaded, save } from "./pluginSettingForm.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";

	const src = { source: "imagegen" };
	let presetImages = $state<GeneratedImage[]>([]);
	let menu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[]; label: string } | null>(null);

	async function load() {
		const list = await call(commands.listAllImages(), { ...src, silent: true }).catch(() => []);
		presetImages = list.filter((i) => i.tags.includes("preset"));
	}

	onMount(() => {
		ensureLoaded();
		void load();
	});

	$effect(() =>
		dropPaths({
			label: $_("settings.more2.dropPresetImgLabel"),
			hint: $_("settings.more2.dropPresetImgHint"),
			accept: (f) => isImage(f) && extOf(f) !== "gif",
			onpaths: addPresetImages,
		}),
	);

	async function uploadPreset() {
		const paths = await pickFiles([{ name: $_("settings.more.picFilter"), extensions: ["png", "jpg", "jpeg", "webp"] }], true);
		await addPresetImages(paths);
	}

	async function addPresetImages(paths: string[]) {
		if (!paths.length) return;
		const tagged = await jobs.run(
			$_("settings.more2.uploadImgJob", { values: { count: paths.length } }),
			async () => {
				const added = await call(commands.importGalleryImages(paths), src);
				const out: GeneratedImage[] = [];
				for (const a of added) out.push(await call(commands.setImageTags(a.path, [...new Set([...a.tags, "preset"])]), src));
				return out;
			},
			{ group: $_("settings.more2.uploadImgGroup") },
		);
		if (!tagged?.length) return;
		presetImages = [...tagged, ...presetImages];
		if (tagged.length === 1) {
			await editAlias(tagged[0], true);
		}
		const latestFirst = presetImages.find((p) => p.path === tagged[0].path) ?? tagged[0];
		const withInfo = [latestFirst, ...tagged.slice(1)].find((t) => Object.keys(presetFromMeta(t.meta)).length);
		if (withInfo) applyPreset(withInfo);
		else toasts.info($_("settings.more2.noGenMetaToast"));
	}

	const aliasOf = (img: GeneratedImage) => img.name?.trim() || $_("settings.imageGenSec.noAlias");

	function applyPreset(img: GeneratedImage) {
		const p = presetFromMeta(img.meta);
		if (!Object.keys(p).length) {
			toasts.info($_("settings.more2.noGenMetaToast"));
			return;
		}
		save("imageGen", p);
		toasts.success($_("settings.more2.appliedGenMetaToast", { values: { name: aliasOf(img) } }));
	}

	async function editAlias(img: GeneratedImage, optional = false) {
		const next = await promptText({
			title: $_("settings.imageGenSec.editAliasTitle"),
			message: $_("settings.imageGenSec.editAliasMsg"),
			input: { value: img.name ?? "", placeholder: $_("settings.imageGenSec.aliasPlaceholder") },
			confirmLabel: $_("common.save"),
		});
		if (next === null || next === undefined) return;
		const trimmed = next.trim();
		if (!trimmed && optional) return;
		if (!trimmed) return;
		const saved = await call(commands.renameGalleryImage(img.path, trimmed), src);
		presetImages = presetImages.map((i) => (i.path === img.path ? { ...i, name: saved.name } : i));
		if (!optional) toasts.success($_("settings.imageGenSec.aliasSavedToast"));
	}

	async function removeFromPresets(img: GeneratedImage) {
		const nextTags = img.tags.filter((t) => t !== "preset");
		await call(commands.setImageTags(img.path, nextTags), src);
		presetImages = presetImages.filter((i) => i.path !== img.path);
		toasts.info($_("settings.imageGenSec.removedFromPresetsToast"));
	}

	async function deleteImage(img: GeneratedImage) {
		const label = aliasOf(img);
		if (
			!(await confirmAction({
				title: $_("settings.imageGenSec.deletePresetImgTitle"),
				message: $_("settings.imageGenSec.deletePresetImgMsg", { values: { name: label } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		)
			return;
		await call(commands.deleteGalleryImages([img.path]), src);
		presetImages = presetImages.filter((i) => i.path !== img.path);
		toasts.success($_("settings.more.deletedToast"));
	}

	function viewLarge(img: GeneratedImage) {
		const url = fileSrc(img.path);
		if (!url) return;
		imageViewer.open({
			src: url,
			name: aliasOf(img),
			rename: () => void editAlias(img),
			remove: () => void deleteImage(img),
		});
	}

	function itemsFor(img: GeneratedImage): MenuItem[] {
		const hasMeta = Object.keys(presetFromMeta(img.meta)).length > 0;
		return [
			{ label: $_("settings.imageGenSec.applyPresetMenu"), icon: Check, disabled: !hasMeta, onselect: () => applyPreset(img) },
			{ label: $_("settings.imageGenSec.editAliasMenu"), icon: Pencil, onselect: () => void editAlias(img) },
			{ label: $_("imagesPage.viewLarge"), icon: Eye, onselect: () => viewLarge(img) },
			{ label: $_("settings.imageGenSec.removeFromPresetsMenu"), icon: X, separator: true, onselect: () => void removeFromPresets(img) },
			{ label: $_("common.delete"), icon: Trash2, danger: true, onselect: () => void deleteImage(img) },
		];
	}

	function openCardMenu(e: MouseEvent, img: GeneratedImage, fromButton = false) {
		e.preventDefault();
		const at = fromButton
			? (() => {
					const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
					return { x: r.right, y: r.bottom + 4, align: "end" as const };
				})()
			: { x: e.clientX, y: e.clientY };
		menu = {
			at,
			label: $_("settings.imageGenSec.presetMenuAria", { values: { name: aliasOf(img) } }),
			items: itemsFor(img),
		};
	}
</script>

<Section title={$_("settings.imageGenSec.presetPageTitle")} lead={$_("settings.imageGenSec.presetPageLead")}>
	{#snippet actions()}
		<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "settings", tab: "imagegen" })}>{#snippet icon()}<ArrowLeft />{/snippet}{$_("common.back")}</Button>
		<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "images" })}>{#snippet icon()}<Images />{/snippet}{$_("nav.images")}</Button>
		<Button size="sm" variant="primary" onclick={uploadPreset}>{#snippet icon()}<Upload />{/snippet}{$_("settings.imageGenSec.uploadImage")}</Button>
	{/snippet}

	{#if presetImages.length}
		<div class="pgrid">
			{#each presetImages as img (img.path)}
				{@const p = presetFromMeta(img.meta)}
				<ItemCard
					ratio="1 / 1"
					title={aliasOf(img)}
					desc={presetSummary(p) || $_("settings.more2.noGenMeta")}
					meta={img.prompt ? img.prompt.slice(0, 60) : undefined}
					image={fileSrc(img.path)}
					onclick={() => applyPreset(img)}
					oncontextmenu={(e) => openCardMenu(e, img)}
				>
					{#snippet fallback()}<ImageIcon />{/snippet}
					{#snippet menu()}
						<IconButton
							size="sm"
							label={$_("settings.imageGenSec.presetMenuAria", { values: { name: aliasOf(img) } })}
							onclick={(e) => openCardMenu(e, img, true)}
						>
							<Ellipsis />
						</IconButton>
					{/snippet}
				</ItemCard>
			{/each}
		</div>
	{:else}
		<Group flush>
			<EmptyState title={$_("settings.imageGenSec.presetGroup")} description={$_("settings.more2.noPresetsHint")}>
				{#snippet action()}<Button size="sm" variant="primary" onclick={uploadPreset}>{#snippet icon()}<Upload />{/snippet}{$_("settings.imageGenSec.uploadImage")}</Button>{/snippet}
			</EmptyState>
		</Group>
	{/if}
</Section>

<ContextMenu at={menu?.at ?? null} items={menu?.items ?? []} label={menu?.label ?? ""} onclose={() => (menu = null)} />

<style>
	.pgrid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
		gap: var(--space-3);
	}
</style>
