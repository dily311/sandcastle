<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Bookmark, Pencil, X } from "@lucide/svelte";
	import { Button, IconButton, Input, Spinner } from "$shared/ui";
	import type { SceneBookmark, SceneEvent } from "./types";

	interface Props {
		bookmarks: SceneBookmark[];
		events: SceneEvent[];
		loading?: boolean;
		onjump: (seq: number) => void;
		oneditnote: (seq: number, note: string | null) => Promise<void> | void;
		onremove: (seq: number) => Promise<void> | void;
	}

	let {
		bookmarks,
		events,
		loading = false,
		onjump,
		oneditnote,
		onremove,
	}: Props = $props();

	let editingSeq = $state<number | null>(null);
	let noteDraft = $state("");
	let saving = $state(false);

	const eventBySeq = $derived(new Map(events.map((e) => [e.seq, e])));

	function previewOf(event: SceneEvent | undefined): string {
		if (!event) return $_("scene.bookmarks.deletedMsg");
		if (event.kind === "image") return $_("scene.illust.summary");
		const trimmed = event.body.replace(/\s+/g, " ").trim();
		return trimmed ? trimmed.slice(0, 140) : $_("scene.bookmarks.emptyMsg");
	}

	function startEdit(bookmark: SceneBookmark) {
		editingSeq = bookmark.seq;
		noteDraft = bookmark.note ?? "";
	}

	function cancelEdit() {
		editingSeq = null;
		noteDraft = "";
	}

	async function saveEdit(seq: number) {
		if (saving) return;
		saving = true;
		try {
			const trimmed = noteDraft.trim();
			await oneditnote(seq, trimmed || null);
			editingSeq = null;
			noteDraft = "";
		} finally {
			saving = false;
		}
	}
</script>

<div class="marks-wrap">
	{#if loading}
		<div class="loading"><Spinner /></div>
	{:else}
		<ol class="marks">
			{#each bookmarks as b (`${b.story}:${b.seq}`)}
				{@const event = eventBySeq.get(b.seq)}
				{@const snippet = previewOf(event)}
				{@const hasNote = Boolean(b.note?.trim())}
				<li class:editing={editingSeq === b.seq}>
					{#if editingSeq === b.seq}
						<form
							class="note-form"
							onsubmit={(e) => {
								e.preventDefault();
								void saveEdit(b.seq);
							}}
						>
							<span class="mmeta">#{b.seq}{event ? ` · ${snippet}` : ""}</span>
							<Input
								bind:value={noteDraft}
								placeholder={$_("scene.bookmarks.notePlaceholder")}
								aria-label={$_("scene.bookmarks.noteInputAria")}
								onkeydown={(e) => {
									if (e.key === "Escape") {
										e.preventDefault();
										cancelEdit();
									}
								}}
							/>
							<div class="note-actions">
								<Button size="sm" variant="ghost" type="button" onclick={cancelEdit}>
									{$_("common.cancel")}
								</Button>
								<Button size="sm" variant="primary" type="submit" loading={saving}>
									{$_("common.save")}
								</Button>
							</div>
						</form>
					{:else}
						<button
							type="button"
							class="mark"
							onclick={() => onjump(b.seq)}
							title={$_("scene.bookmarks.jumpTitle")}
							disabled={!event}
						>
							<span class="mtext">{hasNote ? b.note : snippet}</span>
							<span class="mmeta">
								#{b.seq}{hasNote && event ? ` · ${snippet}` : !event ? ` · ${$_("scene.bookmarks.deletedMsg")}` : ""}
							</span>
						</button>
						<div class="mark-tools">
							<IconButton
								label={$_("scene.bookmarks.editNoteAria")}
								size="sm"
								onclick={() => startEdit(b)}
							>
								<Pencil />
							</IconButton>
							<IconButton
								label={$_("scene.bookmarks.removeAria")}
								size="sm"
								onclick={() => void onremove(b.seq)}
							>
								<X />
							</IconButton>
						</div>
					{/if}
				</li>
			{:else}
				<li class="none">
					<Bookmark />
					<p>{$_("scene.bookmarks.emptyHint")}</p>
				</li>
			{/each}
		</ol>
	{/if}
</div>

<style>
	.marks-wrap {
		flex: 1;
		min-height: 0;
		overflow: auto;
	}
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-6) 0;
	}
	.marks {
		list-style: none;
		margin: 0;
		padding: var(--space-2);
	}
	.marks li:not(.none) {
		display: flex;
		align-items: flex-start;
		gap: 2px;
		border-radius: var(--radius-md);
	}
	.marks li:not(.none):not(.editing):hover {
		background: var(--surface-hover);
	}
	.mark {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: var(--space-2);
		border: none;
		background: transparent;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.mark:disabled {
		cursor: default;
		opacity: 0.55;
	}
	.mtext {
		font-size: var(--text-sm);
		line-height: 1.5;
		border-left: 2px solid var(--accent);
		padding-left: var(--space-2);
		display: -webkit-box;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		-webkit-box-orient: vertical;
		overflow: hidden;
		overflow-wrap: anywhere;
	}
	.mmeta {
		font-size: var(--text-xs);
		color: var(--text-faint);
		padding-left: calc(var(--space-2) + 2px);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.mark-tools {
		display: inline-flex;
		align-items: center;
		flex: none;
		padding-top: var(--space-1);
	}
	.note-form {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2);
	}
	.note-form .mmeta {
		padding-left: 0;
	}
	.note-actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
	.none {
		padding: var(--space-4);
		text-align: center;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	.none :global(svg) {
		width: 22px;
		height: 22px;
	}
	.none p {
		margin: var(--space-2) 0 0;
	}
</style>
