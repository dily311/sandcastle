<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { href } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";
	import StoryCover from "./StoryCover.svelte";
	import { ago } from "./time";

	let { stories }: { stories: Story[] } = $props();
	const app = useApp();
	const id = $props.id();

	$effect(() => app.loadPreviews(stories));
</script>

<ul>
	{#each stories as story (story.id)}
		<li>
			<a
				href={href({ page: "story", id: story.id })}
				aria-labelledby="{id}-{story.id}"
				onclick={e => {
					e.preventDefault();
					app.router.go({ page: "story", id: story.id });
				}}
			>
				<StoryCover id={story.id} />
				<div class="body">
					<h3 id="{id}-{story.id}">{story.title}</h3>
					<p>{app.preview(story.id) || t("stories.empty")}</p>
					<div class="foot">
						{#if story.id === app.lastStory}<span class="badge">{t("stories.last")}</span>{/if}
						<span class="time"><Icon name="clock" small />{ago(Number(story.updatedAtMs), language())}</span>
					</div>
				</div>
			</a>
		</li>
	{/each}
</ul>

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 13.75rem), 1fr));
		gap: var(--space-6);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	a {
		display: flex;
		flex-direction: column;
		height: 100%;
		overflow: hidden;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	a:hover {
		background: var(--bg-hover);
	}
	.body {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-1);
		padding: var(--space-3) var(--space-3) var(--space-4);
	}
	h3,
	p {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}
	h3 {
		margin: 0;
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
		line-height: 1.3;
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.foot {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-1) var(--space-2);
		margin-top: auto;
		padding-top: var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.badge {
		padding: 0.125rem 0.375rem;
		border-radius: 0.25rem;
		background: var(--accent-soft);
		color: var(--text-primary);
		font-weight: var(--fw-medium);
	}
	.time {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
	}
	@media (max-width: 900px) {
		ul {
			grid-template-columns: repeat(auto-fill, minmax(min(100%, 9.5rem), 1fr));
			gap: var(--space-3);
		}
		h3 {
			font-size: var(--fs-body);
		}
	}
</style>
