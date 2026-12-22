<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Face from "$/ui/Face.svelte";
	import AddCast from "./AddCast.svelte";
	import { href } from "./router.svelte";
	import StoryModel from "./StoryModel.svelte";
	import { useApp } from "./state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const time = $derived(new Date(Number(story.clock.effectiveClockAtMs)).toLocaleString(language(), { dateStyle: "long", timeStyle: "short" }));
</script>

<aside aria-label={t("side.right")}>
	<dl>
		<div><dt>{t("story.persona")}</dt><dd>{app.person(story.personaId)?.name ?? t("story.nobody")}</dd></div>
		<div>
			<dt class="cast">{t("story.cast")}<AddCast {story} /></dt>
			{#each cast as person (person.id)}
				<dd><a href={href({ page: "characters", id: person.id })}><Face {person} size="1.5rem" />{person.name}</a></dd>
			{:else}
				<dd>{t("story.nobody")}</dd>
			{/each}
		</div>
		<div><dt>{t("story.clock")}</dt><dd>{time}</dd></div>
	</dl>
	<StoryModel {story} />
</aside>

<style>
	aside {
		height: 100%;
		padding: calc(var(--space-4) + var(--safe-top)) calc(var(--space-3) + var(--safe-right)) calc(var(--space-4) + var(--safe-bottom)) var(--space-3);
		overflow-y: auto;
	}
	dl {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		margin: 0;
		padding: var(--space-3);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	dt {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
	}
	dd {
		margin: 0;
		font-size: var(--fs-secondary);
	}
	.cast {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	a {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 2rem;
	}
	a:hover {
		text-decoration: underline;
	}
</style>
