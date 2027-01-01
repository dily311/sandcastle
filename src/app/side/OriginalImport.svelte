<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { saveFile } from "../files";
	let { raw, name }: { raw: string; name: string } = $props();
	async function download() {
		try {
			await saveFile("original-import.json", new Blob([raw], { type: "application/json" }));
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
</script>
<Button onclick={download}>{t("tavern.originalJson", { name })}</Button>
