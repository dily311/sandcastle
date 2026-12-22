<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { exportStory, formats, type Format } from "../exporting";
	import { useApp } from "../state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const KEY = "sandcastle.export";
	let format = $state<Format>(formats.find(f => f === localStorage.getItem(KEY)) ?? "jsonl");
	let busy = $state(false);

	async function run() {
		busy = true;
		try {
			await exportStory(app.commands, story, format);
		} catch (error) {
			showError(t("error.export"), error);
		}
		busy = false;
	}
	function choose(next: Format) {
		format = next;
		localStorage.setItem(KEY, next);
	}
</script>

<div>
	<Button look="primary" disabled={busy} onclick={run}>{t("export.run")}</Button>
	<Menu icon="down" label={t("export.format")} items={formats.map(f => ({ label: t(`export.${f}`), checked: f === format, run: () => choose(f) }))} />
</div>
<p class="note">{t(`export.${format}`)} · {t(`export.${format}Help`)}</p>

<style>
	div {
		display: flex;
		align-items: center;
		gap: var(--space-1);
	}
</style>
