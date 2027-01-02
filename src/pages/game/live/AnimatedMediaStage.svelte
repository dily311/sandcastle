<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import type { HitZone } from "./clip";

	/** Someone moving on the stage. At most two pictures are held: the one shown, and the one that takes over. */
	let { sha256, zones, speaking, ontouch }: { sha256: string | null; zones: HitZone[]; speaking: boolean; ontouch: (zone: HitZone) => void } = $props();
	const app = useApp();
	let shown = $state.raw<{ sha: string; url: string; release: () => void }[]>([]);
	let ripple = $state.raw<{ id: number; x: number; y: number } | null>(null);
	let box = $state<HTMLElement>();

	$effect(() => {
		const sha = sha256;
		void app.personaEpoch;
		if (!sha) return;
		const lease = app.pictures.acquire(sha);
		let live = true;
		let taken = false;
		void lease.url.then(url => {
			if (!live || !url) return;
			taken = true;
			shown = [...shown.slice(-1), { sha, url, release: lease.release }];
		});
		return () => {
			live = false;
			if (!taken) lease.release();
		};
	});
	const settle = () => {
		for (const old of shown.slice(0, -1)) old.release();
		if (shown.length > 1) shown = shown.slice(-1);
	};
	$effect(() => () => shown.forEach(one => one.release()));
	function touch(e: MouseEvent, zone: HitZone) {
		const frame = box!.getBoundingClientRect();
		ripple = { id: (ripple?.id ?? 0) + 1, x: e.clientX - frame.left, y: e.clientY - frame.top };
		ontouch(zone);
	}
</script>

<div class="stage" class:speaking bind:this={box}>
	{#each shown as one, i (one.url)}<img src={one.url} alt="" draggable="false" class:old={i < shown.length - 1} onanimationend={i === shown.length - 1 ? settle : undefined} />{/each}
	{#each zones as zone (zone.id)}
		<button type="button" aria-label={zone.label} style:left="{zone.x * 100}%" style:top="{zone.y * 100}%" style:width="{zone.width * 100}%" style:height="{zone.height * 100}%" onclick={e => touch(e, zone)}></button>
	{/each}
	{#if ripple}{#key ripple.id}<i style:left="{ripple.x}px" style:top="{ripple.y}px" onanimationend={() => (ripple = null)}></i>{/key}{/if}
</div>

<style>
	.stage {
		position: absolute;
		inset: 0;
		width: min(100%, var(--width-form));
		margin: 0 auto;
		transform-origin: center bottom;
		animation: breathe calc(var(--motion-writing) * 4) var(--ease-in-out) infinite alternate;
		animation-play-state: var(--motion-art);
	}
	.speaking {
		animation-duration: var(--motion-writing);
	}
	img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: contain;
		object-position: center bottom;
		animation: come var(--motion-panel) var(--ease-out);
	}
	button {
		position: absolute;
		min-width: 2.75rem;
		min-height: 2.75rem;
		padding: 0;
		border: 0;
		border-radius: var(--radius-card);
		background: none;
		cursor: pointer;
	}
	i {
		position: absolute;
		width: var(--size-app);
		height: var(--size-app);
		border: var(--stroke-thick) solid var(--color-on-picture);
		border-radius: var(--radius-round);
		translate: -50% -50%;
		pointer-events: none;
		animation: spread calc(var(--motion-writing) / 2) var(--ease-out) forwards;
	}
	@keyframes breathe {
		to {
			transform: scale(1.012);
		}
	}
	@keyframes come {
		from {
			opacity: 0;
		}
	}
	@keyframes spread {
		from {
			scale: 0;
		}
		to {
			opacity: 0;
		}
	}
</style>
