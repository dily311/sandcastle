<script lang="ts">
	import { _ } from "svelte-i18n";
	import {
		Bookmark,
		BookmarkX,
		Brain,
		ChevronLeft,
		ChevronRight,
		Copy,
		Ellipsis,
		FastForward,
		GitBranch,
		RefreshCw,
		Scissors,
	} from "@lucide/svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { ContextMenu, IconButton, type MenuItem } from "$shared/ui";
	import { toasts } from "$shared/stores/toast.svelte";
	import { absolute, relative } from "./time";
	import RichText from "./RichText.svelte";
	import TypingIndicator from "./TypingIndicator.svelte";
	import type { LiveReply, SceneEvent } from "./types";

	type TargetedLive = Extract<LiveReply, { kind: "regenerate" | "continue" }>;

	interface Props {
		event: SceneEvent;
		isLast?: boolean;
		live?: TargetedLive | null;
		busy?: boolean;
		choosing?: boolean;
		bookmarked?: boolean;
		jumped?: boolean;
		onchoose?: (seq: number, index: number) => void;
		onregenerate?: (seq: number) => void;
		oncontinue?: (seq: number) => void;
		onfork?: (seq: number) => void;
		onbookmark?: (seq: number) => void;
		onsplitchapter?: (seq: number) => void;
		onusedmemory?: (seq: number) => void;
	}

	let {
		event,
		isLast = false,
		live = null,
		busy = false,
		choosing = false,
		bookmarked = false,
		jumped = false,
		onchoose,
		onregenerate,
		oncontinue,
		onfork,
		onbookmark,
		onsplitchapter,
		onusedmemory,
	}: Props = $props();

	const isAi = $derived(event.kind === "assistant");
	const isUser = $derived(event.kind === "user");
	const isImage = $derived(event.kind === "image");
	const imageSrc = $derived(isImage ? fileSrc(event.imagePath) : null);
	const speakerLabel = $derived(
		event.actor?.name || (isUser || isImage ? $_("scene.meFallback") : isAi ? "AI" : $_("scene.systemFallback")),
	);
	const initial = $derived((speakerLabel.trim()[0] ?? "?").toUpperCase());
	const candidateCount = $derived(Math.max(event.candidateCount, 1));
	const chosenIndex = $derived(Math.max(0, Math.min(event.chosenIndex, candidateCount - 1)));
	const displayBody = $derived(
		live ? (live.kind === "continue" ? live.base + live.body : live.body) : event.body,
	);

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
		const out: MenuItem[] = [];
		if (!isImage || event.body) {
			out.push({
				id: "copy",
				label: $_("scene.msgItem.copyMenu"),
				icon: Copy,
				onselect: () => void copy(),
			});
		}
		out.push(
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
		if (isAi && onusedmemory) {
			out.push({
				id: "used-memory",
				label: $_("scene.msgItem.usedMemoryMenu"),
				icon: Brain,
				separator: true,
				onselect: () => onusedmemory(event.seq),
			});
		}
		if (isAi && isLast) {
			out.push(
				{
					id: "regenerate",
					label: $_("scene.msgItem.regenerateMenu"),
					icon: RefreshCw,
					separator: true,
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
		return out;
	});
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="block sc-msg"
	class:ai={isAi}
	class:user={isUser}
	class:sc-msg-ai={isAi}
	class:sc-msg-user={isUser}
	class:sc-msg-image={isImage}
	class:sc-msg-live={Boolean(live)}
	class:jumped
	id="msg-{event.story}-{event.seq}"
	data-no={event.seq}
	oncontextmenu={openMenu}
>
	<div class="msg-main">
		<div class="who sc-msg-head">
			<span class="avatar sc-avatar" class:avatar-user={isUser || isImage} aria-hidden="true">
				<span class="initial">{initial}</span>
			</span>
			<div class="who-meta">
				<span class="no sc-msg-no">#{event.seq}</span><b class="sc-msg-name">{speakerLabel}</b>
				{#if bookmarked}
					<span class="bm-mark" title={$_("scene.bookmarks.bookmarkedTitle")}>
						<Bookmark />
					</span>
				{/if}
				{#if live}
					<span class="stamp">{$_("scene.msgItem.creatingStamp")}</span>
				{:else}
					<span class="stamp">
						<time datetime={new Date(event.at).toISOString()} title={absolute(event.at)}>{relative(event.at)}</time>
					</span>
				{/if}
			</div>
			<div
				class="actions sc-msg-actions"
				role="toolbar"
				aria-label={$_("scene.msgItem.actionsAria", { values: { no: event.seq } })}
			>
				<IconButton label={$_("scene.msgItem.moreAria")} size="xs" onclick={openMenuFromButton}>
					<Ellipsis />
				</IconButton>
			</div>
		</div>
		<div class="msg-contents">
			{#if isImage}
				<figure class="illust sc-illust">
					{#if imageSrc}
						<img src={imageSrc} alt={$_("scene.illust.alt")} loading="lazy" />
					{/if}
					<figcaption class="illust-note">{$_("scene.illust.notSentNote")}</figcaption>
				</figure>
			{:else if displayBody}
				<div class="msg-body sc-msg-body">
					<RichText text={displayBody} />
				</div>
			{:else if live}
				<div class="typing"><TypingIndicator /></div>
			{/if}

			{#if isAi && isLast && !live}
				<div class="swipe">
					<IconButton
						label={$_("scene.msgItem.prevSwipeAria")}
						size="sm"
						disabled={chosenIndex <= 0 || busy || choosing}
						onclick={() => onchoose?.(event.seq, chosenIndex - 1)}
					>
						<ChevronLeft />
					</IconButton>
					<span>{chosenIndex + 1} / {candidateCount}</span>
					<IconButton
						label={$_("scene.msgItem.nextSwipeAria")}
						size="sm"
						disabled={chosenIndex >= candidateCount - 1 || busy || choosing}
						onclick={() => onchoose?.(event.seq, chosenIndex + 1)}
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
	.block {
		position: relative;
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		scroll-margin-top: var(--space-6);
		transition: background var(--duration) var(--ease);
	}
	.block.jumped {
		background: var(--accent-soft);
	}
	@media (hover: hover) and (pointer: fine) {
		.block:hover {
			background: var(--surface-2);
		}
	}
	.msg-main {
		min-width: 0;
	}
	.msg-contents {
		display: contents;
	}
	.msg-body {
		display: contents;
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
	.avatar {
		position: relative;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		background: var(--accent-soft);
		color: var(--accent-text);
		font-size: var(--text-xs);
		font-weight: 700;
		overflow: hidden;
	}
	.avatar.avatar-user {
		background: var(--accent);
		color: var(--text-on-accent);
	}
	.who-meta {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-width: 0;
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
	.illust {
		margin: var(--space-2) 0;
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
	.stamp {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px 6px;
		color: var(--text-faint);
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
	.block:focus-within .actions {
		opacity: 1;
		pointer-events: auto;
	}
	@media (hover: hover) and (pointer: fine) {
		.block:hover .actions {
			opacity: 1;
			pointer-events: auto;
		}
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
	.typing {
		padding: var(--space-2) 0;
	}
</style>
