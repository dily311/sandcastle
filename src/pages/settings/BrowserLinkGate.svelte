<script lang="ts">
	import { onMount } from "svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import {
		fetchBrowserBootstrap,
		parseBrowserPairingHash,
		pollBrowserPair,
		submitBrowserPair,
		writeStoredBrowserCsrf,
		type ParsedBrowserHashPair,
	} from "$/lib/ipc/remoteTransport";
	import type { RemoteSessionInfo } from "$/lib/ipc/transport";
	import Button from "$/ui/Button.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { formatCountdown } from "./transferFormat";

	let {
		initialHashPair = null,
		disconnectedReason = null,
		onAuthenticated,
		fetchImpl = fetch,
		pollIntervalMs = 1500,
	}: {
		initialHashPair?: ParsedBrowserHashPair | null;
		disconnectedReason?: string | null;
		onAuthenticated: (result: { bootstrap: RemoteSessionInfo; csrfToken: string }) => void | Promise<void>;
		fetchImpl?: typeof fetch;
		pollIntervalMs?: number;
	} = $props();

	let clientName = $state(defaultBrowserName());
	let shortCode = $state("");
	let pastedLink = $state("");
	let pasteOpen = $state(false);
	let stage = $state<"form" | "submitting" | "waiting" | "rejected" | "expired">("form");
	let errorMessage = $state<string | null>(null);
	let pending = $state.raw<{ requestId: string; pollSecret: string; expiresAtMs: number } | null>(null);
	let nowMs = $state(Date.now());
	let destroyed = false;

	const countdown = $derived(pending ? formatCountdown(String(pending.expiresAtMs), nowMs) : null);
	const shortCodeValid = $derived(/^\d{6}$/.test(shortCode.trim()));
	const pastedPair = $derived(pasteOpen ? parsePastedLink(pastedLink) : null);
	const canSubmit = $derived(stage !== "submitting" && (pasteOpen ? pastedPair !== null : shortCodeValid));

	function parsePastedLink(raw: string): ParsedBrowserHashPair | null {
		const hash = raw.trim().split("#").slice(1).join("#");
		return hash ? parseBrowserPairingHash(hash) : null;
	}

	function defaultBrowserName(): string {
		const ua = typeof navigator !== "undefined" ? navigator.userAgent : "";
		if (/Android/i.test(ua)) return "Android Browser";
		if (/iPhone|iPad/i.test(ua)) return "iOS Browser";
		return "Web Browser";
	}

	let submits = 0;
	let polling: AbortController | null = null;

	function stopPolling() {
		polling?.abort();
		polling = null;
	}

	async function startPair(code: string, pairingId?: string) {
		const trimmedCode = code.trim();
		if (!trimmedCode) return;
		stopPolling();
		const mine = ++submits;
		pending = null;
		stage = "submitting";
		errorMessage = null;
		try {
			const res = await submitBrowserPair(
				{
					pairingId,
					code: trimmedCode,
					clientName: clientName.trim() || undefined,
				},
				fetchImpl,
			);
			if (destroyed || mine !== submits) return;
			pending = {
				requestId: res.requestId,
				pollSecret: res.pollSecret,
				expiresAtMs: res.expiresAtMs,
			};
			stage = "waiting";
			beginPolling(pending);
		} catch (error) {
			if (destroyed || mine !== submits) return;
			errorMessage = explain(error);
			stage = "form";
		}
	}

	/** One poll at a time: the next is asked for only after the last answered. */
	function beginPolling(request: { requestId: string; pollSecret: string }) {
		stopPolling();
		const controller = new AbortController();
		polling = controller;
		const { signal } = controller;
		const mine = submits;
		const live = () => !signal.aborted && !destroyed && pending?.requestId === request.requestId;
		let timer: ReturnType<typeof setTimeout> | undefined;
		signal.addEventListener("abort", () => clearTimeout(timer));
		const next = () => {
			if (live()) timer = setTimeout(() => void pollOnce(), pollIntervalMs);
		};
		const pollOnce = async () => {
			if (!live()) return;
			let result;
			try {
				result = await pollBrowserPair(request.requestId, request.pollSecret, fetchImpl, signal);
			} catch (error) {
				if (!live()) return;
				stopPolling();
				errorMessage = explain(error);
				pending = null;
				stage = "form";
				return;
			}
			if (!live()) return;
			if (result.status === "approved" && result.csrfToken) {
				clearTimeout(timer);
				pending = null;
				// Cancel stays possible until the session is handed over: it aborts this signal.
				const kept = () => !destroyed && !signal.aborted && submits === mine;
				try {
					const bootstrap = await fetchBrowserBootstrap(fetchImpl);
					if (!kept()) return;
					stopPolling();
					writeStoredBrowserCsrf(result.csrfToken);
					await onAuthenticated({ bootstrap, csrfToken: result.csrfToken });
				} catch (error) {
					if (!kept()) return;
					stopPolling();
					errorMessage = explain(error);
					stage = "form";
				}
				return;
			}
			if (result.status === "rejected" || result.status === "expired") {
				stopPolling();
				pending = null;
				stage = result.status;
				return;
			}
			next();
		};
		next();
	}

	function handleSubmit(event: SubmitEvent) {
		event.preventDefault();
		if (!canSubmit) return;
		if (pasteOpen && pastedPair) void startPair(pastedPair.code, pastedPair.pairingId);
		else void startPair(shortCode);
	}

	function resetForm() {
		stopPolling();
		submits++;
		pending = null;
		errorMessage = null;
		stage = "form";
	}

	onMount(() => {
		if (initialHashPair) void startPair(initialHashPair.code, initialHashPair.pairingId);
		return () => {
			destroyed = true;
			stopPolling();
		};
	});

	$effect(() => {
		if (stage !== "waiting" || !pending) return;
		const tick = setInterval(() => {
			nowMs = Date.now();
		}, 1000);
		return () => clearInterval(tick);
	});
</script>

<main class="gate" data-region="main">
	<section class="card" aria-labelledby="browser-gate-title">
		<header class="head">
			<h1 id="browser-gate-title">{t("link.browserGate.title")}</h1>
			<p class="subtitle">{t("link.browserGate.subtitle")}</p>
		</header>

		{#if disconnectedReason && stage === "form" && !errorMessage}
			<p class="notice" role="status">{t("link.browserGate.disconnected")}</p>
		{/if}

		{#if errorMessage}
			<p class="notice warn" role="alert">{errorMessage}</p>
		{/if}

		{#if stage === "waiting"}
			<div class="waiting" role="status">
				<h2>{t("link.browserGate.waitingTitle")}</h2>
				<p>{t("link.browserGate.waitingBody")}</p>
				{#if countdown}
					<p class="countdown" class:expired={countdown.expired}>
						{countdown.expired ? t("link.expired") : t("link.expiresIn", { time: countdown.text })}
					</p>
				{/if}
				<div class="actions">
					<Button onclick={resetForm}>{t("link.browserGate.cancel")}</Button>
				</div>
			</div>
		{:else if stage === "rejected"}
			<div class="waiting" role="alert">
				<p class="notice warn">{t("link.browserGate.rejected")}</p>
				<div class="actions">
					<Button look="primary" onclick={resetForm}>{t("link.browserGate.retry")}</Button>
				</div>
			</div>
		{:else if stage === "expired"}
			<div class="waiting" role="alert">
				<p class="notice warn">{t("link.browserGate.expired")}</p>
				<div class="actions">
					<Button look="primary" onclick={resetForm}>{t("link.browserGate.retry")}</Button>
				</div>
			</div>
		{:else}
			<form class="form" onsubmit={handleSubmit}>
				{#if pasteOpen}
					<TextField
						label={t("link.browserGate.pasteLink")}
						placeholder="https://192.168.0.10:37912/#p=…"
						bind:value={pastedLink}
						disabled={stage === "submitting"}
					/>
				{:else}
					<p class="hint">{t("link.browserGate.codeHelp")}</p>
					<TextField
						label={t("link.browserGate.shortCode")}
						bind:value={shortCode}
						inputmode="numeric"
						maxlength={6}
						autocomplete="one-time-code"
						disabled={stage === "submitting"}
					/>
				{/if}
				<TextField label={t("link.clientName")} bind:value={clientName} disabled={stage === "submitting"} />
				<div class="actions">
					<Button disabled={stage === "submitting"} onclick={() => (pasteOpen = !pasteOpen)}>
						{pasteOpen ? t("link.browserGate.useShortCode") : t("link.browserGate.usePasteLink")}
					</Button>
					<Button look="primary" type="submit" disabled={!canSubmit}>
						{stage === "submitting" ? t("link.browserGate.submitting") : t("link.browserGate.connectSubmit")}
					</Button>
				</div>
			</form>
		{/if}

		<p class="note" role="note">{t("link.browserTofuNote")}</p>
	</section>
</main>

<style>
	.gate {
		display: flex;
		min-height: 100%;
		align-items: center;
		justify-content: center;
		padding: var(--space-24);
		background-color: var(--color-canvas);
	}
	.card {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
		width: min(100%, var(--width-dialog));
		padding: var(--space-24);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-dialog);
		background-color: var(--color-card);
	}
	.head {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
	}
	h1 {
		margin: 0;
		color: var(--color-text);
		font: var(--text-page);
	}
	h2 {
		margin: 0;
		color: var(--color-text);
		font: var(--text-body-strong);
	}
	.subtitle,
	.hint,
	.waiting p {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.form,
	.waiting {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.notice {
		margin: 0;
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
		font: var(--text-caption-medium);
	}
	.notice.warn {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.countdown {
		color: var(--color-text);
		font: var(--text-caption-strong);
	}
	.countdown.expired {
		color: var(--color-danger-text);
	}
	.note {
		margin: 0;
		padding-top: var(--space-12);
		border-top: var(--stroke-thin) solid var(--color-line);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
