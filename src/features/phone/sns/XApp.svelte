<script lang="ts">
	// 폰 X(구 트위터) 모방 앱: 추천/팔로잉 타임라인 · 게시물 상세/답글 타래 · 프로필 · 검색 · 북마크 · 작성
	import { onMount, untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { Bookmark, ChevronLeft, Feather, Heart, Home, ImagePlus, MessageCircle, RefreshCw, Repeat2, Search, Sparkles, User, X } from "@lucide/svelte";
	import { Avatar, Button } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { pluginSetting } from "$shared/stores/aiTools.svelte";
	import { relative } from "$shared/time";
	import { getAppLocale } from "$lib/utils/i18n";
	import type { SnsPost } from "$ipc/bindings";
	import { lookup, type Who } from "../phone.svelte";
	import { snsFeed, type Author } from "./feed.svelte";
	import XPostCard from "./XPostCard.svelte";
	import { formatCompactCount, readXMeta, tokenizeXText } from "./xFormat";

	const X_APP = "x" as const;
	const MAX_CHARS = 280;

	let { owner, onback }: { owner: Who; onback: () => void } = $props();
	const ownerWho = $derived(lookup(owner));
	const me = $derived.by<Author>(() => ({ kind: owner.kind, id: owner.id, name: ownerWho?.name ?? "" }));

	onMount(() => {
		if (!pluginSetting.value) void pluginSetting.load();
	});
	$effect(() => {
		const kind = owner.kind;
		const id = owner.id;
		untrack(() => {
			void snsFeed.load({ kind, id }, X_APP);
		});
	});

	const drawAll = $derived(!!pluginSetting.value?.sns?.drawAll && plugins.on("imagegen") && !!pluginSetting.value?.imageGen?.autoGenerate);

	// ---- 화면 상태 ----
	let navTab = $state<"home" | "search" | "bookmarks" | "profile">("home");
	let feedTab = $state<"foryou" | "following">("foryou");
	let profileTab = $state<"posts" | "media">("posts");
	let searchQuery = $state("");
	let account = $state<Author | null>(null);
	let openPostId = $state<string | null>(null);
	let replyDraft = $state("");

	const sameAuthor = (p: SnsPost, a: Author) => (a.id ? p.authorId === a.id : !p.authorId && p.authorName === a.name);
	const openPost = $derived(openPostId ? (snsFeed.posts.find((p) => p.id === openPostId) ?? null) : null);
	const activeAccount = $derived(navTab === "profile" ? (account ?? me) : account);
	const accountWho = $derived(activeAccount?.id && (activeAccount.kind === "character" || activeAccount.kind === "persona") ? lookup({ kind: activeAccount.kind, id: activeAccount.id } as Who) : undefined);

	const filteredPosts = $derived.by(() => {
		if (activeAccount) {
			const list = snsFeed.posts.filter((p) => sameAuthor(p, activeAccount));
			return profileTab === "media" ? list.filter((p) => !!p.imagePath || !!p.imagePrompt) : list;
		}
		if (navTab === "bookmarks") {
			return snsFeed.posts.filter((p) => readXMeta(p).bookmarked);
		}
		if (navTab === "search") {
			const q = searchQuery.trim().toLowerCase();
			if (!q) return snsFeed.posts;
			return snsFeed.posts.filter(
				(p) =>
					p.caption.toLowerCase().includes(q) ||
					p.authorName.toLowerCase().includes(q) ||
					p.handle.toLowerCase().includes(q),
			);
		}
		if (feedTab === "following") {
			return snsFeed.posts.filter((p) => p.authorKind === "character" || sameAuthor(p, me));
		}
		return snsFeed.posts;
	});

	// ---- 작성 / 수정 ----
	let composing = $state<{ id: string | null; caption: string; imagePath: string | null; imagePrompt: string; createdAt: number | null; author: Author; likes: number; liked: boolean; saving: boolean } | null>(null);

	function startNew() {
		composing = { id: null, caption: "", imagePath: null, imagePrompt: "", createdAt: null, author: me, likes: 0, liked: false, saving: false };
	}
	function startEdit(p: SnsPost) {
		composing = { id: p.id, caption: p.caption, imagePath: p.imagePath ?? null, imagePrompt: p.imagePrompt, createdAt: p.createdAt, author: { kind: p.authorKind, id: p.authorId ?? null, name: p.authorName }, likes: p.likes, liked: p.liked, saving: false };
	}
	async function pickPhoto() {
		if (!composing || composing.saving) return;
		const [path] = (await pickFiles([IMAGE_FILES], false)) ?? [];
		if (!path) return;
		const imported = await call(commands.importGalleryImages([path]), { source: "sns" });
		if (composing && imported[0]?.path) {
			composing.imagePath = imported[0].path;
			composing.imagePrompt = "";
		}
	}
	async function publish() {
		const c = composing;
		if (!c || c.saving || (!c.caption.trim() && !c.imagePath && !c.imagePrompt.trim())) return;
		c.saving = true;
		try {
			const old = c.id ? snsFeed.posts.find((p) => p.id === c.id) : undefined;
			const saved = await snsFeed.save({
				id: c.id,
				app: X_APP,
				ownerKind: owner.kind,
				ownerId: owner.id,
				authorKind: c.author.kind,
				authorId: c.author.id,
				authorName: c.author.name,
				handle: old?.handle ?? "",
				caption: c.caption.trim(),
				imagePrompt: c.imagePrompt.trim(),
				imagePath: c.imagePath,
				location: "",
				likes: c.likes,
				liked: c.liked,
				meta: old?.meta ?? { reposts: 0, reposted: false, views: 1, bookmarked: false, verified: false },
				createdAt: c.createdAt,
			});
			composing = null;
			if (!c.id) void snsFeed.react(saved);
		} catch {
			if (composing === c) c.saving = false;
		}
	}
	async function remove(p: SnsPost) {
		if (!(await confirmAction({ title: $_("phoneSns.deleteTitle"), message: $_("phoneSns.deleteMsg"), confirmLabel: $_("common.delete"), danger: true }))) return;
		if (openPostId === p.id) openPostId = null;
		await snsFeed.remove(p);
		toasts.success($_("phoneSns.deleted"));
	}
	async function sendReply(post: SnsPost) {
		const t = replyDraft.trim();
		if (!t) return;
		replyDraft = "";
		await snsFeed.comment(post, me, t);
		if (!(post.authorKind === me.kind && post.authorId === me.id)) void snsFeed.reply(post);
	}

	function openProfile(a: Author) {
		openPostId = null;
		account = a;
		profileTab = "posts";
	}
	function openTag(q: string) {
		openPostId = null;
		account = null;
		navTab = "search";
		searchQuery = q;
	}
	function goBack() {
		if (openPostId) {
			openPostId = null;
			return;
		}
		if (account) {
			account = null;
			if (navTab === "profile") navTab = "home";
			return;
		}
		if (navTab !== "home") {
			navTab = "home";
			return;
		}
		onback();
	}

	const sourceLabel = (s: { kind: string; characterName: string; title: string }) => (s.kind === "phone" ? $_("phoneSns.sourcePhone", { values: { name: s.characterName } }) : $_("phoneSns.sourceChat", { values: { name: s.characterName, title: s.title } }));
	const dateLoc = $derived(getAppLocale() === "en" ? "en-US" : "ko-KR");
	function fullDate(ms: number) {
		const d = new Date(ms);
		return `${d.toLocaleTimeString(dateLoc, { hour: "numeric", minute: "2-digit" })} · ${d.toLocaleDateString(dateLoc, { year: "numeric", month: "short", day: "numeric" })}`;
	}
	const profileHandle = $derived.by(() => {
		if (!activeAccount) return "";
		const hit = snsFeed.posts.find((p) => sameAuthor(p, activeAccount));
		return hit?.handle || activeAccount.name.toLowerCase().replace(/\s+/g, "_");
	});
</script>

<div class="x-app sc-sns-x">
	{#if composing}
		{@const c = composing}
		<div class="bar compose-bar">
			<button class="cancel-btn" onclick={() => (composing = null)}>{$_("common.cancel")}</button>
			<button class="post-pill" disabled={c.saving || (!c.caption.trim() && !c.imagePath && !c.imagePrompt.trim())} onclick={publish}>
				{c.id ? $_("common.save") : $_("phoneX.postBtn")}
			</button>
		</div>
		<div class="compose-body">
			<Avatar name={me.name} src={fileSrc(ownerWho?.avatar)} fit={ownerWho?.avatarFit} color={ownerWho?.color} size={38} />
			<div class="compose-main">
				<textarea
					class="compose-input"
					bind:value={c.caption}
					rows={5}
					placeholder={$_("phoneX.composePlaceholder")}
					aria-label={$_("phoneX.composePlaceholder")}
				></textarea>
				{#if c.imagePath}
					<div class="pic">
						<img src={fileSrc(c.imagePath)} alt="" />
						<button class="plain rm" aria-label={$_("phoneSns.removePhoto")} onclick={() => (c.imagePath = null)}><X /></button>
					</div>
				{/if}
			</div>
		</div>
		<div class="compose-tools">
			<button class="tool-btn" aria-label={$_("phoneSns.addPhoto")} onclick={pickPhoto}><ImagePlus /></button>
			<span class="char-count" class:over={c.caption.length > MAX_CHARS}>{MAX_CHARS - c.caption.length}</span>
		</div>
	{:else if openPost}
		{@const p = openPost}
		{@const pWho = p.authorId && (p.authorKind === "character" || p.authorKind === "persona") ? lookup({ kind: p.authorKind, id: p.authorId } as Who) : undefined}
		{@const pMeta = readXMeta(p)}
		{@const pAuthor = { kind: p.authorKind, id: p.authorId ?? null, name: p.authorName }}
		<div class="bar">
			<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={() => (openPostId = null)}><ChevronLeft /></button>
			<h2>{$_("phoneX.postDetailTitle")}</h2>
		</div>
		<div class="scroll">
			<article class="detail-post">
				<button class="detail-head" onclick={() => openProfile(pAuthor)}>
					<Avatar name={p.authorName} src={fileSrc(pWho?.avatar)} fit={pWho?.avatarFit} color={pWho?.color} size={42} />
					<div class="detail-names">
						<b>{p.authorName}</b>
						<span>@{p.handle || p.authorName}</span>
					</div>
				</button>
				{#if p.caption}
					<p class="detail-body">
						{#each tokenizeXText(p.caption) as tok, i (i)}
							{#if tok.kind === "text"}{tok.value}{:else}<button type="button" class="token" onclick={() => openTag(tok.value)}>{tok.value}</button>{/if}
						{/each}
					</p>
				{/if}
				{#if p.imagePath}
					<img class="detail-media" src={fileSrc(p.imagePath)} alt={p.imagePrompt || p.caption} />
				{:else if p.imagePrompt}
					<div class="detail-media text-photo">
						<p>{p.imagePrompt}</p>
						{#if plugins.on("imagegen")}
							<Button size="sm" variant="secondary" loading={!!snsFeed.drawing[p.id]} title={$_("phoneSns.drawCost")} onclick={() => void snsFeed.draw(p)}>{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSns.draw")}</Button>
						{/if}
					</div>
				{/if}
				{#if pMeta.quoted}
					<div class="quote">
						<div class="q-head"><b>{pMeta.quoted.author}</b>{#if pMeta.quoted.handle}<span>@{pMeta.quoted.handle}</span>{/if}</div>
						<p>{pMeta.quoted.text}</p>
					</div>
				{/if}
				<div class="detail-time">
					<span>{fullDate(p.createdAt)}</span>
					{#if pMeta.views > 0}
						<span>·</span>
						<strong>{formatCompactCount(pMeta.views)}</strong>
						<span>{$_("phoneX.viewsLabel")}</span>
					{/if}
				</div>
				<div class="detail-stats">
					<span><strong>{pMeta.reposts}</strong> {$_("phoneX.repostsLabel")}</span>
					<span><strong>{p.likes}</strong> {$_("phoneX.likesLabel")}</span>
					<span><strong>{p.comments.length}</strong> {$_("phoneX.repliesLabel")}</span>
				</div>
				<div class="detail-acts">
					<button class="act reply" aria-label={$_("phoneX.replyAria")} onclick={() => document.getElementById("x-reply-input")?.focus()}><MessageCircle /></button>
					<button class="act repost" class:on={pMeta.reposted} aria-label={$_("phoneX.repostAria")} aria-pressed={pMeta.reposted} onclick={() => void snsFeed.toggleRepost(p)}><Repeat2 /></button>
					<button class="act like" class:on={p.liked} aria-label={p.liked ? $_("phoneSns.unlikeAria") : $_("phoneSns.likeAria")} aria-pressed={p.liked} onclick={() => void snsFeed.like(p)}><Heart /></button>
					<button class="act bookmark" class:on={pMeta.bookmarked} aria-label={$_("phoneX.bookmarkAria")} aria-pressed={pMeta.bookmarked} onclick={() => void snsFeed.toggleBookmark(p)}><Bookmark /></button>
				</div>
			</article>

			<div class="replies">
				{#each p.comments as c (c.id)}
					{@const cWho = c.authorId && (c.authorKind === "character" || c.authorKind === "persona") ? lookup({ kind: c.authorKind, id: c.authorId } as Who) : undefined}
					<div class="reply-item">
						<Avatar name={c.authorName} src={fileSrc(cWho?.avatar)} fit={cWho?.avatarFit} color={cWho?.color} size={34} />
						<div class="reply-main">
							<div class="reply-head">
								<b>{c.authorName}</b>
								<span>·</span>
								<time datetime={new Date(c.createdAt).toISOString()}>{relative(c.createdAt)}</time>
							</div>
							<p class="replying-to">{$_("phoneX.replyingTo", { values: { handle: p.handle || p.authorName } })}</p>
							<p class="reply-text">{c.text}</p>
						</div>
					</div>
				{:else}
					<p class="none small">{$_("phoneX.noReplies")}</p>
				{/each}
				{#if snsFeed.waiting[p.id]}
					<p class="typing" aria-live="polite">{$_("phoneSns.typing")}</p>
				{/if}
			</div>
		</div>
		<form
			class="reply-bar"
			onsubmit={(e) => {
				e.preventDefault();
				void sendReply(p);
			}}
		>
			<Avatar name={me.name} src={fileSrc(ownerWho?.avatar)} fit={ownerWho?.avatarFit} color={ownerWho?.color} size={30} />
			<input id="x-reply-input" bind:value={replyDraft} placeholder={$_("phoneX.replyPlaceholder")} aria-label={$_("phoneX.replyAria")} />
			<button class="post-pill sm" type="submit" disabled={!replyDraft.trim()}>{$_("phoneX.replyBtn")}</button>
		</form>
	{:else}
		<div class="bar top-bar">
			<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={goBack}><ChevronLeft /></button>
			{#if activeAccount}
				<div class="bar-title">
					<h2>{activeAccount.name}</h2>
					<small>{$_("phoneSns.postCount", { values: { n: filteredPosts.length } })}</small>
				</div>
			{:else if navTab === "search"}
				<label class="x-search">
					<Search />
					<input bind:value={searchQuery} placeholder={$_("phoneX.searchPlaceholder")} aria-label={$_("phoneX.searchPlaceholder")} />
				</label>
			{:else if navTab === "bookmarks"}
				<h2>{$_("phoneX.bookmarksTitle")}</h2>
			{:else}
				<button class="me-av" aria-label={$_("phoneX.myProfileAria")} onclick={() => openProfile(me)}>
					<Avatar name={me.name} src={fileSrc(ownerWho?.avatar)} fit={ownerWho?.avatarFit} color={ownerWho?.color} size={26} />
				</button>
				<div class="x-logo" aria-label={$_("phoneX.appName")}>
					<svg viewBox="0 0 24 24" aria-hidden="true">
						<path fill="currentColor" d="M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-5.214-6.817L4.99 21.75H1.68l7.73-8.835L1.254 2.25H8.08l4.713 6.231zm-1.161 17.52h1.833L7.084 4.126H5.117z" />
					</svg>
				</div>
			{/if}
			{#if !activeAccount && navTab === "home"}
				<button class="plain" class:spin={snsFeed.refreshing} aria-label={$_("phoneSns.refresh")} title={$_("phoneSns.refreshCost")} disabled={snsFeed.refreshing} onclick={() => void snsFeed.refresh(drawAll)}><RefreshCw /></button>
			{/if}
		</div>

		{#if activeAccount}
			<div class="scroll">
				<div class="profile-banner" style:background={accountWho?.color ? `linear-gradient(135deg, ${accountWho.color}, #15202b)` : "linear-gradient(135deg, #1d9bf0, #0f1419)"}></div>
				<div class="profile-head">
					<div class="profile-av">
						<Avatar name={activeAccount.name} src={fileSrc(accountWho?.avatar)} fit={accountWho?.avatarFit} color={accountWho?.color} size={64} />
					</div>
					<b class="p-name">{activeAccount.name}</b>
					<span class="p-handle">@{profileHandle}</span>
					<div class="p-stats">
						<span><strong>{filteredPosts.length}</strong> {$_("phoneX.postsLabel")}</span>
					</div>
				</div>
				<div class="tabs">
					<button class:on={profileTab === "posts"} onclick={() => (profileTab = "posts")}><span>{$_("phoneX.postsLabel")}</span></button>
					<button class:on={profileTab === "media"} onclick={() => (profileTab = "media")}><span>{$_("phoneX.mediaTab")}</span></button>
				</div>
				{#each filteredPosts as p (p.id)}
					<XPostCard post={p} onauthor={openProfile} onopen={(x) => (openPostId = x.id)} onedit={startEdit} ondelete={remove} ontag={openTag} />
				{:else}
					<p class="none">{$_("phoneSns.emptyAccount")}</p>
				{/each}
			</div>
		{:else}
			{#if navTab === "home"}
				<div class="tabs" role="tablist" aria-label={$_("phoneX.feedTabsAria")}>
					<button role="tab" aria-selected={feedTab === "foryou"} class:on={feedTab === "foryou"} onclick={() => (feedTab = "foryou")}><span>{$_("phoneX.forYouTab")}</span></button>
					<button role="tab" aria-selected={feedTab === "following"} class:on={feedTab === "following"} onclick={() => (feedTab = "following")}><span>{$_("phoneX.followingTab")}</span></button>
				</div>
				{#if snsFeed.sources.length}
					<div class="chips" role="group" aria-label={$_("phoneSns.sourcesAria")}>
						{#each snsFeed.sources as s (s.conversationId)}
							{@const off = snsFeed.exclude.includes(s.conversationId)}
							<button class="chip" class:off class:used={snsFeed.used?.includes(s.conversationId)} aria-pressed={!off} onclick={() => snsFeed.toggleSource(s.conversationId)}>{sourceLabel(s)}</button>
						{/each}
					</div>
				{/if}
			{/if}

			<div class="scroll">
				{#if snsFeed.loading}
					<p class="none">{$_("phoneExtra.loading")}</p>
				{:else if !filteredPosts.length}
					<p class="none">
						{navTab === "bookmarks" ? $_("phoneX.emptyBookmarks") : navTab === "search" ? $_("phoneX.emptySearch") : $_("phoneX.empty")}
					</p>
				{:else}
					{#each filteredPosts as p (p.id)}
						<XPostCard post={p} onauthor={openProfile} onopen={(x) => (openPostId = x.id)} onedit={startEdit} ondelete={remove} ontag={openTag} />
					{/each}
				{/if}
			</div>

			<button class="fab" aria-label={$_("phoneX.newPost")} onclick={startNew}>
				<Feather />
			</button>
		{/if}

		<nav class="bottom-nav" aria-label={$_("phoneX.bottomNavAria")}>
			<button class:on={navTab === "home" && !account} aria-label={$_("phoneX.homeTab")} onclick={() => ((account = null), (navTab = "home"))}><Home /></button>
			<button class:on={navTab === "search" && !account} aria-label={$_("phoneX.searchTab")} onclick={() => ((account = null), (navTab = "search"))}><Search /></button>
			<button class:on={navTab === "bookmarks" && !account} aria-label={$_("phoneX.bookmarksTitle")} onclick={() => ((account = null), (navTab = "bookmarks"))}><Bookmark /></button>
			<button class:on={navTab === "profile" || (!!account && sameAuthor({ authorId: account.id, authorName: account.name } as SnsPost, me))} aria-label={$_("phoneX.myProfileAria")} onclick={() => ((account = me), (navTab = "profile"))}><User /></button>
		</nav>
	{/if}
</div>

<style>
	.x-app {
		--x-line: color-mix(in srgb, currentColor 13%, transparent);
		--x-faint: color-mix(in srgb, currentColor 54%, transparent);
		--x-card: color-mix(in srgb, currentColor 6%, transparent);
		position: relative;
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.bar {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 8px 14px;
		border-bottom: 1px solid var(--x-line);
		flex: none;
	}
	.top-bar {
		min-height: 46px;
	}
	.bar h2 {
		margin: 0;
		font-size: 17px;
		font-weight: 700;
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.bar-title {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.bar-title small {
		font-size: 11px;
		color: var(--x-faint);
	}
	.me-av {
		padding: 0;
		border: none;
		background: none;
		border-radius: 999px;
		cursor: pointer;
	}
	.x-logo {
		flex: 1;
		display: flex;
		justify-content: center;
		align-items: center;
		margin-right: 12px;
	}
	.x-logo svg {
		width: 22px;
		height: 22px;
	}
	.x-search {
		flex: 1;
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 6px 12px;
		border-radius: 999px;
		background: var(--x-card);
		color: var(--x-faint);
	}
	.x-search :global(svg) {
		width: 15px;
		height: 15px;
		flex: none;
	}
	.x-search input {
		flex: 1;
		min-width: 0;
		border: none;
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: 13.5px;
		outline: none;
	}
	.plain {
		display: grid;
		place-items: center;
		padding: 4px;
		border: none;
		background: none;
		color: inherit;
		cursor: pointer;
		border-radius: 999px;
	}
	.plain :global(svg) {
		width: 20px;
		height: 20px;
	}
	.plain:disabled {
		opacity: 0.45;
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
	.tabs {
		display: grid;
		grid-template-columns: 1fr 1fr;
		border-bottom: 1px solid var(--x-line);
		flex: none;
	}
	.tabs button {
		display: flex;
		justify-content: center;
		padding: 0;
		border: none;
		background: none;
		color: var(--x-faint);
		font: inherit;
		font-size: 13.5px;
		font-weight: 600;
		cursor: pointer;
	}
	.tabs button span {
		position: relative;
		padding: 11px 4px;
	}
	.tabs button.on {
		color: inherit;
		font-weight: 700;
	}
	.tabs button.on span::after {
		content: "";
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 3px;
		border-radius: 999px;
		background: #1d9bf0;
	}
	.chips {
		display: flex;
		gap: 6px;
		padding: 7px 12px;
		overflow-x: auto;
		border-bottom: 1px solid var(--x-line);
		flex: none;
	}
	.chip {
		flex: none;
		padding: 3px 10px;
		border: 1px solid var(--x-line);
		border-radius: 999px;
		background: var(--x-card);
		color: inherit;
		font: inherit;
		font-size: 11.5px;
		cursor: pointer;
	}
	.chip.off {
		background: transparent;
		color: var(--x-faint);
		text-decoration: line-through;
	}
	.chip.used {
		border-color: #1d9bf0;
	}
	.scroll {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
	}
	.scroll > * {
		flex-shrink: 0;
	}
	.none {
		padding: 44px 24px;
		text-align: center;
		color: var(--x-faint);
		font-size: 13.5px;
		line-height: 1.55;
	}
	.none.small {
		padding: 24px 16px;
		font-size: 12.5px;
	}
	.fab {
		position: absolute;
		right: 16px;
		bottom: 62px;
		width: 48px;
		height: 48px;
		border: none;
		border-radius: 999px;
		background: #1d9bf0;
		color: #ffffff;
		display: grid;
		place-items: center;
		box-shadow: 0 4px 14px rgb(29 155 240 / 0.4);
		cursor: pointer;
	}
	.fab:hover {
		background: #1a8cd8;
	}
	.fab :global(svg) {
		width: 22px;
		height: 22px;
	}
	.bottom-nav {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
		border-top: 1px solid var(--x-line);
		padding: 6px 0 10px;
		flex: none;
	}
	.bottom-nav button {
		display: grid;
		place-items: center;
		padding: 6px 0;
		border: none;
		background: none;
		color: var(--x-faint);
		cursor: pointer;
	}
	.bottom-nav button.on {
		color: inherit;
	}
	.bottom-nav button :global(svg) {
		width: 21px;
		height: 21px;
	}

	/* ---- 프로필 ---- */
	.profile-banner {
		height: 92px;
		flex: none;
	}
	.profile-head {
		padding: 0 14px 12px;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.profile-av {
		margin-top: -32px;
		margin-bottom: 6px;
		width: fit-content;
		border-radius: 999px;
		border: 3px solid var(--surface);
		background: var(--surface);
	}
	.p-name {
		font-size: 17px;
		font-weight: 800;
	}
	.p-handle {
		font-size: 13px;
		color: var(--x-faint);
	}
	.p-stats {
		margin-top: 8px;
		font-size: 13px;
		color: var(--x-faint);
	}
	.p-stats strong {
		color: var(--text);
	}

	/* ---- 게시물 상세 ---- */
	.detail-post {
		padding: 12px 14px 4px;
		border-bottom: 1px solid var(--x-line);
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.detail-head {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.detail-names {
		display: flex;
		flex-direction: column;
		line-height: 1.25;
	}
	.detail-names b {
		font-size: 14.5px;
	}
	.detail-names span {
		font-size: 12.5px;
		color: var(--x-faint);
	}
	.detail-body {
		margin: 0;
		font-size: 15.5px;
		line-height: 1.48;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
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
	.detail-media {
		width: 100%;
		max-height: 300px;
		object-fit: cover;
		border-radius: 14px;
		border: 1px solid var(--x-line);
		display: block;
	}
	.text-photo {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 10px;
		padding: 20px 16px;
		min-height: 120px;
		background: var(--x-card);
	}
	.text-photo p {
		margin: 0;
		font-size: 13px;
		color: var(--x-faint);
		font-style: italic;
		text-align: center;
	}
	.quote {
		padding: 10px 12px;
		border: 1px solid var(--x-line);
		border-radius: 12px;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.q-head {
		display: flex;
		gap: 5px;
		font-size: 12.5px;
	}
	.q-head span {
		color: var(--x-faint);
	}
	.quote p {
		margin: 0;
		font-size: 13px;
		white-space: pre-wrap;
	}
	.detail-time {
		display: flex;
		align-items: center;
		gap: 5px;
		font-size: 12.5px;
		color: var(--x-faint);
	}
	.detail-time strong {
		color: var(--text);
	}
	.detail-stats {
		display: flex;
		gap: 14px;
		padding: 8px 0;
		border-top: 1px solid var(--x-line);
		border-bottom: 1px solid var(--x-line);
		font-size: 12.5px;
		color: var(--x-faint);
	}
	.detail-stats strong {
		color: var(--text);
	}
	.detail-acts {
		display: flex;
		justify-content: space-around;
		padding: 4px 0 8px;
	}
	.act {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		padding: 6px;
		border: none;
		border-radius: 999px;
		background: none;
		color: var(--x-faint);
		cursor: pointer;
	}
	.act :global(svg) {
		width: 19px;
		height: 19px;
	}
	.act.repost.on {
		color: #00ba7c;
	}
	.act.like.on {
		color: #f91880;
	}
	.act.like.on :global(svg) {
		fill: currentColor;
	}
	.act.bookmark.on {
		color: #1d9bf0;
	}
	.act.bookmark.on :global(svg) {
		fill: currentColor;
	}
	.replies {
		display: flex;
		flex-direction: column;
	}
	.reply-item {
		display: flex;
		gap: 10px;
		padding: 10px 14px;
		border-bottom: 1px solid var(--x-line);
	}
	.reply-main {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.reply-head {
		display: flex;
		align-items: center;
		gap: 4px;
		font-size: 13px;
	}
	.reply-head span,
	.reply-head time {
		color: var(--x-faint);
		font-size: 12px;
	}
	.replying-to {
		margin: 0;
		font-size: 12px;
		color: var(--x-faint);
	}
	.reply-text {
		margin: 2px 0 0;
		font-size: 13.5px;
		line-height: 1.42;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.typing {
		margin: 0;
		padding: 10px 14px;
		font-size: 12.5px;
		color: var(--x-faint);
		font-style: italic;
	}
	.reply-bar {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 12px 12px;
		border-top: 1px solid var(--x-line);
		flex: none;
	}
	.reply-bar input {
		flex: 1;
		min-width: 0;
		padding: 7px 12px;
		border: 1px solid var(--x-line);
		border-radius: 999px;
		background: var(--x-card);
		color: inherit;
		font: inherit;
		font-size: 13px;
		outline: none;
	}
	.reply-bar input:focus {
		border-color: #1d9bf0;
	}

	/* ---- 작성 ---- */
	.compose-bar {
		justify-content: space-between;
	}
	.cancel-btn {
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		font-size: 14px;
		cursor: pointer;
		padding: 4px 2px;
	}
	.post-pill {
		padding: 6px 16px;
		border: none;
		border-radius: 999px;
		background: #1d9bf0;
		color: #ffffff;
		font: inherit;
		font-size: 13.5px;
		font-weight: 700;
		cursor: pointer;
	}
	.post-pill.sm {
		padding: 6px 13px;
		font-size: 12.5px;
	}
	.post-pill:disabled {
		opacity: 0.45;
		cursor: default;
	}
	.compose-body {
		flex: 1;
		min-height: 0;
		display: flex;
		gap: 10px;
		padding: 12px 14px;
		overflow-y: auto;
	}
	.compose-main {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.compose-input {
		width: 100%;
		border: none;
		background: transparent;
		color: inherit;
		font: inherit;
		font-size: 15.5px;
		line-height: 1.45;
		resize: none;
		outline: none;
	}
	.pic {
		position: relative;
	}
	.pic img {
		width: 100%;
		max-height: 240px;
		object-fit: cover;
		border-radius: 14px;
		display: block;
	}
	.rm {
		position: absolute;
		top: 8px;
		right: 8px;
		background: rgb(0 0 0 / 0.65);
		color: #ffffff;
	}
	.compose-tools {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 8px 14px 12px;
		border-top: 1px solid var(--x-line);
	}
	.tool-btn {
		display: grid;
		place-items: center;
		padding: 6px;
		border: none;
		border-radius: 999px;
		background: none;
		color: #1d9bf0;
		cursor: pointer;
	}
	.tool-btn :global(svg) {
		width: 20px;
		height: 20px;
	}
	.char-count {
		font-size: 12px;
		color: var(--x-faint);
	}
	.char-count.over {
		color: var(--danger);
		font-weight: 700;
	}
</style>
