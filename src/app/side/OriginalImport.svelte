<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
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
<IconButton icon="download" label={t("tavern.originalJson", { name })} onclick={download} />
