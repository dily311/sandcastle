<script lang="ts">
	import BottomNav from "./BottomNav.svelte";
	import { edgeOf, swipeOf } from "./gesture";
	import { announcer } from "$shared/stores/announce.svelte";
	import { shortcuts } from "./shortcuts.svelte";
	import CommandPalette from "./CommandPalette.svelte";
	import { checkOnStart } from "./updateCheck";
	import { watchAutoSync } from "./autoSync.svelte";
	import { onMount } from "svelte";
	import { ConfirmHost, ImageViewerHost, installImageZoom, Spinner, Toasts } from "$shared/ui";
	import { library } from "$features/character/library.svelte";
	import CharacterPage from "$features/character/CharacterPage.svelte";
	import { captureGlobalErrors, logs } from "$shared/stores/log.svelte";
	import { lastRoute, nav, saveLastRoute } from "./nav.svelte";
	import { theme } from "./theme.svelte";
	import Titlebar from "./Titlebar.svelte";
	import Sidebar from "./Sidebar.svelte";
	import DropLayer from "./DropLayer.svelte";
	import ExportPicker from "./ExportPicker.svelte";
	import { layout } from "./layout.svelte";
	import SettingsPage from "$features/settings/SettingsPage.svelte";
	import PersonaPage from "$features/persona/PersonaPage.svelte";
	import PhonePage from "$features/phone/PhonePage.svelte";
	import GamePage from "$features/game/GamePage.svelte";
	import LorebookPage from "$features/lorebook/LorebookPage.svelte";
	import { fade, fly } from "$shared/motion"; // 움직임 줄이기를 따름 (5-C-3-3)
	import { panel } from "./panel.svelte";
	import { recoverInterruptedChats } from "$features/character/recovery";
	import { plugins } from "$shared/stores/plugins.svelte";
	import PluginOff from "./PluginOff.svelte";
	import PluginHost from "$features/community/PluginHost.svelte";
	import ImagesPage from "$features/images/ImagesPage.svelte";
	import HomePage from "$features/home/HomePage.svelte";
	import { watchTaskErrors } from "$shared/stores/taskLog";
	import { watchNotifySound } from "./notifySound";
	import { watchSyncProgress } from "./syncProgress.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { _ } from "svelte-i18n";

	let ready = $state(false);
	let bootKey = $state<"preparing" | "loadingTheme" | "loadingSettings" | "loadingLibrary">("preparing");

	// 모바일: 다른 화면으로 가면 서랍과 패널 시트를 닫음
	$effect(() => {
		void nav.current;
		layout.closeDrawer();
		panel.closeSheet();
	});

	// 모바일: 화면 왼쪽 끝에서 오른쪽으로 쓸면 서랍 열기
	/** 손가락으로 쓰는 좁은 화면 (휴대폰) — 마우스로 쓰는 좁은 데스크톱 창은 사이드바 서랍 그대로 */
	const touchPhone = typeof matchMedia !== "undefined" && matchMedia("(pointer: coarse)").matches;
	/** 목록 단계의 화면인가 — 대화방·게임 플레이·편집 화면은 아님 (하단 탐색을 보일지) */
	const listLevel = $derived.by(() => {
		const r = nav.current as { page: string; convId?: string; sessionId?: string; edit?: unknown };
		return !r.convId && !r.sessionId && !r.edit;
	});
	const showBottomNav = $derived((layout.mobile || (touchPhone && layout.narrow)) && listLevel);

	// 가장자리에서 안쪽으로 쓸기 (5-C-4-1): 왼쪽 → 서랍(사이드바), 오른쪽 → 오른쪽 패널. 좁은 화면에서만
	let swipe: { x: number; y: number; edge: "left" | "right" } | null = null;
	function touchStart(e: TouchEvent) {
		const t = e.touches[0];
		const edge = layout.narrow && !layout.drawer && !panel.open ? edgeOf(t.clientX, window.innerWidth) : null;
		swipe = edge ? { x: t.clientX, y: t.clientY, edge } : null;
	}
	function touchMove(e: TouchEvent) {
		if (!swipe) return;
		const t = e.touches[0];
		const dir = swipeOf(swipe, { x: t.clientX, y: t.clientY });
		if (swipe.edge === "left" && dir === "right") {
			layout.drawer = true;
			swipe = null;
		} else if (swipe.edge === "right" && dir === "left" && panel.tabs.length) {
			panel.toggle();
			swipe = null;
		}
	}

	// 모든 그림은 눌러서 크게 보기 (링크·버튼 안의 그림은 제외, 이유는 imageZoom.ts)
	onMount(() => installImageZoom());

	$effect(() => {
		const r = nav.current;
		if (ready) saveLastRoute(r);
	});

	onMount(async () => {
		captureGlobalErrors();
		bootKey = "loadingTheme";
		await theme.init().catch((e) => logs.error("app", String(e)));
		logs.info("app", $_("boot.started"));
		bootKey = "loadingSettings";
		await Promise.all([
			appSetting.load().catch((e) => logs.error("app", String(e))),
			plugins.load().catch((e) => logs.error("app", String(e))),
		]);
		bootKey = "loadingLibrary";
		await library.load().catch((e) => logs.error("app", String(e)));
		// 새 버전 확인: 설정을 켰을 때만 (기본 꺼짐, 1-E-2)
		checkOnStart(appSetting.value?.checkUpdatesOnStart ?? false);
		// 첫 화면: 홈부터 보기를 켰으면 홈, 아니면 마지막으로 보던 화면 (5-E-5)
		if (nav.current.page === "character" && !nav.canBack) {
			const last = appSetting.value?.home?.startOnHome ? { page: "home" as const } : lastRoute();
			if (last) void nav.replace(last);
		}
		ready = true;
		// 앱 시작 시 알림 권한을 미리 확인·요청한다 (모바일 Android 13+ 포함, 1-J-5)
		if (__IS_TAURI__) {
			void call(commands.requestNotifyPermission(), { source: "notify", silent: true }).catch(() => {});
		}
		void recoverInterruptedChats();
		watchTaskErrors();
		watchNotifySound();
		watchSyncProgress();
		// 자동 동기화: 동기화 플러그인·자동 동기화·폴더가 모두 있을 때만 타이머 (기본 꺼짐)
		watchAutoSync();
	});
</script>

<svelte:window
	ontouchstart={touchStart}
	ontouchmove={touchMove}
	onkeydown={(e) => {
		if (e.key === "Escape" && layout.drawer) return layout.closeDrawer();
		// 단축키는 동작 목록 하나로 (5-C-1): 설정 > 단축키에서 바꿀 수 있고 명령 팔레트도 같은 목록
		shortcuts.handle(e);
	}}
	onmouseup={(e) => {
		if (e.button === 3) nav.back();
		if (e.button === 4) nav.forward();
	}}
/>

<div class="app sc-app" data-page={nav.current.page} class:desktop={!layout.mobile} class:mobile={layout.mobile}>
	<Titlebar />
	<CommandPalette />
	<!-- 화면 읽기 알림 (5-C-3-5): 응답이 끝나면 한 번 -->
	<div class="sr-only" role="status" aria-live="polite" aria-atomic="true">{announcer.text}</div>
	{#if !ready}
		<div class="boot-screen" role="status" aria-live="polite" out:fade={{ duration: 180 }}>
			<div class="boot-card">
				<Spinner size={28} />
				<p class="boot-msg">{$_(`boot.${bootKey}`)}</p>
			</div>
		</div>
	{:else}
		{@const r = nav.current}
		<div class="body" in:fade={{ duration: 160 }}>
			{#if layout.narrow}
				{#if layout.drawer}
					<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (Esc·뒤로로도 닫힘) -->
					<div class="scrim" transition:fade={{ duration: 150 }} onclick={() => layout.closeDrawer()}></div>
					<div class="drawer" transition:fly={{ x: -300, duration: 200 }}><Sidebar /></div>
				{/if}
			{:else if layout.sidebar}
				<Sidebar />
			{/if}
			<main class="content sc-main">
				{#if r.page === "home"}
					<HomePage />
				{:else if r.page === "character"}
					<CharacterPage charId={r.charId} convId={r.convId} edit={r.edit} msgId={r.msgId} />
				{:else if r.page === "game"}
					{#if plugins.on("game")}<GamePage gameId={r.gameId} sessionId={r.sessionId} edit={r.edit} />{:else}<PluginOff id="game" name={$_("settings.tabs.game")} />{/if}
				{:else if r.page === "phone"}
					{#if plugins.on("phone")}<PhonePage app={r.app} convId={r.convId} />{:else}<PluginOff id="phone" name={$_("settings.tabs.phone")} />{/if}
				{:else if r.page === "images"}
					<ImagesPage />
				{:else if r.page === "lorebook"}
					<LorebookPage bookId={r.bookId} />
				{:else if r.page === "persona"}
					<PersonaPage personaId={r.personaId} />
				{:else if r.page === "settings"}
					<SettingsPage tab={r.tab} edit={r.edit} />
				{/if}
			</main>
		</div>
		<!-- 휴대폰 하단 탐색 (5-C-4-2): 목록 화면에서만 (대화·게임 플레이·편집 안에서는 숨김) -->
		{#if showBottomNav}<BottomNav />{/if}
	{/if}
</div>
<DropLayer />
<ExportPicker />
<Toasts />
<ConfirmHost />
<ImageViewerHost />
<PluginHost enabled={plugins.on("community")} />

<style>
	.app {
		display: flex;
		flex-direction: column;
		height: 100vh;
		height: 100dvh;
		overflow: hidden;
	}
	/* 휴대폰: 노치·홈 막대 피하기 */
	.app.mobile {
		padding: var(--safe-top) env(safe-area-inset-right) var(--safe-bottom) env(safe-area-inset-left);
	}
	.scrim {
		position: fixed;
		inset: 0;
		z-index: var(--z-app-drawer);
		background: rgb(0 0 0 / 0.4);
	}
	.drawer {
		position: fixed;
		top: 0;
		bottom: 0;
		left: 0;
		z-index: calc(var(--z-app-drawer) + 1);
		display: flex;
		width: min(84vw, 300px);
		padding-top: var(--safe-top);
		padding-bottom: var(--safe-bottom);
		background: var(--bg);
		box-shadow: var(--shadow-lg);
	}
	.drawer > :global(.sidebar) {
		width: 100%;
		border-right: none;
	}
	.body {
		flex: 1;
		min-height: 0;
		display: flex;
	}
	.content {
		flex: 1;
		min-width: 0;
		min-height: 0;
	}
	.boot-screen {
		flex: 1;
		min-height: 0;
		display: grid;
		place-items: center;
		background: var(--bg);
		color: var(--text);
	}
	.boot-card {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-4);
		padding: var(--space-6);
	}
	.boot-brand {
		font-size: 22px;
		font-weight: 700;
		letter-spacing: -0.02em;
		color: var(--text);
	}
	.boot-msg {
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
</style>
