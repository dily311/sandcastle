<script lang="ts">
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { useApp } from "./state.svelte";

	const app = useApp();
	const active = $derived(app.tasks.snapshot?.tasks.filter(task => task.status === "running" || task.status === "pending") ?? []);
	const running = $derived(active.filter(task => task.status === "running"));
	const pending = $derived(active.filter(task => task.status === "pending"));
	const current = $derived(running[0] ?? pending[0]);
	// Only fixed, localized task-kind labels; never show scopeKey, resultText or errors here.
	const labels: Record<string, TextKey> = {
		generate_v1: "taskStatus.generate",
		generate_action_v1: "taskStatus.generate",
		story_assistant_v1: "taskStatus.assistant",
		memory_extract_v1: "taskStatus.extract",
		memory_compress_v1: "taskStatus.compress",
		proactive_deliver_v1: "taskStatus.proactive",
		sync_run_v1: "taskStatus.sync",
	};
</script>

{#if current && !app.notify?.disguiseMode}
	<div class="task-bar" role="status" aria-label={t("taskStatus.title")}>
		<Icon name="clock" small />
		<span class="kind sc-truncate">{t(Object.hasOwn(labels, current.taskType) ? labels[current.taskType] : "taskStatus.other")}</span>
		{#if running.length}<span>{t("taskStatus.running", { count: String(running.length) })}</span>{/if}
		{#if pending.length}<span>{t("taskStatus.pending", { count: String(pending.length) })}</span>{/if}
	</div>
{/if}

<style>
	.task-bar {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
		height: var(--task-status-height);
		padding: 0 calc(var(--space-12) + var(--safe-right)) var(--safe-bottom) calc(var(--space-12) + var(--safe-left));
		border-top: var(--stroke-thin) solid var(--color-line);
		background-color: var(--color-panel);
		color: var(--color-text-soft);
		font: var(--text-caption);
		white-space: nowrap;
	}
	.kind { min-width: 0; }
</style>
