<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Button, Dialog, Field, Input, Select, Spinner } from "$shared/ui";
	import type { ActorRef, CreateStoryInput } from "./types";

	interface Props {
		open: boolean;
		loading?: boolean;
		character: { id: string; name: string } | null;
		castIds?: string[];
		personas: ActorRef[];
		defaultPersonaId?: string | null;
		defaultPresetId?: string | null;
		defaultProfileId?: string | null;
		defaultTitle?: string;
		onclose: () => void;
		onsubmit: (input: CreateStoryInput) => Promise<void>;
		onOpenSettings?: () => void;
	}

	let {
		open,
		loading = false,
		character,
		castIds = [],
		personas,
		defaultPersonaId = null,
		defaultPresetId = null,
		defaultProfileId = null,
		defaultTitle = "",
		onclose,
		onsubmit,
		onOpenSettings,
	}: Props = $props();

	let title = $state("");
	let personaId = $state("");
	let submitting = $state(false);
	let wasOpen = false;

	function resolveDefaultPersona(): string {
		if (defaultPersonaId && personas.some((p) => p.id === defaultPersonaId)) return defaultPersonaId;
		return personas[0]?.id ?? "";
	}

	$effect(() => {
		if (open && !wasOpen) {
			title = defaultTitle || (character?.name ? $_("charMisc.newConvTitle", { values: { name: character.name, n: 1 } }) : "");
			personaId = resolveDefaultPersona();
			submitting = false;
		}
		wasOpen = open;
	});

	$effect(() => {
		if (!open) return;
		if (!personaId && personas.length > 0) {
			personaId = resolveDefaultPersona();
		}
		if (!title && defaultTitle) {
			title = defaultTitle;
		}
	});

	const personaOptions = $derived(personas.map((p) => ({ value: p.id, label: p.name })));
	const canSubmit = $derived(Boolean(personaId) && !loading && !submitting);

	async function handleSubmit() {
		if (!canSubmit) return;
		submitting = true;
		try {
			const people = character
				? [character.id, ...castIds.filter((id) => id !== character.id)]
				: [...castIds];
			const resolvedTitle =
				title.trim() ||
				defaultTitle ||
				(character?.name ? $_("charMisc.newConvTitle", { values: { name: character.name, n: 1 } }) : $_("scene.untitledStory"));
			await onsubmit({
				title: resolvedTitle,
				persona: personaId,
				people,
				preset: defaultPresetId ?? null,
				profile: defaultProfileId ?? null,
			});
		} finally {
			submitting = false;
		}
	}

	function goToSettings() {
		onclose();
		onOpenSettings?.();
	}
</script>

<Dialog
	{open}
	title={character ? `${character.name} · ${$_("scene.newStory.title")}` : $_("scene.newStory.title")}
	description={$_("scene.newStory.personaOnlyDesc")}
	size="sm"
	{onclose}
>
	{#if loading}
		<div class="loading"><Spinner /></div>
	{:else}
		<div class="fields">
			<Field label={$_("scene.newStory.personaLabel")} for="new-story-persona" required>
				{#if personaOptions.length > 0}
					<Select id="new-story-persona" bind:value={personaId} options={personaOptions} />
				{:else}
					<div class="empty-hint">
						<p>{$_("scene.newStory.personaEmpty")}</p>
						{#if onOpenSettings}
							<Button size="sm" variant="soft" onclick={goToSettings}>
								{$_("scene.newStory.openSettings")}
							</Button>
						{/if}
					</div>
				{/if}
			</Field>

			<Field label={$_("scene.newStory.titleLabel")} for="new-story-title">
				<Input
					id="new-story-title"
					bind:value={title}
					placeholder={$_("scene.newStory.titlePlaceholder")}
					onkeydown={(e) => {
						if (e.key === "Enter" && !e.isComposing) {
							e.preventDefault();
							void handleSubmit();
						}
					}}
				/>
			</Field>
		</div>
	{/if}

	{#snippet footer()}
		<Button variant="ghost" onclick={onclose}>{$_("common.cancel")}</Button>
		<Button variant="primary" disabled={!canSubmit} loading={submitting} onclick={() => void handleSubmit()}>
			{$_("scene.newStory.create")}
		</Button>
	{/snippet}
</Dialog>

<style>
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-8) 0;
	}
	.fields {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.empty-hint {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: var(--surface-2);
	}
	.empty-hint p {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
