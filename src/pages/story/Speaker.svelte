<script lang="ts">
	import type { Snippet } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Thumb from "$/ui/Thumb.svelte";

	/** Who speaks, on a line of its own, and under it what they say. */
	let { person, name = person?.name, number = null, tools, children }: { person: Person | undefined; name?: string | null; /** Counted over the whole story. */ number?: number | null; tools?: Snippet; children: Snippet } = $props();
</script>

{#if name || number !== null || tools}
	<div class="head">
		{#if person}<span class="face"><Thumb {person} size="var(--speaker-face, 2rem)" /></span>{/if}
		{#if name}<b>{name}</b>{/if}
		{#if number !== null}<small>#{number}</small>{/if}
		{#if tools}<span class="tools">{@render tools()}</span>{/if}
	</div>
{/if}
<div class="content">{@render children()}</div>

<style>
	.head {
		display: flex;
		align-items: center;
		gap: 0.5625rem;
		min-height: 2rem;
		margin-bottom: var(--space-25);
	}
	b {
		overflow: hidden;
		font-size: var(--fs-body);
		font-weight: var(--fw-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small {
		color: var(--text-tertiary);
		font-size: var(--fs-caption);
	}
	/* In bubbles, what is said stands beside the face. */
	:global(:is([data-style="bubble"], [data-style="messenger"])) .head {
		position: relative;
		min-height: 2.375rem;
		margin-bottom: 0;
		padding-left: 3.125rem;
	}
	:global(:is([data-style="bubble"], [data-style="messenger"])) .face {
		position: absolute;
		left: 0;
	}
	:global(:is([data-style="bubble"], [data-style="messenger"])) small {
		position: absolute;
		top: 100%;
		left: 0;
		width: 2.375rem;
		text-align: center;
	}
	:global(:is([data-style="bubble"], [data-style="messenger"])) .content {
		padding-left: 3.125rem;
	}
	.face {
		display: inline-flex;
	}
	.tools {
		display: inline-flex;
		align-items: center;
		min-width: 0;
		margin-left: auto;
	}
</style>
