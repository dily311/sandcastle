<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ChevronDown, Clock3, CloudSun, Film, MapPin, Music } from "@lucide/svelte";
	import { formatGameTime } from "../playUtils";
	import { fade } from "$shared/motion"; // 움직임 줄이기를 따름

	// 무대 위에 떠 있는 정보 상자: 장소 · 날씨 · 시각(누르면 시간 보내기)
	// 씬 이름은 씬에 들어갈 때만 가운데 위에 잠깐 띄운다 (늘 띄우면 좁은 화면에서 장소까지 잘림)
	// (예전 머리줄을 없애고 무대를 넓게. 지도·소지품·지난 대사는 오른쪽 패널)
	type Props = {
		sceneName: string | null;
		locationName: string;
		weatherName: string;
		gameTime?: number;
		canWait: boolean;
		isLoading: boolean;
		showWaitMenu: boolean;
		bgmBlocked: boolean;
		onToggleWaitMenu: () => void;
		onWait: (hours: number) => void;
		onResumeBgm: () => void;
	};
	let p: Props = $props();
	const waitDurations = [1, 3, 6, 12, 24];

	/** 지금 띄운 씬 이름 (들어간 뒤 잠깐만) */
	let sceneBanner = $state<string | null>(null);
	let lastScene: string | null = null;
	$effect(() => {
		const name = p.sceneName;
		if (name === lastScene) return;
		lastScene = name;
		sceneBanner = name;
		if (!name) return;
		const t = setTimeout(() => (sceneBanner = null), 2600);
		return () => clearTimeout(t);
	});
</script>

{#if sceneBanner}
	<div class="scene-banner" role="status" title={$_("gamePlayExtra.currentSceneTitle")} transition:fade={{ duration: 250 }}><Film /><b>{sceneBanner}</b></div>
{/if}

<div class="info" role="status" aria-label={$_("gamePlayExtra.statusAria")}>
	<div class="status">
		<div class="state-box">
			<span class="item" title={$_("gamePlayExtra.currentPlaceTitle")}><MapPin /><b>{p.locationName}</b></span>
			{#if p.weatherName}<span class="sep" aria-hidden="true"></span><span class="item" title={$_("gamePlayExtra.weatherTitle")}><CloudSun />{p.weatherName}</span>{/if}
			<span class="sep" aria-hidden="true"></span>
			<div class="wait">
				<button
					class="item time"
					onclick={p.onToggleWaitMenu}
					disabled={!p.canWait || p.isLoading}
					aria-expanded={p.showWaitMenu}
					title={p.canWait ? $_("gamePlayExtra.waitTitle") : $_("gamePlayExtra.cantWaitInScene")}
				>
					<Clock3 />{formatGameTime(p.gameTime)}{#if p.canWait}<ChevronDown class="more" />{/if}
				</button>
				{#if p.showWaitMenu}
					<div class="wait-menu" role="menu" aria-label={$_("gamePlayExtra.waitMenuAria")}>
						<span>{$_("gamePlayExtra.waitMenuHeading")}</span>
						{#each waitDurations as hours (hours)}
							<button role="menuitem" disabled={p.isLoading} onclick={() => p.onWait(hours)}>{$_("gamePlayExtra.hoursUnit", { values: { h: hours } })}</button>
						{/each}
					</div>
				{/if}
			</div>
		</div>
		{#if p.bgmBlocked}<button class="g-chip unlock" onclick={p.onResumeBgm}><Music />{$_("gamePlayExtra.playBgmBtn")}</button>{/if}
	</div>

</div>

<style>
	.info {
		position: absolute;
		z-index: var(--z-stage-ui);
		top: 14px;
		left: 14px;
		right: 128px;
		display: flex;
		pointer-events: none;
	}
	/* 오른쪽 위 버튼 묶음이 손가락용으로 커지면 그만큼 비킴 (GamePage .play-btn) */
	@media (pointer: coarse) {
		.info {
			right: 152px;
		}
	}
	.info > :global(*) {
		pointer-events: auto;
	}
	.status {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.status {
		flex-wrap: wrap;
	}
	.wait {
		position: relative;
	}
	.wait-menu {
		position: absolute;
		top: calc(100% + 8px);
		left: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 150px;
		padding: 8px;
		border: 1px solid var(--game-border);
		border-radius: 12px;
		background: var(--game-panel-bg);
		box-shadow: var(--game-shadow-panel);
	}
	.wait-menu span {
		padding: 4px 8px 6px;
		color: var(--game-text-muted);
		font-size: 12px;
	}
	.wait-menu button {
		height: 32px;
		padding: 0 10px;
		border: none;
		border-radius: 8px;
		background: transparent;
		color: var(--game-text-main);
		font: inherit;
		font-size: 14px;
		text-align: left;
		cursor: pointer;
	}
	.wait-menu button:hover:not(:disabled) {
		background: var(--game-accent-soft);
	}
	.unlock {
		border-color: var(--game-accent-border);
		color: var(--game-accent-strong);
	}
	/* 장소 · 날씨 · 시각을 한 상자에 */
	.state-box {
		display: flex;
		align-items: center;
		min-width: 0;
		height: 30px;
		padding: 0 2px;
		border: 1px solid var(--game-border);
		border-radius: 999px;
		background: var(--game-scene-label-bg);
		box-shadow: var(--shadow-sm);
		backdrop-filter: blur(12px);
		color: var(--game-text-main);
		font-size: 12px;
	}
	.item {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		min-width: 0;
		height: 26px;
		padding: 0 7px;
		border: none;
		border-radius: 999px;
		background: transparent;
		color: inherit;
		font: inherit;
		white-space: nowrap;
	}
	.item b {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.item :global(svg) {
		flex: none;
		width: 13px;
		height: 13px;
		color: var(--game-text-muted);
	}
	/* 씬에 들어갈 때 잠깐 뜨는 이름 */
	.scene-banner {
		position: absolute;
		z-index: var(--z-stage-ui);
		top: 64px;
		left: 50%;
		transform: translateX(-50%);
		display: flex;
		align-items: center;
		gap: 8px;
		max-width: calc(100% - 32px);
		padding: 8px 16px;
		border: 1px solid var(--game-border);
		border-radius: 999px;
		background: var(--game-scene-label-bg);
		box-shadow: var(--shadow-sm);
		backdrop-filter: blur(12px);
		color: var(--game-text-main);
		font-size: 15px;
		pointer-events: none;
	}
	.scene-banner b {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.scene-banner :global(svg) {
		flex: none;
		width: 16px;
		height: 16px;
		color: var(--game-accent);
	}
	.item :global(.more) {
		width: 12px;
		height: 12px;
	}
	button.item {
		cursor: pointer;
		font-variant-numeric: tabular-nums;
	}
	button.item:hover:not(:disabled) {
		background: var(--game-surface-hover);
	}
	button.item:disabled {
		cursor: default;
	}
	.sep {
		flex: none;
		width: 1px;
		height: 14px;
		background: var(--game-border);
	}
</style>
