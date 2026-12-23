<script lang="ts" module>
	declare global {
		interface Window {
			SandcastleNotify?: { take(): string | null };
		}
	}
</script>

<script lang="ts">
	import { onMount, untrack } from "svelte";
	import type { TaskTransport } from "$/lib/ipc/transport";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Questions from "$/ui/Questions.svelte";
	import Toasts from "$/ui/Toasts.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { isDaily, parse } from "./people";
	import { createApp, provideApp } from "./state.svelte";
	import { restoreAppearance, restoreOwnThemes } from "./appearance.svelte";
	import AppShell from "./AppShell.svelte";
	import WindowButtons from "./WindowButtons.svelte";

	let { transport, preview = false }: { transport: TaskTransport; preview?: boolean } = $props();
	restoreOwnThemes();
	restoreAppearance();
	const app = provideApp(createApp(untrack(() => transport)));
	const phase = $derived(app.tasks.health?.lifecycleState);
	const ready = $derived(phase?.phase === "ready" || phase?.phase === "degraded");

	function openTarget(storyId: string, channel: string | null) {
		const target = app.story(storyId);
		if (target && isDaily(target)) return app.openPhone(storyId, channel);
		app.router.go({ page: "story", id: storyId });
		if (!channel || channel === "scene") return;
		app.setRoom(storyId, channel);
		app.openPanel("phone");
	}
	onMount(() => {
		void app.tasks.start();
		const saveFailed = () => showError(t("error.export"), "SAVE_FAILED");
		window.addEventListener("sc-save-failed", saveFailed);
		// On Android the pressed notification waits until the page asks.
		const pressed = () => {
			const target = parse(window.SandcastleNotify?.take() ?? "{}");
			if (typeof target.storyId === "string") openTarget(target.storyId, typeof target.channel === "string" ? target.channel : null);
		};
		window.addEventListener("sc-notify-open", pressed);
		pressed();
		const listening = transport.onOpen?.(({ storyId, channel }) => void (storyId && openTarget(storyId, channel)));
		return () => {
			window.removeEventListener("sc-save-failed", saveFailed);
			window.removeEventListener("sc-notify-open", pressed);
			void listening?.then(stop => stop());
			app.destroy();
		};
	});
	$effect(() => {
		if (ready) untrack(() => void app.load());
	});
	// Notifications stay quiet about the story on screen.
	$effect(() => {
		const { route } = app.router;
		if (!ready) return;
		const report = () =>
			void app.commands
				.notifySetFocusV1({ visible: !document.hidden, storyId: route.page === "story" ? route.id : route.page === "phone" ? (app.dailyOf(app.phoneHolder?.id)?.id ?? null) : null, channel: null })
				.catch(() => {});
		report();
		document.addEventListener("visibilitychange", report);
		return () => document.removeEventListener("visibilitychange", report);
	});
</script>

<svelte:head><title>Sandcastle</title></svelte:head>

{#if app.router.route.page === "diagnostics"}
	<div class="diagnostics">
		<div class="back" data-tauri-drag-region><Button onclick={() => app.router.go({ page: "settings" })}>{t("nav.back")}</Button></div>
		{#await import("$/dev/Diagnostics.svelte") then { default: Diagnostics }}
			<Diagnostics {transport} {preview} />
		{/await}
	</div>
{:else if phase?.phase === "initializationFailed"}
	<main data-tauri-drag-region>
		<EmptyState title={t("start.failed")} body={t("start.failedBody")}>
			<code>{phase.code} · {phase.message}</code>
			<Button onclick={() => app.router.go({ page: "diagnostics" })}>{t("settings.diagnostics")}</Button>
		</EmptyState>
	</main>
{:else if ready}
	<AppShell degraded={phase?.phase === "degraded"} />
{:else}
	<main data-tauri-drag-region><p role="status">{t("start.waiting")}</p></main>
{/if}
<WindowButtons />
<Questions />
<Toasts />

<style>
	main {
		display: flex;
		height: 100%;
		align-items: center;
		justify-content: center;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
	}
	code {
		font-size: var(--fs-caption);
		user-select: text;
	}
	.diagnostics {
		height: 100%;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
		overflow-y: auto;
		background: #121318;
		color: #e6e8ef;
		color-scheme: dark;
	}
	.back {
		padding: var(--space-2);
	}
	.back :global(button) {
		color: var(--text-primary);
	}
</style>
