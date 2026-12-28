<script lang="ts">
	import type { SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Row from "./Row.svelte";

	/** A line of a card that opens a list of its own. */
	let { tab }: { tab: SettingsTab } = $props();
	const { router } = useApp();
	const name = $derived(t(`settings.${tab}`));
</script>

<Row label={name}>
	<Button aria-label={t("settings.manageOf", { name })} onclick={() => router.go({ page: "settings", tab })}>{t("side.manage")}</Button>
</Row>
