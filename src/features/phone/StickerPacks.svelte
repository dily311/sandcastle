<script lang="ts">
	// 이모티콘 팩 관리 (5-L-2, ADR-039 추가): 설정 > 폰 > 이모티콘 > 팩 관리.
	// 새 팩은 그림을 고르면 이름이 자동("팩 N"), 이모티콘 이름은 파일 이름 — 둘 다 그 자리에서 고친다. 뜻은 AI에게 같이 간다.
	// 지우기·빼기는 태그만 떼므로 그림은 갤러리에 남는다.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronLeft, ImagePlus, Plus, Star, Trash2, X } from "@lucide/svelte";
	import { Button, IconButton, Input } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { nextPackName, stickers } from "./stickers.svelte";

	let { onback }: { onback: () => void } = $props();
	let selected = $state<string | null>(null);
	let busy = $state(false);
	onMount(() => void stickers.load());

	const current = $derived(stickers.packs.find((p) => p.name === selected) ?? stickers.packs[0] ?? null);
	const items = $derived(current ? stickers.list.filter((s) => s.pack === current.name) : []);

	async function work(fn: () => Promise<void>) {
		busy = true;
		try {
			await fn();
		} finally {
			busy = false;
		}
	}
	async function newPack() {
		const paths = await pickFiles([IMAGE_FILES], true);
		if (!paths?.length) return;
		const name = nextPackName(
			stickers.packs.map((p) => p.name),
			$_("phoneUi.stickerPackBase"),
		);
		await work(() => stickers.add(name, paths));
		selected = name;
	}
	async function addTo(pack: string) {
		const paths = await pickFiles([IMAGE_FILES], true);
		if (paths?.length) await work(() => stickers.add(pack, paths));
	}
	async function renamePack(from: string, to: string) {
		await work(() => stickers.renamePack(from, to));
		if (to.trim() && !to.includes("/")) selected = to.trim();
	}
	async function deletePack(name: string) {
		if (!(await confirmAction({ title: $_("phoneUi.stickerDeletePack"), message: $_("phoneUi.stickerDeletePackMsg", { values: { name } }), confirmLabel: $_("phoneUi.stickerDeletePack"), danger: true }))) return;
		await work(() => stickers.deletePack(name));
		selected = null;
	}
</script>

<div class="packs sc-sticker-packs">
	<div class="head">
		<IconButton label={$_("phoneUi.backAria")} onclick={onback}><ChevronLeft /></IconButton>
		<h3>{$_("phoneUi.stickerPacks")}</h3>
	</div>

	<div class="pack-row" role="tablist" aria-label={$_("phoneUi.stickerPacks")}>
		{#each stickers.packs as p (p.name)}
			<button type="button" role="tab" class="pack" class:on={current?.name === p.name} aria-selected={current?.name === p.name} onclick={() => (selected = p.name)}>
				{#if p.cover}<img src={fileSrc(p.cover)} alt="" />{/if}
				<span class="pname">{p.name}</span>
				<span class="count">{p.count}</span>
			</button>
		{/each}
		<button type="button" class="pack new" disabled={busy} onclick={newPack}><Plus /><span class="pname">{$_("phoneUi.stickerNewPack")}</span></button>
	</div>

	{#if current}
		<div class="detail">
			<div class="bar">
				<Input value={current.name} aria-label={$_("phoneUi.stickerPackNameAria")} onchange={(e) => void renamePack(current.name, e.currentTarget.value)} />
				<Button size="sm" variant="secondary" disabled={busy} onclick={() => addTo(current.name)}>{#snippet icon()}<ImagePlus />{/snippet}{$_("phoneUi.stickerAddImages")}</Button>
				<Button size="sm" variant="ghost" disabled={busy} onclick={() => deletePack(current.name)}>{#snippet icon()}<Trash2 />{/snippet}{$_("phoneUi.stickerDeletePack")}</Button>
			</div>
			<ul class="grid">
				{#each items as s (s.path)}
					<li class="tile" class:cover={current.cover === s.path}>
						<div class="pic">
							<img src={fileSrc(s.path)} alt={s.name} loading="lazy" />
							<div class="acts">
								<IconButton size="sm" label={$_("phoneUi.stickerSetCover")} active={current.cover === s.path} onclick={() => work(() => stickers.setCover(s))}><Star /></IconButton>
								<IconButton size="sm" label={$_("phoneUi.stickerRemove")} onclick={() => work(() => stickers.remove(s))}><X /></IconButton>
							</div>
						</div>
						<Input value={s.name} aria-label={$_("phoneUi.stickerNameAria")} onchange={(e) => void work(() => stickers.rename(s, e.currentTarget.value))} />
						<Input value={s.description} placeholder={$_("phoneUi.stickerDescPlaceholder")} aria-label={$_("phoneUi.stickerDescAria")} onchange={(e) => void work(() => stickers.describe(s, e.currentTarget.value))} />
					</li>
				{/each}
			</ul>
			<p class="hint">{$_("phoneUi.stickerDescHint")}</p>
		</div>
	{:else}
		<p class="empty">{$_("phoneUi.stickerNoPacks")}</p>
	{/if}
</div>

<style>
	.packs {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.head h3 {
		margin: 0;
		font-size: var(--text-md);
	}
	.pack-row {
		display: flex;
		gap: var(--space-2);
		overflow-x: auto;
		padding: var(--space-1);
	}
	.pack {
		flex: none;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 4px;
		width: 84px;
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--text);
		font: inherit;
		cursor: pointer;
	}
	.pack.on {
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.pack img {
		width: 48px;
		height: 48px;
		object-fit: contain;
	}
	.pack.new {
		justify-content: center;
		color: var(--text-muted);
		border-style: dashed;
	}
	.pack.new :global(svg) {
		width: 20px;
		height: 20px;
	}
	.pname {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-xs);
	}
	.count {
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.detail {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.bar {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.bar :global(input) {
		flex: 1;
		min-width: 140px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.tile {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
	}
	.tile.cover {
		border-color: var(--warning);
	}
	.pic {
		position: relative;
		display: grid;
		place-items: center;
		height: 96px;
	}
	.pic {
		overflow: hidden;
	}
	.pic img {
		width: 100%;
		height: 100%;
		object-fit: contain;
	}
	.acts {
		position: absolute;
		top: 0;
		right: 0;
		display: flex;
	}
	.hint,
	.empty {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
