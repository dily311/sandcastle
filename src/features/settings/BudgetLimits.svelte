<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Slider } from "$shared/ui";
	import { settingsStore, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
	}

	let { store = settingsStore }: Props = $props();
	const settings = $derived(store.state);

	const MAX_DAILY_USD = 200;
	const MAX_MONTHLY_USD = 1000;

	let drafts = $state<{ dailyUsd?: string; monthlyUsd?: string }>({});

	function savedVal(kind: "dailyUsd" | "monthlyUsd"): string {
		const v = $settings.budget[kind];
		return v != null && v > 0 ? String(v) : "";
	}

	function valOf(kind: "dailyUsd" | "monthlyUsd"): string {
		return kind in drafts && drafts[kind] !== undefined ? drafts[kind]! : savedVal(kind);
	}

	async function commitValue(kind: "dailyUsd" | "monthlyUsd", raw: string) {
		const trimmed = raw.trim();
		const max = kind === "dailyUsd" ? MAX_DAILY_USD : MAX_MONTHLY_USD;
		const parsed = trimmed === "" ? null : Math.min(max, Math.max(0, Number(trimmed)));
		const next = parsed != null && Number.isFinite(parsed) ? parsed : null;
		drafts = { ...drafts, [kind]: next != null ? String(next) : "" };
		try {
			await store.setBudgetLimits({ [kind]: next });
		} catch {
			// error toast handled by IPC client
		} finally {
			const copy = { ...drafts };
			delete copy[kind];
			drafts = copy;
		}
	}
</script>

<div class="prof">
	<div class="head">
		<span class="name">{$_("settings.budget.dailyLimit")}</span>
	</div>
	<div class="slider-wrap">
		<Slider
			label={$_("settings.budget.dailyLimit")}
			hint={$_("settings.budget.dailyLimitDesc")}
			bind:value={() => valOf("dailyUsd"), (v) => (drafts = { ...drafts, dailyUsd: v })}
			min={0.5}
			max={MAX_DAILY_USD}
			step={0.5}
			fallback={5}
			unsetLabel={$_("settings.budget.noLimit")}
			format={(n) => `$${n} / day`}
			oncommit={(v) => void commitValue("dailyUsd", v)}
		/>
	</div>
</div>

<div class="prof">
	<div class="head">
		<span class="name">{$_("settings.budget.monthlyLimit")}</span>
	</div>
	<div class="slider-wrap">
		<Slider
			label={$_("settings.budget.monthlyLimit")}
			hint={$_("settings.budget.monthlyLimitDesc")}
			bind:value={() => valOf("monthlyUsd"), (v) => (drafts = { ...drafts, monthlyUsd: v })}
			min={1}
			max={MAX_MONTHLY_USD}
			step={1}
			fallback={100}
			unsetLabel={$_("settings.budget.noLimit")}
			format={(n) => `$${n} / mo`}
			oncommit={(v) => void commitValue("monthlyUsd", v)}
		/>
	</div>
</div>

<style>
	.prof {
		padding: var(--space-3) 0;
	}
	.prof + .prof {
		border-top: 1px solid var(--border);
	}
	.head {
		display: flex;
		align-items: baseline;
		gap: var(--space-2);
		min-width: 0;
	}
	.name {
		font-weight: 500;
	}
	.slider-wrap {
		margin-top: var(--space-2);
	}
</style>
