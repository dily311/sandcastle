<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Spinner } from "$shared/ui";
	import GameLibrary from "./GameLibrary.svelte";
	import GameDetail from "./GameDetail.svelte";
	// 플레이 화면은 화면 레지스트리에서 쓸 때만 불러온다 (4-B-2). 플레이마다 고른 화면, 없으면 템플릿의 기본 화면 (4-B-3)
	import { screenForSession } from "./play/screens";
	import { sessionScreen } from "./play/sessionScreen.svelte";
	import GameEditor from "./editor/GameEditor.svelte";
	import { games } from "./game.svelte";
	import GamePanel from "./play/GamePanel.svelte";
	import SidePanel from "$app/SidePanel.svelte";
	import { panel } from "$app/panel.svelte";
	import { Activity, Compass, Gauge, GitBranch, HeartHandshake, Map as MapIcon, Package, SlidersHorizontal } from "@lucide/svelte";

	// 게임 목록 → 게임 상세(플레이 기록) → 플레이 / 편집
	let { gameId, sessionId, edit = false }: { gameId?: string; sessionId?: string; edit?: boolean } = $props();

	$effect(() => {
		if (!games.loaded) void games.load();
	});

	// 오른쪽 패널은 플레이 중에만
	const playing = $derived(!!(gameId && sessionId));
	const game = $derived(games.game(gameId));
	// 꺼진 기능의 패널 탭은 숨김 (지도) — 편집기와 같은 규칙 (4-B-1)
	const caps = $derived(games.caps(gameId));
	$effect(() => {
		if (sessionId) void sessionScreen.load(sessionId);
	});
	const screenReady = $derived(!!sessionId && sessionScreen.sessionId === sessionId);
	const screen = $derived(screenForSession(sessionScreen.chosen, game?.templateId, caps));
	$effect(() => {
		if (!playing) return;
		return panel.register([
			{ id: "settings", label: $_("gameUi.panelSettings"), icon: SlidersHorizontal },
			{ id: "context", label: $_("gameUi.panelContext"), icon: Gauge },
			{ id: "branches", label: $_("gameUi.panelBranches"), icon: GitBranch },
			{ id: "actions", label: $_("gameUi.panelActions"), icon: Compass },
			...(caps.map ? [{ id: "map", label: $_("gameUi.panelMap"), icon: MapIcon }] : []),
			{ id: "status", label: $_("gameUi.panelStatus"), icon: Activity },
			{ id: "relations", label: $_("gameUi.panelRelations"), icon: HeartHandshake },
			{ id: "items", label: $_("gameUi.panelItems"), icon: Package },
			// 화면 전용 탭 (비주얼노벨 테마 등)
			...screen.panelTabs.map((t) => ({ id: t.id, label: $_(t.labelKey), icon: t.icon })),
		], "actions");
	});

</script>

{#if !games.loaded}
	<div class="center"><Spinner /></div>
{:else if gameId && sessionId}
	<div class="play">
		<div class="stage">
			{#if !screenReady}
				<div class="center"><Spinner /></div>
			{:else}
			{#key `${sessionId}:${screen.id}`}
				{#await screen.load()}
					<div class="center"><Spinner /></div>
				{:then mod}
					<mod.default {gameId} {sessionId} />
				{/await}
			{/key}
			{/if}
		</div>
		{#if panel.open}<SidePanel label={$_("gameUi.gamePanelAria")}><GamePanel gameId={gameId!} sessionId={sessionId!} {screen} /></SidePanel>{/if}
	</div>
{:else if gameId && edit}
	{#key gameId}<GameEditor {gameId} />{/key}
{:else if gameId}
	{#key gameId}<GameDetail {gameId} />{/key}
{:else}
	<GameLibrary />
{/if}

<style>
	.play {
		display: flex;
		height: 100%;
		min-height: 0;
	}
	/* 플레이 화면 안의 z-index(머리줄·알림 등)가 앱의 패널·서랍 위로 올라오지 않게 가둠 */
	.stage {
		position: relative;
		isolation: isolate;
		flex: 1;
		min-width: 0;
		min-height: 0;
	}
	.center {
		display: grid;
		place-items: center;
		height: 100%;
	}
</style>
