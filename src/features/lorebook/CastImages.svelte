<script lang="ts">
	// 로어북 '캐릭터' 항목의 등장인물 그림 (5-F-2-5, ADR-023 추가): 감정 이름별 그림. 다인봇 말머리 `이름|감정:`의 그림이 된다.
	// 감정 이름은 처음에 파일 이름(smile.png → smile), 비우면 기본 그림.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ImagePlus, Trash2 } from "@lucide/svelte";
	import { Button, IconButton, Input } from "$shared/ui";
	import type { WorldinfoEntryImage_Serialize as Img } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { castStore } from "$features/character/castStore.svelte";

	let { entryId }: { entryId: string } = $props();
	const src = { source: "lorebook" };
	let images = $state<Img[]>([]);

	onMount(async () => {
		images = await call(commands.listWorldinfoEntryImages([entryId]), { ...src, silent: true }).catch(() => []);
	});

	async function add() {
		const paths = await pickFiles([IMAGE_FILES], true);
		if (!paths.length) return;
		const added = await call(commands.addWorldinfoEntryImages(entryId, paths), src).catch(() => null);
		if (!added) return;
		const ids = new Set(added.map((a) => a.id));
		images = [...images.filter((i) => !ids.has(i.id)), ...added];
		castStore.forget();
	}
	async function rename(img: Img, emotion: string) {
		if (emotion.trim() === img.emotion) return;
		const saved = await call(commands.updateWorldinfoEntryImage(img.id, { emotion }), src).catch(() => null);
		images = images.map((i) => (i.id === img.id ? (saved ?? { ...i }) : i));
		if (saved) castStore.forget();
	}
	async function remove(img: Img) {
		await call(commands.deleteWorldinfoEntryImage(img.id), src);
		images = images.filter((i) => i.id !== img.id);
		castStore.forget();
	}
</script>

<div class="cast sc-cast-images">
	<ul>
		{#each images as img (img.id)}
			<li>
				<img src={fileSrc(img.thumbnailPath || img.path)} alt={img.emotion || $_("lorebook.castDefault")} loading="lazy" />
				<Input value={img.emotion} placeholder={$_("lorebook.castDefault")} aria-label={$_("lorebook.castEmotionAria")} onchange={(e) => void rename(img, e.currentTarget.value)} />
				<IconButton label={$_("common.delete")} size="sm" variant="danger" onclick={() => void remove(img)}><Trash2 /></IconButton>
			</li>
		{/each}
	</ul>
	<Button size="sm" variant="ghost" onclick={add}>{#snippet icon()}<ImagePlus />{/snippet}{$_("lorebook.castAdd")}</Button>
</div>

<style>
	.cast {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--thumb-sm), 1fr));
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: grid;
		grid-template-columns: 1fr auto;
		gap: var(--space-1);
		align-items: center;
	}
	img {
		grid-column: 1 / -1;
		width: 100%;
		aspect-ratio: 1;
		object-fit: cover;
		border-radius: var(--radius-md);
		background: var(--surface-2);
	}
</style>
