<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Dialog, Spinner } from "$shared/ui";
	import type { PromptPreview } from "./types";

	interface Props {
		open: boolean;
		loading?: boolean;
		prompt: PromptPreview | null;
		onclose: () => void;
	}

	let { open, loading = false, prompt, onclose }: Props = $props();

	let openMap = $state<Record<number, boolean>>({});
	$effect(() => {
		if (!prompt) {
			openMap = {};
			return;
		}
		const next: Record<number, boolean> = {};
		for (let i = 0; i < prompt.messages.length; i++) {
			next[i] = true;
		}
		openMap = next;
	});

	const roleName = $derived<Record<string, string>>({
		system: $_("scene.previewPrompt.roles.system"),
		user: $_("scene.previewPrompt.roles.user"),
		assistant: $_("scene.previewPrompt.roles.assistant"),
	});
</script>

<Dialog
	{open}
	title={$_("scene.previewPrompt.title")}
	description={$_("scene.previewPrompt.desc")}
	size="lg"
	{onclose}
>
	{#if loading}
		<div class="loading"><Spinner /></div>
	{:else if prompt && prompt.messages.length > 0}
		{@const total = prompt.messages.reduce((sum, m) => sum + m.token, 0)}
		<p class="ptotal">
			{#if total > 0}
				{$_("scene.previewPrompt.summary", {
					values: { count: prompt.messages.length, tokens: total.toLocaleString() },
				})}
			{:else}
				{$_("scene.previewPrompt.summaryNoTokens", {
					values: { count: prompt.messages.length },
				})}
			{/if}
		</p>
		<ol class="plist">
			{#each prompt.messages as pm, i (i)}
				<li>
					<details
						class="prole"
						open={!!openMap[i]}
						ontoggle={(e) => {
							const isOpen = e.currentTarget.open;
							if (!!openMap[i] !== isOpen) openMap[i] = isOpen;
						}}
					>
						<summary>
							<b>{roleName[pm.role] ?? pm.role}</b>
							{#if pm.token > 0}
								<span class="ptok">{$_("scene.previewPrompt.tokens", { values: { count: pm.token } })}</span>
							{/if}
						</summary>
						{#if openMap[i]}
							<pre>{pm.content}</pre>
						{/if}
					</details>
				</li>
			{/each}
		</ol>
	{:else if open}
		<p class="ptotal">{$_("scene.previewPrompt.empty")}</p>
	{/if}
</Dialog>

<style>
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-8) 0;
	}
	.ptotal {
		font-size: var(--text-sm);
		color: var(--text-muted);
		margin-bottom: var(--space-3);
	}
	.plist {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.plist > li {
		min-width: 0;
	}
	.prole {
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.prole summary {
		cursor: pointer;
	}
	.prole summary > b {
		margin-right: var(--space-2);
	}
	.ptok {
		margin-left: var(--space-2);
		color: var(--text-faint);
	}
	.plist pre {
		margin: var(--space-1) 0 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-family: var(--font-mono);
		font-size: 12px;
		color: var(--text);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		max-height: 320px;
		overflow: auto;
	}
</style>
