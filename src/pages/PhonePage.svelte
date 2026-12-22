<script lang="ts">
	import Phone from "$/app/side/Phone.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Picker from "$/ui/Picker.svelte";

	/** The phone of any story, one at a time. */
	const app = useApp();
	let picked = $state<string | null>(null);
	const story = $derived(app.story(picked ?? app.lastStory ?? "") ?? app.stories[0]);
	$effect(() => {
		if (story) void app.library.open(story.id);
	});
</script>

{#if story}
	<div class="page">
		<div class="which"><Picker label={t("phone.whose")} value={story.id} options={app.stories.map(s => ({ value: s.id, label: s.title, detail: app.person(s.personaId)?.name }))} onchange={id => (picked = id)} /></div>
		<div class="device">{#key story.id}<Phone {story} />{/key}</div>
	</div>
{:else if app.loaded}
	<EmptyState title={t("stories.none")}><Button look="primary" onclick={() => app.newStory()}>{t("stories.new")}</Button></EmptyState>
{/if}

<style>
	.page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-3);
		width: 100%;
		max-width: 28rem;
		min-height: 0;
		margin: 0 auto;
		padding: var(--space-2) var(--space-3) var(--space-3);
	}
	.which {
		--bg-main: var(--bg-sunken);
	}
	.device {
		flex: 1;
		min-height: 0;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		padding-top: var(--space-3);
	}
</style>
