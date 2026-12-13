<script lang="ts">
	let { text }: { text: string } = $props();

	const paragraphs = $derived(
		text
			.replace(/\r\n/g, "\n")
			.split(/\n{2,}/)
			.filter((p) => p.length > 0),
	);
</script>

<div class="md sc-md">
	{#each paragraphs as paragraph, i (i)}
		<p>{paragraph}</p>
	{/each}
</div>

<style>
	.md {
		overflow-wrap: anywhere;
		font-family: var(--font-text, var(--font-sans));
	}
	.md p {
		margin: 0;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.md p + p {
		margin-top: 0.6em;
	}
</style>
