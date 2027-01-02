<script lang="ts">
	import { drop } from "$/app/drop";
	import { pick } from "$/app/files";
	import { isFavorite } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Back from "$/app/Back.svelte";
	import Contents from "$/ui/Contents.svelte";
	import Heading from "$/ui/Heading.svelte";
	import Page from "$/ui/Page.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Portrait from "$/ui/Portrait.svelte";
	import StoryGrid from "$/ui/StoryGrid.svelte";

	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import PersonForm from "./PersonForm.svelte";
	import { personMenu } from "./personMenu.svelte";

	/** One of the person's own personas, or someone inside a card. */
	let { person }: { person: Person } = $props();
	const app = useApp();
	const isCharacter = $derived(person.kind !== "persona");
	const page = $derived(isCharacter ? ("characters" as const) : ("personas" as const));
	const stories = $derived(app.stories.filter(s => s.personaId === person.id));
	const titles = $derived(isCharacter ? [t("card.basics"), t("card.greetings"), t("host.cast"), t("statusConfig.title"), t("people.expressions"), t("providers.details")] : []);
	let deleting = $state(false);

	async function changePicture(given?: File[]) {
		const [file] = given ?? (await pick("image/*", false));
		if (file) await app.setAvatar(person.id, file);
	}
</script>

<Page>
	<div class="bar">
		<Back />{#if isCharacter}<h1>{t("people.editCharacter", { name: person.name })}</h1>{/if}
		<span>
			{#if isCharacter}<Button onclick={() => app.router.up({ page: "characters", id: person.id })}>{t("people.editDone")}</Button>{/if}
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
		<PersonForm {person} />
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
		gap: var(--space-8);
		padding-bottom: var(--space-16);
	}
	.bar > :global(button:first-child) {
		margin-left: calc(-1 * var(--bleed-icon));
	}
	h1 { font: var(--text-page); overflow-wrap: anywhere; min-width: 0; }
	.bar span {
		display: flex;
		gap: var(--space-4);
		margin-right: calc(-1 * var(--bleed-icon));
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
</style>
