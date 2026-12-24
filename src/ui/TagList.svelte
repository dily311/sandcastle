<script lang="ts">
	let { label, tags }: { label: string; tags: string[] } = $props();
</script>

{#if tags.length}<ul aria-label={label}>{#each tags as tag, i (i)}<li>{tag}</li>{/each}</ul>{/if}

<style>
	ul {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1) var(--space-3);
		margin: 0;
		padding: 0;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		list-style: none;
	}
</style>
