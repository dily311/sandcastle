<script lang="ts">
	import { untrack } from "svelte";
	import { pick } from "$/app/files";
	import { cardText, greetingsOf, isFavorite, tagsOf, withCard, type CardField } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import GrowingText from "$/ui/GrowingText.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Portrait from "$/ui/Portrait.svelte";
	import StoryGrid from "$/ui/StoryGrid.svelte";

	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import HostCast from "./HostCast.svelte";
	import Expressions from "./Expressions.svelte";
	import { personMenu } from "./personMenu.svelte";

	let { person }: { person: Person } = $props();
	const app = useApp();
	const isCharacter = $derived(person.kind !== "persona");
	const isCard = $derived(person.kind === "character");
	const page = $derived(isCharacter ? ("characters" as const) : ("personas" as const));
	const basics: CardField[] = untrack(() => (person.kind !== "persona" ? ["description", "personality", "scenario"] : ["description"]));
	const advanced: CardField[] = ["mes_example", "system_prompt", "post_history_instructions"];
	const stories = $derived(app.stories.filter(s => s.personaId === person.id));
	let name = $state(untrack(() => person.name));
	let greetings = $state(untrack(() => greetingsOf(person)));
	let deleting = $state(false);

	const save = (field: CardField, text: string) => app.savePerson(person.id, { cardJson: withCard(person, { [field]: text }) });
	function saveGreetings() {
		const [first = "", ...rest] = greetings.filter(text => text.trim());
		return app.savePerson(person.id, { cardJson: withCard(person, { first_mes: first, alternate_greetings: rest }) });
	}
	async function changePicture() {
		const [file] = await pick("image/*", false);
		if (file) await app.setAvatar(person.id, file);
	}
</script>

{#snippet field(key: CardField)}
	<GrowingText label={t(`card.${key}`)} value={cardText(person, key)} onchange={text => save(key, text)} />
{/snippet}

<article>
	<header>
		<button type="button" class="picture" aria-label={t("people.picture")} title={t("people.picture")} onclick={changePicture}><Portrait {person} /></button>
		<div class="head">
			<div class="title">
			<input
				class="name"
				aria-label={t("providers.name")}
				maxlength="80"
				bind:value={name}
				onchange={() => (name.trim() ? app.savePerson(person.id, { name: name.trim() }) : (name = person.name))}
			/>
				<IconButton icon="heart" label={t(isFavorite(person) ? "people.unfavorite" : "people.favorite")} aria-pressed={isFavorite(person)} onclick={() => app.favor(person.id, !isFavorite(person))} />
				<Menu icon="dots" label={t("stories.menu", { title: person.name })} items={personMenu(app, person, () => (deleting = true)).slice(1)} />
			</div>
			{#if tagsOf(person).length}<p class="tags">{#each tagsOf(person) as tag, i (i)}<span>{tag}</span>{/each}</p>{/if}
			<div class="actions">
				{#if isCharacter}
					<Button look="primary" onclick={() => app.router.up({ page, id: person.id })}><Icon name="check" small />{t("people.doneEditing")}</Button>
				{:else}
					<Button disabled={app.persona?.id === person.id} onclick={() => app.change({ defaultPersonaId: person.id })}>{t(app.persona?.id === person.id ? "people.isDefault" : "providers.makeDefault")}</Button>
				{/if}
			</div>
		</div>
	</header>
	{#each basics as key (key)}{@render field(key)}{/each}
	{#if isCard}
		<section>
			<h2>{t("card.greetings")}</h2>
			{#each greetings as _, i (i)}
				<div class="greeting">
					<GrowingText label={t("card.greeting", { n: String(i + 1) })} value={greetings[i]} onchange={text => ((greetings[i] = text), saveGreetings())} />
					<IconButton icon="close" label={t("card.removeGreeting", { n: String(i + 1) })} onclick={() => (greetings.splice(i, 1), saveGreetings())} />
				</div>
			{/each}
			<Button onclick={() => greetings.push("")}>{t("card.addGreeting")}</Button>
		</section>
		<HostCast host={person} />
	{/if}
	{#if isCharacter}
		<Expressions {person} />
		<details>
			<summary>{t("providers.details")}</summary>
			<div class="more">{#each advanced as key (key)}{@render field(key)}{/each}</div>
		</details>
	{/if}
	{#if !isCharacter && stories.length}
		<section>
			<h2>{t("nav.stories")}</h2>
			<StoryGrid {stories} />
		</section>
	{/if}
</article>

{#if deleting}<DeletePersonDialog {person} ondeleted={() => app.router.replace({ page })} onclose={() => (deleting = false)} />{/if}

<style>
	article {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		width: 100%;
		max-width: 48rem;
		margin: 0 auto;
		padding: var(--space-3) var(--space-5) var(--space-8);
	}
	header {
		display: flex;
		gap: var(--space-5);
	}
	.picture {
		width: 9rem;
		aspect-ratio: 3 / 4;
		flex-shrink: 0;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		font-size: 3rem;
	}
	.head {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-3);
		min-width: 0;
	}
	.title {
		display: flex;
		align-items: center;
		gap: var(--space-1);
	}
	.name {
		flex: 1;
		min-width: 0;
		width: 100%;
		padding: 0 var(--space-2);
		margin-left: calc(-1 * var(--space-2));
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--fs-section-heading);
		font-weight: var(--fw-heavy);
		line-height: 1.3;
	}
	.name:hover,
	.name:focus {
		background: var(--bg-sunken);
	}
	.tags {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.tags span {
		padding: 0.125rem 0.5rem;
		border-radius: 0.25rem;
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-top: auto;
	}
	section {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-3);
	}
	section > :global(ul) {
		width: 100%;
	}
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
	}
	.greeting {
		display: flex;
		gap: var(--space-1);
		width: 100%;
	}
	summary {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
		cursor: pointer;
	}
	.more {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		margin-top: var(--space-4);
	}
	@media (max-width: 900px) {
		article {
			padding: var(--space-2) var(--space-4) var(--space-6);
		}
		.picture {
			width: 6.5rem;
		}
		.name {
			font-size: var(--fs-subsection-heading);
		}
	}
	.title :global([aria-pressed="true"]) {
		color: var(--red);
	}
</style>
