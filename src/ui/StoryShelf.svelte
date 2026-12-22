<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { href } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import StorySticker from "./StorySticker.svelte";

	let { stories }: { stories: Story[] } = $props();
	const { router } = useApp();
</script>

<ul>
	{#each stories as story (story.id)}
		<li>
			<a
				href={href({ page: "story", id: story.id })}
				onclick={e => {
					e.preventDefault();
					router.go({ page: "story", id: story.id });
				}}><StorySticker id={story.id} />{story.title}</a
			>
		</li>
	{/each}
</ul>

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 12.5rem), 1fr));
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	a {
		display: flex;
		flex-direction: column;
		justify-content: space-between;
		gap: var(--space-3);
		height: 100%;
		min-height: var(--choice-min-height);
		padding: var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-weight: var(--fw-medium);
	}
	a:hover {
		background: var(--bg-hover);
	}
</style>
