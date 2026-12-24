<script lang="ts">
	/** Blown over the page from time to time. Where they are and how fast they go, in percent and seconds. */
	const petals = [
		[4, 9, 31],
		[9, 62, 38],
		[13, 30, 27],
		[87, 14, 34],
		[92, 48, 29],
		[96, 76, 41],
		[84, 88, 36],
		[2, 84, 33],
	];
</script>

<div aria-hidden="true">
	{#each petals as [x, y, time], i (i)}<i style:left="{x}%" style:top="{y}%" style:animation-duration="{time}s" style:rotate="{i * 47}deg"></i>{/each}
</div>

<style>
	div {
		position: absolute;
		inset: 0;
		overflow: hidden;
		pointer-events: none;
	}
	i {
		position: absolute;
		width: 0.625rem;
		height: 0.5rem;
		border-radius: 60% 40% 60% 40%;
		background: var(--accent-soft);
		animation: drift ease-in-out infinite alternate;
	}
	@keyframes drift {
		to {
			transform: translate(2rem, 4rem) rotate(160deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		i {
			animation: none;
		}
	}
</style>
