<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ArrowLeft } from "@lucide/svelte";
	import type { WidgetMusicSetting_Serialize } from "$ipc/bindings";
	import { Button, Switch } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { pickFolder } from "$shared/ipc/dialog";
	import { call, commands } from "$shared/ipc/client";
	import { widgetFeatureConfig } from "$lib/features/widgetFeatures.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	const src = { source: "widget" };
	let features = $state<Record<string, boolean>>({});
	let music = $state<WidgetMusicSetting_Serialize | null>(null);
	let ready = $state(false);

	onMount(async () => {
		const [f, m] = await Promise.all([
			call(commands.getFeatureSetting(), { ...src, silent: true }).catch(() => ({ feature: {} })),
			call(commands.getWidgetMusicSettings(), { ...src, silent: true }).catch(() => null),
		]);
		features = { ...f.feature };
		music = m;
		ready = true;
	});

	async function toggleFeature(on: boolean) {
		features["widget.music"] = on;
		await call(commands.updateFeatureSetting("widget.music", on), src);
		widgetFeatureConfig.value.set("widget.music", on);
	}

	async function setMusic(patch: Partial<WidgetMusicSetting_Serialize>) {
		if (!music) return;
		music = { ...music, ...patch };
		await call(commands.saveWidgetMusicSettings(patch as never), src);
	}

	async function chooseMusicFolder() {
		const dir = await pickFolder();
		if (dir) await setMusic({ selectedFolder: dir });
	}
</script>

<Section title={$_("settings.widgetSec.musicGroup")} lead={$_("settings.widgetSec.musicLead")}>
	{#snippet actions()}
		<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "settings", tab: "widget" })}>{#snippet icon()}<ArrowLeft />{/snippet}{$_("common.back")}</Button>
	{/snippet}

	{#if ready}
		<Group>
			<Row label={$_("settings.widgetSec.enableFeature")} nowrap>
				<Switch
					checked={features["widget.music"] ?? false}
					label={$_("settings.widgetSec.musicGroup")}
					hideLabel
					disabled={!features["widget"]}
					onchange={toggleFeature}
				/>
			</Row>
			{#if music}
				<Row label={$_("settings.widgetSec.miniPlayer")} nowrap>
					<Switch checked={music.isMiniPlayer} label={$_("settings.widgetSec.miniPlayer")} hideLabel onchange={(v) => void setMusic({ isMiniPlayer: v })} />
				</Row>
				<Row label={$_("settings.widgetSec.musicFolder")} desc={music.selectedFolder ?? $_("settings.chatSec.notSelected")}>
					<Button size="sm" onclick={chooseMusicFolder}>{$_("settings.chatSec.change")}</Button>
				</Row>
				<Row label={$_("settings.widgetSec.position")}>
					<Button size="sm" variant="ghost" disabled={!music.pos} onclick={() => void setMusic({ pos: null })}>{$_("settings.widgetSec.resetPos")}</Button>
				</Row>
			{/if}
		</Group>
	{/if}
</Section>
