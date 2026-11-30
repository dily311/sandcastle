<script lang="ts">
	// 폰 SNS 앱 (5-M-2-3, ADR-040): 피드·계정 페이지·게시물 쓰기.
	// 새로고침은 AI 한 번(누를 때만). 위의 칩 = 새로고침에 넣을 대화 — 눌러 끄면 그 대화는 읽지 않는다.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronLeft, FileSearch, ImagePlus, Plus, RefreshCw, X } from "@lucide/svelte";
	import { Avatar, Button, Dialog, Input, Spinner, Textarea } from "$shared/ui";
	import type { SnsPreview } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import type { SnsPost } from "$ipc/bindings";
	import { lookup, type Who } from "../phone.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { pluginSetting } from "$shared/stores/aiTools.svelte";
	import { SNS_APP, snsFeed, type Author } from "./feed.svelte";
	import SnsPostCard from "./SnsPostCard.svelte";

	let { owner, onback }: { owner: Who; onback: () => void } = $props();
	const me = $derived.by<Author>(() => ({ kind: owner.kind, id: owner.id, name: lookup(owner)?.name ?? "" }));

	onMount(() => {
		void snsFeed.load(owner);
		if (!pluginSetting.value) void pluginSetting.load();
	});
	// 새로고침 때 모두 그리기 (5-M-2-4): 옵션 + 그림 생성·이미지 자동 생성이 켜졌을 때만
	const drawAll = $derived(!!pluginSetting.value?.sns?.drawAll && plugins.on("imageauto") && plugins.on("imagegen"));

	// ---- 보낼 내용 (5-M-9): 새로고침이 보낼 프롬프트 그대로, AI 호출 없음 ----
	let previewOpen = $state(false);
	let preview = $state<SnsPreview | null>(null);
	async function openPreview() {
		previewOpen = true;
		preview = null;
		preview = await call(commands.snsPreview(owner.kind, owner.id, snsFeed.exclude), { source: "sns" }).catch(() => null);
	}

	// ---- 화면 상태 ----
	let account = $state<Author | null>(null);
	const sameAuthor = (p: SnsPost, a: Author) => (a.id ? p.authorId === a.id : !p.authorId && p.authorName === a.name);
	const shown = $derived(account ? snsFeed.posts.filter((p) => sameAuthor(p, account as Author)) : snsFeed.posts);
	const accountWho = $derived(account?.id && (account.kind === "character" || account.kind === "persona") ? lookup({ kind: account.kind, id: account.id } as Who) : undefined);

	// 쓰기·고치기
	let composing = $state<{ id: string | null; caption: string; location: string; imagePath: string | null; imagePrompt: string; createdAt: number | null; author: Author; likes: number; liked: boolean } | null>(null);
	function startNew() {
		composing = { id: null, caption: "", location: "", imagePath: null, imagePrompt: "", createdAt: null, author: me, likes: 0, liked: false };
	}
	function startEdit(p: SnsPost) {
		composing = { id: p.id, caption: p.caption, location: p.location, imagePath: p.imagePath ?? null, imagePrompt: p.imagePrompt, createdAt: p.createdAt, author: { kind: p.authorKind, id: p.authorId ?? null, name: p.authorName }, likes: p.likes, liked: p.liked };
	}
	async function pickPhoto() {
		if (!composing) return;
		const [path] = (await pickFiles([IMAGE_FILES], false)) ?? [];
		if (!path) return;
		const imported = await call(commands.importGalleryImages([path]), { source: "sns" });
		if (composing && imported[0]?.path) composing.imagePath = imported[0].path;
	}
	async function publish() {
		const c = composing;
		if (!c || (!c.caption.trim() && !c.imagePath && !c.imagePrompt.trim())) return;
		const old = c.id ? snsFeed.posts.find((p) => p.id === c.id) : undefined;
		const saved = await snsFeed.save({
			id: c.id,
			app: SNS_APP,
			ownerKind: owner.kind,
			ownerId: owner.id,
			authorKind: c.author.kind,
			authorId: c.author.id,
			authorName: c.author.name,
			handle: old?.handle ?? "",
			caption: c.caption.trim(),
			imagePrompt: c.imagePrompt.trim(),
			imagePath: c.imagePath,
			location: c.location.trim(),
			likes: c.likes,
			liked: c.liked,
			meta: old?.meta ?? null,
			createdAt: c.createdAt,
		});
		composing = null;
		// 새 게시물이면 연락처들의 반응 (AI 한 번 — 올리기가 실행 주체)
		if (!c.id) void snsFeed.react(saved);
	}
	async function remove(p: SnsPost) {
		if (!(await confirmAction({ title: $_("phoneSns.deleteTitle"), message: $_("phoneSns.deleteMsg"), confirmLabel: $_("common.delete"), danger: true }))) return;
		await snsFeed.remove(p);
		toasts.success($_("phoneSns.deleted"));
	}
	const sourceLabel = (s: { kind: string; characterName: string; title: string }) => (s.kind === "phone" ? $_("phoneSns.sourcePhone", { values: { name: s.characterName } }) : $_("phoneSns.sourceChat", { values: { name: s.characterName, title: s.title } }));
</script>

<div class="sns sc-sns-{SNS_APP}">
	{#if composing}
		{@const c = composing}
		<div class="bar">
			<button class="plain" aria-label={$_("common.cancel")} onclick={() => (composing = null)}><X /></button>
			<h2>{c.id ? $_("phoneSns.editTitle") : $_("phoneSns.newTitle")}</h2>
			<Button size="sm" disabled={!c.caption.trim() && !c.imagePath && !c.imagePrompt.trim()} onclick={publish}>{c.id ? $_("common.save") : $_("phoneSns.publish")}</Button>
		</div>
		<div class="compose">
			{#if c.imagePath}
				<div class="pic"><img src={fileSrc(c.imagePath)} alt="" /><button class="plain rm" aria-label={$_("phoneSns.removePhoto")} onclick={() => (c.imagePath = null)}><X /></button></div>
			{:else}
				<button class="pick" onclick={pickPhoto}><ImagePlus />{$_("phoneSns.addPhoto")}</button>
			{/if}
			<Textarea bind:value={c.caption} rows={4} placeholder={$_("phoneSns.captionPlaceholder")} aria-label={$_("phoneSns.captionPlaceholder")} />
			<Input bind:value={c.location} placeholder={$_("phoneSns.locationPlaceholder")} aria-label={$_("phoneSns.locationPlaceholder")} />
		</div>
	{:else}
		<div class="bar">
			<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={() => (account ? (account = null) : onback())}><ChevronLeft /></button>
			<h2 class="logo">{account ? account.name : $_("phoneSns.appName")}</h2>
			{#if !account}
				<button class="plain" aria-label={$_("phoneSns.previewAria")} title={$_("phoneSns.previewAria")} onclick={openPreview}><FileSearch /></button>
				<button class="plain" aria-label={$_("phoneSns.newPost")} onclick={startNew}><Plus /></button>
				<button class="plain" class:spin={snsFeed.refreshing} aria-label={$_("phoneSns.refresh")} title={$_("phoneSns.refreshCost")} disabled={snsFeed.refreshing} onclick={() => void snsFeed.refresh(drawAll)}><RefreshCw /></button>
			{/if}
		</div>

		{#if account}
			<div class="profile">
				<Avatar name={account.name} src={fileSrc(accountWho?.avatar)} fit={accountWho?.avatarFit} color={accountWho?.color} size={72} />
				<div><b>{account.name}</b><span>{$_("phoneSns.postCount", { values: { n: shown.length } })}</span></div>
			</div>
		{:else if snsFeed.sources.length}
			<div class="chips" role="group" aria-label={$_("phoneSns.sourcesAria")}>
				{#each snsFeed.sources as s (s.conversationId)}
					{@const off = snsFeed.exclude.includes(s.conversationId)}
					<button class="chip" class:off class:used={snsFeed.used?.includes(s.conversationId)} aria-pressed={!off} onclick={() => snsFeed.toggleSource(s.conversationId)}>{sourceLabel(s)}</button>
				{/each}
			</div>
		{/if}

		<div class="feed">
			{#if snsFeed.loading}
				<p class="none">{$_("phoneExtra.loading")}</p>
			{:else if !shown.length}
				<p class="none">{account ? $_("phoneSns.emptyAccount") : $_("phoneSns.empty")}</p>
			{:else}
				{#each shown as p (p.id)}
					<SnsPostCard post={p} {me} onauthor={(a) => (account = a)} onedit={startEdit} ondelete={remove} />
				{/each}
			{/if}
		</div>
	{/if}
</div>

<Dialog bind:open={previewOpen} title={$_("phoneSns.previewTitle")} size="lg">
	{#if preview}
		<p class="meta">{$_("phoneSns.previewMeta", { values: { tokens: preview.tokens, max: preview.maxTokens, n: preview.used.length } })}</p>
		<pre class="prompt">{preview.prompt}</pre>
	{:else}
		<Spinner />
	{/if}
</Dialog>

<style>
	.meta {
		margin: 0 0 var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.prompt {
		margin: 0;
		max-height: 60vh;
		overflow: auto;
		padding: var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		font-size: var(--text-xs);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.sns {
		--sns-line: color-mix(in srgb, currentColor 12%, transparent);
		--sns-faint: color-mix(in srgb, currentColor 55%, transparent);
		--sns-text-soft: color-mix(in srgb, currentColor 85%, transparent);
		--sns-card: color-mix(in srgb, var(--accent) 10%, transparent);
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 8px 14px 10px;
		border-bottom: 1px solid var(--sns-line);
	}
	.bar h2 {
		flex: 1;
		margin: 0;
		font-size: 18px;
	}
	.logo {
		font-family: var(--font-display, inherit);
		letter-spacing: -0.01em;
	}
	.plain {
		display: grid;
		place-items: center;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		cursor: pointer;
	}
	.plain :global(svg) {
		width: 22px;
		height: 22px;
	}
	.plain:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.spin :global(svg) {
		animation: spin 1s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	.chips {
		display: flex;
		gap: 6px;
		padding: 8px 12px;
		overflow-x: auto;
		border-bottom: 1px solid var(--sns-line);
	}
	.chip {
		flex: none;
		padding: 4px 10px;
		border: 1px solid var(--sns-line);
		border-radius: 999px;
		background: var(--sns-card);
		color: inherit;
		font: inherit;
		font-size: 12px;
		cursor: pointer;
	}
	.chip.off {
		background: transparent;
		color: var(--sns-faint);
		text-decoration: line-through;
	}
	.chip.used {
		border-color: var(--accent);
	}
	.profile {
		display: flex;
		align-items: center;
		gap: 14px;
		padding: 14px;
		border-bottom: 1px solid var(--sns-line);
	}
	.profile div {
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-size: 14px;
	}
	.profile span {
		color: var(--sns-faint);
		font-size: 12px;
	}
	.feed {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: 14px;
		padding-top: 12px;
	}
	.none {
		padding: 40px 24px;
		text-align: center;
		color: var(--sns-faint);
		font-size: 13px;
		line-height: 1.6;
	}
	.compose {
		display: flex;
		flex-direction: column;
		gap: 10px;
		padding: 12px;
		overflow-y: auto;
	}
	.pick {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 6px;
		aspect-ratio: 1;
		border: 1px dashed var(--sns-line);
		border-radius: 12px;
		background: var(--sns-card);
		color: var(--sns-faint);
		font: inherit;
		font-size: 13px;
		cursor: pointer;
	}
	.pick :global(svg) {
		width: 28px;
		height: 28px;
	}
	.pic {
		position: relative;
	}
	.pic img {
		width: 100%;
		aspect-ratio: 1;
		object-fit: cover;
		border-radius: 12px;
		display: block;
	}
	.rm {
		position: absolute;
		top: 8px;
		right: 8px;
		padding: 4px;
		border-radius: 999px;
		background: rgb(0 0 0 / 0.5);
		color: white;
	}
</style>
