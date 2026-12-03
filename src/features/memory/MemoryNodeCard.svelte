<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ArrowUpRight, Check, Link2, Lock, LockOpen, Pencil, Pin, Trash2, X } from "@lucide/svelte";
	import type { MemoryNode, MemorySubjectType, MemoryType, PromotionState } from "$ipc/bindings";
	import { Badge, Button, IconButton, Input, Select, Textarea } from "$shared/ui";
	import { CARD_HEIGHT, CARD_WIDTH } from "./canvasLayout";

	let {
		node,
		conversationId,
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
		conversationId?: string;
		x: number;
		y: number;
		selected?: boolean;
		connectingFrom?: boolean;
		connectTargetHighlight?: boolean;
		onselect: () => void;
		ondragstart: (e: PointerEvent) => void;
		onstartconnect: () => void;
		oncompleteconnect: () => void;
		onsaveedit: (content: string, keywords: string[], subjectType: MemorySubjectType) => Promise<void>;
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
	let draftSubjectType = $state<MemorySubjectType>("unknown");

	function beginEdit() {
		draftContent = node.content;
		draftKeywords = node.keywords.join(", ");
		draftSubjectType = node.subjectType;
		editing = true;
	}

	async function save() {
		const text = draftContent.trim();
		if (!text) return;
		const kws = draftKeywords
			.split(",")
			.map((s) => s.trim())
			.filter(Boolean);
		await onsaveedit(text, kws, draftSubjectType);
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

	const subjectLabel = $derived.by(() => {
		const map: Record<MemorySubjectType, string> = {
			person: $_("extraTools.mgSubjectPerson"),
			event: $_("extraTools.mgSubjectEvent"),
			item: $_("extraTools.mgSubjectItem"),
			place: $_("extraTools.mgSubjectPlace"),
			group: $_("extraTools.mgSubjectGroup"),
			concept: $_("extraTools.mgSubjectConcept"),
			unknown: $_("extraTools.mgSubjectUnknown"),
		};
		return map[node.subjectType];
	});

	const subjectOptions = $derived([
		{ value: "person", label: $_("extraTools.mgSubjectPerson") },
		{ value: "event", label: $_("extraTools.mgSubjectEvent") },
		{ value: "item", label: $_("extraTools.mgSubjectItem") },
		{ value: "place", label: $_("extraTools.mgSubjectPlace") },
		{ value: "group", label: $_("extraTools.mgSubjectGroup") },
		{ value: "concept", label: $_("extraTools.mgSubjectConcept") },
		{ value: "unknown", label: $_("extraTools.mgSubjectUnknown") },
	]);

	const originBadge = $derived.by(() => {
		if (node.originScope === "phone.sns") return $_("extraTools.mgOriginSns");
		if (conversationId && node.conversationId && node.conversationId !== conversationId) {
			return $_("extraTools.mgOriginPartnerShared");
		}
		return null;
	});

	const validityLabel = $derived.by(() => {
		const from = node.validFromStory?.trim();
		const until = node.validUntilStory?.trim();
		if (from && until) return `${from} ~ ${until}`;
		if (until) return `~ ${until}`;
		if (from) return from;
		return null;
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

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<article
	class="mg-card"
	class:selected
	class:pinned={node.pinned}
	class:shared={node.promotion === "shared"}
	class:candidate={node.promotion === "candidate"}
	class:demoted={node.promotion === "demoted"}
	class:superseded={node.lifecycle === "superseded"}
	class:connecting={connectingFrom}
	class:connect-target={connectTargetHighlight}
	style:left="{x}px"
	style:top="{y}px"
	style:width="{CARD_WIDTH}px"
	style:min-height="{CARD_HEIGHT}px"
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
	<!-- svelte-ignore a11y_no_static_element_interactions -->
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
			<Badge>{subjectLabel}</Badge>
			{#if originBadge}<Badge tone="accent">{originBadge}</Badge>{/if}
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
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div class="edit-box" onpointerdown={(e) => e.stopPropagation()}>
			<Select
				value={draftSubjectType}
				options={subjectOptions}
				aria-label={$_("extraTools.mgFilterSubjectAria")}
				onchange={(e) => (draftSubjectType = e.currentTarget.value as MemorySubjectType)}
			/>
			<Textarea bind:value={draftContent} rows={3} aria-label={$_("extraTools.mgContentAria")} />
			<Input bind:value={draftKeywords} placeholder={$_("extraTools.mgKeywordsPlaceholder")} aria-label={$_("extraTools.mgKeywordsAria")} />
			<div class="edit-acts">
				<Button size="sm" variant="primary" onclick={save}><Check />{$_("common.save")}</Button>
				<Button size="sm" onclick={() => (editing = false)}><X />{$_("common.cancel")}</Button>
			</div>
		</div>
	{:else}
		<p class="content">{node.content}</p>
		{#if validityLabel}
			<span class="valid-pill">{$_("extraTools.mgValidSpan", { values: { span: validityLabel } })}</span>
		{/if}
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
				<span class="meta-dim">{$_("extraTools.mgRevLabel", { values: { rev: node.rev } })}</span>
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
</article>

<style>
	.mg-card {
		position: absolute;
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		background: var(--surface);
		color: var(--text);
		box-shadow: var(--shadow-sm);
		user-select: text;
		transition: border-color var(--duration-fast) var(--ease), box-shadow var(--duration-fast) var(--ease);
	}
	.mg-card:focus-visible,
	.mg-card.selected {
		outline: none;
		border-color: var(--focus-ring);
		box-shadow: 0 0 0 2px color-mix(in oklab, var(--accent) 30%, transparent), var(--shadow-md);
	}
	.mg-card.pinned {
		border-top: 3px solid var(--accent);
	}
	.mg-card.shared {
		background: var(--accent-soft);
	}
	.mg-card.candidate {
		border-style: dashed;
		border-color: var(--warning);
	}
	.mg-card.demoted,
	.mg-card.superseded {
		opacity: 0.72;
	}
	.mg-card.connecting {
		border-color: var(--accent);
		box-shadow: 0 0 0 3px color-mix(in oklab, var(--accent) 45%, transparent);
	}
	.mg-card.connect-target {
		cursor: crosshair;
		border-color: var(--success);
	}
	.card-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-1);
		cursor: grab;
		user-select: none;
	}
	.card-head:active {
		cursor: grabbing;
	}
	.badges {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
		min-width: 0;
	}
	.tools {
		display: flex;
		align-items: center;
		gap: 2px;
		flex-shrink: 0;
	}
	.content {
		margin: 0;
		font-size: var(--text-xs);
		line-height: var(--leading-tight);
		color: var(--text);
		word-break: break-word;
	}
	.valid-pill {
		align-self: flex-start;
		font-size: var(--text-xs);
		color: var(--text-muted);
		background: var(--bg-sunken);
		padding: 1px var(--space-2);
		border-radius: var(--radius-xs);
	}
	.kws {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.kw {
		font-size: var(--text-xs);
		padding: 1px var(--space-1);
		border-radius: var(--radius-full);
		background: var(--bg-sunken);
		color: var(--text-muted);
	}
	.card-foot {
		margin-top: auto;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding-top: var(--space-1);
		border-top: 1px solid var(--border);
		font-size: var(--text-xs);
	}
	.src-jump {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		padding: 1px var(--space-2);
		border-radius: var(--radius-sm);
		border: 1px solid var(--border);
		background: var(--bg-sunken);
		color: var(--accent-text);
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.meta-dim {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.mini-pill {
		padding: 2px var(--space-2);
		border-radius: var(--radius-full);
		border: 1px solid var(--border);
		background: transparent;
		color: var(--text-muted);
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.mini-pill:hover {
		border-color: var(--accent);
		color: var(--accent-text);
	}
	.edit-box {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.edit-acts {
		display: flex;
		gap: var(--space-2);
		justify-content: flex-end;
	}
</style>
