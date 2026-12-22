<script lang="ts">
	import type { NotifyPermissionStatusV1 as Permission, NotifySettingsV1_Serialize as Notify } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const { commands } = useApp();
	const kinds = ["reply", "proactive", "task", "failure", "sync"] as const;
	let now = $state.raw<Notify | null>(null);
	let permission = $state.raw<Permission | null>(null);

	$effect(() => {
		commands.notifyGetSettingsV1().then(
			found => (now = found),
			error => showError(t("error.load"), error),
		);
	});
	async function change(patch: Partial<Notify>) {
		if (!now) return;
		const before = now;
		now = { ...now, ...patch };
		try {
			now = await commands.notifySetSettingsV1(now);
			if (patch.enabled) await ask();
		} catch (error) {
			now = before;
			showError(t("error.save"), error);
		}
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
			{#each now.enabled ? kinds : [] as kind (kind)}
				<Row label={t(`notify.${kind}`)}><Switch label={t(`notify.${kind}`)} checked={now.kinds[kind]} onchange={on => change({ kinds: { ...now!.kinds, [kind]: on } })} /></Row>
			{/each}
		</Group>
		{#if now.enabled}
			<Group>
				<Row label={t("notify.sound")}><Switch label={t("notify.sound")} checked={now.soundMode === "default"} onchange={on => change({ soundMode: on ? "default" : "mute" })} /></Row>
				<Row label={t("notify.quiet")}><Switch label={t("notify.quiet")} checked={now.quietHours.enabled} onchange={enabled => change({ quietHours: { ...now!.quietHours, enabled } })} /></Row>
				{#if now.quietHours.enabled}
					<Row label={t("life.quiet")}><span><input type="time" aria-label={t("life.quietFrom")} value={now.quietHours.start} onchange={e => e.currentTarget.value && change({ quietHours: { ...now!.quietHours, start: e.currentTarget.value } })} /> – <input type="time" aria-label={t("life.quietTo")} value={now.quietHours.end} onchange={e => e.currentTarget.value && change({ quietHours: { ...now!.quietHours, end: e.currentTarget.value } })} /></span></Row>
				{/if}
			</Group>
			<Group>
				<Row label={t("notify.disguise")} help={t("notify.disguiseHelp")}><Switch label={t("notify.disguise")} checked={now.disguiseMode} onchange={disguiseMode => change({ disguiseMode })} /></Row>
				{#if now.disguiseMode}
					<div class="words">
						<TextField label={t("notify.disguiseTitle")} bind:value={() => now!.disguiseTitle, v => (now = { ...now!, disguiseTitle: v })} onblur={() => change({})} />
						<TextField label={t("notify.disguiseBody")} bind:value={() => now!.disguiseBody, v => (now = { ...now!, disguiseBody: v })} onblur={() => change({})} />
					</div>
				{/if}
			</Group>
			<div><Button onclick={test}>{t("notify.test")}</Button></div>
		{/if}
	{/if}
</Section>

<style>
	p {
		padding-bottom: var(--space-3);
		color: var(--danger);
		font-size: var(--fs-caption);
	}
	.words {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding-bottom: var(--space-3);
	}
	input {
		padding: 0.25rem var(--space-2);
		border: 0;
		border-radius: 0.375rem;
		background: var(--bg-main);
	}
</style>
