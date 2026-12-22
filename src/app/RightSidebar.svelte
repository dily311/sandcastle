<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Context from "./side/Context.svelte";
	import Overview from "./side/Overview.svelte";
	import { useApp } from "./state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const tabs = [
		{ id: "overview", icon: "general" },
		{ id: "context", icon: "gauge" },
	] as const;
	type Tab = (typeof tabs)[number]["id"];
	let tab = $state<Tab>("overview");
	const id = $props.id();

	$effect(() => void app.library.open(story.id));
	function onkeydown(e: KeyboardEvent) {
		const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
		if (!step) return;
		e.preventDefault();
		const at = tabs.findIndex(one => one.id === tab);
		tab = tabs[(at + step + tabs.length) % tabs.length].id;
		document.getElementById(`${id}-${tab}`)?.focus();
	}
</script>

<aside aria-label={t("side.right")}>
	<div class="tabs" role="tablist" aria-label={t("side.right")} tabindex="-1" {onkeydown}>
		{#each tabs as one (one.id)}
			<button type="button" role="tab" id="{id}-{one.id}" aria-selected={tab === one.id} aria-controls="{id}-panel" tabindex={tab === one.id ? 0 : -1} onclick={() => (tab = one.id)}><Icon name={one.icon} small />{t(`side.${one.id}`)}</button>
		{/each}
	</div>
	<div class="content" role="tabpanel" id="{id}-panel" aria-labelledby="{id}-{tab}">
		{#key story.id}
			{#if tab === "overview"}<Overview {story} onpreset={() => (tab = "context")} />{:else}<Context {story} />{/if}
		{/key}
	</div>
</aside>

<style>
	aside {
		display: flex;
		flex-direction: column;
		height: 100%;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) 0;
	}
	.tabs {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: 0.25rem;
		height: var(--topbar-height);
		padding: 0 var(--space-3);
	}
	[role="tab"] {
		display: inline-flex;
		align-items: center;
		gap: 0.375rem;
		height: 2.125rem;
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	[role="tab"]:hover {
		background: var(--bg-hover);
	}
	[aria-selected="true"] {
		background: var(--bg-active);
		color: var(--text-primary);
		font-weight: var(--fw-bold);
	}
	.content {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}
</style>
