<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Switch from "$/ui/Switch.svelte";
	import AddCastDialog from "../AddCastDialog.svelte";
	import { cardText, tagsOf } from "../people";
	import { href } from "../router.svelte";
	import { useApp } from "../state.svelte";
	import { plain } from "./moments";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const here = $derived(app.hereOf(story.id));
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	let adding = $state(false);
</script>

<Panel>
	<Button onclick={() => (adding = true)}><Icon name="plus" small />{t("story.addCast")}</Button>
	{#if cast.length}
		<ul aria-label={t("side.cast")}>
			{#each cast as person, i (person.id)}
				{@const about = tagsOf(person).slice(0, 3).join(" · ") || plain(cardText(person, "description")).slice(0, 80)}
				<li>
					<Face {person} size="2.5rem" />
					<div class="who"><a href={href({ page: "characters", id: person.id })}>{person.name}</a>{#if about}<small>{about}</small>{/if}</div>
					{#if cast.length > 1}<span title={t("cast.here")}><Switch label={t("cast.hereOf", { name: person.name })} checked={here.includes(person.id)} disabled={here.length === 1 && here[0] === person.id} onchange={on => app.setHere(story.id, person, on)} /></span>{/if}
					<IconButton icon="up" label={t("cast.earlier", { name: person.name })} disabled={i === 0} onclick={() => app.moveCast(story.id, person.id, -1)} />
					<IconButton icon="down" label={t("cast.later", { name: person.name })} disabled={i === cast.length - 1} onclick={() => app.moveCast(story.id, person.id, 1)} />
					<IconButton icon="close" label={t("side.detach", { name: person.name })} onclick={() => app.removeCast(story.id, person.id)} />
				</li>
			{/each}
		</ul>
		<p class="note">{t("cast.orderHelp")}{#if cast.length > 1}<br />{t("cast.hereHelp")}{/if}</p>
	{:else}
		<EmptyState icon="characters" title={t("cast.nobody")} body={t("cast.nobodyHelp")} />
	{/if}
</Panel>
{#if adding}<AddCastDialog {story} onclose={() => (adding = false)} />{/if}

<style>
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		padding: var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.who {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		margin-left: var(--space-12);
	}
	a,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	a {
		font: var(--text-body-strong);
	}
	a:hover {
		text-decoration: underline;
	}
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	li :global(button:disabled) {
		opacity: var(--opacity-off);
	}
</style>
