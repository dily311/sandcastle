<script lang="ts">
	import { untrack } from "svelte";
	import { aliasesOf, cardText, greetingsOf, introOf, normalizeAliases, parse, tagsOf, withCard, type CardField } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import GrowingText from "$/ui/GrowingText.svelte";
	import Heading from "$/ui/Heading.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Expressions from "./Expressions.svelte";
	import HostCast from "./HostCast.svelte";
	import StatusSettings from "$/app/side/StatusSettings.svelte";
	import { introPage } from "./introduction";

	/** Everything a person is written with. */
	let { person }: { person: Person } = $props();
	const app = useApp();
	const isCharacter = $derived(person.kind !== "persona");
	const isCard = $derived(person.kind === "character");
	const basics: CardField[] = untrack(() => (person.kind !== "persona" ? ["description", "personality", "scenario"] : ["description"]));
	const advanced: CardField[] = ["mes_example", "system_prompt", "post_history_instructions"];
	const intro = $derived(introOf(person));
	let name = $state(untrack(() => person.name));
	let greetings = $state(untrack(() => greetingsOf(person)));

	const save = (field: CardField, text: string) => app.savePerson(person.id, { cardJson: withCard(person, { [field]: text }) });
	function saveGreetings() {
		const [first = "", ...rest] = greetings.filter(text => text.trim());
		return app.savePerson(person.id, { cardJson: withCard(person, { first_mes: first, alternate_greetings: rest }) });
	}
</script>

{#snippet field(key: CardField)}
	<GrowingText label={t(`card.${key}`)} value={cardText(person, key)} onchange={text => save(key, text)} />
{/snippet}

<section aria-label={t("card.basics")}>
	<Heading title={t("card.basics")} />
	<div class="form">
		<label>{t("providers.name")}<input class="sc-edge sc-field" maxlength="80" bind:value={name} onchange={() => (name.trim() ? app.savePerson(person.id, { name: name.trim() }) : (name = person.name))} /></label>
		{#if !isCharacter}<TextField label={t("people.aliases")} value={aliasesOf(person).join(", ")} onchange={e => app.savePerson(person.id, { metaJson: JSON.stringify({ ...parse(person.metaJson), aliases: normalizeAliases(e.currentTarget.value.split(",")) }) })} />{/if}
		{#each basics as key (key)}{@render field(key)}{/each}
		{#if tagsOf(person).length}<p class="tags">{#each tagsOf(person) as tag, i (i)}<span>{tag}</span>{/each}</p>{/if}
	</div>
</section>
{#if isCard}
	<section aria-label={t("people.introText")}>
		<Heading title={t("people.introText")} />
		<div class="form">
			<p>{t("people.introHelp")}</p>
			<GrowingText label={t("people.introText")} value={intro.text} onchange={text => app.saveIntro(person.id, { text })} />
			{#if introPage(intro.text).scripts}
				<div class="line"><span>{t("people.introScripts")}<small>{t("people.introScriptsHelp")}</small></span><Switch label={t("people.introScripts")} checked={intro.scripts} onchange={scripts => app.saveIntro(person.id, { scripts })} /></div>
			{/if}
		</div>
	</section>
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
	<StatusSettings {person} />
{/if}
{#if isCharacter}
	<section aria-label={t("people.expressions")}><Expressions {person} /></section>
	<section aria-label={t("providers.details")}>
		<Heading title={t("providers.details")} />
		<div class="form">{#each advanced as key (key)}{@render field(key)}{/each}</div>
	</section>
{/if}

<style>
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
	p,
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
	}
	small {
		display: block;
	}
</style>
