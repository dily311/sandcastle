<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { byName } from "./listing.svelte";
	import { useApp } from "./state.svelte";

	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	/** Without this they know only what happens from now on. */
	let told = $state(false);
	const others = $derived(app.people.filter(p => p.kind === "character" && !app.castOf(story.id).includes(p.id)).toSorted((a, b) => byName(a.name, b.name)));
</script>

<Dialog title={t("story.addCast")} {onclose}>
	{#if others.length}
		<div class="told"><span aria-hidden="true">{t("cast.told")}</span><Switch label={t("cast.told")} checked={told} onchange={on => (told = on)} /></div>
		<p>{t(told ? "cast.toldHelp" : "cast.untoldHelp")}</p>
		<div class="people">
			{#each others as person (person.id)}
				<Button
					onclick={() => {
						void app.addCast(story.id, person.id, told);
						onclose();
					}}><Thumb {person} size="1.5rem" />{person.name}</Button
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
	.told {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
	}
	p {
		margin-top: calc(-1 * var(--space-3));
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
