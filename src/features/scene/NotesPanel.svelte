<script lang="ts">
	import { untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { HelpTip, Input, Textarea } from "$shared/ui";

	interface Props {
		memo: string;
		authorNote: string;
		authorNoteDepth: number;
		bare?: boolean;
		onsaveMemo: (value: string) => void;
		onsaveAuthorNote: (text: string, depth: number) => void;
	}

	let {
		memo,
		authorNote,
		authorNoteDepth,
		bare = false,
		onsaveMemo,
		onsaveAuthorNote,
	}: Props = $props();

	let memoDraft = $state(untrack(() => memo));
	let noteDraft = $state(untrack(() => authorNote));
	let depthDraft = $state(untrack(() => authorNoteDepth));

	function saveMemo() {
		if (memoDraft === (memo ?? "")) return;
		onsaveMemo(memoDraft);
	}

	function saveNote() {
		const depth = Math.max(0, Math.min(50, Math.round(Number(depthDraft) || 0)));
		depthDraft = depth;
		if (noteDraft === (authorNote ?? "") && depth === (Number.isFinite(authorNoteDepth) ? authorNoteDepth : 4)) {
			return;
		}
		onsaveAuthorNote(noteDraft, depth);
	}
</script>

{#snippet fields()}
	<section>
		<h4>{$_("notesPanel.memoHeading")}</h4>
		<Textarea
			bind:value={memoDraft}
			autosize
			rows={4}
			maxRows={14}
			placeholder={$_("notesPanel.memoPlaceholder")}
			aria-label={$_("notesPanel.memoAria")}
			onblur={saveMemo}
		/>
	</section>
	<section>
		<h4>{$_("notesPanel.anHeading")}</h4>
		<Textarea
			bind:value={noteDraft}
			autosize
			rows={4}
			maxRows={14}
			placeholder={$_("notesPanel.anPlaceholder")}
			aria-label={$_("notesPanel.anHeading")}
			onblur={saveNote}
		/>
		<label class="depth">
			<span class="depth-lbl">{$_("notesPanel.depthLabel")}<HelpTip text={$_("notesPanel.depthHint")} /></span>
			<Input
				type="number"
				min="0"
				max="50"
				bind:value={depthDraft}
				aria-label={$_("notesPanel.depthAria")}
				onblur={saveNote}
			/>
		</label>
	</section>
{/snippet}

{#if bare}
	{@render fields()}
{:else}
	<div class="panel-body">{@render fields()}</div>
{/if}

<style>
	.depth {
		display: grid;
		grid-template-columns: auto 96px;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.depth-lbl {
		display: inline-flex;
		align-items: center;
		gap: 4px;
	}
</style>
