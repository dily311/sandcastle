<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Settings2 } from "@lucide/svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Badge, IconButton, Switch } from "$shared/ui";
	import Group from "./Group.svelte";
	import MemoryBackfillDialog from "./MemoryBackfillDialog.svelte";
	import type { BackfillEstimateRow } from "./memorySettings";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import { settingsStore, type CorePluginId, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
		onopen?: (id: CorePluginId) => void;
	}

	let { store = settingsStore, onopen }: Props = $props();
	const settings = $derived(store.state);

	const GROUPS = $derived<{ title: string; ids: CorePluginId[] }[]>([
		{ title: $_("corePlugins.groups.screen"), ids: ["phone", "schedule"] },
		{ title: $_("corePlugins.groups.ai"), ids: ["memory"] },
	]);

	const HAS_DETAIL = new Set<CorePluginId>(["memory"]);

	const pluginText = $derived<Record<CorePluginId, { name: string; desc: string }>>({
		phone: {
			name: $_("settings.plugins.items.phone.name"),
			desc: $_("settings.plugins.items.phone.desc"),
		},
		memory: {
			name: $_("settings.plugins.items.memory.name"),
			desc: $_("settings.plugins.items.memory.desc"),
		},
		schedule: {
			name: $_("settings.plugins.items.schedule.name"),
			desc: $_("settings.plugins.items.schedule.desc"),
		},
	});

	const byId = (id: CorePluginId) => $settings.plugins.find((p) => p.id === id);

	let syncTick = $state(0);
	let backfillOpen = $state(false);
	let backfillLoading = $state(false);
	let backfillRows = $state<BackfillEstimateRow[]>([]);

	async function checkMemoryBackfill() {
		backfillLoading = true;
		try {
			const rows = await store.estimateMemoryBackfill();
			if (rows.length > 0) {
				backfillRows = rows;
				backfillOpen = true;
			}
		} catch {
			// estimate errors shouldn't break plugin enablement
		} finally {
			backfillLoading = false;
		}
	}

	async function handleToggle(id: CorePluginId, enabled: boolean) {
		const prev = byId(id)?.enabled ?? false;
		try {
			await store.setPluginEnabled(id, enabled);
		} catch {
			syncTick += 1;
			return;
		}
		if (id === "memory" && !prev && enabled) {
			await checkMemoryBackfill();
		}
	}

	async function handleRunBackfill(selected: BackfillEstimateRow[]) {
		await store.runMemoryBackfill(selected);
		toasts.success($_("settings.memoryBackfill.doneToast", { values: { count: selected.length } }));
		backfillOpen = false;
		backfillRows = [];
	}

	function closeBackfill() {
		backfillOpen = false;
		backfillRows = [];
	}
</script>

<Section title={$_("corePlugins.title")} lead={$_("settings.plugins.lead")}>
	{#each GROUPS as g (g.title)}
		<Group title={g.title}>
			{#each g.ids as id (id)}
				{@const p = byId(id)}
				{#if p}
					{@const meta = pluginText[id]}
					<Row label={meta.name} desc={meta.desc} nowrap>
						{#if p.paid}<Badge tone="neutral">{$_("settings.plugins.paidBadge")}</Badge>{/if}
						{#if HAS_DETAIL.has(id) && p.enabled && onopen}
							<IconButton
								label={$_("settings.plugins.detailAria", { values: { name: meta.name } })}
								size="sm"
								onclick={() => onopen(id)}
							>
								<Settings2 />
							</IconButton>
						{/if}
						{#key `${id}:${syncTick}`}
							<Switch
								checked={p.enabled}
								label={meta.name}
								hideLabel
								onchange={(v) => void handleToggle(id, v)}
							/>
						{/key}
					</Row>
				{/if}
			{/each}
		</Group>
	{/each}
</Section>

<MemoryBackfillDialog
	open={backfillOpen}
	loading={backfillLoading}
	rows={backfillRows}
	onrun={handleRunBackfill}
	onclose={closeBackfill}
/>
