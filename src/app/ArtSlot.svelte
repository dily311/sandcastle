<script lang="ts">
	/** Where a theme puts its drawings. What they are and how they move is in `lib/design/themes/<id>/theme.css`. */
	let { slot }: { slot: "nav" | "chapter" | "margin" } = $props();
</script>

<div data-art={slot} aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></div>

<style>
	div {
		position: absolute;
		z-index: var(--layer-art);
		inset: 0;
		overflow: hidden;
		image-rendering: var(--art-image-rendering);
		pointer-events: none;
	}
	i {
		position: absolute;
		background-repeat: no-repeat;
		animation-play-state: var(--motion-art);
	}
</style>
