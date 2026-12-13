<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Settings2 } from "@lucide/svelte";
	import { IconButton, Switch } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { WIDGET_FEATURES } from "$lib/features/setFeautres";
	import { widgetFeatureConfig } from "$lib/features/widgetFeatures.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	const src = { source: "widget" };
	let features = $state<Record<string, boolean>>({});
	let autostart = $state(false);
	let ready = $state(false);

	onMount(async () => {
		const [f, a] = await Promise.all([
			call(commands.getFeatureSetting(), { ...src, silent: true }).catch(() => ({ feature: {} })),
			call(commands.isAutostartEnabled(), { ...src, silent: true }).catch(() => false),
		]);
		features = { ...f.feature };
		autostart = a;
		ready = true;
	});

	async function toggle(id: string, on: boolean) {
		features[id] = on;
		await call(commands.updateFeatureSetting(id, on), src);
		widgetFeatureConfig.value.set(id, on);
	}
	async function setAutostart(on: boolean) {
		autostart = on;
		await call(commands.setAutostart(on), src).catch(() => (autostart = !on));
	}

	function editSubpageOf(id: string): string | null {
		if (id === "widget.mascot") return "shimeji";
		if (id === "widget.music") return "music";
		return null;
	}
</script>

<Section title={$_("settings.widgetSec.title")} lead={$_("settings.widgetSec.lead")}>
	{#if ready}
		<Group>
			<Row label={$_("settings.widgetSec.autostart")} desc={$_("settings.widgetSec.autostartDesc")} nowrap>
				<Switch checked={autostart} label={$_("settings.widgetSec.autostart")} hideLabel onchange={setAutostart} />
			</Row>
		</Group>
		<Group title={$_("settings.widgetSec.featuresGroup")}>
			{#each WIDGET_FEATURES as f (f.id)}
				{@const fid = f.id.replaceAll(".", "_")}
				{@const fname = $_(`widgetExtra.features.${fid}.name`, { default: f.name })}
				{@const fdesc = $_(`widgetExtra.features.${fid}.desc`, { default: f.description })}
				{@const sub = editSubpageOf(f.id)}
				<Row label={fname} desc={fdesc} nowrap>
					{#if sub}
						<IconButton
							label="{fname} {$_('nav.settings')}"
							size="sm"
							onclick={() => nav.go({ page: "settings", tab: "widget", edit: sub })}
						>
							<Settings2 />
						</IconButton>
					{/if}
					<Switch
						checked={features[f.id] ?? f.defaultEnabled}
						label={fname}
						hideLabel
						disabled={!features["widget"]}
						onchange={(v) => toggle(f.id, v)}
					/>
				</Row>
			{/each}
		</Group>
	{/if}
</Section>
