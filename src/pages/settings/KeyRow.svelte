<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import type { ProviderProfileV1 as Profile } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Row from "./Row.svelte";

	/** Whether there is a key. A new one is asked for only when the key is pressed. */
	let { profile }: { profile: Profile } = $props();
	const app = useApp();
	const service = $derived(profile.providerKind === "vertex");
	let open = $state(false);
	let secret = $state("");
	let problem = $state("");
	function close() {
		open = false;
		secret = problem = "";
	}
	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!secret.trim()) return;
		try {
			await app.providers.setSecret(profile.id, secret);
			close();
		} catch (error) {
			problem = explain(error);
		}
	}
</script>

<Row label={t("providers.key")} help={t(profile.hasSecret ? "providers.keySaved" : "providers.keyMissing")}><IconButton icon="key" label={t("providers.manageKey")} onclick={() => (open = true)} /></Row>
{#if open}
	<Dialog title={t("providers.key")} onclose={close}>
		<form onsubmit={save}>
			<p>{t(profile.hasSecret ? "providers.keyReplace" : "providers.keyMissing")}</p>
			{#if service}
				<TextField label={t("providers.serviceAccount")} rows={5} bind:value={secret} />
			{:else}
				<TextField label={t("providers.newKey")} type="password" bind:value={secret} />
			{/if}
			{#if problem}<p class="problem" role="alert">{problem}</p>{/if}
			<div><Button onclick={close}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!secret.trim()}>{t("common.save")}</Button></div>
		</form>
	</Dialog>
{/if}

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.problem {
		color: var(--color-danger-text);
	}
	div {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
