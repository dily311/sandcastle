<script lang="ts">
	import { allowThemeSnippets, setOwnThemes, themeSnippetsAllowed } from "$/app/appearance.svelte";
	import { useApp } from "$/app/state.svelte";
	import { themeOf } from "$/app/themes";
	import type { ThemeSnippet } from "$/app/themeSnippets";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import ThemeSnippets from "./ThemeSnippets.svelte";
	let { onclose }: { onclose: () => void } = $props();
	const app = useApp();
	async function save(id: string, snippets: ThemeSnippet[], snippetsEnabled: boolean) {
		const item = app.library.get(id);
		if (!item) return;
		const saved = await app.library.save(item, { dataJson: JSON.stringify({ ...themeOf(item), snippets, snippetsEnabled }) });
		if (saved) setOwnThemes(app.library.all("theme"));
	}
</script>
<Dialog title={t("theme.snippets")} wide {onclose}>
	{#each app.library.all("theme") as item (item.id)}
		{@const theme = themeOf(item)}
		<ThemeSnippets title={item.name} items={theme.snippets ?? []} enabled={theme.snippetsEnabled === true} onapply={(snippets, enabled) => save(item.id, snippets, enabled)} />
	{/each}
	<Button onclick={() => allowThemeSnippets(!themeSnippetsAllowed())}>{t(themeSnippetsAllowed() ? "theme.snippetsEmergency" : "theme.snippetsResume")}</Button>
</Dialog>
