<script lang="ts">
	import { _ } from "svelte-i18n";
	import {
		ArrowLeftRight,
		Bookmark,
		BookmarkX,
		Brain,
		ChevronDown,
		ChevronLeft,
		ChevronRight,
		ChevronsDownUp,
		ChevronsUpDown,
		Copy,
		Ellipsis,
		Eye,
		EyeOff,
		FastForward,
		FileSearch,
		GitBranch,
		Pencil,
		RefreshCw,
		Scissors,
		Trash2,
	} from "@lucide/svelte";
	import type { AvatarFit } from "$/ipc/bindings";
	import { layout } from "$/app/layout.svelte";
	import { theme } from "$/app/theme.svelte";
	import { toBlocks } from "$/features/character/format";
	import { castStore } from "$/features/character/castStore.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { estimateTokens } from "$shared/token";
	import { Avatar, Badge, Button, ContextMenu, IconButton, ProviderIcon, Textarea, type AvatarFrameShape, type MenuItem } from "$shared/ui";
	import { findTextRange, paintBookmarks } from "./highlight";
	import { absolute, relative } from "./time";
	import RichText from "./RichText.svelte";
	import TypingIndicator from "./TypingIndicator.svelte";
	import type { LiveReply, SceneBookmark, SceneEvent } from "./types";

	type TargetedLive = Extract<LiveReply, { kind: "regenerate" | "swipe" | "continue" }>;

	interface Props {
		event: SceneEvent;
		avatar?: string | null;
		avatarFit?: AvatarFit | null;
		avatarColor?: string | null;
		mainCharId?: string | null;
		images?: Record<string, string>;
		isLast?: boolean;
		live?: TargetedLive | null;
		busy?: boolean;
		choosing?: boolean;
		bookmarked?: boolean;
		bookmark?: SceneBookmark | null;
		jumped?: boolean;
		readonly?: boolean;
		onchoose?: (seq: number, index: number) => void;
		onswipegenerate?: (seq: number) => void;
		onregenerate?: (seq: number) => void;
		oncontinue?: (seq: number) => void;
		onedit?: (seq: number, content: string) => Promise<void> | void;
		ondelete?: (seq: number) => Promise<void> | void;
		onhide?: (seq: number, hidden: boolean) => Promise<void> | void;
		onfork?: (seq: number) => void;
		onbookmark?: (seq: number) => void;
		onsplitchapter?: (seq: number) => void;
		onusedmemory?: (seq: number) => void;
		onprompt?: () => void;
	}

	let {
		event,
		avatar,
		avatarFit = null,
		avatarColor = null,
		mainCharId = null,
		images = {},
		isLast = false,
		live = null,
		busy = false,
		choosing = false,
		bookmarked = false,
		bookmark = null,
		jumped = false,
		readonly = false,
		onchoose,
		onswipegenerate,
		onregenerate,
		oncontinue,
		onedit,
		ondelete,
		onhide,
		onfork,
		onbookmark,
		onsplitchapter,
		onusedmemory,
		onprompt,
	}: Props = $props();

	const isAi = $derived(event.kind === "assistant");
	const isUser = $derived(event.kind === "user");
	const isImage = $derived(event.kind === "image");
	const isHidden = $derived(Boolean(event.hidden));
	const imageSrc = $derived(isImage ? fileSrc(event.imagePath) : null);
	const speakerLabel = $derived(
		event.actor?.name || (isUser || isImage ? $_("scene.meFallback") : isAi ? "AI" : $_("scene.systemFallback")),
	);

	function toFrameShape(raw: string | null | undefined): AvatarFrameShape {
		if (raw === "none" || raw === "circle" || raw === "square" || raw === "rect" || raw === "custom") return raw;
		return "circle";
	}

	const avatarShape = $derived(toFrameShape(isAi ? theme.chat.charAvatarFrame : theme.chat.userAvatarFrame));
	const avatarFrameSrc = $derived(
		avatarShape === "custom"
			? fileSrc(isAi ? theme.chat.charAvatarFrameImage : theme.chat.userAvatarFrameImage)
			: null,
	);
	const messageStyle = $derived(theme.chat.messageStyle ?? "document");
	const showAvatar = $derived(avatar !== undefined && avatarShape !== "none");
	const sideGutter = $derived((messageStyle === "bubble" || messageStyle === "messenger") && showAvatar);
	const gutterAvatarSize = $derived(layout.narrow ? 36 : 42);

	const candidateCount = $derived(Math.max(event.candidateCount, 1));
	const chosenIndex = $derived(Math.max(0, Math.min(event.chosenIndex, candidateCount - 1)));
	const displayBody = $derived(
		live ? (live.kind === "continue" ? live.base + live.body : live.body) : event.body,
	);

	const multi = $derived(theme.chat.showMultiCharAvatars);
	$effect(() => {
		if (!multi || !event.story) return;
		castStore.ensure(event.story, mainCharId);
	});
	const speakerAvatar = $derived(multi ? castStore.avatarOf(event.story, mainCharId) : undefined);
	const blocks = $derived(
		!isImage && displayBody
			? toBlocks(displayBody, { speakers: multi, avatarOf: speakerAvatar })
			: [],
	);
	const model = $derived(event.model || undefined);
	const reportedTokens = $derived(typeof event.outputTokens === "number" && event.outputTokens > 0 ? event.outputTokens : null);
	const tokenExact = $derived(reportedTokens !== null && !live);
	const tokenCount = $derived(isImage ? 0 : reportedTokens !== null && !live ? reportedTokens : estimateTokens(event.body));

	let open = $state<boolean | null>(null);
	const folded = $derived(!live && (open === null ? isHidden : !open));
	function toggleFold() {
		open = folded;
	}
	const previewText = $derived(displayBody.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim().slice(0, 120));

	let editing = $state(false);
	let draft = $state("");
	function startEdit() {
		if (readonly || isImage || !onedit) return;
		draft = event.body;
		editing = true;
	}
	async function saveEdit() {
		await onedit?.(event.seq, draft);
		editing = false;
	}
	async function remove() {
		if (readonly || !ondelete) return;
		if (
			await confirmAction({
				title: $_("msgItem.deleteTitle"),
				message: $_("msgItem.deleteMsg", { values: { no: event.seq } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			})
		) {
			await ondelete(event.seq);
		}
	}

	let tapped = $state(false);
	let el: HTMLDivElement | undefined = $state();
	function tap(e: MouseEvent) {
		if (!layout.touch || editing) return;
		if ((e.target as Element).closest("button, a, input, textarea")) return;
		if (window.getSelection()?.toString()) return;
		tapped = !tapped;
	}
	$effect(() => {
		if (!tapped) return;
		const off = (e: PointerEvent) => !el?.contains(e.target as Node) && (tapped = false);
		window.addEventListener("pointerdown", off);
		return () => window.removeEventListener("pointerdown", off);
	});

	$effect(() => {
		void displayBody;
		void blocks;
		const root = el;
		const ownerKey = `${event.story}:${event.seq}`;
		const markText = bookmark?.note?.trim();
		if (root && !folded && !editing && markText) {
			const range = findTextRange(root, markText);
			paintBookmarks(ownerKey, range ? [{ range }] : []);
		} else {
			paintBookmarks(ownerKey, []);
		}
		return () => {
			paintBookmarks(ownerKey, []);
		};
	});

	let menuAt = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);

	async function copy() {
		try {
			await navigator.clipboard.writeText(event.body);
			toasts.show({ tone: "success", message: $_("scene.msgItem.copiedToast") });
		} catch {
			toasts.error($_("scene.msgItem.copyFailedToast"));
		}
	}

	function openMenu(e: MouseEvent) {
		if (editing || live) return;
		if ((e.target as Element).closest("button, a, input, textarea")) return;
		if (window.getSelection()?.toString().trim()) return;
		e.preventDefault();
		menuAt = { x: e.clientX, y: e.clientY };
	}

	function openMenuFromButton(e: MouseEvent & { currentTarget: HTMLButtonElement }) {
		const r = e.currentTarget.getBoundingClientRect();
		menuAt = { x: r.right, y: r.bottom + 4, align: "end" };
	}

	const menuItems = $derived.by<MenuItem[]>(() => {
		if (readonly) {
			const ro: MenuItem[] = [];
			if (!isImage || event.body) {
				ro.push({
					id: "copy",
					label: $_("scene.msgItem.copyMenu"),
					icon: Copy,
					onselect: () => void copy(),
				});
			}
			ro.push(
				{
					id: "fold",
					label: folded ? $_("msgItem.expand") : $_("msgItem.collapse"),
					icon: folded ? ChevronsUpDown : ChevronsDownUp,
					onselect: toggleFold,
				},
				{
					id: "fork",
					label: $_("scene.msgItem.branchHere"),
					icon: GitBranch,
					separator: true,
					onselect: () => onfork?.(event.seq),
				},
			);
			return ro;
		}
		const out: MenuItem[] = [];
		if (!isImage || event.body) {
			out.push({
				id: "copy",
				label: $_("scene.msgItem.copyMenu"),
				icon: Copy,
				onselect: () => void copy(),
			});
		}
		if (!isImage && onedit) {
			out.push({
				id: "edit",
				label: $_("msgItem.editMenu"),
				icon: Pencil,
				disabled: busy,
				onselect: startEdit,
			});
		}
		out.push(
			{
				id: "fold",
				label: folded ? $_("msgItem.expand") : $_("msgItem.collapse"),
				icon: folded ? ChevronsUpDown : ChevronsDownUp,
				onselect: toggleFold,
			},
			{
				id: "bookmark",
				label: bookmarked ? $_("scene.msgItem.removeBookmarkMenu") : $_("scene.msgItem.addBookmarkMenu"),
				icon: bookmarked ? BookmarkX : Bookmark,
				onselect: () => onbookmark?.(event.seq),
			},
			{
				id: "fork",
				label: $_("scene.msgItem.branchHere"),
				icon: GitBranch,
				separator: true,
				onselect: () => onfork?.(event.seq),
			},
		);
		if (onsplitchapter) {
			out.push({
				id: "split-chapter",
				label: $_("scene.msgItem.splitChapterMenu"),
				icon: Scissors,
				onselect: () => onsplitchapter(event.seq),
			});
		}
		if (!isImage && onhide) {
			out.push({
				id: "hide",
				label: isHidden ? $_("msgItem.showToAi") : $_("msgItem.hideFromAi"),
				icon: isHidden ? Eye : EyeOff,
				disabled: busy,
				onselect: () => void onhide(event.seq, !isHidden),
			});
		}
		if (isAi && onusedmemory) {
			out.push({
				id: "used-memory",
				label: $_("scene.msgItem.usedMemoryMenu"),
				icon: Brain,
				separator: true,
				onselect: () => onusedmemory(event.seq),
			});
		}
		if (isAi && onprompt) {
			out.push({
				id: "view-prompt",
				label: $_("scene.previewPrompt.aria"),
				icon: FileSearch,
				separator: !onusedmemory,
				onselect: () => onprompt(),
			});
		}
		if (isAi && isLast) {
			const swipeList = event.candidates ?? [];
			const swipeChildren: MenuItem[] = [
				{
					id: "swipe-prev",
					label: $_("msgItem.prevSwipeAria"),
					icon: ChevronLeft,
					disabled: chosenIndex <= 0 || busy || choosing,
					onselect: () => onchoose?.(event.seq, chosenIndex - 1),
				},
				{
					id: "swipe-next",
					label: chosenIndex >= candidateCount - 1 ? $_("msgItem.newSwipeAria") : $_("msgItem.nextSwipeAria"),
					icon: ChevronRight,
					disabled: busy || choosing,
					onselect: () =>
						chosenIndex >= candidateCount - 1
							? onswipegenerate?.(event.seq)
							: onchoose?.(event.seq, chosenIndex + 1),
				},
				...(swipeList.length > 1
					? swipeList.map((text, idx) => {
							const snippet = text.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim().slice(0, 28);
							return {
								id: `swipe-${idx}`,
								label: snippet ? `${idx + 1}. ${snippet}` : `#${idx + 1}`,
								checked: idx === chosenIndex,
								disabled: busy || choosing,
								separator: idx === 0,
								onselect: () => onchoose?.(event.seq, idx),
							};
						})
					: []),
			];
			out.push(
				{
					id: "swipe",
					label: $_("msgItem.swipeMenu"),
					icon: ArrowLeftRight,
					value: `${chosenIndex + 1} / ${candidateCount}`,
					separator: true,
					children: swipeChildren,
				},
				{
					id: "regenerate",
					label: $_("scene.msgItem.regenerateMenu"),
					icon: RefreshCw,
					disabled: busy,
					onselect: () => onregenerate?.(event.seq),
				},
				{
					id: "continue",
					label: $_("scene.msgItem.continueMenu"),
					icon: FastForward,
					disabled: busy,
					onselect: () => oncontinue?.(event.seq),
				},
			);
		}
		if (ondelete) {
			out.push({
				id: "delete",
				label: $_("common.delete"),
				icon: Trash2,
				danger: true,
				separator: true,
				disabled: busy,
				onselect: () => void remove(),
			});
		}
		return out;
	});
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
	bind:this={el}
	class="block sc-msg"
	class:ai={isAi}
	class:user={isUser}
	class:sc-msg-ai={isAi}
	class:sc-msg-user={isUser}
	class:sc-msg-image={isImage}
	class:sc-msg-hidden={isHidden}
	class:hidden={isHidden}
	class:editing
	class:sc-msg-live={Boolean(live)}
	class:style-bubble={messageStyle === "bubble"}
	class:style-messenger={messageStyle === "messenger"}
	class:has-gutter={sideGutter}
	class:jumped
	class:tapped
	id="msg-{event.story}-{event.seq}"
	data-no={event.seq}
	onclick={tap}
	oncontextmenu={openMenu}
>
	{#if sideGutter}
		<div class="msg-gutter">
			{#if avatar}
				<button
					type="button"
					class="avatar-btn"
					aria-label={$_("msgItem.viewAvatarAria", { values: { name: speakerLabel } })}
					onclick={(e) => {
						e.stopPropagation();
						imageViewer.open({ src: avatar, name: speakerLabel });
					}}
				>
					<Avatar
						name={speakerLabel}
						src={avatar}
						fit={avatarFit}
						color={avatarColor}
						shape={avatarShape === "none" ? "circle" : avatarShape}
						frameSrc={avatarFrameSrc}
						size={gutterAvatarSize}
					/>
				</button>
			{:else}
				<Avatar
					name={speakerLabel}
					src={avatar}
					fit={avatarFit}
					color={avatarColor}
					shape={avatarShape === "none" ? "circle" : avatarShape}
					frameSrc={avatarFrameSrc}
					size={gutterAvatarSize}
				/>
			{/if}
			<span class="no sc-msg-no">#{event.seq}</span>
		</div>
	{/if}

	<div class="msg-main" class:msg-bubble-col={messageStyle === "bubble"} class:msg-body={messageStyle === "messenger"}>
		<div class="who sc-msg-head">
			{#if showAvatar && !sideGutter}
				{#if avatar}
					<button
						type="button"
						class="avatar-btn"
						aria-label={$_("msgItem.viewAvatarAria", { values: { name: speakerLabel } })}
						onclick={(e) => {
							e.stopPropagation();
							imageViewer.open({ src: avatar, name: speakerLabel });
						}}
					>
						<Avatar
							name={speakerLabel}
							src={avatar}
							fit={avatarFit}
							color={avatarColor}
							shape={avatarShape === "none" ? "circle" : avatarShape}
							frameSrc={avatarFrameSrc}
							size={avatarShape === "rect" || avatarShape === "custom" ? 30 : 24}
						/>
					</button>
				{:else}
					<Avatar
						name={speakerLabel}
						src={avatar}
						fit={avatarFit}
						color={avatarColor}
						shape={avatarShape === "none" ? "circle" : avatarShape}
						frameSrc={avatarFrameSrc}
						size={avatarShape === "rect" || avatarShape === "custom" ? 30 : 24}
					/>
				{/if}
			{/if}
			<div class="who-meta">
				{#if !sideGutter}<span class="no sc-msg-no">#{event.seq}</span>{/if}<b class="sc-msg-name">{speakerLabel}</b>
				{#if isHidden}
					<Badge><EyeOff /> {$_("msgItem.hiddenBadge")}</Badge>
				{/if}
				{#if bookmarked}
					<span class="bm-mark" title={$_("scene.bookmarks.bookmarkedTitle")}>
						<Bookmark />
					</span>
				{/if}
				{#if live}
					<span class="stamp">{$_("scene.msgItem.creatingStamp")}</span>
				{:else}
					<span class="stamp">
						{#if theme.chat.showTimestamps}
							<time datetime={new Date(event.at).toISOString()} title={absolute(event.at)}>{relative(event.at)}</time>
						{/if}
						{#if isAi}<ProviderIcon {model} size={12} />{/if}
						{#if isAi && model && theme.chat.showModelName}
							<span class="model-name" title={model}>{model}</span>
						{/if}
						{#if theme.chat.showTokens && tokenCount > 0}
							<span class="token-count" title={tokenExact ? $_("msgItem.tokensExactTitle") : $_("msgItem.tokensEstTitle")}>{tokenExact ? "" : "~"}{tokenCount.toLocaleString()} tok</span>
						{/if}
					</span>
				{/if}
			</div>

			{#if !editing}
				<div
					class="actions sc-msg-actions"
					role="toolbar"
					aria-label={$_("scene.msgItem.actionsAria", { values: { no: event.seq } })}
				>
					{#if !layout.narrow}
						<IconButton label={$_("scene.msgItem.branchHere")} size="xs" disabled={busy} onclick={() => onfork?.(event.seq)}>
							<GitBranch />
						</IconButton>
					{/if}
					{#if !isImage || event.body}
						<IconButton label={$_("scene.msgItem.copyMenu")} size="xs" onclick={copy}>
							<Copy />
						</IconButton>
					{/if}
					{#if !readonly && !isImage && onedit}
						<IconButton label={$_("msgItem.editMenu")} size="xs" disabled={busy} onclick={startEdit}>
							<Pencil />
						</IconButton>
					{/if}
					<IconButton label={folded ? $_("msgItem.expand") : $_("msgItem.collapseVisual")} size="xs" onclick={toggleFold}>
						{#if folded}<ChevronsUpDown />{:else}<ChevronsDownUp />{/if}
					</IconButton>
					{#if !readonly && !layout.narrow}
						<IconButton
							label={bookmarked ? $_("scene.msgItem.removeBookmarkMenu") : $_("scene.msgItem.addBookmarkMenu")}
							size="xs"
							onclick={() => onbookmark?.(event.seq)}
						>
							{#if bookmarked}<BookmarkX />{:else}<Bookmark />{/if}
						</IconButton>
						{#if !isImage && onhide}
							<IconButton
								label={isHidden ? $_("msgItem.showToAi") : $_("msgItem.hideFromAi")}
								size="xs"
								disabled={busy}
								onclick={() => void onhide(event.seq, !isHidden)}
							>
								{#if isHidden}<Eye />{:else}<EyeOff />{/if}
							</IconButton>
						{/if}
						{#if isAi && isLast}
							<IconButton
								label={$_("scene.msgItem.regenerateMenu")}
								size="xs"
								disabled={busy}
								onclick={() => onregenerate?.(event.seq)}
							>
								<RefreshCw />
							</IconButton>
						{/if}
						{#if isAi && onprompt}
							<IconButton label={$_("scene.previewPrompt.aria")} size="xs" onclick={() => onprompt()}>
								<FileSearch />
							</IconButton>
						{/if}
						{#if ondelete}
							<IconButton label={$_("common.delete")} size="xs" disabled={busy} onclick={() => void remove()}>
								<Trash2 />
							</IconButton>
						{/if}
					{/if}
					<IconButton label={$_("scene.msgItem.moreAria")} size="xs" onclick={openMenuFromButton}>
						<Ellipsis />
					</IconButton>
				</div>
			{/if}
		</div>

		<div class:msg-card={messageStyle === "bubble"} class:msg-contents={messageStyle !== "bubble"}>
			{#if folded && !editing}
				<button
					type="button"
					class="folded-line"
					onclick={(e) => {
						e.stopPropagation();
						open = true;
					}}
					title={$_("msgItem.expandTitle")}
				>
					{previewText || $_("msgItem.emptyMsg")}
				</button>
			{:else if editing}
				<div class="edit">
					<Textarea bind:value={draft} autosize maxRows={20} aria-label={$_("msgItem.editAria")} />
					<div class="edit-btns">
						<Button size="sm" variant="ghost" onclick={() => (editing = false)}>{$_("common.cancel")}</Button>
						<Button size="sm" variant="primary" onclick={() => void saveEdit()}>{$_("common.save")}</Button>
					</div>
				</div>
			{:else if isImage}
				<figure class="illust sc-illust">
					{#if imageSrc}
						<button
							type="button"
							class="illust-btn"
							onclick={() => imageViewer.open({ src: imageSrc, name: $_("scene.illust.alt") })}
						>
							<img src={imageSrc} alt={$_("scene.illust.alt")} loading="lazy" />
						</button>
					{/if}
					<figcaption class="illust-note">{$_("scene.illust.notSentNote")}</figcaption>
				</figure>
			{:else if blocks.length}
				<div class="msg-body sc-msg-body">
					<RichText {blocks} {images} />
				</div>
			{:else if live}
				<div class="typing"><TypingIndicator name={speakerLabel} /></div>
			{/if}

			{#if (isHidden || open === false) && !live && !editing}
				<button
					type="button"
					class="fold"
					aria-expanded={!folded}
					onclick={(e) => {
						e.stopPropagation();
						toggleFold();
					}}
				>
					<ChevronDown class={folded ? "rot" : ""} />{folded ? $_("msgItem.expand") : $_("msgItem.collapse")}
				</button>
			{/if}

			{#if isAi && isLast && !editing && !live && !readonly}
				<div class="swipe">
					<IconButton
						label={$_("msgItem.prevSwipeAria")}
						size="sm"
						disabled={chosenIndex <= 0 || busy || choosing}
						onclick={() => onchoose?.(event.seq, chosenIndex - 1)}
					>
						<ChevronLeft />
					</IconButton>
					<span>{chosenIndex + 1} / {candidateCount}</span>
					<IconButton
						label={chosenIndex >= candidateCount - 1 ? $_("msgItem.newSwipeAria") : $_("msgItem.nextSwipeAria")}
						size="sm"
						disabled={busy || choosing}
						onclick={() =>
							chosenIndex >= candidateCount - 1
								? onswipegenerate?.(event.seq)
								: onchoose?.(event.seq, chosenIndex + 1)}
					>
						<ChevronRight />
					</IconButton>
				</div>
			{/if}
		</div>
	</div>
</div>

<ContextMenu
	at={menuAt}
	items={menuItems}
	label={$_("scene.msgItem.msgMenuAria", { values: { no: event.seq } })}
	sheet
	onclose={() => (menuAt = null)}
/>

<style>
	.fold {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		margin: 2px 0 0 -6px;
		padding: 2px 6px;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-faint);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.fold:hover {
		background: var(--surface-2);
		color: var(--text-muted);
	}
	.fold :global(svg) {
		width: 12px;
		height: 12px;
		transition: transform var(--duration-fast) var(--ease);
	}
	.fold :global(.rot) {
		transform: rotate(-90deg);
	}
	.folded-line {
		display: block;
		width: 100%;
		padding: 0;
		border: none;
		background: none;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		cursor: pointer;
	}
	.block {
		position: relative;
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		scroll-margin-top: var(--space-6);
	}
	.block.jumped {
		background: var(--accent-soft);
	}
	@media (hover: hover) and (pointer: fine) {
		.block:hover {
			background: var(--surface-2);
		}
	}
	.block :global(p) {
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.who {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-height: 28px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.4;
	}
	.who-meta {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-width: 0;
	}
	.avatar-btn {
		display: inline-flex;
		padding: 0;
		border: none;
		background: none;
		cursor: zoom-in;
		flex: none;
		border-radius: var(--radius-xs);
	}
	.avatar-btn:focus-visible {
		outline: 2px solid var(--focus-ring);
		outline-offset: 2px;
	}
	.who b {
		white-space: nowrap;
	}
	.no {
		color: var(--text-faint);
		font-variant-numeric: tabular-nums;
	}
	.bm-mark {
		display: inline-flex;
		align-items: center;
		color: var(--warning);
	}
	.bm-mark :global(svg) {
		width: 12px;
		height: 12px;
	}
	.stamp {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px 6px;
		color: var(--text-faint);
	}
	.stamp :global(svg) {
		align-self: center;
	}
	.model-name {
		max-width: 180px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-family: var(--font-mono, monospace);
		font-size: 11px;
		color: var(--text-faint);
	}
	.token-count {
		font-variant-numeric: tabular-nums;
		font-size: 11px;
		color: var(--text-faint);
		white-space: nowrap;
	}
	.stamp time {
		cursor: help;
	}
	.actions {
		position: absolute;
		top: 2px;
		right: var(--space-2);
		z-index: var(--z-float);
		display: flex;
		padding: 2px;
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--duration-fast) var(--ease);
	}
	.block:focus-within .actions,
	.block.tapped .actions {
		opacity: 1;
		pointer-events: auto;
	}
	@media (hover: hover) and (pointer: fine) {
		.block:hover .actions {
			opacity: 1;
			pointer-events: auto;
		}
	}
	.hidden {
		opacity: 0.6;
		outline: 1px dashed var(--border-strong);
	}
	.swipe {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 2px;
		margin-top: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.edit {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin-top: var(--space-1);
	}
	.edit-btns {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
	.msg-body {
		display: contents;
	}
	.typing {
		padding: var(--space-2) 0;
	}
	.illust {
		margin: var(--space-2) 0;
	}
	.illust-btn {
		display: block;
		padding: 0;
		border: none;
		background: none;
		cursor: zoom-in;
		border-radius: var(--radius-md);
	}
	.illust img {
		max-width: 100%;
		max-height: 60vh;
		border-radius: var(--radius-md);
		display: block;
	}
	.illust-note {
		margin-top: var(--space-1);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.msg-main {
		min-width: 0;
	}
	.msg-contents {
		display: contents;
	}
	.msg-gutter {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		flex: none;
		padding-top: 2px;
	}
	.msg-gutter .no {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		padding: 1px 7px;
		border-radius: var(--radius-full, 999px);
		background: color-mix(in oklab, var(--text) 6%, transparent);
		color: var(--text-muted);
		font-size: 11px;
		line-height: 1.4;
		font-weight: 500;
	}
	.block.style-bubble {
		display: flex;
		align-items: flex-start;
		gap: var(--space-3);
		width: 100%;
		margin: 0;
		padding: 0;
		border: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-bubble.user {
		border-left: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-bubble.hidden {
		outline: none;
	}
	.block.style-bubble.hidden .msg-card {
		outline: 1px dashed var(--border-strong);
	}
	.block.style-bubble .msg-bubble-col {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.block.style-bubble .msg-card {
		position: relative;
		width: 100%;
		min-width: 0;
		padding: var(--space-3) var(--space-4);
		border: 1px solid var(--border);
		border-radius: 4px var(--radius-lg) var(--radius-lg) var(--radius-lg);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
		transition:
			border-color var(--duration-fast) var(--ease),
			background var(--duration-fast) var(--ease);
	}
	.block.style-bubble.user .msg-card {
		border-color: color-mix(in oklab, var(--accent) 28%, var(--border));
		background: var(--accent-soft);
	}
	.block.style-bubble .who b {
		font-size: var(--text-sm);
		color: var(--text);
	}
	.block.style-bubble .actions {
		top: 0;
		right: 0;
	}
	@media (hover: hover) and (pointer: fine) {
		.block.style-bubble:hover,
		.block.style-bubble.user:hover {
			background: transparent;
		}
		.block.style-bubble:hover .msg-card {
			border-color: var(--border-strong);
		}
		.block.style-bubble.user:hover .msg-card {
			background: var(--accent-soft-hover);
		}
	}
	.block.style-messenger {
		display: flex;
		flex-direction: row;
		align-items: flex-start;
		gap: var(--space-3);
		width: 100%;
		margin: 0;
		padding: var(--space-1) 0;
		border: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-messenger.user {
		flex-direction: row-reverse;
		border-left: none;
		background: transparent;
	}
	.block.style-messenger .msg-body {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
		align-items: flex-start;
	}
	.block.style-messenger.user .msg-body {
		align-items: flex-end;
	}
	.block.style-messenger .who {
		width: 100%;
	}
	.block.style-messenger.user .who {
		justify-content: flex-end;
	}
	.block.style-messenger .actions {
		top: 0;
		right: 0;
	}
	.block.style-messenger.user .actions {
		right: auto;
		left: 0;
	}
	.block.style-messenger .edit {
		width: 100%;
	}
	.block.style-messenger .swipe {
		width: 100%;
		justify-content: flex-start;
	}
	.block.style-messenger :global(.md) {
		display: flex;
		flex-direction: column;
		gap: 6px;
		width: 100%;
	}
	.block.style-messenger.ai :global(.md) {
		align-items: flex-start;
	}
	.block.style-messenger.user :global(.md) {
		align-items: flex-end;
	}
	.block.style-messenger :global(.md > *),
	.block.style-messenger :global(.ui-html),
	.block.style-messenger :global(.illust),
	.block.style-messenger :global(.cg),
	.block.style-messenger .folded-line {
		max-width: min(86%, 600px);
	}
	.block.style-messenger :global(.cg) {
		margin: 1em 0;
	}
	.block.style-messenger :global(.md > p) {
		display: inline-block;
		width: fit-content;
		max-width: min(86%, 600px);
		margin: 0;
		padding: 8px 14px;
		border: 1px solid var(--border);
		border-radius: 4px 16px 16px 16px;
		background: var(--surface-2);
	}
	.block.style-messenger :global(.md > p + p) {
		margin-top: 0;
		border-radius: 16px;
	}
	.block.style-messenger.user :global(.md > p) {
		max-width: min(86%, 600px);
		border-color: color-mix(in oklab, var(--accent) 28%, var(--border));
		border-radius: 16px 4px 16px 16px;
		background: var(--accent-soft);
	}
	.block.style-messenger.user :global(.md > p + p) {
		border-radius: 16px;
	}
	@media (hover: hover) and (pointer: fine) {
		.block.style-messenger:hover,
		.block.style-messenger.user:hover {
			background: transparent;
		}
	}
	:global(:root[data-bg-image]) .block.style-bubble,
	:global(:root[data-bg-image]) .block.style-bubble.user {
		background: transparent;
		backdrop-filter: none;
		-webkit-backdrop-filter: none;
		padding: 0;
		border-radius: 0;
	}
	:global(:root[data-bg-image]) .block.style-bubble .msg-card {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) calc(var(--chat-bg-scrim-alpha, 0.35) * 100%),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .block.style-bubble.user .msg-card {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(95%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 15%)),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 18%, transparent);
		backdrop-filter: blur(12px);
		-webkit-backdrop-filter: blur(12px);
	}
	:global(:root[data-bg-image]) .block.style-messenger,
	:global(:root[data-bg-image]) .block.style-messenger.user {
		background: transparent;
		backdrop-filter: none;
		-webkit-backdrop-filter: none;
		padding: var(--space-1) 0;
		border-radius: 0;
	}
	:global(:root[data-bg-image]) .block.style-messenger :global(.md > p) {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) calc(var(--chat-bg-scrim-alpha, 0.35) * 100%),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .block.style-messenger.user :global(.md > p) {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(95%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 15%)),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 18%, transparent);
	}
	:global(:root[data-bg-image]) .block:not(.style-messenger):not(.style-bubble) {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) calc(var(--chat-bg-scrim-alpha, 0.35) * 100%),
			transparent
		);
		border-radius: var(--radius-lg);
		padding: var(--space-3) var(--space-4);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .user:not(.style-messenger):not(.style-bubble) {
		border: none;
		border-radius: var(--radius-lg);
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(95%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 15%)),
			transparent
		);
		backdrop-filter: blur(12px);
		-webkit-backdrop-filter: blur(12px);
		padding: var(--space-3) var(--space-4);
	}
	@media (hover: hover) and (pointer: fine) {
		:global(:root[data-bg-image]) .user:not(.style-messenger):not(.style-bubble):hover {
			background: color-mix(
				in srgb,
				var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(98%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 22%)),
				transparent
			);
			border-color: color-mix(in oklab, var(--text) 24%, transparent);
		}
	}
	:global(:root[data-theme="dark"][data-bg-image]) .ai {
		text-shadow: 0 1px 3px rgb(0 0 0 / 0.45);
	}
	:global(:root[data-theme="light"][data-bg-image]) .ai {
		text-shadow: 0 1px 2px rgb(255 255 255 / 0.65);
	}
	:global(:root[data-bg-image]) .who {
		color: color-mix(in oklab, var(--text) 82%, transparent);
	}
	:global(:root[data-bg-image]) .no,
	:global(:root[data-bg-image]) .stamp {
		color: color-mix(in oklab, var(--text) 72%, transparent);
	}
	:global(:root[data-bg-image]) .actions {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 80%, transparent);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
</style>
