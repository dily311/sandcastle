<script lang="ts">
	import type { SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Row from "./Row.svelte";

	/** A line of a card that opens a list of its own. */
	let { tab, count }: { tab: SettingsTab; count: number } = $props();
	const { router } = useApp();
	const name = $derived(t(`settings.${tab}`));
</script>

<Row label={name}>
	<div><small>{count}</small><Button aria-label={t("settings.manageOf", { name })} onclick={() => router.go({ page: "settings", tab })}>{t("side.manage")}</Button></div>
</Row>

<style>
	div {
		display: flex;
		align-items: center;
		gap: var(--space-12);
	}
	small {
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
</style>
