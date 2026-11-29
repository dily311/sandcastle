<script lang="ts">
	// 2D RPG 화면 (4-C-2-1, 화면 레지스트리 `rpg`): 위는 pixi 지도(이동), 아래는 대화 화면(기록·선택지·입력)을 그대로 쓴다.
	// 엔진 규칙은 그대로라 어느 게임이든 고를 수 있다 (모든 기능을 그림).
	import ChatTemplatePlay from "../chat/ChatTemplatePlay.svelte";
	import RpgMap from "./RpgMap.svelte";
	import type { PlayScreenProps } from "../screens";

	let { gameId, sessionId }: PlayScreenProps = $props();
</script>

<div class="rpg-play sc-game-rpg">
	<div class="map"><RpgMap {sessionId} /></div>
	<div class="talk"><ChatTemplatePlay {gameId} {sessionId} /></div>
</div>

<style>
	.rpg-play {
		display: grid;
		grid-template-rows: minmax(0, 1fr) minmax(0, 1fr);
		height: 100%;
	}
	.map {
		min-height: 0;
		border-bottom: 1px solid var(--border);
		background: var(--surface-2);
	}
	.talk {
		min-height: 0;
	}
</style>
