<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ArrowUpRight, Check, Link2, Lock, LockOpen, Pencil, Pin, Trash2, X } from "@lucide/svelte";
	import type { MemoryNode, MemoryType, PromotionState } from "$ipc/bindings";
	import { Badge, Button, IconButton, Input, Textarea } from "$shared/ui";
	import { CARD_HEIGHT, CARD_WIDTH } from "./canvasLayout";

	let {
		node,
		x,
		y,
		selected = false,
		connectingFrom = false,
		connectTargetHighlight = false,
		onselect,
		ondragstart,
		onstartconnect,
		oncompleteconnect,
		onsaveedit,
		ontogglepin,
		ontogglelock,
		onpromote,
		ondelete,
		onopen,
		onnudge,
	}: {
		node: MemoryNode;
		x: number;
		y: number;
		selected?: boolean;
		connectingFrom?: boolean;
		connectTargetHighlight?: boolean;
		onselect: () => void;
		ondragstart: (e: PointerEvent) => void;
		onstartconnect: () => void;
		oncompleteconnect: () => void;
		onsaveedit: (content: string, keywords: string[]) => Promise<void>;
		ontogglepin: () => void;
		ontogglelock: () => void;
		onpromote: (target: PromotionState) => void;
		ondelete: () => void;
		onopen: (conversationId: string, messageId: string) => void;
		onnudge: (dx: number, dy: number) => void;
	} = $props();

	let editing = $state(false);
	let draftContent = $state("");
	let draftKeywords = $state("");

	function beginEdit() {
		draftContent = node.content;
		draftKeywords = node.keywords.join(", ");
		editing = true;
	}

	async function save() {
		const text = draftContent.trim();
		if (!text) return;
		const kws = draftKeywords
			.split(",")
			.map((s) => s.trim())
			.filter(Boolean);
		await onsaveedit(text, kws);
		editing = false;
	}

	const typeLabel = $derived.by(() => {
		const map: Record<MemoryType, string> = {
			fact: $_("extraTools.mgTypeFact"),
			event: $_("extraTools.mgTypeEvent"),
			relationship: $_("extraTools.mgTypeRelationship"),
			preference: $_("extraTools.mgTypePreference"),
			promise: $_("extraTools.mgTypePromise"),
			summary: $_("extraTools.mgTypeSummary"),
		};
		return map[node.type];
	});

	const firstMsgSource = $derived(
		node.sourceRefs.find((sr) => sr.kind === "message") as
			| { kind: "message"; conversationId: string; id: string; seq: number; contentHash: string }
			| undefined,
	);

	function handleKeydown(e: KeyboardEvent) {
		if (editing) return;
		if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLButtonElement) return;
		const step = e.shiftKey ? 48 : 16;
		if (e.key === "ArrowLeft") {
			e.preventDefault();
			onnudge(-step, 0);
		} else if (e.key === "ArrowRight") {
			e.preventDefault();
			onnudge(step, 0);
		} else if (e.key === "ArrowUp") {
			e.preventDefault();
			onnudge(0, -step);
		} else if (e.key === "ArrowDown") {
			e.preventDefault();
			onnudge(0, step);
		} else if (e.key === "Enter") {
			e.preventDefault();
			beginEdit();
		} else if (e.key.toLowerCase() === "p") {
			e.preventDefault();
			ontogglepin();
		} else if (e.key.toLowerCase() === "l") {
			e.preventDefault();
			ontogglelock();
		} else if (e.key === "Delete") {
			e.preventDefault();
			ondelete();
		}
	}
</script>

<div
	class="mg-card"
	class:selected
	class:pinned={node.pinned}
	class:shared={node.promotion === "shared"}
	class:candidate={node.promotion === "candidate"}
	class:demoted={node.promotion === "demoted"}
	class:connecting={connectingFrom}
	class:connect-target={connectTargetHighlight}
	style:left="{x}px"
	style:top="{y}px"
	style:width="{CARD_WIDTH}px"
	style:min-height="{CARD_HEIGHT}px"
	role="region"
	aria-label={node.content.slice(0, 60)}
	tabindex="0"
	onfocus={onselect}
	onkeydown={handleKeydown}
	onclick={(e) => {
		e.stopPropagation();
		if (connectTargetHighlight) {
			oncompleteconnect();
		} else {
			onselect();
		}
	}}
>
	<div
		class="card-head"
		onpointerdown={(e) => {
			if (editing) return;
			if ((e.target as HTMLElement).closest("button")) return;
			e.stopPropagation();
			onselect();
			ondragstart(e);
		}}
	>
		<div class="badges">
			<Badge>{node.frame === "real" ? $_("extraTools.mgFrameReal") : $_("extraTools.mgFrameStory")}</Badge>
			<Badge>{typeLabel}</Badge>
			{#if node.sourceStale}<Badge tone="warning">{$_("extraTools.mgStaleBadge")}</Badge>{/if}
		</div>
		<div class="tools">
			<IconButton
				size="sm"
				label={$_("extraTools.mgCanvasConnectAria")}
				onclick={(e) => {
					e.stopPropagation();
					if (connectTargetHighlight) oncompleteconnect();
					else onstartconnect();
				}}
			>
				<Link2 />
			</IconButton>
			<IconButton size="sm" label={node.pinned ? $_("extraTools.mgUnpinAria") : $_("extraTools.mgPinAria")} onclick={() => ontogglepin()}>
				<Pin />
			</IconButton>
			<IconButton size="sm" label={node.locked ? $_("extraTools.mgUnlockAria") : $_("extraTools.mgLockAria")} onclick={() => ontogglelock()}>
				{#if node.locked}<Lock />{:else}<LockOpen />{/if}
			</IconButton>
			<IconButton size="sm" label={$_("common.edit")} onclick={() => beginEdit()}>
				<Pencil />
			</IconButton>
			<IconButton size="sm" variant="danger" label={$_("common.delete")} onclick={() => ondelete()}>
				<Trash2 />
			</IconButton>
		</div>
	</div>

	{#if editing}
		<div class="edit-box" onpointerdown={(e) => e.stopPropagation()}>
			<Textarea bind:value={draftContent} rows={3} aria-label={$_("extraTools.mgContentAria")} />
			<Input bind:value={draftKeywords} placeholder={$_("extraTools.mgKeywordsPlaceholder")} aria-label={$_("extraTools.mgKeywordsAria")} />
			<div class="edit-acts">
				<Button size="sm" variant="primary" onclick={save}><Check />{$_("common.save")}</Button>
				<Button size="sm" onclick={() => (editing = false)}><X />{$_("common.cancel")}</Button>
			</div>
		</div>
	{:else}
		<p class="content">{node.content}</p>
		{#if node.keywords.length > 0}
			<div class="kws">
				{#each node.keywords.slice(0, 4) as kw (kw)}
					<span class="kw">#{kw}</span>
				{/each}
			</div>
		{/if}
		<div class="card-foot">
			{#if firstMsgSource}
				<button
					type="button"
					class="src-jump"
					onclick={(e) => {
						e.stopPropagation();
						onopen(firstMsgSource.conversationId, firstMsgSource.id);
					}}
				>
					#{firstMsgSource.seq} <ArrowUpRight size={11} />
				</button>
			{:else}
				<span class="meta-dim">rev {node.rev}</span>
			{/if}
			<div class="promo-quick">
				{#if node.promotion !== "shared"}
					<button type="button" class="mini-pill" onclick={() => onpromote("shared")}>{$_("extraTools.mgPromoteShared")}</button>
				{:else}
					<button type="button" class="mini-pill" onclick={() => onpromote("local")}>{$_("extraTools.mgPromoLocal")}</button>
				{/if}
			</div>
		</div>
	{/if}
</div>

<style>
	.mg-card {
		position: absolute;
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 10px 11px;
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		background: var(--surface);
		color: var(--text);
		box-shadow: var(--shadow-sm);
		user-select: text;
		transition: border-color 120ms ease, box-shadow 120ms ease;
	}
	.mg-card:focus-visible,
	.mg-card.selected {
		outline: none;
		border-color: var(--accent);
		box-shadow: 0 0 0 2px color-mix(in oklab, var(--accent) 30%, transparent), var(--shadow-md);
	}
	.mg-card.pinned {
		border-top: 3px solid var(--accent);
	}
	.mg-card.shared {
		background: color-mix(in oklab, var(--accent) 6%, var(--surface));
	}
	.mg-card.candidate {
		border-style: dashed;
		border-color: var(--warning, #c98a1b);
	}
	.mg-card.demoted {
		opacity: 0.72;
	}
	.mg-card.connecting {
		border-color: var(--accent);
		box-shadow: 0 0 0 3px color-mix(in oklab, var(--accent) 45%, transparent);
	}
	.mg-card.connect-target {
		cursor: crosshair;
		border-color: var(--success, #22c55e);
	}
	.card-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 4px;
		cursor: grab;
		user-select: none;
	}
	.card-head:active {
		cursor: grabbing;
	}
	.badges {
		display: flex;
		flex-wrap: wrap;
		gap: 3px;
		min-width: 0;
	}
	.tools {
		display: flex;
		align-items: center;
		gap: 1px;
		flex-shrink: 0;
	}
	.content {
		margin: 0;
		font-size: var(--text-xs);
		line-height: 1.45;
		color: var(--text);
		word-break: break-word;
	}
	.kws {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
	}
	.kw {
		font-size: 10px;
		padding: 1px 5px;
		border-radius: 999px;
		background: var(--bg-sunken);
		color: var(--text-muted);
	}
	.card-foot {
		margin-top: auto;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 6px;
		padding-top: 4px;
		border-top: 1px solid var(--border);
		font-size: 11px;
	}
	.src-jump {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		padding: 1px 6px;
		border-radius: var(--radius-sm);
		border: 1px solid var(--border);
		background: var(--bg-sunken);
		color: var(--accent-text);
		font-size: 11px;
		cursor: pointer;
	}
	.meta-dim {
		color: var(--text-faint);
		font-size: 10px;
	}
	.mini-pill {
		padding: 2px 7px;
		border-radius: 999px;
		border: 1px solid var(--border);
		background: transparent;
		color: var(--text-muted);
		font-size: 10px;
		cursor: pointer;
	}
	.mini-pill:hover {
		border-color: var(--accent);
		color: var(--accent-text);
	}
	.edit-box {
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.edit-acts {
		display: flex;
		gap: 6px;
		justify-content: flex-end;
	}
</style>
