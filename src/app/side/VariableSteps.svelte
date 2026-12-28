<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story, VariableStepV1_Serialize as Step } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { moment } from "$/ui/time";
	import { useApp } from "../state.svelte";

	/** When one value changed, and to what, newest first. */
	let { story, name }: { story: Story; name: string } = $props();
	const app = useApp();
	const MOST = 50;
	let steps = $state.raw<Step[] | null>(null);
	const stamp = $derived(`${app.changes}:${story.updatedAtMs}:${app.personaEpoch}`);
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	async function load() {
		const epoch = app.personaEpoch;
		try {
			const all = await app.commands.storyVariableHistoryV1(story.id, "scene");
			if (epoch === app.personaEpoch) steps = all.filter(s => s.key === name).toReversed();
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	const words = (json: string | null) => {
		if (json === null) return "–";
		try {
			const value: unknown = JSON.parse(json);
			return value === null ? "–" : typeof value === "string" ? value : JSON.stringify(value);
		} catch {
			return json;
		}
	};
	/** How much a number went up or down. */
	function by({ fromJson, toJson }: Step) {
		const [from, to] = [Number(words(fromJson)), Number(words(toJson))];
		return fromJson !== null && Number.isFinite(from) && Number.isFinite(to) && from !== to ? ` (${to > from ? "+" : ""}${Number((to - from).toFixed(4))})` : "";
	}
</script>

{#if steps}
	<ol aria-label={t("status.history", { name })}>
		{#each steps.slice(0, MOST) as step (`${step.seq}:${step.toJson}`)}
			<li><button type="button" class="sc-press" title={t("moment.open")} onclick={() => app.show(story.id, step.seq)}><span>{words(step.fromJson)} → {words(step.toJson)}{by(step)}</span><time>{moment(Number(step.atMs), language())}</time></button></li>
		{:else}
			<li class="none">{t("status.noHistory")}</li>
		{/each}
	</ol>
{/if}

<style>
	ol {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	button {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-row);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		font: var(--text-caption);
		text-align: left;
	}
	span {
		min-width: 0;
		overflow-wrap: anywhere;
	}
	time,
	.none {
		flex: none;
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	.none {
		padding: var(--space-4) var(--space-8);
	}
</style>
