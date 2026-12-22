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
		<div class="device">{#key story.id}<Phone {story} bare {chooser} />{/key}</div>
	</div>
	{#snippet chooser()}<Picker label={t("phone.whose")} value={story.id} options={app.stories.map(s => ({ value: s.id, label: s.title, detail: app.person(s.personaId)?.name }))} onchange={id => (picked = id)} />{/snippet}
{:else if app.loaded}
	<EmptyState title={t("stories.none")}><Button look="primary" onclick={() => app.newStory()}>{t("stories.new")}</Button></EmptyState>
{/if}

<style>
	.page {
		display: flex;
		flex: 1;
		align-items: center;
		justify-content: center;
		min-height: 0;
		padding: var(--space-2) var(--space-3) var(--space-5);
	}
	.device {
		width: 24rem;
		height: min(48rem, 100%);
		overflow: hidden;
		border: 0.5rem solid var(--text-primary);
		border-radius: 2.5rem;
	}
	/* On a phone, the phone is the screen. */
	@media (max-width: 900px) {
		.page {
			padding: 0;
		}
		.device {
			width: 100%;
			height: 100%;
			border: 0;
			border-radius: 0;
		}
	}
</style>
