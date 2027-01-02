<script lang="ts">
	import { keyLabel } from "$/app/providers.svelte";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import type { ProviderApiKeyV1 as ApiKey, ProviderProfileV1_Serialize as Profile } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Row from "./Row.svelte";

	let { profile }: { profile: Profile } = $props();
	const app = useApp();
	const service = $derived(profile.providerKind === "vertex");
	const keys = $derived(profile.apiKeys);
	let adding = $state(false);
	let renaming = $state.raw<ApiKey | null>(null);
	let label = $state("");
	let secret = $state("");
	let problem = $state("");

	function close() {
		adding = false;
		renaming = null;
		label = secret = problem = "";
	}
	function startRename(key: ApiKey) {
		renaming = key;
		label = key.label;
		problem = "";
	}
	async function add(e: SubmitEvent) {
		e.preventDefault();
		if (!secret.trim()) return;
		try {
			await app.providers.addKey(profile.id, label, secret, true);
			close();
		} catch (error) {
			problem = explain(error);
		}
	}
	async function rename(e: SubmitEvent) {
		e.preventDefault();
		if (!renaming) return;
		try {
			await app.providers.renameKey(profile.id, renaming.id, label);
			close();
		} catch (error) {
			problem = explain(error);
		}
	}
	async function select(key: ApiKey) {
		if (key.isActive) return;
		try {
			await app.providers.selectKey(profile.id, key.id);
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
	async function remove(keyId: string) {
		try {
			await app.providers.deleteKey(profile.id, keyId);
		} catch (error) {
			showError(t("error.delete"), error);
		}
	}
</script>

<Row label={t("providers.key")} help={t(keys.length || profile.hasSecret ? "providers.keySaved" : "providers.keyMissing")}><IconButton icon="plus" label={t("providers.addKey")} onclick={() => (adding = true)} /></Row>
{#if keys.length}
	<div class="keys" role="radiogroup" aria-label={t("providers.key")}>
		{#each keys as key, i (key.id)}
			{@const name = keyLabel(key, i, t)}
			<div class="item">
				<button type="button" role="radio" aria-checked={key.isActive} class="pick sc-press sc-press-inset" onclick={() => select(key)}><Icon name={key.isActive ? "check" : "key"} small /><span>{name}</span></button>
				<IconButton icon="edit" label={t("providers.renameKeyOf", { name })} onclick={() => startRename(key)} />
				<IconButton icon="trash" label={t("providers.deleteKeyOf", { name })} onclick={() => remove(key.id)} />
			</div>
		{/each}
	</div>
{/if}
{#if adding}
	<Dialog title={t("providers.addKey")} onclose={close}>
		<form onsubmit={add}>
			<TextField label={t("providers.keyLabel")} maxlength={80} bind:value={label} />
			{#if service}
				<TextField label={t("providers.serviceAccount")} rows={5} bind:value={secret} />
			{:else}
				<TextField label={t("providers.newKey")} type="password" bind:value={secret} />
			{/if}
			{#if problem}<p class="problem" role="alert">{problem}</p>{/if}
			<div class="actions"><Button onclick={close}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!secret.trim()}>{t("common.save")}</Button></div>
		</form>
	</Dialog>
{/if}
{#if renaming}
	<Dialog title={t("providers.renameKey")} onclose={close}>
		<form onsubmit={rename}>
			<TextField label={t("providers.keyLabel")} maxlength={80} bind:value={label} />
			{#if problem}<p class="problem" role="alert">{problem}</p>{/if}
			<div class="actions"><Button onclick={close}>{t("common.cancel")}</Button><Button look="primary" type="submit">{t("common.save")}</Button></div>
		</form>
	</Dialog>
{/if}

<style>
	.keys {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding-bottom: var(--space-8);
	}
	.item {
		display: flex;
		align-items: center;
		gap: var(--space-4);
	}
	.pick {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
		min-height: var(--height-row);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		font: var(--text-body);
		text-align: left;
	}
	.pick > :global(.icon) {
		color: var(--color-text-soft);
	}
	.pick[aria-checked="true"] {
		font: var(--text-body-medium);
	}
	.pick span {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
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
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
