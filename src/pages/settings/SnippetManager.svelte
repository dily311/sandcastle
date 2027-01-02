<script lang="ts">
	import { globalSnippets, setGlobalSnippets } from "$/app/appearance.svelte";
	import { t } from "$/i18n/index.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import ThemeSnippets from "./ThemeSnippets.svelte";

	let { onclose }: { onclose: () => void } = $props();
</script>

<Dialog title={t("theme.snippets")} wide {onclose}>
	<ThemeSnippets items={globalSnippets()} onapply={setGlobalSnippets} />
</Dialog>
