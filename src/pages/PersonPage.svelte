<script lang="ts">
	import { drop } from "$/app/drop";
	import { untrack } from "svelte";
	import { pick } from "$/app/files";
	import { cardText, greetingsOf, isFavorite, tagsOf, withCard, type CardField } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Back from "$/app/Back.svelte";
	import Contents from "$/ui/Contents.svelte";
	import Heading from "$/ui/Heading.svelte";
	import Page from "$/ui/Page.svelte";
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
	const titles = $derived(isCard ? [t("card.basics"), t("card.greetings"), t("host.cast"), t("people.expressions"), t("providers.details")] : isCharacter ? [t("card.basics"), t("people.expressions"), t("providers.details")] : []);
	let greetings = $state(untrack(() => greetingsOf(person)));
	let deleting = $state(false);

	const save = (field: CardField, text: string) => app.savePerson(person.id, { cardJson: withCard(person, { [field]: text }) });
	function saveGreetings() {
		const [first = "", ...rest] = greetings.filter(text => text.trim());
		return app.savePerson(person.id, { cardJson: withCard(person, { first_mes: first, alternate_greetings: rest }) });
	}
	async function changePicture(given?: File[]) {
		const [file] = given ?? (await pick("image/*", false));
		if (file) await app.setAvatar(person.id, file);
	}
</script>

{#snippet field(key: CardField)}
	<GrowingText label={t(`card.${key}`)} value={cardText(person, key)} onchange={text => save(key, text)} />
{/snippet}

<Page>
	<div class="bar">
		<Back />
		<span>
			<IconButton icon="heart" label={t(isFavorite(person) ? "people.unfavorite" : "people.favorite")} aria-pressed={isFavorite(person)} onclick={() => app.favor(person.id, !isFavorite(person))} />
			<Menu icon="dots" label={t("stories.menu", { title: person.name })} items={personMenu(app, person, () => (deleting = true)).slice(1)} />
		</span>
	</div>
	<Contents start label={t("side.chapters")} {titles}>
		{#snippet index()}
			<div class="face">
				<button type="button" class="picture" aria-label={t("people.picture")} title={t("people.picture")} onclick={() => changePicture()} {@attach drop("image/*", changePicture, { over: "[data-region=main]", one: true })}><Portrait {person} /></button>
				{#if !isCharacter}<Button disabled={app.persona?.id === person.id} onclick={() => app.change({ defaultPersonaId: person.id })}>{t(app.persona?.id === person.id ? "people.isDefault" : "providers.makeDefault")}</Button>{/if}
			</div>
		{/snippet}
		<section aria-label={t("card.basics")}>
			<Heading title={t("card.basics")} />
			<div class="form">
				<label>{t("providers.name")}<input class="sc-edge sc-field" maxlength="80" bind:value={name} onchange={() => (name.trim() ? app.savePerson(person.id, { name: name.trim() }) : (name = person.name))} /></label>
				{#each basics as key (key)}{@render field(key)}{/each}
				{#if tagsOf(person).length}<p class="tags">{#each tagsOf(person) as tag, i (i)}<span>{tag}</span>{/each}</p>{/if}
			</div>
		</section>
		{#if isCard}
			<section aria-label={t("card.greetings")}>
				<Heading title={t("card.greetings")} count={greetings.length}><Button onclick={() => greetings.push("")}><Icon name="plus" small />{t("card.addGreeting")}</Button></Heading>
				<div class="form">
					{#each greetings as _, i (i)}
						<div class="greeting">
							<GrowingText label={t("card.greeting", { n: String(i + 1) })} value={greetings[i]} onchange={text => ((greetings[i] = text), saveGreetings())} />
							<IconButton icon="trash" label={t("card.removeGreeting", { n: String(i + 1) })} onclick={() => (greetings.splice(i, 1), saveGreetings())} />
						</div>
					{/each}
				</div>
			</section>
			<section aria-label={t("host.cast")}><HostCast host={person} /></section>
		{/if}
		{#if isCharacter}
			<section aria-label={t("people.expressions")}><Expressions {person} /></section>
			<section aria-label={t("providers.details")}>
				<Heading title={t("providers.details")} />
				<div class="form">{#each advanced as key (key)}{@render field(key)}{/each}</div>
			</section>
		{/if}
		{#if !isCharacter && stories.length}
			<section aria-label={t("nav.stories")}>
				<Heading title={t("nav.stories")} count={stories.length} />
				<StoryGrid {stories} />
			</section>
		{/if}
	</Contents>
</Page>

{#if deleting}<DeletePersonDialog {person} ondeleted={() => app.router.replace({ page })} onclose={() => (deleting = false)} />{/if}

<style>
	.bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: 0 calc(-1 * var(--bleed-icon));
		padding-bottom: var(--space-16);
	}
	.bar span {
		display: flex;
		gap: var(--space-4);
		margin-left: auto;
	}
	.bar :global([aria-pressed="true"]) {
		background-color: transparent;
		color: var(--color-red-text);
	}
	.face {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		padding-bottom: var(--space-12);
	}
	.picture {
		width: var(--width-tile-small);
		overflow: hidden;
		border-radius: var(--radius-card);
		font: var(--text-page);
		aspect-ratio: var(--ratio-portrait);
	}
	.picture:hover {
		opacity: var(--opacity-hover);
	}
	.form {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		color: var(--color-text-soft);
	}
	input {
		min-height: var(--height-button);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text);
	}
	.tags {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
	}
	.tags span {
		padding: var(--space-2) var(--space-8);
		border-radius: var(--radius-small);
		background-color: var(--color-scope-global);
		color: var(--color-on-scope-global);
		font: var(--text-caption-medium);
	}
	.greeting {
		display: flex;
		align-items: flex-start;
		gap: var(--space-4);
	}
</style>
