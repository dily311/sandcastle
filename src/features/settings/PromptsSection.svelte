<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { RotateCcw } from "@lucide/svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Badge, Button, EmptyState, Spinner, Textarea } from "$shared/ui";
	import Group from "./Group.svelte";
	import type { PromptEntry } from "./memorySettings";
	import Section from "./Section.svelte";
	import { settingsStore, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
	}

	let { store = settingsStore }: Props = $props();
	const settings = $derived(store.state);

	let loading = $state(true);
	let busyKey = $state<string | null>(null);
	let drafts = $state<Record<string, string>>({});

	const KEY_LABELS = $derived<Record<string, string>>({
		"channel.scene": $_("settings.prompts.keys.channelScene"),
		"channel.dm": $_("settings.prompts.keys.channelDm"),
		"channel.group": $_("settings.prompts.keys.channelGroup"),
		"channel.call": $_("settings.prompts.keys.channelCall"),
		"channel.feed": $_("settings.prompts.keys.channelFeed"),
		"plugin.phone.scene": $_("settings.prompts.keys.pluginPhoneScene"),
		"plugin.phone.tags": $_("settings.prompts.keys.pluginPhoneTags"),
		"plugin.memory.tags": $_("settings.prompts.keys.pluginMemoryTags"),
		"memory.relative_time": $_("settings.prompts.keys.memoryRelativeTime"),
		"memory.diary": $_("settings.prompts.keys.memoryDiary"),
		"memory.chapter": $_("settings.prompts.keys.memoryChapter"),
	});

	onMount(async () => {
		loading = true;
		try {
			await store.loadPrompts();
		} catch {
			// silent load failure handled gracefully
		} finally {
			loading = false;
		}
	});

	function labelFor(key: string): string {
		return KEY_LABELS[key] ?? key;
	}

	function draftOf(entry: PromptEntry): string {
		return keyInDrafts(entry.key) ? drafts[entry.key] : entry.value;
	}

	function keyInDrafts(key: string): boolean {
		return Object.prototype.hasOwnProperty.call(drafts, key);
	}

	function setDraft(key: string, text: string) {
		drafts = { ...drafts, [key]: text };
	}

	function clearDraft(key: string) {
		const next = { ...drafts };
		delete next[key];
		drafts = next;
	}

	function isDirty(entry: PromptEntry): boolean {
		return keyInDrafts(entry.key) && drafts[entry.key] !== entry.value;
	}

	async function handleSave(entry: PromptEntry) {
		if (busyKey) return;
		const text = draftOf(entry);
		if (text === entry.value) return;
		busyKey = entry.key;
		try {
			await store.setPromptOverride(entry.key, text);
			clearDraft(entry.key);
			toasts.success($_("settings.prompts.savedToast"));
		} catch {
			// error toast handled by IPC client
		} finally {
			busyKey = null;
		}
	}

	async function handleReset(key: string) {
		if (busyKey) return;
		busyKey = key;
		try {
			await store.resetPromptOverride(key);
			clearDraft(key);
			toasts.success($_("settings.prompts.resetToast"));
		} catch {
			// error toast handled by IPC client
		} finally {
			busyKey = null;
		}
	}
</script>

<Section title={$_("settings.prompts.title")} lead={$_("settings.prompts.lead")}>
	{#if loading && $settings.prompts.length === 0}
		<Group flush>
			<div class="loading"><Spinner /></div>
		</Group>
	{:else if $settings.prompts.length === 0}
		<Group flush>
			<EmptyState title={$_("settings.prompts.emptyTitle")} description={$_("settings.prompts.emptyDesc")} />
		</Group>
	{:else}
		<Group>
			<div class="slots">
				{#each $settings.prompts as entry (entry.key)}
					{@const label = labelFor(entry.key)}
					{@const dirty = isDirty(entry)}
					<details class="slot sc-preset-util">
						<summary>
							<span class="nm">
								<span class="lbl">{label}</span>
								{#if label !== entry.key}
									<code class="key">{entry.key}</code>
								{/if}
							</span>
							<Badge tone={entry.overridden ? "accent" : "neutral"}>
								{entry.overridden ? $_("settings.prompts.overriddenBadge") : $_("common.default")}
							</Badge>
						</summary>
						<div class="body">
							<Textarea
								value={draftOf(entry)}
								lang="en"
								mono
								rows={4}
								autosize
								maxRows={16}
								aria-label={$_("settings.prompts.editorAria", { values: { key: entry.key } })}
								oninput={(e) => setDraft(entry.key, e.currentTarget.value)}
							/>
							<div class="tools">
								<span>{$_("settings.prompts.englishNote")}</span>
								<span class="sp"></span>
								{#if entry.overridden}
									<Button
										size="sm"
										variant="ghost"
										disabled={busyKey === entry.key}
										onclick={() => void handleReset(entry.key)}
									>
										{#snippet icon()}<RotateCcw />{/snippet}
										{$_("common.reset")}
									</Button>
								{/if}
								<Button
									size="sm"
									variant="primary"
									loading={busyKey === entry.key}
									disabled={busyKey === entry.key || !dirty}
									onclick={() => void handleSave(entry)}
								>
									{$_("common.save")}
								</Button>
							</div>
						</div>
					</details>
				{/each}
			</div>
		</Group>
	{/if}
</Section>

<style>
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-8) 0;
	}
	.slots {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding: var(--space-3) 0;
	}
	.slot {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		cursor: pointer;
		font-size: var(--text-sm);
	}
	.nm {
		flex: 1;
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-2);
		min-width: 0;
	}
	.lbl {
		color: var(--text);
		font-weight: 500;
	}
	.key {
		font-family: var(--font-mono);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: 0 var(--space-3) var(--space-3);
	}
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.sp {
		flex: 1;
	}
</style>
