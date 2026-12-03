<script lang="ts">
	// 피드의 게시물 하나 (5-M-2-3): 올린 사람·그림(없으면 그림 설명 카드)·좋아요·글·댓글
	import { _ } from "svelte-i18n";
	import { Ellipsis, Heart, MessageCircle, Send, Sparkles } from "@lucide/svelte";
	import { Avatar, Button, ContextMenu, type MenuItem } from "$shared/ui";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { relative } from "$shared/time";
	import type { SnsPost } from "$ipc/bindings";
	import { lookup, type Who } from "../phone.svelte";
	import { snsFeed, type Author } from "./feed.svelte";

	let {
		post,
		me,
		onauthor,
		onedit,
		ondelete,
	}: {
		post: SnsPost;
		/** 폰 주인 (댓글 쓰는 사람) */
		me: Author;
		onauthor: (a: Author) => void;
		onedit: (p: SnsPost) => void;
		ondelete: (p: SnsPost) => void;
	} = $props();

	const who = $derived(post.authorId && (post.authorKind === "character" || post.authorKind === "persona") ? lookup({ kind: post.authorKind, id: post.authorId } as Who) : undefined);
	const author = $derived<Author>({ kind: post.authorKind, id: post.authorId ?? null, name: post.authorName });
	let draft = $state("");
	let menu = $state<{ x: number; y: number; align: "end" } | null>(null);
	const items = $derived<MenuItem[]>([
		{ label: $_("common.edit"), onselect: () => onedit(post) },
		{ label: $_("common.delete"), danger: true, onselect: () => ondelete(post) },
	]);

	let open = $state(false);

	async function send() {
		const t = draft.trim();
		if (!t) return;
		draft = "";
		await snsFeed.comment(post, me, t);
		// 남의 게시물이면 주인이 답글 (AI 한 번)
		if (!(post.authorKind === me.kind && post.authorId === me.id)) void snsFeed.reply(post);
	}
</script>

<article class="post sc-sns-post">
	<header>
		<button class="who" onclick={() => onauthor(author)}>
			<Avatar name={post.authorName} src={fileSrc(who?.avatar)} fit={who?.avatarFit} color={who?.color} size={32} />
			<span class="names"><b>{post.handle || post.authorName}</b>{#if post.location}<small>{post.location}</small>{/if}</span>
		</button>
		<button
			class="plain"
			aria-label={$_("phoneSns.postMenuAria")}
			onclick={(e) => {
				const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
				menu = { x: r.right, y: r.bottom + 4, align: "end" };
			}}><Ellipsis /></button
		>
	</header>

	{#if post.imagePath}
		<img class="photo" src={fileSrc(post.imagePath)} alt={post.imagePrompt || post.caption} loading="lazy" />
	{:else if post.imagePrompt}
		<!-- 그림 설명 카드 (ADR-040 ④): 그림 생성이 켜졌으면 눌러서 한 장 그리기 (이미지 요금 1회) -->
		<div class="photo text-photo">
			<p>{post.imagePrompt}</p>
			{#if plugins.on("imagegen")}
				<Button size="sm" variant="secondary" loading={!!snsFeed.drawing[post.id]} title={$_("phoneSns.drawCost")} onclick={() => void snsFeed.draw(post)}>{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSns.draw")}</Button>
			{/if}
		</div>
	{/if}

	<div class="acts">
		<button class="plain" class:liked={post.liked} aria-label={post.liked ? $_("phoneSns.unlikeAria") : $_("phoneSns.likeAria")} aria-pressed={post.liked} onclick={() => void snsFeed.like(post)}><Heart /></button>
		<button class="plain" onclick={() => open = !open} aria-label={post.liked ? $_("phoneSns.showComment") : $_("phoneSns.hiddenComment")}><MessageCircle /></button>
		<span class="likes">{$_("phoneSns.likes", { values: { n: post.likes } })}</span>
	</div>

	{#if post.caption}
		<div class="caption" class:hidden={!open}>
			<p class="caption-text"><b>{post.handle || post.authorName}</b> {post.caption}</p>
			{#if !open}<button class="more" onclick={() => open = !open}>{$_("phoneSns.more")}</button>{/if}
		</div>
	{/if}
	{#if open}
		{#each post.comments as c (c.id)}
			<p class="comment"><b>{c.authorName}</b> {c.text}</p>
		{/each}
		{#if snsFeed.waiting[post.id]}<p class="comment typing" aria-live="polite">{$_("phoneSns.typing")}</p>{/if}
		<time datetime={new Date(post.createdAt).toISOString()}>{relative(post.createdAt)}</time>

		<form
			class="reply"
			onsubmit={(e) => {
				e.preventDefault();
				void send();
			}}
		>
			<input bind:value={draft} placeholder={$_("phoneSns.commentPlaceholder")} aria-label={$_("phoneSns.commentAria")} />
			<button class="plain" type="submit" aria-label={$_("phoneSns.commentSend")} disabled={!draft.trim()}><Send /></button>
		</form>
	{/if}
</article>
<ContextMenu at={menu} {items} label={$_("phoneSns.postMenuAria")} onclose={() => (menu = null)} />

<style>
	.post {
		display: flex;
		flex-direction: column;
		gap: 12px;
		padding-bottom: 14px;
		border-bottom: 1px solid var(--sns-line);
		max-width: var(--page-reading);
		margin: 0 auto;
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 0 12px;
	}
	.who {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		cursor: pointer;
		text-align: left;
	}
	.names {
		display: flex;
		flex-direction: column;
		font-size: 13px;
		line-height: 1.2;
	}
	.names small {
		color: var(--sns-faint);
		font-size: 11px;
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
	.plain:disabled {
		opacity: 0.4;
		cursor: default;
	}
	.plain :global(svg),
	.acts > :global(svg) {
		width: 18px;
		height: 18px;
	}
	.liked {
		color: var(--danger);
	}
	.liked :global(svg) {
		fill: currentColor;
	}
	.photo {
		width: 100%;
		aspect-ratio: 1;
		object-fit: cover;
		display: block;
	}
	.text-photo {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 14px;
		padding: 24px;
		background: var(--sns-card);
	}
	.text-photo p {
		margin: 0;
		font-size: 13px;
		line-height: 1.5;
		color: var(--sns-faint);
		font-style: italic;
		text-align: center;
	}
	.acts {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 0 12px;
	}
	.likes {
		margin-left: auto;
		font-size: 13px;
		font-weight: 600;
	}
	.caption {
		overflow: hidden;
		padding: 0 12px;
		gap: 8px;
	}

	.caption .more {
		padding: 0;
		font-size: var(--text-sm);
		border-radius: var(--radius-xs);
		color: var(--sns-faint);
		border: none;
		background: none;
		white-space: nowrap;
	}

	.caption-text,
	.comment {
		margin: 0;
		font-size: 13px;
		line-height: 1.45;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.comment {
		padding: 0 12px;
		color: var(--sns-text-soft);
	}
	.typing {
		color: var(--sns-faint);
		font-style: italic;
	}
	time {
		padding: 0 12px;
		font-size: 11px;
		color: var(--sns-faint);
	}
	.reply {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0 12px;
	}
	.reply input {
		flex: 1;
		min-width: 0;
		padding: 6px 0;
		border: none;
		border-bottom: 1px solid var(--sns-line);
		background: transparent;
		color: inherit;
		font: inherit;
		font-size: 13px;
	}
	.reply input:focus {
		outline: none;
		border-bottom-color: var(--accent);
	}
</style>
