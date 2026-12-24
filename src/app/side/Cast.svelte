<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import AddCastDialog from "../AddCastDialog.svelte";
	import { cardText, tagsOf } from "../people";
	import { href } from "../router.svelte";
	import { useApp } from "../state.svelte";
	import { plain } from "./moments";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	let adding = $state(false);
	let query = $state("");
	const MANY = 7;
	const shown = $derived(cast.filter(p => p.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));
</script>

<Panel>
	<Button onclick={() => (adding = true)}><Icon name="plus" small />{t("story.addCast")}</Button>
	{#if cast.length > MANY}<SearchField bind:value={query} />{/if}
	{#if cast.length}
		<ul aria-label={t("side.cast")}>
			{#each shown as person (person.id)}
				{@const i = cast.indexOf(person)}
				{@const about = tagsOf(person).slice(0, 3).join(" · ") || plain(cardText(person, "description")).slice(0, 80)}
				<li>
					<Thumb {person} size="2rem" />
					<div class="who"><a href={href({ page: "characters", id: person.id })}>{person.name}</a>{#if about}<small>{about}</small>{/if}</div>
					<IconButton icon="up" label={t("cast.earlier", { name: person.name })} disabled={i === 0} onclick={() => app.moveCast(story.id, person.id, -1)} />
					<IconButton icon="down" label={t("cast.later", { name: person.name })} disabled={i === cast.length - 1} onclick={() => app.moveCast(story.id, person.id, 1)} />
					<IconButton icon="close" label={t("side.detach", { name: person.name })} onclick={() => app.removeCast(story.id, person.id)} />
				</li>
			{/each}
		</ul>
		<p class="note">{t("cast.orderHelp")}</p>
	{:else}
		<EmptyState title={t("cast.nobody")} body={t("cast.nobodyHelp")} />
	{/if}
</Panel>
{#if adding}<AddCastDialog {story} onclose={() => (adding = false)} />{/if}

<style>
	ul {
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: var(--space-15) 0;
		border-radius: var(--radius-item);
		background: var(--bg-control);
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		padding: var(--space-15) var(--space-2) var(--space-15) var(--space-3);
	}
	.who {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		margin-left: var(--space-3);
	}
	a,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	a {
		font-size: var(--fs-secondary);
		font-weight: var(--fw-bold);
	}
	a:hover {
		text-decoration: underline;
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	li :global(button:not(:hover)) {
		background: transparent;
	}
	li :global(button:disabled) {
		opacity: 0.3;
	}
</style>
