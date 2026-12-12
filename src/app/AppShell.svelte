<script lang="ts">
	import { titlebarHidden } from "./chrome";
	import { edgeOf, swipeOf } from "./gesture";
	import { announcer } from "$shared/stores/announce.svelte";
	import { shortcuts } from "./shortcuts.svelte";
	import CommandPalette from "./CommandPalette.svelte";
	import { checkOnStart } from "./updateCheck";
	import { watchAutoSync } from "./autoSync.svelte";
	import { onMount, untrack } from "svelte";
	import { lockedPersonaToFollow } from "./personaFollow";
	import { ConfirmHost, ImageViewerHost, installImageZoom, Toasts } from "$shared/ui";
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
	import IncomingCall from "$features/phone/IncomingCall.svelte";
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
	import { watchNotifyOpen } from "./notifyOpen";
	import { watchSyncProgress } from "./syncProgress.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { phone } from "$features/phone/phone.svelte";
	import { _ } from "svelte-i18n";
	import { toasts } from "$shared/stores/toast.svelte";

	let ready = $state(false);
	function setSplashMsg(key: "preparing" | "loadingTheme" | "loadingSettings" | "loadingLibrary") {
		const el = document.getElementById("boot-splash-msg");
		if (el) el.textContent = $_(`boot.${key}`);
	}
	function dismissSplash() {
		const el = document.getElementById("boot-splash");
		if (!el) return;
		el.style.opacity = "0";
		el.style.pointerEvents = "none";
		setTimeout(() => el.remove(), 200);
	}

	const hideTitlebar = $derived(titlebarHidden());

	// 모바일: 다른 화면으로 가면 서랍과 패널 시트를 닫고 숨긴 헤더를 복구
	$effect(() => {
		void nav.current;
		layout.closeDrawer();
		layout.chromeHidden = false;
		panel.closeSheet();
	});

	$effect(() => {
		const route = nav.current as { page: string; convId?: string };
		const inChat = route.page === "character" && !!route.convId;
		document.documentElement.toggleAttribute("data-bg-scrim", layout.desktop && !inChat);
	});

	// 페르소나를 잠근(자물쇠) 대화로 가면 전역 페르소나도 그 페르소나로 (M52-6). 대화를 옮길 때만 —
	// 그 대화 안에서 사이드바로 고른 전역 페르소나는 되돌리지 않는다
	let followedConv: string | null = null;
	$effect(() => {
		const convId = (nav.current as { convId?: string }).convId ?? null;
		if (!library.loaded) return;
		untrack(() => {
			if (convId === followedConv) return;
			followedConv = convId;
			const id = lockedPersonaToFollow(convId ? library.conversation(convId) : undefined, library.defaultPersonaId, (p) => !!library.persona(p));
			if (!id) return;
			void library.setDefaultPersona(id).then(() => toasts.info($_("settings.chrome.followedPersona", { values: { name: library.persona(id)?.name ?? "" } })));
		});
	});

	// 모바일: 화면 왼쪽 끝에서 오른쪽으로 쓸면 서랍 열기
	/** 손가락으로 쓰는 좁은 화면 (휴대폰) — 마우스로 쓰는 좁은 데스크톱 창은 사이드바 서랍 그대로 */

	// 가장자리에서 안쪽으로 쓸기 (5-C-4-1): 왼쪽 → 서랍(사이드바), 오른쪽 → 오른쪽 패널.
	// 모바일 폰 화면은 타이틀바가 없으므로(시스템 뒤로 제스처와 겹치지 않게) 화면 어디서든 가로 스와이프로 열기·닫기 허용.
	let swipe: { x: number; y: number; edge: "left" | "right" | "any" | "close-drawer" | "close-panel" } | null = null;
	function isSwipeBlocked(target: EventTarget | null): boolean {
		if (!(target instanceof Element)) return false;
		if (target.closest("input, textarea, select, [contenteditable], dialog[open], .ctx-portal, .fs-portal")) return true;
		for (let el: Element | null = target; el && el !== document.body; el = el.parentElement) {
			if (el.scrollWidth > el.clientWidth + 2) {
				const ox = getComputedStyle(el).overflowX;
				if (ox === "auto" || ox === "scroll") return true;
			}
		}
		return false;
	}
	function touchStart(e: TouchEvent) {
		if (e.touches.length !== 1) {
			swipe = null;
			return;
		}
		const t = e.touches[0];
		if (!layout.narrow) {
			swipe = null;
			return;
		}
		if (layout.drawer) {
			swipe = isSwipeBlocked(e.target) ? null : { x: t.clientX, y: t.clientY, edge: "close-drawer" };
			return;
		}
		if (panel.open) {
			swipe = isSwipeBlocked(e.target) ? null : { x: t.clientX, y: t.clientY, edge: "close-panel" };
			return;
		}
		if (layout.mobile && nav.current.page === "phone") {
			swipe = isSwipeBlocked(e.target) ? null : { x: t.clientX, y: t.clientY, edge: "any" };
			return;
		}
		const edge = edgeOf(t.clientX, window.innerWidth);
		swipe = edge ? { x: t.clientX, y: t.clientY, edge } : null;
	}
	function touchMove(e: TouchEvent) {
		if (!swipe || e.touches.length !== 1) return;
		const t = e.touches[0];
		const dir = swipeOf(swipe, { x: t.clientX, y: t.clientY });
		if (!dir) return;
		if ((swipe.edge === "left" || swipe.edge === "any") && dir === "right") {
			layout.drawer = true;
			swipe = null;
		} else if ((swipe.edge === "right" || swipe.edge === "any") && dir === "left" && panel.tabs.length) {
			panel.toggle();
			swipe = null;
		} else if (swipe.edge === "close-drawer" && dir === "left") {
			layout.closeDrawer();
			swipe = null;
		} else if (swipe.edge === "close-panel" && dir === "right") {
			panel.toggle();
			swipe = null;
		}
	}
	function touchEnd() {
		swipe = null;
	}

	// 모든 그림은 눌러서 크게 보기 (링크·버튼 안의 그림은 제외, 이유는 imageZoom.ts)
	onMount(() => installImageZoom());

	$effect(() => {
		const r = nav.current;
		if (ready) saveLastRoute(r);
	});

	// 현재 포커스된 페이지(대화방·게임 플레이)를 백엔드에 알려 모바일에서 보고 있는 화면의 답변 알림을 막는다
	let pageVisible = $state(typeof document === "undefined" ? true : document.visibilityState === "visible");
	onMount(() => {
		const syncVis = () => {
			pageVisible = document.visibilityState === "visible" && (layout.mobile || document.hasFocus());
		};
		const onHide = () => {
			pageVisible = false;
		};
		syncVis();
		document.addEventListener("visibilitychange", syncVis);
		window.addEventListener("focus", syncVis);
		window.addEventListener("blur", syncVis);
		window.addEventListener("pageshow", syncVis);
		window.addEventListener("pagehide", onHide);
		return () => {
			document.removeEventListener("visibilitychange", syncVis);
			window.removeEventListener("focus", syncVis);
			window.removeEventListener("blur", syncVis);
			window.removeEventListener("pageshow", syncVis);
			window.removeEventListener("pagehide", onHide);
		};
	});
	$effect(() => {
		if (!__IS_TAURI__) return;
		const r = nav.current;
		const convId =
			r.page === "character" && !r.edit
				? (r.convId ?? null)
				: r.page === "phone"
					? (r.convId ?? null)
					: null;
		const gamePlay = r.page === "game" && !!r.sessionId;
		void call(commands.setNotifyFocus(pageVisible, convId, gamePlay), { source: "notify", silent: true }).catch(() => {});
	});

	onMount(async () => {
		captureGlobalErrors();
		setSplashMsg("loadingTheme");
		await theme.init().catch((e) => logs.error("app", String(e)));
		logs.info("app", $_("boot.started"));
		setSplashMsg("loadingSettings");
		await Promise.all([
			appSetting.load().catch((e) => logs.error("app", String(e))),
			plugins.load().catch((e) => logs.error("app", String(e))),
		]);
		setSplashMsg("loadingLibrary");
		await library.load().catch((e) => logs.error("app", String(e)));
		// 새 버전 확인: 설정을 켰을 때만 (기본 꺼짐, 1-E-2)
		checkOnStart(appSetting.value?.checkUpdatesOnStart ?? false);
		// 첫 화면: 홈부터 보기를 켰으면 홈, 아니면 마지막으로 보던 화면 (5-E-5). 처음 설치해 마지막 화면이 없으면 안내가 있는 홈 (M97-10)
		if (nav.current.page === "character" && !nav.canBack) {
			const last = appSetting.value?.home?.startOnHome ? { page: "home" as const } : (lastRoute() ?? { page: "home" as const });
			void nav.replace(last);
		}
		ready = true;
		dismissSplash();
		// 폰 플러그인이 켜져 있으면 선톡 등 안 읽음 배지가 사이드바에 바로 뜨도록 미리 초기화
		if (plugins.on("phone")) {
			void phone.init().catch((e) => logs.error("phone", String(e)));
		}
		// 앱 시작 시 알림 권한을 미리 확인·요청한다 (모바일 Android 13+ 포함, 1-J-5)
		if (__IS_TAURI__) {
			void call(commands.requestNotifyPermission(), { source: "notify", silent: true }).catch(() => {});
		}
		void recoverInterruptedChats();
		watchTaskErrors();
		watchNotifySound();
		watchNotifyOpen();
		watchSyncProgress();
		// 자동 동기화: 동기화 플러그인·자동 동기화·폴더가 모두 있을 때만 타이머 (기본 꺼짐)
		watchAutoSync();
	});
</script>

<svelte:window
	ontouchstart={touchStart}
	ontouchmove={touchMove}
	ontouchend={touchEnd}
	ontouchcancel={touchEnd}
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
	{#if !hideTitlebar}<Titlebar />{/if}
	<CommandPalette />
	<!-- 화면 읽기 알림 (5-C-3-5): 응답이 끝나면 한 번 -->
	<div class="sr-only" role="status" aria-live="polite" aria-atomic="true">{announcer.text}</div>
	{#if ready}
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
	{/if}
</div>
{#if ready && plugins.on("phone")}<IncomingCall />{/if}
<DropLayer />
<ExportPicker />
<Toasts narrow={layout.narrow} />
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
</style>
