<script lang="ts">
	import { installAndroidBridge } from "./androidBridge";
	import { ask } from "$/ui/asking.svelte";
	import { platformOf } from "./music";
	import { connectMusicWidget, guardMusicWidget } from "./musicWidgetHost.svelte";
	import SongActions from "./SongActions.svelte";
	import { onMount, untrack } from "svelte";
	import type { TaskTransport } from "$/lib/ipc/transport";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Questions from "$/ui/Questions.svelte";
	import Toasts from "$/ui/Toasts.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { isDaily, parse } from "./people";
	import { registerAmbiguousResyncHandler } from "./link.svelte";
	import { createApp, provideApp } from "./state.svelte";
	import { effectiveNoticePlace, restoreForCurrentNamespace } from "./appearance.svelte";
	import AppShell from "./AppShell.svelte";
	import { watchBurst } from "$/lib/design/themes/terminal/burst";
	import WindowButtons from "./WindowButtons.svelte";

	let { transport, onDisconnect }: { transport: TaskTransport; onDisconnect?: () => Promise<void> | void } = $props();
	installAndroidBridge();
	void restoreForCurrentNamespace();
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
	async function openEnvelope(slot: number, characterId: string, live: () => boolean) {
		const rooms = await app.commands.shimejiEnvelopeOpenV1(slot, characterId);
		if (!live() || !rooms.length) return;
		let room = rooms[0];
		if (rooms.length > 1) {
			const choices = rooms.map(({ storyId }, i) => (i + 1) + " · " + (app.story(storyId ?? "")?.title ?? t("shimeji.open")));
			const choice = await ask({ kind: "choose", title: t("shimeji.open"), choices });
			if (!choice || !live()) return;
			room = rooms[choices.indexOf(choice)];
			const current = await app.commands.shimejiEnvelopeOpenV1(slot, characterId);
			if (!live() || !current.some(r => r.storyId === room.storyId && r.channel === room.channel)) return;
		}
		if (room.storyId && room.channel && app.story(room.storyId)) openTarget(room.storyId, room.channel);
	}
	onMount(watchBurst);
	let widgetSongs = $state<SongActions>();
	onMount(() => connectMusicWidget(app, () => widgetSongs));
	$effect(() => guardMusicWidget(app));
	onMount(() => {
		registerAmbiguousResyncHandler(() => app.resyncRemote());
		void app.tasks.start();
		const saveFailed = () => showError(t("error.export"), "SAVE_FAILED");
		window.addEventListener("sc-save-failed", saveFailed);
		// On Android the pressed notification waits until the page asks.
		let taking = false, queued = false, disposed = false;
		const pressed = async () => {
			if (taking) { queued = true; return; }
			taking = true;
			try {
				do {
					queued = false;
					const target = parse((await window.SandcastleNotify?.take()) ?? "{}");
					if (!disposed && typeof target.storyId === "string") openTarget(target.storyId, typeof target.channel === "string" ? target.channel : null);
				} while (queued && !disposed);
			} finally {
				taking = false;
			}
		};
		window.addEventListener("sc-notify-open", pressed);
		pressed();
		const listening = transport.onOpen?.(({ storyId, channel }) => {
			if (storyId) openTarget(storyId, channel);
			else if (!transport.remote && platformOf() === "windows") {
				const friend = /^shimeji:open:([0-3]):(.+)$/.exec(channel ?? "");
				if (friend) void openEnvelope(Number(friend[1]), friend[2], () => !disposed).catch(error => showError(t("shimeji.title"), error));
			}
		});
		return () => {
			disposed = true;
			registerAmbiguousResyncHandler(null);
			window.removeEventListener("sc-save-failed", saveFailed);
			window.removeEventListener("sc-notify-open", pressed);
			void listening?.then(stop => stop());
			app.destroy();
		};
	});
	$effect(() => {
		if (ready) untrack(() => {
			void app.load();
			if (!transport.remote && transport.window && platformOf() === "windows" && phase?.phase === "ready") {
				void app.commands.shimejiSettingsGetV1().catch(error => showError(t("shimeji.title"), error));
			}
		});
	});
	// Notifications stay quiet about the story on screen.
	$effect(() => {
		const { page: route } = app.router;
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

{#if phase?.phase === "initializationFailed"}
	<main data-tauri-drag-region>
		<EmptyState title={t("start.failed")} body={t("start.failedBody")}>
			<code>{phase.code} · {phase.message}</code>
		</EmptyState>
	</main>
{:else if ready}
	<SongActions bind:this={widgetSongs} />
	<AppShell degraded={phase?.phase === "degraded"} {onDisconnect} />
{:else}
	<main data-tauri-drag-region><p role="status">{t("start.waiting")}</p></main>
{/if}
<WindowButtons only={app.router.settings && ready ? "seen" : undefined} />
<!-- The settings have their own, because nothing outside them can be pressed. -->
{#if !app.router.settings || !ready}
	<Questions />
	<Toasts place={effectiveNoticePlace(app.settings)} />
{/if}

<style>
	main {
		display: flex;
		height: 100%;
		align-items: center;
		justify-content: center;
		padding: var(--safe-top) var(--safe-right) var(--safe-bottom) var(--safe-left);
	}
	code {
		font: var(--text-caption);
		user-select: text;
	}
</style>
