<script lang="ts">
	import type { LinkPairingV1 } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { fittingQrSvg } from "$/lib/qr";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Tabs from "$/ui/Tabs.svelte";

	type PairTab = "app" | "browser" | "manual";

	let {
		pairing,
		addresses,
		port,
		oncancel,
		onclose,
	}: {
		pairing: LinkPairingV1;
		addresses: string[];
		port: number;
		oncancel: () => Promise<void> | void;
		onclose: () => void;
	} = $props();

	let tab = $state<PairTab>("app");
	let browserIndex = $state(0);
	let cancelling = $state(false);
	let now = $state(Date.now());

	$effect(() => {
		now = Date.now();
		const timer = setInterval(() => {
			now = Date.now();
		}, 1000);
		return () => clearInterval(timer);
	});

	const expiresAt = $derived(Number(pairing.expiresAtMs) || 0);
	const remainingSecs = $derived(Math.max(0, Math.ceil((expiresAt - now) / 1000)));
	const expired = $derived(expiresAt > 0 && remainingSecs <= 0);
	const countdown = $derived(`${Math.floor(remainingSecs / 60)}:${String(remainingSecs % 60).padStart(2, "0")}`);

	const appQr = $derived(fittingQrSvg(pairing.qrUri));
	const activeBrowserUrl = $derived(pairing.browserUrls[browserIndex] ?? pairing.browserUrls[0] ?? "");
	const shortBrowserUrls = $derived([...new Set(pairing.browserUrls.map(url => url.split("#")[0] ?? url))]);
	const browserQr = $derived(activeBrowserUrl ? fittingQrSvg(activeBrowserUrl) : null);

	const tabs = $derived<{ value: PairTab; label: string; icon: "phone" | "cast" | "code" }[]>([
		{ value: "app", label: t("link.tabAppQr"), icon: "phone" },
		{ value: "browser", label: t("link.tabBrowser"), icon: "cast" },
		{ value: "manual", label: t("link.tabManual"), icon: "code" },
	]);

	async function copyText(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			showInfo(t("link.copied"));
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function cancel() {
		if (cancelling) return;
		cancelling = true;
		try {
			await oncancel();
		} finally {
			cancelling = false;
		}
	}
</script>

<Dialog title={t("link.pairDialogTitle")} wide {onclose}>
	<div class="meta" role="status" class:expired>
		{#if expired}
			<span>{t("link.expired")}</span>
		{:else}
			<span>{t("link.expiresIn", { time: countdown })}</span>
		{/if}
	</div>

	<Tabs label={t("link.pairTabs")} {tabs} value={tab} onchange={next => (tab = next)} />

	{#if tab === "app"}
		<div class="panel" role="tabpanel">
			<p>{t("link.appQrHelp")}</p>
			{#if appQr}
				<div class="qr-frame">
					<svg class="qr" viewBox={appQr.viewBox} role="img" aria-label={t("link.qrCodeAlt")} shape-rendering="crispEdges">
						<path d={appQr.path} fill="currentColor" />
					</svg>
				</div>
			{:else}
				<p class="notice" role="status">{t("link.qrTooLong")}</p>
			{/if}
			<div class="copy-row">
				<code class="uri">{pairing.qrUri}</code>
				<Button onclick={() => copyText(pairing.qrUri)}>{t("link.copyUri")}</Button>
			</div>
		</div>
	{:else if tab === "browser"}
		<div class="panel" role="tabpanel">
			<p>{t("link.browserShortHelp")}</p>
			<div class="code-box">
				<span class="label">{t("link.browserCode")}</span>
				<strong class="spake-code" data-testid="browser-code">{pairing.browserCode}</strong>
				<Button onclick={() => copyText(pairing.browserCode)}>{t("link.copy")}</Button>
			</div>
			{#if shortBrowserUrls.length}
				<ul class="url-list" aria-label={t("link.browserShortAddresses")}>
					{#each shortBrowserUrls as url (url)}
						<li class="copy-row">
							<code class="uri" data-testid="browser-short-url">{url}</code>
							<Button onclick={() => copyText(url)}>{t("link.copyUrl")}</Button>
						</li>
					{/each}
				</ul>
			{/if}
			<p>{t("link.browserQrHelp")}</p>
			{#if activeBrowserUrl}
				{#if browserQr}
					<div class="qr-frame">
						<svg class="qr" viewBox={browserQr.viewBox} role="img" aria-label={t("link.qrCodeAlt")} shape-rendering="crispEdges">
							<path d={browserQr.path} fill="currentColor" />
						</svg>
					</div>
				{:else}
					<p class="notice" role="status">{t("link.qrTooLong")}</p>
				{/if}
				<ul class="url-list">
					{#each pairing.browserUrls as url, index (url)}
						<li class="copy-row" class:picked={index === browserIndex}>
							<button type="button" class="url-pick sc-press" onclick={() => (browserIndex = index)}>
								<code class="uri">{url}</code>
							</button>
							<Button onclick={() => copyText(url)}>{t("link.copyUrl")}</Button>
						</li>
					{/each}
				</ul>
			{:else}
				<p>{t("link.noBrowserUrls")}</p>
			{/if}
			<p class="notice" role="note">{t("link.browserTofuNote")}</p>
		</div>
	{:else}
		<div class="panel" role="tabpanel">
			<p>{t("link.manualHelp")}</p>
			<div class="code-box">
				<span class="label">{t("link.spake2Code")}</span>
				<strong class="spake-code" data-testid="spake2-code">{pairing.manualSpake2Code}</strong>
			</div>
			<dl class="details">
				<div>
					<dt>{t("link.pairingId")}</dt>
					<dd class="copy-row">
						<code class="uri">{pairing.pairingId}</code>
						<Button onclick={() => copyText(pairing.pairingId)}>{t("link.copy")}</Button>
					</dd>
				</div>
				<div>
					<dt>{t("link.hostAddresses")}</dt>
					<dd><code>{addresses.join(", ") || "-"}</code></dd>
				</div>
				<div>
					<dt>{t("link.port")}</dt>
					<dd><code>{port}</code></dd>
				</div>
			</dl>
		</div>
	{/if}

	<div class="actions">
		<Button look="danger" disabled={cancelling} onclick={cancel}>{t("link.cancelPairing")}</Button>
		<Button onclick={onclose}>{t("common.close")}</Button>
	</div>
</Dialog>

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.meta {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		color: var(--color-text);
		font: var(--text-caption-medium);
	}
	.meta.expired {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.panel {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.qr-frame {
		display: flex;
		align-items: center;
		justify-content: center;
		align-self: center;
		width: min(100%, var(--width-side));
		aspect-ratio: 1;
		padding: var(--space-8);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-card);
		background-color: var(--color-field);
		color: var(--color-text);
	}
	.qr {
		width: 100%;
		height: 100%;
		display: block;
	}
	.copy-row {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	.uri {
		flex: 1;
		min-width: 0;
		padding: var(--space-8) var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		color: var(--color-text);
		font: var(--text-code);
		overflow-wrap: anywhere;
	}
	.url-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		list-style: none;
	}
	.url-pick {
		flex: 1;
		min-width: 0;
		border-radius: var(--radius-control);
	}
	.picked .uri {
		box-shadow: 0 0 0 var(--stroke-thin) var(--color-accent-text);
	}
	.notice {
		padding: var(--space-10) var(--space-12);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.code-box {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-6);
		padding: var(--space-16);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
	}
	.label {
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	.spake-code {
		color: var(--color-text);
		font: var(--text-page);
		letter-spacing: var(--space-4);
	}
	.details {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
		margin: 0;
	}
	.details > div {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	dt {
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	dd {
		margin: 0;
	}
	code {
		font: var(--text-code);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
