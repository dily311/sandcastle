<script lang="ts">
	import type { PromptPreviewV1 } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";

	let { preview }: { preview: Pick<PromptPreviewV1, "loreReport" | "lastLoreReport"> } = $props();
</script>

{#each [preview.loreReport, preview.lastLoreReport] as report, i}
	{#if report?.skipped}
		<details>
			<summary>{t(i === 0 ? "lore.skippedPreview" : "lore.skippedLast", { count: String(report.skipped) })}</summary>
			<ul>
				{#each report.examples as issue}
					<li>{issue.book} · {issue.entry} — {t(`lore.issue.${issue.reason}`)}</li>
				{/each}
			</ul>
			{#if report.examples.length < report.skipped}
				<p>{t("lore.moreIssues", { count: String(report.skipped - report.examples.length) })}</p>
			{/if}
		</details>
	{/if}
{/each}

<style>
	details {
		font-size: var(--fs-secondary);
		overflow-wrap: anywhere;
	}
	summary {
		cursor: pointer;
		font-weight: var(--fw-bold);
	}
	ul {
		padding-inline-start: var(--space-4);
		color: var(--text-secondary);
	}
</style>
