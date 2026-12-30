<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { exportStory, formats, type Format } from "../exporting";
	import { parse } from "../people";
	import { useApp } from "../state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const KEY = "sandcastle.export";
	let format = $state<Format>(formats.find(f => f === localStorage.getItem(KEY)) ?? "jsonl");
	let busy = $state(false);
	/** Values the AI is not told still go into the file, as SillyTavern keeps them. */
	const secret = $derived(((parse(story.metaJson).game as { variables?: { visibility?: string }[] } | undefined)?.variables ?? []).some(v => v.visibility !== "public"));

	async function run() {
		busy = true;
		try {
			await exportStory(app.commands, story, format, e => app.sees(story.id, e));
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

<div class="split">
	<Button look="primary" disabled={busy} onclick={run}>{t("export.run")}</Button>
	<Menu icon="down" label={t("export.format")} items={formats.map(f => ({ label: t(`export.${f}`), checked: f === format, run: () => choose(f) }))} />
</div>
<p class="note">{t(`export.${format}`)} · {t(`export.${format}Help`)}{#if format === "jsonl" && secret} {t("export.gameSecrets")}{/if}</p>
<div class="epub-action">
	<Button onclick={() => app.collection.openEpub(story)}>{t("epub.open")}</Button>
	<p class="note">{t("epub.openHelp")}</p>
</div>

<style>
	.split {
		display: flex;
		gap: 2px;
	}
	.split > :global(button.primary) {
		flex: 1;
		min-height: var(--height-property);
		border-radius: var(--radius-control) 0 0 var(--radius-control);
	}
	.split > :global(button[aria-haspopup]) {
		width: 2.5rem;
		height: var(--height-property);
		border-radius: 0 var(--radius-control) var(--radius-control) 0;
		background: var(--color-accent);
		color: var(--color-on-accent);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.epub-action {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		margin-top: var(--space-8);
	}
	.epub-action > :global(button) {
		width: 100%;
	}
</style>
