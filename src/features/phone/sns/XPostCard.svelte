<script lang="ts">
	// X(구 트위터) 타임라인 카드: 왼쪽 아바타 + 오른쪽 본문·인용·사진·5개 액션 바
	import { _ } from "svelte-i18n";
	import { BarChart2, Bookmark, Ellipsis, Heart, MessageCircle, Repeat2, Sparkles } from "@lucide/svelte";
	import { Avatar, Button, ContextMenu, type MenuItem } from "$shared/ui";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { relative } from "$shared/time";
	import type { SnsPost } from "$ipc/bindings";
	import { lookup, type Who } from "../phone.svelte";
	import { snsFeed, type Author } from "./feed.svelte";
	import { formatCompactCount, readXMeta, tokenizeXText } from "./xFormat";

	let {
		post,
		onauthor,
		onopen,
		onedit,
		ondelete,
		ontag,
	}: {
		post: SnsPost;
		onauthor: (a: Author) => void;
		onopen: (p: SnsPost) => void;
		onedit: (p: SnsPost) => void;
		ondelete: (p: SnsPost) => void;
		ontag?: (q: string) => void;
	} = $props();

	const who = $derived(post.authorId && (post.authorKind === "character" || post.authorKind === "persona") ? lookup({ kind: post.authorKind, id: post.authorId } as Who) : undefined);
	const author = $derived<Author>({ kind: post.authorKind, id: post.authorId ?? null, name: post.authorName });
	const meta = $derived(readXMeta(post));
	const tokens = $derived(tokenizeXText(post.caption));
	const handle = $derived(post.handle || post.authorName);

	let menu = $state<{ x: number; y: number; align: "end" } | null>(null);
	const items = $derived<MenuItem[]>([
		{ label: $_("common.edit"), onselect: () => onedit(post) },
		{ label: $_("common.delete"), danger: true, onselect: () => ondelete(post) },
	]);
</script>

<article class="tweet sc-sns-post">
	<div class="col-left">
		<button class="avatar-btn" aria-label={post.authorName} onclick={() => onauthor(author)}>
			<Avatar name={post.authorName} src={fileSrc(who?.avatar)} fit={who?.avatarFit} color={who?.color} size={40} />
		</button>
	</div>
	<div class="col-right">
		<header class="head">
			<button class="author-row" onclick={() => onauthor(author)}>
				<b class="name">{post.authorName}</b>
				{#if meta.verified}
					<svg class="verified" viewBox="0 0 22 22" aria-hidden="true">
						<path fill="#1d9bf0" d="M20.396 11c-.018-.646-.215-1.275-.57-1.816-.354-.54-.852-.972-1.438-1.246.223-.607.27-1.264.14-1.897-.131-.634-.437-1.218-.882-1.687-.47-.445-1.053-.75-1.687-.882-.633-.13-1.29-.083-1.897.14-.273-.587-.704-1.086-1.245-1.44S11.647 1.62 11 1.604c-.646.017-1.273.213-1.813.568s-.969.854-1.24 1.44c-.608-.223-1.267-.272-1.902-.14-.635.13-1.22.436-1.69.882-.445.47-.749 1.055-.878 1.688-.13.633-.08 1.29.144 1.896-.587.274-1.087.705-1.443 1.245-.356.54-.555 1.17-.574 1.817.02.647.218 1.276.574 1.817.356.54.856.972 1.443 1.245-.224.606-.274 1.263-.144 1.896.13.634.433 1.218.877 1.688.47.443 1.054.747 1.687.878.633.132 1.29.084 1.897-.136.274.586.705 1.084 1.246 1.439.54.354 1.17.551 1.816.569.647-.016 1.276-.213 1.817-.567s.972-.854 1.245-1.44c.604.239 1.266.296 1.903.164.636-.132 1.22-.447 1.68-.907.46-.46.776-1.044.908-1.681s.075-1.299-.165-1.903c.586-.274 1.084-.705 1.439-1.246.354-.54.551-1.17.569-1.816zM9.662 14.85l-3.429-3.428 1.293-1.302 2.072 2.072 4.4-4.794 1.347 1.246z" />
					</svg>
				{/if}
				<span class="handle">@{handle}</span>
				<span class="dot" aria-hidden="true">·</span>
				<time datetime={new Date(post.createdAt).toISOString()}>{relative(post.createdAt)}</time>
			</button>
			<button
				class="plain more-btn"
				aria-label={$_("phoneSns.postMenuAria")}
				onclick={(e) => {
					e.stopPropagation();
					const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
					menu = { x: r.right, y: r.bottom + 4, align: "end" };
				}}><Ellipsis /></button
			>
		</header>

		{#if post.caption}
			<!-- svelte-ignore a11y_click_events_have_key_events a11y_no_noninteractive_element_interactions -->
			<p class="body" onclick={() => onopen(post)}>
				{#each tokens as tok, i (i)}
					{#if tok.kind === "text"}
						{tok.value}
					{:else}
						<button
							type="button"
							class="token"
							onclick={(e) => {
								e.stopPropagation();
								ontag?.(tok.value);
							}}>{tok.value}</button
						>
					{/if}
				{/each}
			</p>
		{/if}

		{#if post.imagePath}
			<button class="media-wrap" aria-label={post.imagePrompt || post.caption || $_("phoneExtra.photoFallback")} onclick={() => onopen(post)}>
				<img class="media" src={fileSrc(post.imagePath)} alt={post.imagePrompt || post.caption} loading="lazy" />
			</button>
		{:else if post.imagePrompt}
			<div class="media text-photo">
				<p>{post.imagePrompt}</p>
				{#if plugins.on("imagegen")}
					<Button size="sm" variant="secondary" loading={!!snsFeed.drawing[post.id]} title={$_("phoneSns.drawCost")} onclick={() => void snsFeed.draw(post)}>{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSns.draw")}</Button>
				{/if}
			</div>
		{/if}

		{#if meta.quoted}
			<div class="quote">
				<div class="q-head">
					<b>{meta.quoted.author}</b>
					{#if meta.quoted.handle}<span>@{meta.quoted.handle}</span>{/if}
				</div>
				<p>{meta.quoted.text}</p>
			</div>
		{/if}

		<div class="actions">
			<button class="act reply" aria-label={$_("phoneX.replyAria")} onclick={() => onopen(post)}>
				<MessageCircle />
				<span>{formatCompactCount(post.comments.length)}</span>
			</button>
			<button class="act repost" class:on={meta.reposted} aria-label={$_("phoneX.repostAria")} aria-pressed={meta.reposted} onclick={() => void snsFeed.toggleRepost(post)}>
				<Repeat2 />
				<span>{formatCompactCount(meta.reposts)}</span>
			</button>
			<button class="act like" class:on={post.liked} aria-label={post.liked ? $_("phoneSns.unlikeAria") : $_("phoneSns.likeAria")} aria-pressed={post.liked} onclick={() => void snsFeed.like(post)}>
				<Heart />
				<span>{formatCompactCount(post.likes)}</span>
			</button>
			<span class="act views" aria-label={$_("phoneX.viewsAria")}>
				<BarChart2 />
				<span>{formatCompactCount(meta.views)}</span>
			</span>
			<button class="act bookmark" class:on={meta.bookmarked} aria-label={$_("phoneX.bookmarkAria")} aria-pressed={meta.bookmarked} onclick={() => void snsFeed.toggleBookmark(post)}>
				<Bookmark />
			</button>
		</div>
	</div>
</article>
<ContextMenu at={menu} {items} label={$_("phoneSns.postMenuAria")} onclose={() => (menu = null)} />

<style>
	.tweet {
		display: flex;
		gap: 10px;
		padding: 12px 14px 10px;
		border-bottom: 1px solid var(--x-line);
		transition: background 120ms ease;
	}
	.tweet:hover {
		background: color-mix(in srgb, currentColor 3%, transparent);
	}
	.col-left {
		flex: none;
		display: flex;
		flex-direction: column;
		align-items: center;
	}
	.avatar-btn {
		padding: 0;
		border: none;
		background: none;
		border-radius: 999px;
		cursor: pointer;
	}
	.col-right {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 5px;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.author-row {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		font-size: 13.5px;
		line-height: 1.25;
		cursor: pointer;
		text-align: left;
	}
	.name {
		font-weight: 700;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		flex-shrink: 0;
		max-width: 48%;
	}
	.verified {
		width: 15px;
		height: 15px;
		flex: none;
	}
	.handle,
	.dot,
	time {
		color: var(--x-faint);
		font-size: 12.5px;
		white-space: nowrap;
	}
	.handle {
		overflow: hidden;
		text-overflow: ellipsis;
		min-width: 0;
	}
	.plain {
		display: grid;
		place-items: center;
		padding: 2px;
		border: none;
		background: none;
		color: var(--x-faint);
		cursor: pointer;
		border-radius: 999px;
	}
	.plain:hover {
		color: #1d9bf0;
		background: rgb(29 155 240 / 0.1);
	}
	.more-btn :global(svg) {
		width: 16px;
		height: 16px;
	}
	.body {
		margin: 0;
		font-size: 14px;
		line-height: 1.42;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		cursor: pointer;
	}
	.token {
		display: inline;
		padding: 0;
		border: none;
		background: none;
		color: #1d9bf0;
		font: inherit;
		cursor: pointer;
	}
	.token:hover {
		text-decoration: underline;
	}
	.media-wrap {
		padding: 0;
		border: none;
		background: none;
		cursor: pointer;
		display: block;
		width: 100%;
		margin-top: 4px;
	}
	.media {
		width: 100%;
		max-height: 260px;
		object-fit: cover;
		border-radius: 14px;
		border: 1px solid var(--x-line);
		display: block;
	}
	.text-photo {
		margin-top: 4px;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 10px;
		padding: 18px 16px;
		min-height: 120px;
		background: var(--x-card);
	}
	.text-photo p {
		margin: 0;
		font-size: 12.5px;
		line-height: 1.45;
		color: var(--x-faint);
		font-style: italic;
		text-align: center;
	}
	.quote {
		margin-top: 4px;
		padding: 10px 12px;
		border: 1px solid var(--x-line);
		border-radius: 12px;
		background: color-mix(in srgb, currentColor 2%, transparent);
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.q-head {
		display: flex;
		align-items: center;
		gap: 5px;
		font-size: 12.5px;
	}
	.q-head span {
		color: var(--x-faint);
	}
	.quote p {
		margin: 0;
		font-size: 13px;
		line-height: 1.38;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-top: 4px;
		padding-right: 4px;
	}
	.act {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 4px 6px;
		margin: -4px -6px;
		border: none;
		border-radius: 999px;
		background: none;
		color: var(--x-faint);
		font: inherit;
		font-size: 12px;
		cursor: pointer;
		transition: color 120ms ease, background 120ms ease;
	}
	.act :global(svg) {
		width: 16px;
		height: 16px;
	}
	.act.views {
		cursor: default;
	}
	.act.reply:hover {
		color: #1d9bf0;
		background: rgb(29 155 240 / 0.1);
	}
	.act.repost:hover,
	.act.repost.on {
		color: #00ba7c;
	}
	.act.repost:hover {
		background: rgb(0 186 124 / 0.1);
	}
	.act.like:hover,
	.act.like.on {
		color: #f91880;
	}
	.act.like:hover {
		background: rgb(249 24 128 / 0.1);
	}
	.act.like.on :global(svg) {
		fill: currentColor;
	}
	.act.bookmark:hover,
	.act.bookmark.on {
		color: #1d9bf0;
	}
	.act.bookmark:hover {
		background: rgb(29 155 240 / 0.1);
	}
	.act.bookmark.on :global(svg) {
		fill: currentColor;
	}
</style>
