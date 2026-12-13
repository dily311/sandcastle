<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Button, ChipPicker, Dialog, Field, Input, Select, Spinner } from "$shared/ui";
	import type { CreateStoryInput, StoryOptions } from "./types";

	interface Props {
		open: boolean;
		loading?: boolean;
		options: StoryOptions;
		onclose: () => void;
		onsubmit: (input: CreateStoryInput) => Promise<void>;
		onOpenSettings?: () => void;
	}

	let { open, loading = false, options, onclose, onsubmit, onOpenSettings }: Props = $props();

	let title = $state("");
	let personaId = $state("");
	let selectedCast = $state<string[]>([]);
	let presetId = $state("");
	let profileId = $state("");
	let submitting = $state(false);
	let wasOpen = false;

	$effect(() => {
		if (open && !wasOpen) {
			title = "";
			personaId = options.personas[0]?.id ?? "";
			selectedCast = [];
			presetId = "";
			profileId = "";
			submitting = false;
		}
		wasOpen = open;
	});

	$effect(() => {
		if (!open) return;
		if (!personaId && options.personas.length > 0) {
			personaId = options.personas[0].id;
		}
	});

	const personaOptions = $derived(options.personas.map((p) => ({ value: p.id, label: p.name })));
	const castOptions = $derived(options.cast.map((p) => ({ id: p.id, label: p.name })));
	const presetOptions = $derived([
		{ value: "", label: $_("scene.newStory.noneOption") },
		...options.presets.map((p) => ({ value: p.id, label: p.name })),
	]);
	const profileOptions = $derived([
		{ value: "", label: $_("scene.newStory.defaultProfileOption") },
		...options.profiles.map((p) => ({ value: p.id, label: `${p.name} (${p.model})` })),
	]);

	const canSubmit = $derived(Boolean(title.trim() && personaId) && !loading && !submitting);

	async function handleSubmit() {
		if (!canSubmit) return;
		submitting = true;
		try {
			await onsubmit({
				title: title.trim(),
				persona: personaId,
				people: [...selectedCast],
				preset: presetId || null,
				profile: profileId || null,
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
	title={$_("scene.newStory.title")}
	description={$_("scene.newStory.desc")}
	size="md"
	{onclose}
>
	{#if loading}
		<div class="loading"><Spinner /></div>
	{:else}
		<div class="fields">
			<Field label={$_("scene.newStory.titleLabel")} for="new-story-title" required>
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

			<Field label={$_("scene.newStory.castLabel")}>
				{#if castOptions.length > 0}
					<ChipPicker
						label={$_("scene.newStory.castLabel")}
						options={castOptions}
						value={selectedCast}
						onchange={(ids) => (selectedCast = ids)}
						empty={$_("scene.newStory.castEmpty")}
					/>
				{:else}
					<div class="empty-hint">
						<p>{$_("scene.newStory.castNoneHint")}</p>
						{#if onOpenSettings}
							<Button size="sm" variant="soft" onclick={goToSettings}>
								{$_("scene.newStory.openSettings")}
							</Button>
						{/if}
					</div>
				{/if}
			</Field>

			<Field label={$_("scene.newStory.presetLabel")} for="new-story-preset">
				<Select id="new-story-preset" bind:value={presetId} options={presetOptions} />
				{#if options.presets.length === 0}
					<p class="hint-note">{$_("scene.newStory.presetNoneHint")}</p>
				{/if}
			</Field>

			<Field label={$_("scene.newStory.profileLabel")} for="new-story-profile">
				{#if options.profiles.length > 0}
					<Select id="new-story-profile" bind:value={profileId} options={profileOptions} />
				{:else}
					<div class="empty-hint">
						<p>{$_("scene.newStory.profileNoneHint")}</p>
						{#if onOpenSettings}
							<Button size="sm" variant="soft" onclick={goToSettings}>
								{$_("scene.newStory.openSettings")}
							</Button>
						{/if}
					</div>
				{/if}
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
	.hint-note {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
</style>
