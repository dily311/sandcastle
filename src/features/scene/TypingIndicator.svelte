<script lang="ts">
	import { _ } from "svelte-i18n";

	let {
		label = "",
		class: cls = "",
	}: {
		label?: string;
		class?: string;
	} = $props();
</script>

<div class="sc-typing {cls}" role="status" aria-label={label || $_("scene.typingAria")}>
	<span class="dots" aria-hidden="true"><span></span><span></span><span></span></span>
	{#if label}<span class="sc-typing-text">{label}</span>{/if}
</div>

<style>
	.sc-typing {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		color: var(--typing-color, var(--text-faint));
		font-size: var(--text-sm);
	}
	.dots {
		display: inline-flex;
		gap: 4px;
	}
	.dots span {
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: currentColor;
		animation: blink 1.2s infinite;
	}
	.dots span:nth-child(2) {
		animation-delay: 0.2s;
	}
	.dots span:nth-child(3) {
		animation-delay: 0.4s;
	}
	@keyframes blink {
		50% {
			opacity: 0.2;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.dots span {
			animation: none;
		}
	}
</style>
