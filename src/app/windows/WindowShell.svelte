<script lang="ts">
	// 메신저·대화방 창의 바탕 (5-I, ADR-037): 메인 셸보다 가볍게 — 테마·설정·기능·라이브러리만 불러온다.
	// 위젯·자동 동기화·업데이트 확인·Android 처리는 메인 창 몫.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ConfirmHost, ImageViewerHost, installImageZoom, Spinner, Toasts } from "$shared/ui";
	import { theme } from "$app/theme.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { library } from "$features/character/library.svelte";
	import { captureGlobalErrors, logs } from "$shared/stores/log.svelte";
	import PluginOff from "$app/PluginOff.svelte";
	import MessengerWindow from "./MessengerWindow.svelte";
	import ChatWindow from "./ChatWindow.svelte";
	import type { WindowKind } from "./windowKind";
	import WindowTitlebar from "./WindowTitlebar.svelte";
	import { shouldDrag } from "./dragAnywhere";
	import { shortcuts } from "$app/shortcuts.svelte";

	// 프레임 없는 창이면 빈 곳 어디든 잡아 끈다 (5-J-1)
	async function dragFrom(e: MouseEvent) {
		if (!__IS_TAURI__ || e.button !== 0 || e.detail > 1 || !theme.setting.isFrameless) return;
		if (!shouldDrag(e.target as Element)) return;
		const { getCurrentWindow } = await import("@tauri-apps/api/window");
		void getCurrentWindow().startDragging();
	}
	import { phone, lookup } from "$features/phone/phone.svelte";

	let { win }: { win: WindowKind } = $props();
	let ready = $state(false);
	// 대화방 창 제목 = 상대 이름 (없으면 대화 제목)
	const chatTitle = $derived.by(() => {
		if (win.kind !== "chat" || !ready) return null;
		const c = library.conversation(win.conv);
		return c ? (lookup(phone.contactOf(c))?.name ?? c.title) : null;
	});

	onMount(() => installImageZoom());
	onMount(async () => {
		captureGlobalErrors();
		await theme.init().catch((e) => logs.error("app", String(e)));
		await Promise.all([appSetting.load().catch((e) => logs.error("app", String(e))), plugins.load().catch((e) => logs.error("app", String(e)))]);
		await library.load().catch((e) => logs.error("app", String(e)));
		ready = true;
	});
</script>

<!-- 메신저·대화방 창에서는 몰래 보내기 단축키만 (5-L-3) -->
<svelte:window onkeydown={(e) => shortcuts.handle(e, ["chat.silentSend"])} />
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<main class="win sc-messenger-window" onmousedown={dragFrom}>
	<WindowTitlebar title={win.kind === "messenger" ? $_("phoneUi.appMessages") : (chatTitle ?? $_("phoneUi.appMessages"))} />
	{#if !ready}
		<div class="center"><Spinner label={$_("boot.loadingLibrary")} /></div>
	{:else if !plugins.on("phone")}
		<PluginOff id="phone" name={$_("settings.tabs.phone")} />
	{:else if win.kind === "messenger"}
		<MessengerWindow />
	{:else}
		<ChatWindow convId={win.conv} />
	{/if}
</main>
<Toasts />
<ConfirmHost />
<ImageViewerHost />

<style>
	.win {
		display: flex;
		flex-direction: column;
		width: 100vw;
		height: 100vh;
		overflow: hidden;
		background: var(--bg);
		color: var(--text);
	}
	.center {
		display: grid;
		place-items: center;
		flex: 1;
	}
</style>
