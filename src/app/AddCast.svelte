<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import AddCastDialog from "./AddCastDialog.svelte";

	let { story }: { story: Story } = $props();
	let open = $state(false);
</script>

<IconButton icon="plus" label={t("story.addCast")} onclick={() => (open = true)} />
{#if open}<AddCastDialog {story} onclose={() => (open = false)} />{/if}
