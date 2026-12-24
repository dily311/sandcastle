<script lang="ts">
	import { untrack } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import BarTools from "$/app/BarTools.svelte";
	import { choosePicture } from "$/app/choosing.svelte";
	import { assetsOf, cardText, greetingsOf, introOf, parse, tagsOf, withCard, type CardField } from "$/app/people";
	import { loreOf } from "$/app/side/lore";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import AsideLayout from "$/ui/AsideLayout.svelte";
	import CardGrid from "$/ui/CardGrid.svelte";
	import FieldPair from "$/ui/FieldPair.svelte";
	import FieldTools from "$/ui/FieldTools.svelte";
	import FormSection from "$/ui/FormSection.svelte";
	import GrowingText from "$/ui/GrowingText.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ListRow from "$/ui/ListRow.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Page from "$/ui/Page.svelte";
	import PictureField from "$/ui/PictureField.svelte";
	import PictureTile from "$/ui/PictureTile.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import Toc from "$/ui/Toc.svelte";
	import { createCharacterPictures } from "./characterPictures.svelte";
	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import { personMenu } from "./personMenu.svelte";

	/** Everything a character is made of, on one long page. What is written is kept at once. */
	let { person }: { person: Person } = $props();
	const app = useApp();
	const page = "characters";
	const advanced: CardField[] = ["mes_example", "system_prompt", "post_history_instructions"];
	let scroller = $state<HTMLElement>();
	let name = $state(untrack(() => person.name));
	let tags = $state(untrack(() => tagsOf(person).join(", ")));
	let greetings = $state(untrack(() => greetingsOf(person)));
	let deleting = $state(false);
	const pictures = createCharacterPictures(app, () => person);
	const shown = $derived(pictures.list.map(e => ({ sha256: e.blobSha256, name: `${person.name} · ${e.label}` })));
	const books = $derived(app.library.all("lorebook").filter(b => b.scope === "character" && b.scopeId === person.id));
	$effect(() => void app.library.load().catch(() => {}));

	const save = (field: CardField, text: string) => app.savePerson(person.id, { cardJson: withCard(person, { [field]: text }) });
	const saveMeta = (patch: Record<string, unknown>) => app.savePerson(person.id, { metaJson: JSON.stringify({ ...parse(person.metaJson), ...patch }) });
	function saveGreetings() {
		const [first = "", ...rest] = greetings.filter(text => text.trim());
		return app.savePerson(person.id, { cardJson: withCard(person, { first_mes: first, alternate_greetings: rest }) });
	}
	async function changePicture() {
		const sha = await choosePicture(assetsOf(person).avatar);
		if (sha) await app.setAvatar(person.id, sha);
	}
	async function addBook() {
		const made = await app.library.add("lorebook", person.name, { entries: [] }, "character", person.id);
		if (made) app.router.go({ page: "library", id: made.id });
	}
	const parts = $derived([
		{ id: "basics", label: t("people.basics") },
		{ id: "greetings", label: t("card.greetings"), count: greetings.length },
		{ id: "pictures", label: t("people.expressions"), count: pictures.list.length },
		{ id: "links", label: t("people.links"), count: books.length },
		{ id: "advanced", label: t("people.advanced") },
	]);
</script>

{#snippet field(key: CardField)}
	<GrowingText label={t(`card.${key}`)} value={cardText(person, key)} onchange={text => save(key, text)} />
{/snippet}

<BarTools><Menu icon="dots" label={t("stories.menu", { title: person.name })} items={personMenu(app, person, () => (deleting = true), ["edit"])} /></BarTools>
<Page width="edit" bind:element={scroller}>
	<AsideLayout size="edit">
		{#snippet aside()}
			<PictureField label={t("people.picture")} onclick={changePicture}><Thumb {person} shape="fill" large /></PictureField>
			<Toc label={t("people.parts")} items={parts} {scroller} />
		{/snippet}
		<FormSection id="basics" title={t("people.basics")}>
			<FieldPair>
				<TextField label={t("providers.name")} maxlength={80} bind:value={name} onchange={() => (name.trim() ? app.savePerson(person.id, { name: name.trim() }) : (name = person.name))} />
				<TextField label={t("people.tags")} placeholder={t("people.tagsHint")} bind:value={tags} onchange={() => saveMeta({ tags: tags.split(",").map(tag => tag.trim()).filter(Boolean) })} />
			</FieldPair>
			{@render field("description")}
			{@render field("personality")}
			{@render field("scenario")}
			<GrowingText label={t("people.notes")} help={t("people.notesHelp")} value={introOf(person)} onchange={text => saveMeta({ creator_notes: text })} />
		</FormSection>
		<FormSection id="greetings" title={t("card.greetings")}>
			{#snippet tools()}<IconButton look="add" icon="plus" label={t("card.addGreeting")} onclick={() => greetings.push("")} />{/snippet}
			{#each greetings as _, i (i)}
				<GrowingText label={t("card.greeting", { n: String(i + 1) })} value={greetings[i]} onchange={text => ((greetings[i] = text), saveGreetings())}>
					{#snippet tools()}<IconButton look="small" icon="trash" label={t("card.removeGreeting", { n: String(i + 1) })} onclick={() => (greetings.splice(i, 1), saveGreetings())} />{/snippet}
				</GrowingText>
			{/each}
		</FormSection>
		<FormSection id="pictures" title={t("people.expressions")} help={t("people.expressionsHelp")}>
			{#snippet tools()}
				<IconButton icon="download" label={t("people.unpack")} disabled={pictures.busy} onclick={pictures.unpack} />
				<IconButton look="add" icon="plus" label={t("people.addExpressions")} disabled={pictures.busy} onclick={pictures.add} />
			{/snippet}
			{#if pictures.list.length}
				<CardGrid of="face" label={t("people.expressions")}>
					{#each pictures.list as one, i (one.label)}
						<PictureTile sha256={one.blobSha256} among={shown} onremove={() => pictures.remove(i)} removeLabel={t("side.delete", { name: one.label })}>
							<TextField bare centered label={t("people.expressionName", { name: one.label })} value={one.label} onchange={e => pictures.rename(i, e.currentTarget.value) || (e.currentTarget.value = one.label)} />
						</PictureTile>
					{/each}
				</CardGrid>
			{/if}
		</FormSection>
		<FormSection id="links" title={t("people.links")}>
			<FieldTools label={t("library.lorebook")}><IconButton look="small" icon="plus" label={t("people.addBook")} onclick={addBook} /></FieldTools>
			{#if books.length}
				<div>{#each books as book (book.id)}<ListRow size="face" title={book.name} detail={t("people.entries", { count: String(loreOf(book).length) })} onclick={() => app.router.go({ page: "library", id: book.id })}>{#snippet picture()}<Thumb name={book.name} shape="square" size="var(--face-sm)" />{/snippet}</ListRow>{/each}</div>
			{/if}
		</FormSection>
		<FormSection id="advanced" title={t("people.advanced")}>{#each advanced as key (key)}{@render field(key)}{/each}</FormSection>
	</AsideLayout>
</Page>

{#if deleting}<DeletePersonDialog {person} ondeleted={() => app.router.replace({ page })} onclose={() => (deleting = false)} />{/if}
