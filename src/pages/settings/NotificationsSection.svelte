<script lang="ts">
	import type { NotifyPermissionStatusV1 as Permission, NotifySettingsV1_Serialize as Notify } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const { commands } = app;
	const now = $derived(app.notify);
	let permission = $state.raw<Permission | null>(null);

	async function change(patch: Partial<Notify>) {
		if ((await app.changeNotify(patch)) && patch.enabled) await ask();
	}
	async function ask() {
		permission = await commands.notifyRequestPermissionV1();
	}
	async function test() {
		try {
			await ask();
			if (!permission?.granted) return;
			const { title } = await commands.notifySendTestV1({});
			showInfo(t("notify.sent", { title }));
		} catch (error) {
			showError(t("notify.failed"), error);
		}
	}
</script>

<Section title={t("settings.notifications")} lead={t("settings.notificationsLead")}>
	{#if now}
		<Group>
			<Row label={t("notify.enabled")}><Switch label={t("notify.enabled")} checked={now.enabled} onchange={enabled => change({ enabled })} /></Row>
			{#if permission && !permission.granted}<p role="alert">{t("notify.denied")}</p>{/if}
		</Group>
		{#if now.enabled}
			<Group>
				<Row label={t("notify.sound")}><Switch label={t("notify.sound")} checked={now.soundMode === "default"} onchange={on => change({ soundMode: on ? "default" : "mute" })} /></Row>
				<Row label={t("notify.quiet")}><Switch label={t("notify.quiet")} checked={now.quietHours.enabled} onchange={enabled => change({ quietHours: { ...now!.quietHours, enabled } })} /></Row>
				{#if now.quietHours.enabled}
					<Row label={t("life.quiet")}><span><input type="time" aria-label={t("life.quietFrom")} value={now.quietHours.start} onchange={e => e.currentTarget.value && change({ quietHours: { ...now!.quietHours, start: e.currentTarget.value } })} /> – <input type="time" aria-label={t("life.quietTo")} value={now.quietHours.end} onchange={e => e.currentTarget.value && change({ quietHours: { ...now!.quietHours, end: e.currentTarget.value } })} /></span></Row>
				{/if}
			</Group>
			<div><Button onclick={test}>{t("notify.test")}</Button></div>
		{/if}
	{/if}
</Section>

<style>
	p {
		padding-bottom: var(--space-12);
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
	input {
		padding: var(--space-4) var(--space-8);
		border: 0;
		border-radius: var(--radius-small);
		background: var(--color-input-card);
	}
</style>
