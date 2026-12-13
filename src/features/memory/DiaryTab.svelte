<script lang="ts">
	import { untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { Pencil, Pin, PinOff, Plus, Sparkles } from "@lucide/svelte";
	import type { ActorRef } from "$/features/scene/types";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Avatar, Badge, Button, IconButton, Input, Segmented, Spinner, Textarea } from "$shared/ui";
	import type { MemoryStore } from "./memoryStore.svelte";
	import { parseDiaryQuotes } from "./quoteParser";
	import type { MemoryDiary } from "./types";

	interface Props {
		storyId: string;
		personaId: string | null;
		people: ActorRef[];
		today: string;
		store: MemoryStore;
		onjump: (seq: number) => void;
	}

	let { storyId, personaId, people, today, store, onjump }: Props = $props();

	let selectedPersonId = $state("");
	let editingKey = $state<string | null>(null);
	let editDraft = $state("");
	let savingEdit = $state(false);
	let noteDraft = $state("");
	let addingNote = $state(false);

	$effect(() => {
		const ids = people.map((p) => p.id);
		if (!ids.length) {
			selectedPersonId = "";
		} else if (!ids.includes(selectedPersonId)) {
			selectedPersonId = ids[0];
		}
	});

	const loadKey = $derived(storyId && selectedPersonId ? `${storyId}\0${selectedPersonId}` : "");

	$effect(() => {
		const key = loadKey;
		editingKey = null;
		if (!key) return;
		const [sid, pid] = key.split("\0");
		untrack(() => {
			void store.loadDiaries(sid, pid);
		});
	});

	const selectedPerson = $derived(people.find((p) => p.id === selectedPersonId) ?? null);
	const personOptions = $derived(people.map((p) => ({ value: p.id, label: p.name })));
	const writing = $derived(selectedPersonId ? store.isWritingDiary(storyId, selectedPersonId) : false);

	function diaryKey(d: MemoryDiary): string {
		return `${d.story}:${d.person}:${d.day}`;
	}

	async function handleWriteToday() {
		if (!selectedPersonId || writing) return;
		const personName = selectedPerson?.name ?? selectedPersonId;
		try {
			const written = await store.writeDiaryNow(storyId, selectedPersonId, today);
			if (written) {
				toasts.show({
					tone: "success",
					message: $_("memory.diary.writtenToast", { values: { name: personName } }),
				});
			}
		} catch {
			// toast handled by IPC client
		}
	}

	function startEdit(d: MemoryDiary) {
		editingKey = diaryKey(d);
		editDraft = d.text;
	}

	function cancelEdit() {
		editingKey = null;
		editDraft = "";
	}

	async function saveEdit(d: MemoryDiary) {
		if (savingEdit) return;
		const trimmed = editDraft.trim();
		if (!trimmed) return;
		savingEdit = true;
		try {
			await store.editDiary(d.story, d.person, d.day, trimmed);
			editingKey = null;
			editDraft = "";
			toasts.show({ tone: "success", message: $_("memory.diary.savedToast") });
		} catch (err) {
			toasts.error(err instanceof Error ? err.message : $_("common.unknownError"));
		} finally {
			savingEdit = false;
		}
	}

	async function togglePin(d: MemoryDiary) {
		const nextPinned = !d.pinned;
		try {
			await store.pinDiary(d.story, d.person, d.day, nextPinned);
			toasts.show({
				tone: "info",
				message: nextPinned ? $_("memory.diary.pinnedToast") : $_("memory.diary.unpinnedToast"),
			});
		} catch (err) {
			toasts.error(err instanceof Error ? err.message : $_("common.unknownError"));
		}
	}

	async function submitNote() {
		if (!personaId || !selectedPersonId || addingNote) return;
		const trimmed = noteDraft.trim();
		if (!trimmed) return;
		addingNote = true;
		try {
			await store.addMemoryNote(storyId, personaId, [selectedPersonId], trimmed);
			noteDraft = "";
			toasts.show({ tone: "success", message: $_("memory.diary.noteAddedToast") });
		} catch (err) {
			toasts.error(err instanceof Error ? err.message : $_("common.unknownError"));
		} finally {
			addingNote = false;
		}
	}
</script>

<div class="panel-body">
	{#if people.length === 0}
		<p class="panel-none">{$_("memory.diary.noPeople")}</p>
	{:else}
		<section class="person-head">
			{#if people.length > 1}
				<Segmented
					bind:value={selectedPersonId}
					options={personOptions}
					label={$_("memory.diary.personAria")}
				/>
			{:else if selectedPerson}
				<div class="single-person">
					<Avatar name={selectedPerson.name} size={24} />
					<strong class="person-name">{selectedPerson.name}</strong>
				</div>
			{/if}

			<div class="write-bar">
				<div class="write-row">
					<Button
						size="sm"
						variant="secondary"
						block
						loading={writing}
						disabled={writing || !selectedPersonId}
						aria-label={$_("memory.diary.writeTodayAria", {
							values: { name: selectedPerson?.name ?? "" },
						})}
						onclick={() => void handleWriteToday()}
					>
						{#snippet icon()}<Sparkles />{/snippet}
						{$_("memory.diary.writeToday")}
					</Button>
					<Badge tone="neutral">{$_("memory.diary.paidBadge")}</Badge>
				</div>
				<p class="paid-hint">{$_("memory.diary.paidHint")}</p>
			</div>
		</section>

		<section class="diary-section">
			{#if store.diariesLoading}
				<div class="loading"><Spinner /></div>
			{:else if store.diaries.length === 0}
				<p class="panel-none">{$_("memory.diary.empty")}</p>
			{:else}
				<ul class="diary-list">
					{#each store.diaries as d (diaryKey(d))}
						{@const key = diaryKey(d)}
						{@const isEditing = editingKey === key}
						<li class="diary-card" class:pinned={d.pinned}>
							<div class="card-head">
								<div class="badges">
									<strong class="day">{d.day}</strong>
									<Badge tone="neutral">{$_("memory.diary.langBadge")}</Badge>
									{#if d.pinned}
										<Badge tone="accent">{$_("memory.diary.pinnedBadge")}</Badge>
									{/if}
									{#if d.edited}
										<Badge>{$_("memory.diary.editedBadge")}</Badge>
									{/if}
								</div>
								<div class="acts">
									<IconButton
										size="sm"
										label={d.pinned ? $_("memory.diary.unpinAria") : $_("memory.diary.pinAria")}
										active={Boolean(d.pinned)}
										onclick={() => void togglePin(d)}
									>
										{#if d.pinned}<PinOff />{:else}<Pin />{/if}
									</IconButton>
									<IconButton
										size="sm"
										label={$_("memory.diary.editAria")}
										onclick={() => startEdit(d)}
									>
										<Pencil />
									</IconButton>
								</div>
							</div>

							{#if isEditing}
								<form
									class="edit-form"
									onsubmit={(e) => {
										e.preventDefault();
										void saveEdit(d);
									}}
								>
									<Textarea
										bind:value={editDraft}
										autosize
										rows={3}
										maxRows={12}
										aria-label={$_("memory.diary.editInputAria", { values: { day: d.day } })}
										onkeydown={(e) => {
											if (e.key === "Escape") {
												e.preventDefault();
												cancelEdit();
											}
										}}
									/>
									<div class="edit-acts">
										<Button size="sm" variant="ghost" type="button" onclick={cancelEdit}>
											{$_("common.cancel")}
										</Button>
										<Button
											size="sm"
											variant="primary"
											type="submit"
											loading={savingEdit}
											disabled={!editDraft.trim()}
										>
											{$_("common.save")}
										</Button>
									</div>
								</form>
							{:else}
								<p class="diary-text" lang="en">
									{#each parseDiaryQuotes(d.text) as seg, idx (idx)}
										{#if seg.kind === "text"}
											{seg.text}
										{:else}
											<button
												type="button"
												class="quote-link"
												title={$_("memory.diary.jumpQuoteTitle", { values: { seq: seg.seq } })}
												aria-label={$_("memory.diary.jumpQuoteAria", { values: { seq: seg.seq } })}
												onclick={() => onjump(seg.seq)}
											>
												{#if seg.quote}<span class="quote-body">"{seg.quote}"</span>{/if}<span class="quote-seq">#{seg.seq}</span>
											</button>
										{/if}
									{/each}
								</p>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		{#if personaId}
			<section class="note-section">
				<h4>{$_("memory.diary.addNoteHeading")}</h4>
				<form
					class="note-form"
					onsubmit={(e) => {
						e.preventDefault();
						void submitNote();
					}}
				>
					<Input
						bind:value={noteDraft}
						placeholder={$_("memory.diary.addNotePlaceholder")}
						aria-label={$_("memory.diary.addNoteAria")}
						disabled={addingNote}
					/>
					<Button
						size="sm"
						variant="secondary"
						type="submit"
						loading={addingNote}
						disabled={!noteDraft.trim() || addingNote}
					>
						{#snippet icon()}<Plus />{/snippet}
						{$_("memory.diary.addNoteBtn")}
					</Button>
				</form>
			</section>
		{/if}
	{/if}
</div>

<style>
	.single-person {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.person-name {
		font-size: var(--text-sm);
		color: var(--text);
	}
	.write-bar {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.write-row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.write-row :global(.btn) {
		flex: 1;
	}
	.paid-hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-6) 0;
	}
	.diary-list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.diary-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		border-left: 3px solid var(--border-strong);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
	}
	.diary-card.pinned {
		border-left-color: var(--accent);
		background: var(--accent-soft);
	}
	.card-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-1);
	}
	.badges {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-1);
		min-width: 0;
	}
	.day {
		font-size: var(--text-xs);
		font-variant-numeric: tabular-nums;
		color: var(--text);
	}
	.acts {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		flex: none;
	}
	.diary-text {
		margin: 0;
		font-size: var(--text-sm);
		line-height: var(--leading);
		color: var(--text);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.quote-link {
		display: inline;
		padding: 1px 4px;
		margin: 0 1px;
		border: none;
		border-radius: var(--radius-xs);
		background: var(--accent-soft);
		color: var(--accent-text);
		font: inherit;
		font-size: inherit;
		line-height: inherit;
		text-align: left;
		cursor: pointer;
	}
	.quote-link:hover {
		background: var(--accent-soft-hover);
	}
	.quote-body {
		margin-right: 4px;
	}
	.quote-seq {
		font-size: var(--text-xs);
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	.edit-form {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.edit-acts {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
	.note-section {
		padding-top: var(--space-3);
		border-top: 1px solid var(--border);
	}
	.note-form {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.note-form :global(.input) {
		flex: 1;
		min-width: 0;
	}
</style>
