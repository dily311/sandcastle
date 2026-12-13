<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Badge, Switch } from "$shared/ui";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import { settingsStore, type CorePluginId, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
	}

	let { store = settingsStore }: Props = $props();
	const settings = $derived(store.state);

	const GROUPS = $derived<{ title: string; ids: CorePluginId[] }[]>([
		{ title: $_("corePlugins.groups.screen"), ids: ["phone", "schedule"] },
		{ title: $_("corePlugins.groups.ai"), ids: ["memory"] },
	]);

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
	async function handleToggle(id: CorePluginId, enabled: boolean) {
		try {
			await store.setPluginEnabled(id, enabled);
		} catch {
			syncTick += 1;
		}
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
