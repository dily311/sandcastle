<script lang="ts">
	import type { LinkDiscoveredHostV1, LinkRemoteHostV1 } from "$/lib/bindings";
	import { allowLocalNetwork } from "$/app/link.svelte";
	import { useApp } from "$/app/state.svelte";
	import { mergeLanAddresses } from "./lanAddresses";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";

	const MIN_PREFIX = 16;

	let {
		hosts,
		disabled = false,
		onapplied,
		onfill,
	}: {
		hosts: LinkRemoteHostV1[];
		disabled?: boolean;
		onapplied: () => Promise<void> | void;
		onfill: (address: string, port: number) => void;
	} = $props();

	const { commands } = useApp();
	let found = $state.raw<LinkDiscoveredHostV1[] | null>(null);
	let searching = $state(false);
	let applying = $state<string | null>(null);

	/** mDNS only suggests where to look; the saved SPKI pin still decides who answers. */
	function savedMatch(item: LinkDiscoveredHostV1): LinkRemoteHostV1 | undefined {
		const prefix = item.spkiPrefix.toLowerCase();
		if (prefix.length < MIN_PREFIX) return undefined;
		return hosts.find(host => host.spkiSha256Hex.toLowerCase().startsWith(prefix));
	}

	function upToDate(item: LinkDiscoveredHostV1, host: LinkRemoteHostV1): boolean {
		const saved = new Set(host.addresses.map(a => a.toLowerCase()));
		return host.port === item.port && item.addresses.every(address => saved.has(address.toLowerCase()));
	}

	async function search() {
		if (searching) return;
		searching = true;
		try {
			await allowLocalNetwork(commands);
			found = await commands.deviceLinkDiscoverLanV1();
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			searching = false;
		}
	}

	/** What mDNS suggests is saved only where the pinned host itself answers; the saved place is never touched first. */
	async function apply(item: LinkDiscoveredHostV1, host: LinkRemoteHostV1) {
		if (applying) return;
		applying = host.hostId;
		try {
			const answered: string[] = [];
			let silence: unknown = null;
			for (const address of item.addresses) {
				try {
					await commands.deviceLinkProbeHostAddressV1(host.hostId, address, item.port);
					answered.push(address);
				} catch (error) {
					silence ??= error;
				}
			}
			if (!answered.length) {
				showError(t("link.addressesRolledBack", { name: host.hostName }), silence);
				return;
			}
			const addresses = mergeLanAddresses(host.addresses, answered);
			const kept = new Set(addresses.map(a => a.toLowerCase()));
			if (!answered.some(a => kept.has(a.toLowerCase()))) {
				showError(t("link.addressesFull", { name: host.hostName }), "");
				return;
			}
			const updated = await commands.deviceLinkUpdateHostAddressesV1({
				hostId: host.hostId,
				addresses,
				port: item.port !== host.port ? item.port : null,
			});
			showInfo(t("link.addressesVerified", { name: updated.hostName }));
			await onapplied();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			applying = null;
		}
	}

	function fill(item: LinkDiscoveredHostV1) {
		const address = item.addresses[0];
		if (!address) return;
		onfill(address, item.port);
		showInfo(t("link.discoverFilled"));
	}
</script>

<section class="discover" aria-labelledby="lan-discover-title">
	<div class="head">
		<h4 id="lan-discover-title">{t("link.discoverTitle")}</h4>
		<Button disabled={disabled || searching} onclick={search}>{searching ? t("link.discovering") : t("link.discover")}</Button>
	</div>
	<p>{t("link.discoverHelp")}</p>
	{#if found && !found.length}
		<p role="status">{t("link.discoverNone")}</p>
	{:else if found}
		<ul class="found">
			{#each found as item (`${item.spkiPrefix}:${item.port}`)}
				{@const host = savedMatch(item)}
				<li>
					<div class="info">
						<div class="row">
							<b>{item.hostName}</b>
							{#if host}
								<span class="badge">{t("link.discoverSaved")}</span>
							{/if}
						</div>
						<code>{item.addresses.join(", ")}:{item.port}</code>
					</div>
					{#if host && upToDate(item, host)}
						<span class="sub">{t("link.discoverUpToDate")}</span>
					{:else if host}
						<Button look="primary" disabled={disabled || applying !== null} onclick={() => apply(item, host)}>{t("link.discoverApply")}</Button>
					{:else}
						<Button disabled={disabled || !item.addresses.length} onclick={() => fill(item)}>{t("link.discoverFill")}</Button>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	.discover {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
		padding: var(--space-12) 0;
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.head,
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.row {
		justify-content: flex-start;
		gap: var(--space-6);
	}
	h4 {
		margin: 0;
		color: var(--color-text);
		font: var(--text-body-medium);
	}
	p,
	.sub {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.found {
		display: flex;
		flex-direction: column;
		list-style: none;
	}
	.found li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8) var(--space-16);
		padding: var(--space-10) 0;
	}
	.found li + li {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.info {
		display: flex;
		flex: 1 1 var(--width-tile);
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
	b {
		font: var(--text-body-medium);
	}
	code {
		color: var(--color-text-soft);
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
</style>
