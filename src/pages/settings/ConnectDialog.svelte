<script lang="ts">
	import { untrack } from "svelte";
	import type { LinkRemoteHostV1 } from "$/lib/bindings";
	import { allowLocalNetwork } from "$/app/link.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Fold from "./Fold.svelte";
	import LanDiscovery from "./LanDiscovery.svelte";

	/** Connects this device to another, with what that one shows under "add device". */
	let { name, hosts, onchanged, onclose }: { name: string; hosts: LinkRemoteHostV1[]; onchanged: () => Promise<void> | void; onclose: () => void } = $props();
	const { commands } = useApp();
	let clientName = $state(untrack(() => name));
	let link = $state("");
	let address = $state("");
	let place = $state("37912");
	let pairingId = $state("");
	let code = $state("");
	let byCode = $state(false);
	let busy = $state(false);
	const ready = $derived(!busy && clientName.trim() !== "");
	const whole = $derived(address.trim() && Number(place) >= 1 && Number(place) <= 65535 && pairingId.trim() && code.trim().length >= 6);

	async function pair(e: SubmitEvent, ask: () => Promise<LinkRemoteHostV1>) {
		e.preventDefault();
		if (!ready) return;
		busy = true;
		try {
			await allowLocalNetwork(commands);
			const host = await ask();
			showInfo(t("link.paired", { name: host.hostName }));
			await onchanged();
			onclose();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = false;
		}
	}
	const byLink = (e: SubmitEvent) => pair(e, () => commands.deviceLinkPairQrV1(link.trim(), clientName.trim()));
	const manually = (e: SubmitEvent) => pair(e, () => commands.deviceLinkPairManualV1({ address: address.trim(), port: Number(place), pairingId: pairingId.trim(), code: code.trim(), clientName: clientName.trim() }));
	function fill(found: string, at: number) {
		address = found;
		place = String(at);
		byCode = true;
	}
</script>

<Dialog title={t("link.clientTitle")} wide {onclose}>
	<p>{t("link.connectHelp")}</p>
	<TextField label={t("link.clientName")} bind:value={clientName} />
	<form onsubmit={byLink}>
		<TextField label={t("link.qrUriLabel")} placeholder={t("link.qrUriPlaceholder")} bind:value={link} />
		<div class="end"><Button look="primary" type="submit" disabled={!ready || !link.trim()}>{t("link.pairQrSubmit")}</Button></div>
	</form>
	<Fold title={t("link.pairManualTitle")} bind:open={byCode}>
		<form onsubmit={manually}>
			<div class="grid">
				<TextField label={t("link.address")} placeholder={t("link.addressPlaceholder")} bind:value={address} />
				<TextField label={t("link.port")} type="number" min="1" max="65535" bind:value={place} />
				<TextField label={t("link.pairingId")} bind:value={pairingId} />
				<TextField label={t("link.spake2Code")} maxlength={6} inputmode="numeric" bind:value={code} />
			</div>
			<div class="end"><Button type="submit" disabled={!ready || !whole}>{t("link.pairManualSubmit")}</Button></div>
		</form>
	</Fold>
	<LanDiscovery {hosts} disabled={busy} onapplied={onchanged} onfill={fill} />
</Dialog>

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(var(--width-tile), 1fr));
		gap: var(--space-12);
	}
	.end {
		display: flex;
		justify-content: flex-end;
	}
</style>
