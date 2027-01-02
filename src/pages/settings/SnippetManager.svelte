<script lang="ts">
	import { setOwnThemes } from "$/app/appearance.svelte";
	import { GALLERY } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { themeOf } from "$/app/themes";
	import type { ThemeSnippet } from "$/app/themeSnippets";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import ThemeSnippets from "./ThemeSnippets.svelte";
	let { onclose }: { onclose: () => void } = $props();
	const app = useApp();
	const customThemes = $derived(app.library.all("theme"));
	async function save(id: string, snippets: ThemeSnippet[], snippetsEnabled: boolean) {
		const item = app.library.get(id);
		if (!item) return;
		const saved = await app.library.save(item, { dataJson: JSON.stringify({ ...themeOf(item), snippets, snippetsEnabled }) });
		if (saved) setOwnThemes(app.library.all("theme"));
	}
	function openGallery() {
		onclose();
		app.router.go({ page: "settings", tab: "theme", item: GALLERY });
	}
</script>
<Dialog title={t("theme.snippets")} wide {onclose}>
	{#each customThemes as item (item.id)}
		{@const theme = themeOf(item)}
		<ThemeSnippets title={item.name} items={theme.snippets ?? []} enabled={theme.snippetsEnabled === true} onapply={(snippets, enabled) => save(item.id, snippets, enabled)} />
	{:else}
		<div class="empty">
			<p>{t("theme.snippetsEmpty")}</p>
			<Button onclick={openGallery}>{t("settings.gallery")}</Button>
		</div>
	{/each}
</Dialog>

<style>
	.empty {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-12);
		padding: var(--space-8) 0;
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
</style>
