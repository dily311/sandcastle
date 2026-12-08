<script lang="ts">
	// 폰 인터넷(스레딕 페이지) 모방 앱: 모바일 브라우저 크롬 + 스레딕 판/스레드 목록 · >>1/>>2 레스 타래 · 스레드 세우기
	import { onMount, untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronLeft, Ellipsis, Home, Image as ImageIcon, ImagePlus, Lock, MessageSquare, RefreshCw, Search, Sparkles, SquarePen, ThumbsUp, X } from "@lucide/svelte";
	import { Button, ContextMenu, Input, Textarea, type MenuItem } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { pluginSetting } from "$shared/stores/aiTools.svelte";
	import { relative } from "$shared/time";
	import type { SnsComment, SnsPost } from "$ipc/bindings";
	import { lookup, type Who } from "../phone.svelte";
	import { snsFeed, type Author } from "./feed.svelte";
	import { anonCode, readThreadicMeta, tokenizeResText } from "./threadicFormat";

	const THREADIC_APP = "threadic" as const;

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
			void snsFeed.load({ kind, id }, THREADIC_APP);
		});
	});

	const drawAll = $derived(!!pluginSetting.value?.sns?.drawAll && plugins.on("imagegen") && !!pluginSetting.value?.imageGen?.autoGenerate);
	const defaultBoard = $derived($_("phoneThreadic.boardFree"));
	const anonLabel = $derived($_("phoneThreadic.anonName"));
	const opLabel = $derived($_("phoneThreadic.opBadge"));

	const presetBoards = $derived([
		$_("phoneThreadic.boardFree"),
		$_("phoneThreadic.boardLove"),
		$_("phoneThreadic.boardConfess"),
		$_("phoneThreadic.boardQuestion"),
		$_("phoneThreadic.boardHorror"),
		$_("phoneThreadic.boardDaily"),
	]);

	// ---- 화면 상태 ----
	let selectedBoard = $state<string>("");
	let searchOpen = $state(false);
	let searchQuery = $state("");
	let openThreadId = $state<string | null>(null);
	let highlightRes = $state<number | null>(null);
	let resDraft = $state("");
	let resAnon = $state(true);
	let resInput = $state<HTMLTextAreaElement | undefined>(undefined);

	let menu = $state<{ at: { x: number; y: number; align: "end" }; items: MenuItem[] } | null>(null);

	const openThread = $derived(openThreadId ? (snsFeed.posts.find((p) => p.id === openThreadId) ?? null) : null);

	const boards = $derived.by(() => {
		const set = new Set<string>();
		for (const p of snsFeed.posts) {
			const b = readThreadicMeta(p, defaultBoard).board;
			if (b) set.add(b);
		}
		return Array.from(set);
	});

	const filteredThreads = $derived.by(() => {
		const q = searchQuery.trim().toLowerCase();
		return snsFeed.posts.filter((p) => {
			const m = readThreadicMeta(p, defaultBoard);
			if (selectedBoard && m.board !== selectedBoard) return false;
			if (!q) return true;
			return (
				m.title.toLowerCase().includes(q) ||
				m.board.toLowerCase().includes(q) ||
				p.caption.toLowerCase().includes(q) ||
				p.comments.some((c) => c.text.toLowerCase().includes(q))
			);
		});
	});

	const addressUrl = $derived.by(() => {
		if (composing) return "m.threadic.com/write";
		if (openThread) return `m.threadic.com/t/${openThread.id.slice(0, 8)}`;
		if (selectedBoard) return `m.threadic.com/b/${selectedBoard}`;
		return "m.threadic.com";
	});

	// ---- 새 스레드 세우기 / 고치기 ----
	let composing = $state<{ id: string | null; board: string; title: string; caption: string; anonymous: boolean; imagePath: string | null; imagePrompt: string; createdAt: number | null; author: Author; likes: number; liked: boolean; saving: boolean } | null>(null);

	function startNew() {
		composing = {
			id: null,
			board: selectedBoard || defaultBoard,
			title: "",
			caption: "",
			anonymous: true,
			imagePath: null,
			imagePrompt: "",
			createdAt: null,
			author: me,
			likes: 0,
			liked: false,
			saving: false,
		};
	}
	function startEdit(p: SnsPost) {
		const m = readThreadicMeta(p, defaultBoard);
		composing = {
			id: p.id,
			board: m.board,
			title: m.title,
			caption: p.caption,
			anonymous: m.anonymous,
			imagePath: p.imagePath ?? null,
			imagePrompt: p.imagePrompt,
			createdAt: p.createdAt,
			author: { kind: p.authorKind, id: p.authorId ?? null, name: p.authorName },
			likes: p.likes,
			liked: p.liked,
			saving: false,
		};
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
		if (!c || c.saving || (!c.title.trim() && !c.caption.trim() && !c.imagePath && !c.imagePrompt.trim())) return;
		c.saving = true;
		try {
			const old = c.id ? snsFeed.posts.find((p) => p.id === c.id) : undefined;
			const title = c.title.trim() || c.caption.trim().split(/\r?\n/)[0]?.slice(0, 48) || "";
			const board = c.board.trim() || defaultBoard;
			const caption = c.caption.trim() || title;
			const saved = await snsFeed.save({
				id: c.id,
				app: THREADIC_APP,
				ownerKind: owner.kind,
				ownerId: owner.id,
				authorKind: c.author.kind,
				authorId: c.author.id,
				authorName: c.anonymous ? anonLabel : c.author.name,
				handle: old?.handle ?? "anon",
				caption,
				imagePrompt: c.imagePrompt.trim(),
				imagePath: c.imagePath,
				location: "",
				likes: c.likes,
				liked: c.liked,
				meta: { title, board, anonymous: c.anonymous },
				createdAt: c.createdAt,
			});
			composing = null;
			openThreadId = saved.id;
			if (!c.id) void snsFeed.react(saved);
		} catch {
			if (composing === c) c.saving = false;
		}
	}
	async function remove(p: SnsPost) {
		if (!(await confirmAction({ title: $_("phoneThreadic.deleteTitle"), message: $_("phoneThreadic.deleteMsg"), confirmLabel: $_("common.delete"), danger: true }))) return;
		if (openThreadId === p.id) openThreadId = null;
		await snsFeed.remove(p);
		toasts.success($_("phoneSns.deleted"));
	}

	function isOwnerPost(p: SnsPost) {
		return p.authorKind === me.kind && p.authorId === me.id;
	}
	function isOpComment(p: SnsPost, c: SnsComment) {
		if (c.authorName === opLabel) return true;
		if (isOwnerPost(p) && c.authorKind === me.kind && c.authorId === me.id) return true;
		if (p.authorId && c.authorId && p.authorId === c.authorId && p.authorKind === c.authorKind) return true;
		return false;
	}
	function resAuthorCode(p: SnsPost, kind: string, id: string | null | undefined, name: string, idx: number) {
		if (idx === 1 || name === opLabel) return anonCode(p.id, `op:${p.authorKind}:${p.authorId ?? p.authorName}`);
		if (id) return anonCode(p.id, `${kind}:${id}`);
		return anonCode(p.id, `res:${name}:${idx}`);
	}

	async function sendRes(thread: SnsPost) {
		const t = resDraft.trim();
		if (!t) return;
		resDraft = "";
		const name = isOwnerPost(thread) ? opLabel : resAnon ? anonLabel : me.name;
		await snsFeed.comment(thread, { kind: me.kind, id: me.id, name }, t);
		void snsFeed.reply(thread);
	}

	function quoteRes(n: number) {
		const prefix = `>>${n} `;
		resDraft = resDraft ? `${resDraft}${resDraft.endsWith("\n") || resDraft.endsWith(" ") ? "" : " "}${prefix}` : prefix;
		resInput?.focus();
	}

	function jumpToRes(n: number) {
		const el = document.getElementById(`th-res-${n}`);
		if (!el) return;
		el.scrollIntoView({ behavior: "smooth", block: "center" });
		highlightRes = n;
		setTimeout(() => {
			if (highlightRes === n) highlightRes = null;
		}, 1400);
	}

	function openPostMenu(e: MouseEvent, p: SnsPost) {
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = {
			at: { x: r.right, y: r.bottom + 4, align: "end" },
			items: [
				{ label: $_("common.edit"), onselect: () => startEdit(p) },
				{ label: $_("common.delete"), danger: true, onselect: () => void remove(p) },
			],
		};
	}

	function goBack() {
		if (composing) {
			composing = null;
			return;
		}
		if (openThreadId) {
			openThreadId = null;
			return;
		}
		onback();
	}

	function boardHue(board: string): number {
		let h = 0;
		for (let i = 0; i < board.length; i++) h = (h * 31 + board.charCodeAt(i)) % 360;
		return h;
	}

	const sourceLabel = (s: { kind: string; characterName: string; title: string }) => (s.kind === "phone" ? $_("phoneSns.sourcePhone", { values: { name: s.characterName } }) : $_("phoneSns.sourceChat", { values: { name: s.characterName, title: s.title } }));
</script>

<div class="browser sc-sns-threadic">
	<!-- 모바일 브라우저 상단 주소창 -->
	<div class="chrome-top">
		<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={goBack}><ChevronLeft /></button>
		<div class="url-bar" title={addressUrl}>
			<Lock />
			<span>{addressUrl}</span>
			{#if !composing && !openThread}
				<button
					class="plain reload"
					class:spin={snsFeed.refreshing}
					aria-label={$_("phoneSns.refresh")}
					title={$_("phoneSns.refreshCost")}
					disabled={snsFeed.refreshing}
					onclick={() => void snsFeed.refresh(drawAll)}
				>
					<RefreshCw />
				</button>
			{/if}
		</div>
	</div>

	<!-- 스레딕 웹페이지 영역 -->
	<div class="webpage">
		{#if composing}
			{@const c = composing}
			<div class="site-head compact">
				<span class="brand"><b>THREADIC</b><small>{$_("phoneThreadic.siteName")}</small></span>
				<span class="head-title">{c.id ? $_("phoneThreadic.editTitle") : $_("phoneThreadic.newTitle")}</span>
				<button class="plain" aria-label={$_("common.cancel")} onclick={() => (composing = null)}><X /></button>
			</div>
			<div class="compose">
				<div class="field-group">
					<span class="field-label">{$_("phoneThreadic.boardLabel")}</span>
					<div class="board-picks">
						{#each presetBoards as b (b)}
							<button type="button" class="board-chip" class:on={c.board === b} onclick={() => (c.board = b)}>{b}</button>
						{/each}
					</div>
					<Input bind:value={c.board} placeholder={$_("phoneThreadic.boardPlaceholder")} aria-label={$_("phoneThreadic.boardLabel")} />
				</div>
				<div class="field-group">
					<span class="field-label">{$_("phoneThreadic.titleLabel")}</span>
					<Input bind:value={c.title} placeholder={$_("phoneThreadic.titlePlaceholder")} aria-label={$_("phoneThreadic.titleLabel")} />
				</div>
				<div class="field-group">
					<span class="field-label">{$_("phoneThreadic.bodyLabel")}</span>
					<Textarea bind:value={c.caption} rows={5} placeholder={$_("phoneThreadic.bodyPlaceholder")} aria-label={$_("phoneThreadic.bodyLabel")} />
				</div>
				{#if c.imagePath}
					<div class="pic">
						<img src={fileSrc(c.imagePath)} alt="" />
						<button class="plain rm" aria-label={$_("phoneSns.removePhoto")} onclick={() => (c.imagePath = null)}><X /></button>
					</div>
				{:else}
					<button type="button" class="photo-btn" onclick={pickPhoto}><ImagePlus />{$_("phoneSns.addPhoto")}</button>
				{/if}
				<div class="compose-foot">
					<label class="anon-check">
						<input type="checkbox" bind:checked={c.anonymous} />
						<span>{$_("phoneThreadic.postAnon")}</span>
					</label>
					<Button size="sm" disabled={c.saving || (!c.title.trim() && !c.caption.trim() && !c.imagePath && !c.imagePrompt.trim())} onclick={publish}>
						{c.id ? $_("common.save") : $_("phoneThreadic.createBtn")}
					</Button>
				</div>
			</div>
		{:else if openThread}
			{@const t = openThread}
			{@const tMeta = readThreadicMeta(t, defaultBoard)}
			{@const totalRes = 1 + t.comments.length}
			<div class="thread-head">
				<div class="thread-head-top">
					<span class="board-tag" style:--hue={boardHue(tMeta.board)}>{tMeta.board}</span>
					<span class="res-total">{$_("phoneThreadic.resCount", { values: { n: totalRes } })}</span>
					<div class="head-acts">
						<button
							class="mini-btn"
							class:spin={!!snsFeed.waiting[t.id]}
							disabled={!!snsFeed.waiting[t.id]}
							title={$_("phoneThreadic.updateCost")}
							onclick={() => void snsFeed.reply(t)}
						>
							<RefreshCw /><span>{$_("phoneThreadic.updateBtn")}</span>
						</button>
						<button class="plain" aria-label={$_("phoneSns.postMenuAria")} onclick={(e) => openPostMenu(e, t)}><Ellipsis /></button>
					</div>
				</div>
				<h2 class="thread-title">{tMeta.title}</h2>
				<div class="thread-meta-bar">
					<button class="upvote-btn" class:liked={t.liked} aria-pressed={t.liked} onclick={() => void snsFeed.like(t)}>
						<ThumbsUp /><span>{$_("phoneThreadic.upvote", { values: { n: t.likes } })}</span>
					</button>
					<time datetime={new Date(t.createdAt).toISOString()}>{relative(t.createdAt)}</time>
				</div>
			</div>

			<div class="scroll thread-scroll">
				<!-- >>1 스레주 (OP) -->
				<article id="th-res-1" class="res op" class:hl={highlightRes === 1}>
					<header class="res-head">
						<span class="res-num">1</span>
						<span class="op-badge">{opLabel}</span>
						{#if !tMeta.anonymous && t.authorName !== anonLabel}
							<span class="res-author">{t.authorName}</span>
						{/if}
						<span class="res-id">ID:{resAuthorCode(t, t.authorKind, t.authorId, t.authorName, 1)}</span>
						<time datetime={new Date(t.createdAt).toISOString()}>{relative(t.createdAt)}</time>
						<button class="quote-btn" aria-label={$_("phoneThreadic.quoteAria", { values: { n: 1 } })} onclick={() => quoteRes(1)}>&gt;&gt;1</button>
					</header>
					<div class="res-body">
						{#if t.imagePath}
							<img class="res-photo" src={fileSrc(t.imagePath)} alt={t.imagePrompt || tMeta.title} loading="lazy" />
						{:else if t.imagePrompt}
							<div class="text-photo">
								<p>{t.imagePrompt}</p>
								{#if plugins.on("imagegen")}
									<Button size="sm" variant="secondary" loading={!!snsFeed.drawing[t.id]} title={$_("phoneSns.drawCost")} onclick={() => void snsFeed.draw(t)}>{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSns.draw")}</Button>
								{/if}
							</div>
						{/if}
						<p class="res-text">
							{#each tokenizeResText(t.caption) as tok, i (i)}
								{#if tok.kind === "text"}{tok.value}{:else}<button type="button" class="anchor" onclick={() => jumpToRes(tok.target)}>{tok.value}</button>{/if}
							{/each}
						</p>
					</div>
				</article>

				<!-- >>2, >>3, ... 레스 목록 -->
				{#each t.comments as c, idx (c.id)}
					{@const num = idx + 2}
					{@const isOp = isOpComment(t, c)}
					<article id={`th-res-${num}`} class="res" class:op={isOp} class:hl={highlightRes === num}>
						<header class="res-head">
							<span class="res-num">{num}</span>
							{#if isOp}
								<span class="op-badge">{opLabel}</span>
							{:else}
								<span class="res-author">{c.authorName || anonLabel}</span>
							{/if}
							<span class="res-id">ID:{resAuthorCode(t, c.authorKind, c.authorId, c.authorName, num)}</span>
							<time datetime={new Date(c.createdAt).toISOString()}>{relative(c.createdAt)}</time>
							<button class="quote-btn" aria-label={$_("phoneThreadic.quoteAria", { values: { n: num } })} onclick={() => quoteRes(num)}>&gt;&gt;{num}</button>
						</header>
						<div class="res-body">
							<p class="res-text">
								{#each tokenizeResText(c.text) as tok, i (i)}
									{#if tok.kind === "text"}{tok.value}{:else}<button type="button" class="anchor" onclick={() => jumpToRes(tok.target)}>{tok.value}</button>{/if}
								{/each}
							</p>
						</div>
					</article>
				{/each}

				{#if snsFeed.waiting[t.id]}
					<p class="typing" aria-live="polite">{$_("phoneThreadic.waitingRes")}</p>
				{/if}
			</div>

			<!-- 하단 레스 작성 폼 -->
			<form
				class="res-form"
				onsubmit={(e) => {
					e.preventDefault();
					void sendRes(t);
				}}
			>
				<div class="res-form-bar">
					{#if !isOwnerPost(t)}
						<label class="anon-check small">
							<input type="checkbox" bind:checked={resAnon} />
							<span>{$_("phoneThreadic.anonToggle")}</span>
						</label>
					{:else}
						<span class="op-badge small">{opLabel}</span>
					{/if}
					<button type="button" class="quote-btn" onclick={() => quoteRes(1)}>&gt;&gt;1</button>
					<span class="res-hint">{$_("phoneThreadic.anchorHint")}</span>
				</div>
				<div class="res-form-row">
					<textarea
						bind:this={resInput}
						bind:value={resDraft}
						rows={2}
						placeholder={$_("phoneThreadic.resPlaceholder")}
						aria-label={$_("phoneThreadic.resAria")}
						onkeydown={(e) => {
							if (e.key === "Enter" && !e.shiftKey) {
								e.preventDefault();
								void sendRes(t);
							}
						}}
					></textarea>
					<button class="submit-res" type="submit" disabled={!resDraft.trim()}>{$_("phoneThreadic.resSend")}</button>
				</div>
			</form>
		{:else}
			<!-- 스레딕 사이트 헤더 -->
			<header class="site-head">
				<button class="brand-btn" onclick={() => ((selectedBoard = ""), (searchQuery = ""))}>
					<span class="brand-mark">T</span>
					<span class="brand"><b>THREADIC</b><small>{$_("phoneThreadic.siteName")}</small></span>
				</button>
				<div class="site-acts">
					<button class="plain" aria-label={$_("phoneThreadic.searchAria")} onclick={() => ((searchOpen = !searchOpen), !searchOpen && (searchQuery = ""))}><Search /></button>
					<button class="write-pill" onclick={startNew}><SquarePen /><span>{$_("phoneThreadic.newBtn")}</span></button>
				</div>
			</header>

			{#if searchOpen}
				<label class="search-bar">
					<Search />
					<input bind:value={searchQuery} placeholder={$_("phoneThreadic.searchPlaceholder")} aria-label={$_("phoneThreadic.searchAria")} />
				</label>
			{/if}

			<!-- 판(게시판) 탭 -->
			<nav class="board-tabs" aria-label={$_("phoneThreadic.boardsAria")}>
				<button class:on={selectedBoard === ""} onclick={() => (selectedBoard = "")}>{$_("phoneThreadic.boardAll")}</button>
				{#each boards as b (b)}
					<button class:on={selectedBoard === b} onclick={() => (selectedBoard = b)}>{b}</button>
				{/each}
			</nav>

			{#if snsFeed.sources.length}
				<div class="chips" role="group" aria-label={$_("phoneSns.sourcesAria")}>
					{#each snsFeed.sources as s (s.conversationId)}
						{@const off = snsFeed.exclude.includes(s.conversationId)}
						<button class="chip" class:off class:used={snsFeed.used?.includes(s.conversationId)} aria-pressed={!off} onclick={() => snsFeed.toggleSource(s.conversationId)}>{sourceLabel(s)}</button>
					{/each}
				</div>
			{/if}

			<!-- 스레드 목록 -->
			<div class="scroll list-scroll">
				{#if snsFeed.loading}
					<p class="none">{$_("phoneExtra.loading")}</p>
				{:else if !filteredThreads.length}
					<p class="none">{$_("phoneThreadic.empty")}</p>
				{:else}
					<ul class="thread-list">
						{#each filteredThreads as p (p.id)}
							{@const m = readThreadicMeta(p, defaultBoard)}
							{@const totalRes = 1 + p.comments.length}
							<li class="thread-row sc-sns-post">
								<button class="thread-hit" onclick={() => (openThreadId = p.id)}>
									<div class="row-top">
										<span class="board-tag" style:--hue={boardHue(m.board)}>{m.board}</span>
										<strong class="row-title">{m.title}</strong>
										<span class="res-badge">[{totalRes}]</span>
									</div>
									{#if p.caption && p.caption !== m.title}
										<p class="row-preview">{p.caption}</p>
									{/if}
									<div class="row-meta">
										<span>{m.anonymous ? anonLabel : p.authorName}</span>
										<span>·</span>
										<time datetime={new Date(p.createdAt).toISOString()}>{relative(p.createdAt)}</time>
										<span>·</span>
										<span class="meta-ic"><ThumbsUp />{p.likes}</span>
										<span class="meta-ic"><MessageSquare />{totalRes}</span>
										{#if p.imagePath || p.imagePrompt}
											<span class="meta-ic"><ImageIcon /></span>
										{/if}
									</div>
								</button>
								<button class="plain row-more" aria-label={$_("phoneSns.postMenuAria")} onclick={(e) => openPostMenu(e, p)}><Ellipsis /></button>
							</li>
						{/each}
					</ul>
				{/if}
			</div>
		{/if}
	</div>

	<!-- 모바일 브라우저 하단 네비게이션 -->
	<nav class="chrome-bottom" aria-label={$_("phoneThreadic.browserNavAria")}>
		<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={goBack}><ChevronLeft /></button>
		<button class="plain" aria-label={$_("phoneThreadic.boardAll")} onclick={() => ((composing = null), (openThreadId = null), (selectedBoard = ""))}><Home /></button>
		<button
			class="plain"
			class:spin={snsFeed.refreshing}
			aria-label={$_("phoneSns.refresh")}
			title={$_("phoneSns.refreshCost")}
			disabled={snsFeed.refreshing}
			onclick={() => {
				if (openThread) void snsFeed.reply(openThread);
				else void snsFeed.refresh(drawAll);
			}}
		>
			<RefreshCw />
		</button>
		<button class="plain" aria-label={$_("phoneThreadic.newBtn")} onclick={startNew}><SquarePen /></button>
	</nav>
</div>

<ContextMenu at={menu?.at ?? null} items={menu?.items ?? []} label={$_("phoneSns.postMenuAria")} onclose={() => (menu = null)} />

<style>
	.browser {
		--th-accent: #5584cf;
		--th-coral: #e85d75;
		--th-line: color-mix(in srgb, currentColor 13%, transparent);
		--th-faint: color-mix(in srgb, currentColor 54%, transparent);
		--th-bg: color-mix(in srgb, currentColor 4%, var(--surface));
		--th-head: color-mix(in srgb, var(--th-accent) 9%, var(--surface));
		--th-op: color-mix(in srgb, var(--th-coral) 10%, var(--surface));
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
		background: var(--th-bg);
	}
	/* ---- 브라우저 상단 주소창 ---- */
	.chrome-top {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 6px 10px 8px;
		background: var(--surface);
		border-bottom: 1px solid var(--th-line);
		flex: none;
	}
	.url-bar {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 6px;
		height: 30px;
		padding: 0 8px 0 10px;
		border-radius: 999px;
		background: var(--bg-sunken);
		font-size: 12px;
		color: var(--th-faint);
	}
	.url-bar > :global(svg) {
		width: 12px;
		height: 12px;
		flex: none;
		color: #34a853;
	}
	.url-bar span {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--text);
		font-family: var(--font-mono, monospace);
		font-size: 11.5px;
	}
	.reload :global(svg) {
		width: 14px;
		height: 14px;
	}
	.plain {
		display: grid;
		place-items: center;
		padding: 3px;
		border: none;
		background: none;
		color: inherit;
		cursor: pointer;
		border-radius: 6px;
	}
	.plain :global(svg) {
		width: 18px;
		height: 18px;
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

	.webpage {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}

	/* ---- 스레딕 사이트 헤더 ---- */
	.site-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		padding: 8px 12px;
		background: var(--surface);
		border-bottom: 2px solid var(--th-accent);
		flex: none;
	}
	.site-head.compact {
		border-bottom-width: 1px;
	}
	.brand-btn {
		display: flex;
		align-items: center;
		gap: 7px;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		cursor: pointer;
		text-align: left;
	}
	.brand-mark {
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		border-radius: 6px;
		background: linear-gradient(135deg, var(--th-accent), var(--th-coral));
		color: #ffffff;
		font-weight: 800;
		font-size: 14px;
	}
	.brand {
		display: flex;
		align-items: baseline;
		gap: 5px;
	}
	.brand b {
		font-size: 14.5px;
		letter-spacing: 0.04em;
		color: var(--th-accent);
	}
	.brand small {
		font-size: 11px;
		color: var(--th-faint);
	}
	.head-title {
		font-size: 13px;
		font-weight: 600;
	}
	.site-acts {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.write-pill {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 5px 10px;
		border: none;
		border-radius: 6px;
		background: var(--th-accent);
		color: #ffffff;
		font: inherit;
		font-size: 12px;
		font-weight: 600;
		cursor: pointer;
	}
	.write-pill :global(svg) {
		width: 13px;
		height: 13px;
	}

	.search-bar {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px 12px;
		background: var(--surface);
		border-bottom: 1px solid var(--th-line);
		color: var(--th-faint);
		flex: none;
	}
	.search-bar :global(svg) {
		width: 14px;
		height: 14px;
	}
	.search-bar input {
		flex: 1;
		border: none;
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: 12.5px;
		outline: none;
	}

	/* ---- 판 탭 ---- */
	.board-tabs {
		display: flex;
		gap: 4px;
		padding: 6px 10px;
		overflow-x: auto;
		background: var(--surface);
		border-bottom: 1px solid var(--th-line);
		flex: none;
	}
	.board-tabs button {
		flex: none;
		padding: 4px 10px;
		border: 1px solid var(--th-line);
		border-radius: 6px;
		background: transparent;
		color: var(--th-faint);
		font: inherit;
		font-size: 12px;
		font-weight: 600;
		cursor: pointer;
	}
	.board-tabs button.on {
		background: var(--th-accent);
		border-color: var(--th-accent);
		color: #ffffff;
	}

	.chips {
		display: flex;
		gap: 5px;
		padding: 6px 10px;
		overflow-x: auto;
		border-bottom: 1px solid var(--th-line);
		background: var(--th-bg);
		flex: none;
	}
	.chip {
		flex: none;
		padding: 2px 9px;
		border: 1px solid var(--th-line);
		border-radius: 999px;
		background: var(--surface);
		color: inherit;
		font: inherit;
		font-size: 11px;
		cursor: pointer;
	}
	.chip.off {
		background: transparent;
		color: var(--th-faint);
		text-decoration: line-through;
	}
	.chip.used {
		border-color: var(--th-accent);
	}

	.scroll {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}
	.none {
		padding: 40px 20px;
		text-align: center;
		color: var(--th-faint);
		font-size: 13px;
		line-height: 1.55;
	}

	/* ---- 스레드 목록 ---- */
	.thread-list {
		list-style: none;
		margin: 0;
		padding: 0;
		background: var(--surface);
	}
	.thread-row {
		display: flex;
		align-items: flex-start;
		border-bottom: 1px solid var(--th-line);
	}
	.thread-row:hover {
		background: color-mix(in srgb, var(--th-accent) 4%, transparent);
	}
	.thread-hit {
		flex: 1;
		min-width: 0;
		padding: 10px 8px 10px 12px;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.row-top {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.board-tag {
		flex: none;
		padding: 1px 6px;
		border-radius: 4px;
		font-size: 10.5px;
		font-weight: 700;
		background: hsl(var(--hue, 215) 65% 52% / 0.14);
		color: hsl(var(--hue, 215) 60% 42%);
	}
	:global(:root[data-theme="dark"]) .board-tag {
		color: hsl(var(--hue, 215) 75% 74%);
	}
	.row-title {
		flex: 1;
		min-width: 0;
		font-size: 13.5px;
		font-weight: 700;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.res-badge {
		flex: none;
		font-size: 12px;
		font-weight: 700;
		color: var(--th-coral);
	}
	.row-preview {
		margin: 0;
		font-size: 12px;
		color: var(--th-faint);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.row-meta {
		display: flex;
		align-items: center;
		gap: 5px;
		font-size: 11px;
		color: var(--th-faint);
	}
	.meta-ic {
		display: inline-flex;
		align-items: center;
		gap: 2px;
	}
	.meta-ic :global(svg) {
		width: 11px;
		height: 11px;
	}
	.row-more {
		margin: 8px 6px 0 0;
		color: var(--th-faint);
	}

	/* ---- 스레드 본문 (>>1, >>2, ...) ---- */
	.thread-head {
		padding: 9px 12px;
		background: var(--surface);
		border-bottom: 1px solid var(--th-line);
		display: flex;
		flex-direction: column;
		gap: 5px;
		flex: none;
	}
	.thread-head-top {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.res-total {
		font-size: 11.5px;
		font-weight: 600;
		color: var(--th-coral);
	}
	.head-acts {
		margin-left: auto;
		display: flex;
		align-items: center;
		gap: 4px;
	}
	.mini-btn {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 3px 8px;
		border: 1px solid var(--th-line);
		border-radius: 5px;
		background: var(--surface);
		color: inherit;
		font: inherit;
		font-size: 11.5px;
		cursor: pointer;
	}
	.mini-btn :global(svg) {
		width: 12px;
		height: 12px;
	}
	.mini-btn:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.thread-title {
		margin: 0;
		font-size: 15px;
		font-weight: 700;
		line-height: 1.35;
		overflow-wrap: anywhere;
	}
	.thread-meta-bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: 11.5px;
		color: var(--th-faint);
	}
	.upvote-btn {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 2px 8px;
		border: 1px solid var(--th-line);
		border-radius: 999px;
		background: transparent;
		color: var(--th-faint);
		font: inherit;
		font-size: 11.5px;
		cursor: pointer;
	}
	.upvote-btn :global(svg) {
		width: 12px;
		height: 12px;
	}
	.upvote-btn.liked {
		border-color: var(--th-coral);
		color: var(--th-coral);
		background: color-mix(in srgb, var(--th-coral) 10%, transparent);
	}

	.thread-scroll {
		padding: 8px;
		display: flex;
		flex-direction: column;
		gap: 7px;
	}
	.thread-scroll > * {
		flex-shrink: 0;
	}
	.res {
		flex-shrink: 0;
		border: 1px solid var(--th-line);
		border-radius: 6px;
		background: var(--surface);
		overflow: hidden;
		transition: box-shadow 250ms ease, border-color 250ms ease;
	}
	.res.hl {
		border-color: var(--th-coral);
		box-shadow: 0 0 0 2px color-mix(in srgb, var(--th-coral) 28%, transparent);
	}
	.res-head {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 5px;
		padding: 5px 9px;
		background: var(--th-head);
		border-bottom: 1px solid var(--th-line);
		font-size: 11.5px;
	}
	.res.op .res-head {
		background: var(--th-op);
	}
	.res-num {
		font-weight: 800;
		color: var(--th-accent);
		font-family: var(--font-mono, monospace);
	}
	.res.op .res-num {
		color: var(--th-coral);
	}
	.op-badge {
		padding: 0 5px;
		border-radius: 4px;
		background: var(--th-coral);
		color: #ffffff;
		font-size: 10.5px;
		font-weight: 700;
	}
	.op-badge.small {
		font-size: 10px;
	}
	.res-author {
		font-weight: 600;
	}
	.res-id {
		font-family: var(--font-mono, monospace);
		font-size: 10.5px;
		color: var(--th-faint);
	}
	.res-head time {
		font-size: 10.5px;
		color: var(--th-faint);
	}
	.quote-btn {
		margin-left: auto;
		padding: 1px 6px;
		border: 1px solid var(--th-line);
		border-radius: 4px;
		background: var(--surface);
		color: var(--th-accent);
		font-family: var(--font-mono, monospace);
		font-size: 10.5px;
		font-weight: 700;
		cursor: pointer;
	}
	.res-form-bar .quote-btn {
		margin-left: 0;
	}
	.res-body {
		padding: 9px 10px;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.res-text {
		margin: 0;
		font-size: 13px;
		line-height: 1.52;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.anchor {
		display: inline;
		padding: 0 3px;
		border: none;
		border-radius: 3px;
		background: color-mix(in srgb, var(--th-accent) 12%, transparent);
		color: var(--th-accent);
		font-family: var(--font-mono, monospace);
		font-size: 12px;
		font-weight: 700;
		cursor: pointer;
	}
	.anchor:hover {
		text-decoration: underline;
	}
	.res-photo {
		width: 100%;
		max-height: 220px;
		object-fit: cover;
		border-radius: 6px;
		display: block;
	}
	.text-photo {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 8px;
		padding: 14px;
		border-radius: 6px;
		background: var(--th-bg);
		border: 1px dashed var(--th-line);
	}
	.text-photo p {
		margin: 0;
		font-size: 12px;
		color: var(--th-faint);
		font-style: italic;
		text-align: center;
	}
	.typing {
		margin: 4px 2px;
		font-size: 12px;
		color: var(--th-faint);
		font-style: italic;
	}

	/* ---- 하단 레스 작성 ---- */
	.res-form {
		padding: 6px 10px 8px;
		background: var(--surface);
		border-top: 1px solid var(--th-line);
		display: flex;
		flex-direction: column;
		gap: 5px;
		flex: none;
	}
	.res-form-bar {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: 11px;
		color: var(--th-faint);
	}
	.res-hint {
		margin-left: auto;
		font-size: 10.5px;
	}
	.res-form-row {
		display: flex;
		gap: 6px;
		align-items: stretch;
	}
	.res-form-row textarea {
		flex: 1;
		min-width: 0;
		padding: 6px 8px;
		border: 1px solid var(--th-line);
		border-radius: 6px;
		background: var(--th-bg);
		color: inherit;
		font: inherit;
		font-size: 12.5px;
		line-height: 1.35;
		resize: none;
		outline: none;
	}
	.res-form-row textarea:focus {
		border-color: var(--th-accent);
	}
	.submit-res {
		flex: none;
		padding: 0 12px;
		border: none;
		border-radius: 6px;
		background: var(--th-accent);
		color: #ffffff;
		font: inherit;
		font-size: 12.5px;
		font-weight: 700;
		cursor: pointer;
	}
	.submit-res:disabled {
		opacity: 0.45;
		cursor: default;
	}

	/* ---- 새 스레드 작성 ---- */
	.compose {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 12px;
		display: flex;
		flex-direction: column;
		gap: 10px;
		background: var(--surface);
	}
	.compose > * {
		flex-shrink: 0;
	}
	.field-group {
		display: flex;
		flex-direction: column;
		gap: 5px;
	}
	.field-label {
		font-size: 12px;
		font-weight: 600;
		color: var(--th-faint);
	}
	.board-picks {
		display: flex;
		flex-wrap: wrap;
		gap: 5px;
	}
	.board-chip {
		padding: 3px 9px;
		border: 1px solid var(--th-line);
		border-radius: 5px;
		background: transparent;
		color: inherit;
		font: inherit;
		font-size: 11.5px;
		cursor: pointer;
	}
	.board-chip.on {
		background: var(--th-accent);
		border-color: var(--th-accent);
		color: #ffffff;
	}
	.photo-btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		padding: 10px;
		border: 1px dashed var(--th-line);
		border-radius: 8px;
		background: var(--th-bg);
		color: var(--th-faint);
		font: inherit;
		font-size: 12.5px;
		cursor: pointer;
	}
	.photo-btn :global(svg) {
		width: 16px;
		height: 16px;
	}
	.pic {
		position: relative;
	}
	.pic img {
		width: 100%;
		max-height: 200px;
		object-fit: cover;
		border-radius: 8px;
		display: block;
	}
	.rm {
		position: absolute;
		top: 6px;
		right: 6px;
		background: rgb(0 0 0 / 0.6);
		color: #ffffff;
		border-radius: 999px;
	}
	.compose-foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding-top: 6px;
		border-top: 1px solid var(--th-line);
	}
	.anon-check {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 12.5px;
		cursor: pointer;
	}
	.anon-check.small {
		font-size: 11.5px;
	}

	/* ---- 브라우저 하단 바 ---- */
	.chrome-bottom {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
		padding: 5px 0 9px;
		background: var(--surface);
		border-top: 1px solid var(--th-line);
		flex: none;
	}
	.chrome-bottom .plain {
		padding: 5px 0;
		color: var(--th-faint);
	}
	.chrome-bottom .plain:hover {
		color: var(--text);
	}
</style>
