<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Select from "$/ui/Select.svelte";

	/** Turning it on is the consent to pay, so it is asked for once, in words. */
	let { onclose, ondone }: { onclose: () => void; ondone: () => void } = $props();
	const app = useApp();
	const media = $derived(app.settings!.media);
	const languages = ["English", "Korean", "Japanese", "Chinese"] as const;
	let language = $state(app.settings?.media.inputLanguage ?? "English");
	let profileId = $state(app.settings?.media.translation.profileId ?? app.settings?.defaultProfileId ?? app.providers.list[0]?.id ?? "");

	async function turnOn() {
		await app.change({ media: { ...media, inputLanguage: language, translation: { ...media.translation, enabled: true, profileId } } });
		onclose();
		if (app.settings?.media.translation.enabled) ondone();
	}
</script>

<Dialog title={t("translate.title")} {onclose}>
	<p>{t("translate.body")}</p>
	<div><span aria-hidden="true">{t("translate.into")}</span><Select label={t("translate.into")} value={language} options={languages.map(value => ({ value, label: t(`translate.${value}`) }))} onchange={next => (language = next)} /></div>
	<div><span aria-hidden="true">{t("settings.providers")}</span><Select label={t("settings.providers")} value={profileId} options={app.providers.list.map(p => ({ value: p.id, label: `${p.name} · ${p.defaultModel}` }))} onchange={next => (profileId = next)} /></div>
	<div class="actions">
		<Button look="text" onclick={onclose}>{t("common.cancel")}</Button>
		<Button look="primary" disabled={!profileId} onclick={turnOn}>{t("translate.turnOn")}</Button>
	</div>
</Dialog>

<style>
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	div {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	div :global(select) {
		width: 100%;
		height: 2.5rem;
		background: var(--bg-sunken);
		color: var(--text-primary);
	}
	.actions {
		flex-direction: row;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
