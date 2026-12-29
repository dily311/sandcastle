<script lang="ts">
	import { untrack } from "svelte";
	import type { LinkRemoteHostV1 } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";

	const MAX_ADDRESSES = 16;

	let { host, onsaved, oncancel }: { host: LinkRemoteHostV1; onsaved: (host: LinkRemoteHostV1) => void; oncancel: () => void } = $props();

	const { commands } = useApp();
	let addresses = $state<string[]>(untrack(() => [...host.addresses]));
	let draft = $state("");
	let port = $state(untrack(() => String(host.port)));
	let saving = $state(false);
	let invalid = $state(false);

	const portNumber = $derived(Number(port));
	const portValid = $derived(Number.isInteger(portNumber) && portNumber >= 1 && portNumber <= 65535);
	const canSave = $derived(!saving && addresses.length > 0 && portValid);

	/** IP literals only: a URL, path, port or hostname is refused before it reaches the host list. */
	function looksLikeIp(value: string): boolean {
		const ipv4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;
		const ipv6 = /^[0-9a-f:.]+$/i;
		return ipv4.test(value) || (value.includes(":") && ipv6.test(value));
	}

	function addDraft(event: SubmitEvent) {
		event.preventDefault();
		const value = draft.trim().replace(/^\[(.*)\]$/, "$1");
		invalid = !looksLikeIp(value);
		if (invalid || addresses.length >= MAX_ADDRESSES) return;
		if (!addresses.includes(value)) addresses = [...addresses, value];
		draft = "";
	}

	function remove(address: string) {
		addresses = addresses.filter(item => item !== address);
	}

	function makePrimary(address: string) {
		addresses = [address, ...addresses.filter(item => item !== address)];
	}

	async function save() {
		if (!canSave) return;
		saving = true;
		try {
			const updated = await commands.deviceLinkUpdateHostAddressesV1({
				hostId: host.hostId,
				addresses,
				port: portNumber === host.port ? null : portNumber,
			});
			showInfo(t("link.addressesSaved", { name: updated.hostName }));
			onsaved(updated);
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			saving = false;
		}
	}
</script>

<div class="editor" role="group" aria-label={t("link.addressesTitle", { name: host.hostName })}>
	<p>{t("link.addressesHelp")}</p>
	<ol class="addresses">
		{#each addresses as address, index (address)}
			<li>
				<code>{address}</code>
				{#if index === 0}
					<span class="badge">{t("link.primaryAddress")}</span>
				{:else}
					<Button disabled={saving} onclick={() => makePrimary(address)}>{t("link.makePrimary")}</Button>
				{/if}
				<Button look="danger" disabled={saving} aria-label={t("link.removeAddress", { address })} onclick={() => remove(address)}>
					{t("link.remove")}
				</Button>
			</li>
		{/each}
	</ol>
	<form class="add" onsubmit={addDraft}>
		<TextField label={t("link.newAddress")} placeholder="100.101.102.103" bind:value={draft} oninput={() => (invalid = false)} disabled={saving} />
		<Button type="submit" disabled={saving || !draft.trim() || addresses.length >= MAX_ADDRESSES}>{t("link.addAddress")}</Button>
	</form>
	{#if invalid}
		<p class="wrong" role="alert">{t("link.addressInvalid")}</p>
	{/if}
	{#if addresses.length >= MAX_ADDRESSES}
		<p role="status">{t("link.addressesLimit")}</p>
	{/if}
	<TextField label={t("link.port")} type="number" min="1" max="65535" bind:value={port} disabled={saving} />
	<div class="actions">
		<Button disabled={saving} onclick={oncancel}>{t("common.cancel")}</Button>
		<Button look="primary" disabled={!canSave} onclick={save}>{t("common.save")}</Button>
	</div>
</div>

<style>
	.editor {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
		width: 100%;
		padding: var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.wrong {
		color: var(--color-danger-text);
	}
	.addresses {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		list-style: none;
	}
	.addresses li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-8);
	}
	code {
		flex: 1;
		min-width: 0;
		font: var(--text-code);
		overflow-wrap: anywhere;
	}
	.badge {
		display: inline-flex;
		align-items: center;
		min-height: var(--height-badge);
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
		font: var(--text-caption-medium);
	}
	.add {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--space-8);
	}
	.add > :global(label) {
		flex: 1 1 var(--width-tile);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
