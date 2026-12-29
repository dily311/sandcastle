<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { disconnectRemote } from "./link.svelte";
	import { useApp } from "./state.svelte";

	let { onDisconnect }: { onDisconnect?: () => Promise<void> | void } = $props();

	const app = useApp();
	const info = $derived(app.transport.remoteInfo ?? null);
	const status = $derived(app.connectionState);
	let disconnecting = $state(false);

	const message = $derived.by(() => {
		if (!info) return "";
		if (status === "reconnecting") return t("link.remote.reconnecting", { name: info.hostName });
		if (status === "disconnected") return t("link.remote.disconnected", { name: info.hostName });
		return t("link.remote.connected", { name: info.hostName });
	});

	async function leave() {
		if (disconnecting) return;
		disconnecting = true;
		try {
			if (onDisconnect) await onDisconnect();
			else await disconnectRemote();
		} catch (error) {
			showError(t("error.load"), error);
			disconnecting = false;
		}
	}
</script>

{#if info}
	<div
		class="remote-banner"
		class:warn={status !== "connected"}
		role="region"
		aria-label={t("link.remote.bannerLabel")}
	>
		<div class="meta">
			<Icon name="cloud" small />
			<span class="text" role="status">{message}</span>
			<span class="badge">{t(`link.role.${info.role}`)}</span>
		</div>
		<Button disabled={disconnecting} onclick={leave}>
			{info.mode === "app" ? t("link.remote.backToLocal") : t("link.remote.disconnect")}
		</Button>
	</div>
{/if}

<style>
	.remote-banner {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8) var(--space-12);
		padding: var(--space-6) var(--space-16);
		border-bottom: var(--stroke-thin) solid var(--color-line);
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
	}
	.remote-banner.warn {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.meta {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-8);
		min-width: 0;
	}
	.text {
		font: var(--text-caption-strong);
	}
	.badge {
		display: inline-flex;
		align-items: center;
		min-height: var(--height-badge);
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-card);
		color: var(--color-text);
		font: var(--text-caption-medium);
	}
</style>
