<script lang="ts">
	// 스티커 얼굴 (상태창 스티커): 고른 그림 또는 이모지를 흰 테두리 스티커처럼. 고른 게 없으면 기본 이모지
	import { fileSrc } from "$shared/ipc/file";
	import { DEFAULT_STICKER_EMOJI, type StickerLook } from "./sticker";

	let { look, size = 56 }: { look: StickerLook | null; size?: number } = $props();
	const src = $derived(look?.kind === "image" ? fileSrc(look.path) : null);
	let broken = $state(false);
	$effect(() => {
		void src;
		broken = false;
	});
	const text = $derived(look?.kind === "emoji" ? look.text : DEFAULT_STICKER_EMOJI);
	/** 글자가 여럿이면 줄여서 칸에 맞춘다 */
	const fontSize = $derived(Math.round(size * (Array.from(text).length > 2 ? 0.36 : 0.62)));
</script>

<span class="face sc-status-sticker-face" style:width="{size}px" style:height="{size}px" aria-hidden="true">
	{#if src && !broken}
		<img {src} alt="" draggable="false" onerror={() => (broken = true)} />
	{:else}
		<span class="emoji" style:font-size="{fontSize}px">{look?.kind === "image" ? DEFAULT_STICKER_EMOJI : text}</span>
	{/if}
</span>

<style>
	.face {
		display: inline-grid;
		place-items: center;
		flex: none;
		/* 흰 테두리 + 그림자: 투명 PNG·이모지 모양을 따라 스티커처럼 */
		filter: drop-shadow(1.5px 0 0 #fff) drop-shadow(-1.5px 0 0 #fff) drop-shadow(0 1.5px 0 #fff) drop-shadow(0 -1.5px 0 #fff) drop-shadow(0 3px 4px rgb(0 0 0 / 0.28));
		user-select: none;
		pointer-events: none;
	}
	img {
		width: 100%;
		height: 100%;
		object-fit: contain;
	}
	.emoji {
		line-height: 1;
		white-space: nowrap;
	}
</style>
