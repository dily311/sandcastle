<script lang="ts">
	import type { BudgetSnapshotV1_Serialize as Budget, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import ModelPicker from "$/pages/settings/ModelPicker.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { dollars } from "$/ui/money";
	import Select from "$/ui/Select.svelte";

	/** The provider and model of this story, and what was spent today. */
	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const choice = $derived(app.generation(story.id)!);
	let picking = $state(false);
	let budget = $state.raw<Budget | null>(null);
	$effect(() => {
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

<Dialog title={t("story.model")} {onclose}>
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
</Dialog>

<style>
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		min-height: 2.5rem;
		font-size: var(--fs-secondary);
	}
	.row :global(select) {
		background: var(--bg-sunken);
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
