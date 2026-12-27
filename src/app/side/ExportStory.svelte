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
	let thoughts = $state(false);

	async function run() {
		busy = true;
		try {
			await exportStory(app.commands, story, format, e => app.sees(story.id, e), thoughts);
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
{#if format === "jsonl"}<label><input type="checkbox" bind:checked={thoughts} />{t("export.thoughts")}</label>{/if}
<p class="note">{t(`export.${format}`)} · {t(`export.${format}Help`)}</p>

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
	label {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		margin-top: var(--space-8);
		font: var(--text-body);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
