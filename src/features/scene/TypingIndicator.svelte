<script lang="ts">
	import { _ } from "svelte-i18n";
	import { appSetting, readTypingSetting, type TypingStyle } from "$shared/stores/appSetting.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { fillNames } from "$/features/character/format";

	let {
		name = "",
		style,
		text,
		image,
		class: cls = "",
	}: {
		name?: string;
		style?: TypingStyle;
		text?: string;
		image?: string | null;
		class?: string;
	} = $props();

	const cfg = $derived(readTypingSetting(appSetting.value?.typing));
	const picked = $derived(image !== undefined ? image : cfg.image);
	const chosen = $derived(style ?? cfg.style);
	const shape = $derived(chosen === "image" && !picked ? "blink" : chosen);
	let broken = $state(false);
	$effect(() => {
		void picked;
		broken = false;
	});
	const label = $derived(fillNames(text ?? cfg.text, { char: name }).trim());
</script>

{#if shape !== "none" || label}
	<div class="sc-typing {cls}" data-style={shape} role="status" aria-label={label || $_("scene.typingAria")}>
		{#if shape === "image" && !broken}
			<img class="sc-typing-image" src={fileSrc(picked)} alt="" aria-hidden="true" onerror={() => (broken = true)} />
		{:else if shape !== "none"}
			<span class="dots" aria-hidden="true"><span></span><span></span><span></span></span>
		{/if}
		{#if label}<span class="sc-typing-text">{label}</span>{/if}
	</div>
{/if}

<style>
	.sc-typing {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		color: var(--typing-color, var(--text-faint));
		font-size: var(--text-sm);
	}
	.sc-typing-image {
		display: block;
		height: var(--typing-image-size, 32px);
		max-width: 160px;
		object-fit: contain;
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
	[data-style="bounce"] .dots span {
		animation-name: bounce;
		animation-duration: 0.9s;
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
	@keyframes bounce {
		0%,
		60%,
		100% {
			transform: translateY(0);
		}
		30% {
			transform: translateY(-4px);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.dots span {
			animation: none;
		}
	}
</style>
