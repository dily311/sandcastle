<script lang="ts">
	// 2D RPG 지도 (4-C-2-1): 지금 지도의 장소를 타일로, 길을 선으로, 플레이어를 말로. 갈 수 있는 타일을 누르면(터치 포함) 이동한다.
	// 이동은 플레이 화면의 다리(playBridge)로 보내 대사·연출이 같은 길로 나온다. 키보드·화면 읽기는 오른쪽 패널의 지도 탭이 같은 일을 한다.
	import { _ } from "svelte-i18n";
	import { onMount } from "svelte";
	import { gameStore, assetUrl } from "$features/game/runtime/gameStore.svelte";
	import { library } from "$features/character/library.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { call, commands } from "$shared/ipc/client";
	import { runtimeStore } from "$features/game/runtime/runtimeStore.svelte";
	import { playBridge } from "$features/game/runtime/playBridge.svelte";
	import { layoutLocations, neighborInDirection, type Direction } from "./layout";
	import { RpgScene, type RpgModel } from "./rpgScene";

	let { sessionId }: { sessionId: string } = $props();
	let host: HTMLDivElement | undefined = $state();
	/** 이 플레이의 플레이어(페르소나) — 말 그림에 쓴다 */
	let playerId = $state<string | null>(null);
	$effect(() => {
		const id = sessionId;
		void call(commands.getGameSessionOptions(id), { source: "game", silent: true })
			.then((o) => (playerId = o.playerId))
			.catch(() => {});
		if (!library.loaded) void library.load();
	});

	/** 지도 그림 (4-C-2-5): 지금 지도 설정의 mapImage */
	function mapImage(): string | null {
		const path = (runtimeStore.currentMap?.settings as { mapImage?: unknown } | null | undefined)?.mapImage;
		return typeof path === "string" && path ? assetUrl(path) : null;
	}

	/** 인물 말 그림 (4-C-2-4): 서 있는 그림 중 normal → 첫 그림 (대화 화면 프로필과 같은 규칙) */
	function portrait(id: string): string | null {
		const assets = (gameStore.view?.assets.characters ?? []).filter((a) => a.characterId === id && a.usage === "standing");
		const a = assets.find((x) => x.emotion === "normal") ?? assets[0];
		return a ? assetUrl(a.path) : null;
	}
	let scene: RpgScene | null = null;
	let ready = $state(false);

	const model = $derived.by<RpgModel>(() => {
		const view = gameStore.view;
		const mapId = runtimeStore.state?.mapId;
		const locations = (view?.locations ?? []).filter((l) => runtimeStore.mapZones.some((z) => z.id === l.zoneId));
		const ids = new Set(locations.map((l) => l.id));
		const connections = (view?.connections ?? []).filter((c) => ids.has(c.fromId) && ids.has(c.toId));
		const at = runtimeStore.currentLocationId ?? null;
		// 배치는 지도의 첫 장소에서 — 지금 위치에서 퍼지면 움직일 때마다 지도 전체가 다시 놓인다
		const cells = layoutLocations(locations, connections);
		const canMove = Boolean(runtimeStore.canWait);
		const reachable = new Set(runtimeStore.destinations.filter((d) => !runtimeStore.moveBlock(d.toId)).map((d) => d.toId));
		// 같은 길이 양쪽으로 있으면 한 번만 그린다
		const seen = new Set<string>();
		const paths = connections.filter((c) => {
			const k = [c.fromId, c.toId].sort().join("|");
			if (seen.has(k)) return false;
			seen.add(k);
			return true;
		});
		void mapId;
		return {
			tiles: locations.map((l) => ({ id: l.id, name: l.name, cell: cells.get(l.id) ?? { x: 0, y: 0 }, here: l.id === at, reachable: canMove && l.id !== at && reachable.has(l.id) })),
			paths: paths.map((c) => ({ from: c.fromId, to: c.toId })),
			at,
			people: runtimeStore.nearbyCharacters.map((c) => ({ name: c.name, image: portrait(c.id) })),
			background: mapImage(),
			meImage: fileSrc(library.personas.find((p) => p.id === playerId)?.avatar ?? null),
			busy: playBridge.loading || !playBridge.dispatch,
			meLabel: $_("gameUi.meFallback").slice(0, 1),
		};
	});

	onMount(() => {
		const s = new RpgScene((locationId) => playBridge.dispatch?.({ type: "moveTo", locationId }));
		scene = s;
		void s.init(host!).then(() => (ready = true));
		return () => {
			s.destroy();
			scene = null;
		};
	});

	$effect(() => {
		const m = model;
		if (ready) scene?.update(m);
	});

	// 방향키 이동 (4-C-2-3): 지도에 초점이 있을 때 그 방향의 갈 수 있는 이웃 타일로
	const KEYS: Record<string, Direction> = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" };
	function onKey(e: KeyboardEvent) {
		const dir = KEYS[e.key];
		const m = model;
		if (!dir || !m.at || m.busy) return;
		e.preventDefault();
		const cells = new Map(m.tiles.map((t) => [t.id, t.cell]));
		const to = neighborInDirection(cells, m.at, m.tiles.filter((t) => t.reachable).map((t) => t.id), dir);
		if (to) playBridge.dispatch?.({ type: "moveTo", locationId: to });
	}
</script>

<!-- 방향키로 움직이는 지도라 초점·키 입력을 받는다 (오른쪽 패널 지도 탭이 같은 일을 목록으로 함) -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
	class="rpg-map sc-game-rpg-map"
	bind:this={host}
	role="application"
	tabindex="0"
	aria-roledescription={$_("gameUi.rpgMapRole")}
	aria-label={$_("gameUi.rpgMapAria", { values: { place: runtimeStore.currentLocation?.name ?? "" } })}
	aria-keyshortcuts="ArrowUp ArrowDown ArrowLeft ArrowRight"
	onkeydown={onKey}></div>

<style>
	.rpg-map {
		position: relative;
		width: 100%;
		height: 100%;
		min-height: 0;
		overflow: hidden;
		touch-action: manipulation;
	}
	.rpg-map:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.rpg-map :global(canvas) {
		display: block;
	}
</style>
