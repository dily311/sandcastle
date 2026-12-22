<script lang="ts">
	import type { BudgetSnapshotV1_Serialize as Budget, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import ModelPicker from "$/pages/settings/ModelPicker.svelte";
	import Button from "$/ui/Button.svelte";
	import { dollars } from "$/ui/money";
	import Select from "$/ui/Select.svelte";
	import { useApp } from "./state.svelte";

	/** The provider and model of this story, and what was spent today. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const choice = $derived(app.generation(story.id));
	let picking = $state(false);
	let budget = $state.raw<Budget | null>(null);
	$effect(() => {
		void app.tasks.snapshot?.revision; // A finished reply has been paid for.
		app.commands.providerGetBudgetV1().then(
			found => (budget = found),
			() => {}, // Only a note here. The budget page says what is wrong.
		);
	});
	function useProfile(id: string) {
		const profile = app.providers.get(id);
		if (profile) void app.setGeneration(story.id, profile.id, profile.defaultModel);
	}
</script>

{#if choice}
	<section aria-label={t("story.model")}>
		<h2>{t("story.model")}</h2>
		<div class="row">
			<span aria-hidden="true">{t("settings.providers")}</span>
			<Select label={t("settings.providers")} value={choice.profile.id} options={app.providers.list.map(p => ({ value: p.id, label: p.name }))} onchange={useProfile} />
		</div>
		<div class="row">
			<b>{choice.model}</b>
			<Button aria-expanded={picking} onclick={() => (picking = !picking)}>{t("providers.chooseModel")}</Button>
		</div>
		{#if picking}
			<ModelPicker
				profile={choice.profile}
				current={choice.model}
				onpick={async model => {
					picking = false;
					await app.setGeneration(story.id, choice.profile.id, model.id, model);
				}}
			/>
		{/if}
		{#if budget}
			{@const limit = budget.policy.dailyLimitMicrousd}
			<p>{t("budget.today")} {dollars(Number(budget.dailySpentMicrousd), language())}{limit === null ? "" : ` / ${dollars(Number(limit), language())}`}</p>
		{/if}
	</section>
{/if}

<style>
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin-top: var(--space-3);
		padding: var(--space-3);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	section :global(button.plain) {
		flex-shrink: 0;
		background: var(--bg-main);
	}
	h2 {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
	}
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		min-height: 2.5rem;
		font-size: var(--fs-secondary);
	}
	.row :global(select) {
		min-width: 0;
		background: var(--bg-main);
	}
	b {
		min-width: 0;
		overflow-wrap: anywhere;
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
