<script lang="ts" module>
	type Brand = { title: string; path: string };

	// CC0 brand mark paths (Gemini 4-point star, Anthropic, Meta, Mistral, X)
	const GEMINI: Brand = {
		title: "Google Gemini",
		path: "M11.04 19.32Q12 21.51 12 24q0-2.49.93-4.68.96-2.19 2.58-3.81t3.81-2.55Q21.51 12 24 12q-2.49 0-4.68-.93a12.3 12.3 0 0 1-3.81-2.58 12.3 12.3 0 0 1-2.58-3.81Q12 2.49 12 0q0 2.49-.96 4.68-.93 2.19-2.55 3.81a12.3 12.3 0 0 1-3.81 2.58Q2.49 12 0 12q2.49 0 4.68.96 2.19.93 3.81 2.55t2.55 3.81",
	};
	const ANTHROPIC: Brand = {
		title: "Anthropic",
		path: "M17.3041 3.541h-3.6718l6.696 16.918H24Zm-10.6082 0L0 20.459h3.7442l1.3693-3.5527h7.0052l1.3693 3.5528h3.7442L10.5363 3.5409Zm-.3712 10.2232 2.2914-5.9456 2.2914 5.9456Z",
	};
	const X_BRAND: Brand = {
		title: "xAI",
		path: "M18.901 1.153h3.68l-8.04 9.19L24 22.846h-7.406l-5.8-7.584-6.638 7.584H.474l8.6-9.83L0 1.154h7.594l5.243 6.932ZM17.61 20.644h2.039L6.486 3.24H4.298Z",
	};

	const RULES: [RegExp, Brand | "openai"][] = [
		[/claude|anthropic/i, ANTHROPIC],
		[/gemini|gemma|palm|bison/i, GEMINI],
		[/(^|\/)(gpt|o\d|chatgpt|dall-e|text-|davinci)/i, "openai"],
		[/grok/i, X_BRAND],
	];

	export function providerOf(model: string | undefined): Brand | "openai" | null {
		if (!model) return null;
		return RULES.find(([re]) => re.test(model))?.[1] ?? null;
	}
</script>

<script lang="ts">
	import { Bot, Sparkles } from "@lucide/svelte";
	import { _ } from "svelte-i18n";

	let { model, size = 14 }: { model: string | undefined; size?: number } = $props();
	const brand = $derived(providerOf(model));
</script>

<span
	class="provider"
	title={model ?? "AI"}
	aria-label={model ? $_("uiPolish.modelAria", { values: { model } }) : "AI"}
	role="img"
	style:--size="{size}px"
>
	{#if brand === "openai"}
		<Sparkles {size} />
	{:else if brand}
		<svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true"><path d={brand.path} fill="currentColor" /></svg>
	{:else}
		<Bot {size} />
	{/if}
</span>

<style>
	.provider {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: var(--size);
		height: var(--size);
		color: var(--text-muted);
		cursor: help;
		flex-shrink: 0;
	}
</style>
