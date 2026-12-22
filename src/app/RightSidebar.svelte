<script lang="ts">
	import type { CastMemberV1, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { useApp } from "./state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	let cast = $state.raw<CastMemberV1[]>([]);
	const time = $derived(new Date(Number(story.clock.effectiveClockAtMs)).toLocaleString(language(), { dateStyle: "long", timeStyle: "short" }));

	$effect(() => {
		let current = true;
		app.commands.storyListCastV1(story.id).then(
			found => current && (cast = found),
			error => current && showError(t("error.load"), error),
		);
		return () => (current = false);
	});
</script>

<aside aria-label={t("side.right")}>
	<dl>
		<div><dt>{t("story.persona")}</dt><dd>{app.person(story.personaId)?.name ?? t("story.nobody")}</dd></div>
		<div><dt>{t("story.cast")}</dt><dd>{cast.filter(c => c.personId !== story.personaId).map(c => c.name).join(", ") || t("story.nobody")}</dd></div>
		<div><dt>{t("story.clock")}</dt><dd>{time}</dd></div>
	</dl>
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
</style>
