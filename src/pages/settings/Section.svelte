<script lang="ts">
	import type { Snippet } from "svelte";

	let { title, lead, children }: { title: string; lead: string; children: Snippet } = $props();
</script>

<h2>{title}</h2>
<p>{lead}</p>
{@render children()}

<style>
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
	}
	p {
		margin: var(--space-1) 0 var(--space-5);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
