<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import { explain } from "$/i18n/errors";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";
	import type { Script } from "./regexes";

	/** What a script makes of some words, by the engine that will run it. */
	let { script }: { script: Script } = $props();
	const app = useApp();
	const PAUSE = 250;
	let sample = $state("");
	let said = $state<{ text: string; note: string } | null>(null);
	let turn = 0;
	$effect(() => {
		const { findRegex, replaceString } = script;
		const [text, mine] = [sample, ++turn];
		if (!text || !findRegex.trim()) return void (said = null);
		const timer = setTimeout(async () => {
			try {
				// Where and how deep it runs is another matter.
				const scriptJson = JSON.stringify([{ ...$state.snapshot(script), scriptName: script.scriptName || "trial", findRegex, replaceString, placement: ["ai_output"], disabled: false, markdownOnly: false, promptOnly: false, minDepth: null, maxDepth: null }]);
				const out = await app.commands.libraryPreviewRegexV1({ characterName: t("panel.char"), userName: t("panel.user"), placement: "ai_output", target: "stored", sampleText: text, applyResponseLint: false, scriptJson });
				if (mine === turn) said = { text: out.outputText, note: out.skippedRuleCount ? t("regex.wrong") : out.appliedRuleCount && out.outputText !== text ? "" : t("regex.same") };
			} catch (error) {
				if (mine === turn) said = { text: "", note: explain(error) };
			}
		}, PAUSE);
		return () => clearTimeout(timer);
	});
</script>

<TextField label={t("regex.trial")} rows={3} placeholder={t("regex.trialHint")} bind:value={sample} />
{#if said}
	<div role="status" aria-label={t("regex.result")}>
		{#if said.note}<p>{said.note}</p>{:else}<pre>{said.text}</pre>{/if}
	</div>
{/if}

<style>
	div {
		max-height: 12rem;
		padding: var(--space-8) var(--space-12);
		overflow-y: auto;
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	pre {
		margin: 0;
		font: var(--text-body);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
</style>
