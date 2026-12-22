<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import { byName } from "./listing.svelte";
	import { useApp } from "./state.svelte";

	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const others = $derived(app.people.filter(p => p.kind === "character" && !app.castOf(story.id).includes(p.id)).toSorted((a, b) => byName(a.name, b.name)));
</script>

<Dialog title={t("story.addCast")} {onclose}>
	{#if others.length}
		<div class="people">
			{#each others as person (person.id)}
				<Button
					onclick={() => {
						void app.addCast(story.id, person.id);
						onclose();
					}}><Face {person} size="1.5rem" />{person.name}</Button
				>
			{/each}
		</div>
	{:else}
		<p>{t("story.noMoreCast")}</p>
	{/if}
</Dialog>

<style>
	.people {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-align: center;
	}
</style>
