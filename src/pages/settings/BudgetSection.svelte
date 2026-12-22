<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import type { BudgetSnapshotV1_Serialize as Budget } from "$/lib/bindings";
	import { dollars, microOf } from "$/ui/money";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	let budget = $state.raw<Budget | null>(null);
	let daily = $state("");
	let monthly = $state("");
	const shown = (micro: string | null) => (micro === null ? "" : String(Number(micro) / 1e6));

	async function load() {
		budget = await app.commands.providerGetBudgetV1();
		daily = shown(budget.policy.dailyLimitMicrousd);
		monthly = shown(budget.policy.monthlyLimitMicrousd);
	}
	$effect(() => {
		load().catch(error => showError(t("error.load"), error));
	});
	async function save(autoPaidEnabled: boolean) {
		// Empty means no limit. Anything that is not an amount goes back to what was saved.
		const limit = (text: string) => (text.trim() === "" ? null : microOf(text));
		const [dailyLimit, monthlyLimit] = [limit(daily), limit(monthly)];
		try {
			if (dailyLimit !== undefined && monthlyLimit !== undefined) {
				await app.commands.providerSetBudgetPolicyV1({ autoPaidEnabled, dailyLimitMicrousd: dailyLimit === null ? null : String(dailyLimit), monthlyLimitMicrousd: monthlyLimit === null ? null : String(monthlyLimit) });
			}
		} catch (error) {
			showError(t("error.save"), error);
		}
		await load();
	}
</script>

<Section title={t("settings.budget")} lead={t("settings.budgetLead")}>
	{#if budget}
		{@const auto = budget.policy.autoPaidEnabled}
		<Group title={t("budget.spent")}>
			<Row label={t("budget.today")} help={t("budget.todayHelp")}>{dollars(budget.dailySpentMicrousd, language())}</Row>
			<Row label={t("budget.month")}>{dollars(budget.monthlySpentMicrousd, language())}</Row>
		</Group>
		<Group title={t("budget.limits")}>
			<Row label={t("budget.daily")} help={t("budget.limitHelp")}>
				<TextField bare label={t("budget.daily")} inputmode="decimal" placeholder={t("budget.none")} bind:value={daily} onchange={() => save(auto)} />
			</Row>
			<Row label={t("budget.monthly")}>
				<TextField bare label={t("budget.monthly")} inputmode="decimal" placeholder={t("budget.none")} bind:value={monthly} onchange={() => save(auto)} />
			</Row>
			<Row label={t("budget.auto")} help={t("budget.autoHelp")}>
				<Switch label={t("budget.auto")} checked={auto} onchange={save} />
			</Row>
		</Group>
	{/if}
</Section>
