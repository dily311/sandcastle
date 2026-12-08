<script lang="ts">
	// 출연진의 감정 그림 (M46): 다인봇 말머리 `이름|감정:`의 그림이 된다.
	// 감정 이름은 처음에 파일 이름(smile.png → smile), 비우면 기본 그림.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ImagePlus, Trash2 } from "@lucide/svelte";
	import { Button, IconButton, Input } from "$shared/ui";
	import type { CastMemberImage_Serialize as Img } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { castStore } from "$features/character/castStore.svelte";

	let { memberId }: { memberId: string } = $props();
	const src = { source: "cast" };
	let images = $state<Img[]>([]);

	onMount(async () => {
		images = await call(commands.listCastMemberImages([memberId]), { ...src, silent: true }).catch(() => []);
	});

	async function add() {
		const paths = await pickFiles([IMAGE_FILES], true);
		if (!paths.length) return;
		const added = await call(commands.addCastMemberImages(memberId, paths), src).catch(() => null);
		if (!added) return;
		const ids = new Set(added.map((a) => a.id));
		images = [...images.filter((i) => !ids.has(i.id)), ...added];
		castStore.forget();
	}
	async function rename(img: Img, emotion: string) {
		if (emotion.trim() === img.emotion) return;
		const saved = await call(commands.updateCastMemberImage(img.id, emotion), src).catch(() => null);
		images = images.map((i) => (i.id === img.id ? (saved ?? { ...i }) : i));
		if (saved) castStore.forget();
	}
	async function remove(img: Img) {
		await call(commands.deleteCastMemberImage(img.id), src);
		images = images.filter((i) => i.id !== img.id);
		castStore.forget();
	}
</script>

<div class="cast-images sc-cast-images">
	{#if images.length}
		<ul>
			{#each images as img (img.id)}
				<li>
					<img src={fileSrc(img.thumbnailPath || img.path)} alt={img.emotion || $_("cast.emotionDefault")} loading="lazy" />
					<Input value={img.emotion} placeholder={$_("cast.emotionDefault")} aria-label={$_("cast.emotionAria")} onchange={(e) => void rename(img, e.currentTarget.value)} />
					<IconButton label={$_("common.delete")} size="sm" variant="danger" onclick={() => void remove(img)}><Trash2 /></IconButton>
				</li>
			{/each}
		</ul>
	{/if}
	<Button size="sm" variant="ghost" onclick={add}>{#snippet icon()}<ImagePlus />{/snippet}{$_("cast.imagesAdd")}</Button>
</div>

<style>
	.cast-images {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-2);
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--thumb-sm), 1fr));
		gap: var(--space-2);
		width: 100%;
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
