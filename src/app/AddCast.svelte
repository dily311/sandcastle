<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { byName } from "./listing.svelte";
	import { useApp } from "./state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const others = $derived(app.people.filter(p => p.kind === "character" && !app.castOf(story.id).includes(p.id)).toSorted((a, b) => byName(a.name, b.name)));
</script>

{#if others.length}
	<Menu icon="plus" label={t("story.addCast")} items={others.map(p => ({ label: p.name, run: () => app.addCast(story.id, p.id) }))} />
{:else if !app.castOf(story.id).length}
	<Button onclick={() => app.router.go({ page: "characters" })}>{t("nav.characters")}</Button>
{/if}
