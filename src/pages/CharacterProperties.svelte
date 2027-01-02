<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { propertiesOf, withProperties, listValue, validDate, propertyTypes, MAX_FIELDS, MAX_DOCUMENTS, MAX_NAME, MAX_TEXT, type CharacterProperties, type UserProperty, type PropertyType } from "$/app/characterProperties";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { tick } from "svelte";
	import { cardText, fillNames, tagsOf, withCard } from "$/app/people";
	import Markdown from "$/ui/Markdown.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { moment } from "$/ui/time";

	let { person, facts }: { person: Person; facts: [string, string][] } = $props();
	const app = useApp();
	const properties = $derived(propertiesOf(person));
	const importedTags = $derived([...new Set(tagsOf(person))].filter(tag => !properties.tags.includes(tag)));
	const description = $derived(fillNames(cardText(person, "description").trim(), person.name, app.persona?.name ?? "User"));
	const LONG = 400;
	let whole = $state(false);
	let section = $state<HTMLElement>();
	let form = $state<HTMLFormElement>();
	// Only library documents the character can link to; never story-private items or prompt bindings.
	const docs = $derived(app.library.all("document").filter(d => d.scope === "global" || (d.scope === "character" && d.scopeId === person.id)));
	const choices = $derived(docs.filter(d => !properties.documents.includes(d.id)).map(d => ({ value: d.id, label: d.name })));
	const latest = () => app.person(person.id) ?? person;
	const save = (patch: Partial<CharacterProperties>) => app.savePerson(person.id, { metaJson: withProperties(latest(), patch) }, true);
	let editing = $state<"tags" | "new" | string | null>(null);
	let draftId = $state("");
	let name = $state("");
	let type = $state<PropertyType>("text");
	let value = $state("");
	let busy = $state(false);
	const nameTaken = $derived(properties.fields.some(f => f.id !== (editing === "new" ? draftId : editing) && f.name.toLocaleLowerCase() === name.trim().toLocaleLowerCase()));
	const valid = $derived(editing === "tags" || editing === "description" || (!!name.trim() && !nameTaken && (type !== "date" || !value || validDate(value))));

	async function focusField() { await tick(); form?.querySelector<HTMLElement>("input, textarea, select")?.focus(); }
	async function closeEdit() {
		const key = editing;
		editing = null;
		await tick();
		Array.from(section?.querySelectorAll<HTMLButtonElement>("[data-property-edit]") ?? []).find(button => button.dataset.propertyEdit === key)?.focus();
	}
	function tags() {
		editing = "tags";
		value = properties.tags.join(", ");
		void focusField();
	}
	function editDescription() {
		editing = "description";
		value = cardText(latest(), "description");
		void focusField();
	}
	function field(item?: UserProperty) {
		editing = item?.id ?? "new";
		draftId = item?.id ?? crypto.randomUUID();
		name = item?.name ?? "";
		type = item?.type ?? "text";
		value = Array.isArray(item?.value) ? item.value.join(", ") : (item?.value ?? "");
		void focusField();
	}
	async function finish() {
		if (!valid || busy || editing === null) return;
		busy = true;
		try {
			let saved: boolean;
			if (editing === "tags") saved = await save({ tags: listValue(value) });
			else if (editing === "description") saved = await app.savePerson(person.id, { cardJson: withCard(latest(), { description: value }) }, true);
			else {
				const fields = propertiesOf(latest()).fields;
				const id = draftId;
				const next: UserProperty = type === "list" ? { id, name: name.trim(), type, value: listValue(value) } : { id, name: name.trim(), type, value };
				saved = await save({ fields: fields.some(f => f.id === id) ? fields.map(f => f.id === id ? next : f) : [...fields, next] });
			}
			if (saved) await closeEdit();
		} finally { busy = false; }
	}
	function keyboard(element: HTMLFormElement) {
		const handle = (e: KeyboardEvent) => {
			if (e.isComposing || busy) return;
			if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); void closeEdit(); }
			if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void finish(); }
		};
		element.addEventListener("keydown", handle);
		return () => element.removeEventListener("keydown", handle);
	}
	function addDoc(id: string) {
		if (docs.some(d => d.id === id)) void save({ documents: [...propertiesOf(latest()).documents, id] });
	}
	function removeDoc(id: string) { void save({ documents: propertiesOf(latest()).documents.filter(d => d !== id) }); }
	function removeField(id: string) { void save({ fields: propertiesOf(latest()).fields.filter(f => f.id !== id) }); }
</script>

<section aria-label={t("properties.title")} class="properties" bind:this={section}>
	<h3>{t("properties.title")}</h3>
	{#each facts as [label, detail] (label)}
		<div class="row"><span class="label">{label}</span><span class="value">{detail}</span></div>
	{/each}
	<div class="row">
		<span class="label">{t("card.description")}</span>
		{#if editing === "description"}{@render editor()}
		{:else}<div class="custom description">
			<div class="value description-text">
				{#if description}
					<div class="words" class:folded={description.length > LONG && !whole}><Markdown text={description} /></div>
					{#if description.length > LONG}<button type="button" class="toggle" onclick={() => whole = !whole}>{t(whole ? "people.less" : "people.more")}</button>{/if}
				{:else}<span class="empty">{t("people.noAbout")}</span>{/if}
			</div>
			<IconButton icon="edit" label={t("properties.editDescription")} data-property-edit="description" disabled={editing !== null} onclick={editDescription} />
		</div>{/if}
	</div>
	<div class="row">
		<span class="label">{t("properties.tags")}</span>
		{#if editing === "tags"}
			<div class="tag-editor">
				{#if importedTags.length}<div class="value">{#each importedTags as tag (tag)}<span class="chip imported" title={t("properties.importedTag")}>{tag}</span>{/each}</div>{/if}
				{@render editor()}
			</div>
		{:else}
			<button type="button" class="value sc-press sc-press-inset" aria-label={t("properties.editTags")} data-property-edit="tags" disabled={editing !== null} onclick={tags}>
				{#each importedTags as tag (tag)}<span class="chip imported" title={t("properties.importedTag")}>{tag}</span>{/each}
				{#each properties.tags as tag (tag)}<span class="chip">{tag}</span>{/each}
				{#if !importedTags.length && !properties.tags.length}<span class="empty">{t("side.none")}</span>{/if}
				<Icon name="edit" small />
			</button>
		{/if}
	</div>
	<div class="row">
		<span class="label">{t("properties.created")}</span>
		<span class="value date">{moment(Number(person.createdAtMs), language())}</span>
	</div>
	<div class="row">
		<span class="label">{t("properties.documents")}</span>
		<div class="docs">
			{#each properties.documents as id (id)}
				{@const doc = docs.find(d => d.id === id)}
				<span class="doc">
					{#if doc}<button type="button" class="link sc-press sc-press-inset" onclick={() => app.router.go({ page: "library", id })}><Icon name="overview" small />{doc.name}</button>
					{:else}<span class="empty">{t("properties.missingDoc")}</span>{/if}
					<IconButton icon="close" label={t("properties.unlink", { name: doc?.name ?? t("properties.missingDoc") })} disabled={editing !== null} onclick={() => removeDoc(id)} />
				</span>
			{/each}
			{#if editing === null && properties.documents.length < MAX_DOCUMENTS && choices.length}<Picker label={t("properties.linkDoc")} value="" options={choices} onchange={addDoc} />
			{:else if !properties.documents.length}<span class="empty">{t("side.none")}</span>{/if}
		</div>
	</div>
	{#each properties.fields as item (item.id)}
		<div class="row">
			<span class="label">{item.name}</span>
			{#if editing === item.id}{@render editor()}
			{:else}<div class="custom">
				<button type="button" class="value sc-press sc-press-inset" aria-label={t("properties.edit", { name: item.name })} data-property-edit={item.id} disabled={editing !== null} onclick={() => field(item)}>
					{#if Array.isArray(item.value)}{#each item.value as v (v)}<span class="chip">{v}</span>{:else}<span class="empty">{t("side.none")}</span>{/each}
					{:else}{#if item.value}<span>{item.value}</span>{:else}<span class="empty">{t("side.none")}</span>{/if}{/if}
					<Icon name="edit" small />
				</button>
				<IconButton icon="close" label={t("properties.remove", { name: item.name })} disabled={editing !== null} onclick={() => removeField(item.id)} />
			</div>{/if}
		</div>
	{/each}
	{#if editing === "new"}<div class="row"><span class="label">{t("properties.add")}</span>{@render editor()}</div>
	{:else}<button type="button" class="add sc-press sc-press-inset" data-property-edit="new" disabled={editing !== null || properties.fields.length >= MAX_FIELDS} onclick={() => field()}><Icon name="plus" small />{t("properties.add")}</button>{/if}
</section>

{#snippet editor()}
	<form class="form" bind:this={form} aria-label={editing === "description" ? t("properties.editDescription") : editing === "tags" ? t("properties.editTags") : editing === "new" ? t("properties.add") : t("properties.edit", { name })} onsubmit={e => { e.preventDefault(); void finish(); }} {@attach keyboard}>
		{#if editing === "description"}
			<TextField label={t("card.description")} bare rows={5} bind:value disabled={busy} />
		{:else}
			{#if editing !== "tags"}
				<TextField label={t("properties.name")} bind:value={name} maxlength={MAX_NAME} disabled={busy} />
				<Select label={t("properties.type")} value={type} options={propertyTypes.map(value => ({ value, label: t(`properties.${value}`) }))} onchange={next => { type = next; if (next === "date") value = ""; }} disabled={busy} />
			{/if}
			{#if editing !== "tags" && type === "date"}<TextField type="date" label={t("properties.value")} bind:value disabled={busy} />
			{:else}<TextField label={t("properties.value")} bind:value maxlength={MAX_TEXT} placeholder={editing === "tags" || type === "list" ? t("properties.listHint") : undefined} disabled={busy} />{/if}
		{/if}
		<div class="actions"><Button disabled={busy} onclick={closeEdit}>{t("common.cancel")}</Button><Button type="submit" look="primary" disabled={!valid || busy}>{t("common.save")}</Button></div>
	</form>
{/snippet}
<style>
	.properties { display: flex; flex-direction: column; gap: var(--space-4); min-width: 0; max-width: var(--width-story); font: var(--text-body); }
	h3 { font: var(--text-body-strong); margin-bottom: var(--space-4); }
	.row { display: grid; grid-template-columns: minmax(0, var(--width-label)) minmax(0, 1fr); align-items: start; gap: var(--space-10); }
	.label { color: var(--color-text-faint); overflow-wrap: anywhere; padding-block: var(--space-6); }
	.value { min-width: 0; min-height: var(--height-control); padding: var(--space-4) var(--space-6); display: flex; align-items: center; flex-wrap: wrap; text-align: start; gap: var(--space-4); border-radius: var(--radius-control); overflow-wrap: anywhere; }
	button.value { justify-content: flex-start; }
	.value > :global(.icon) { margin-inline-start: auto; color: var(--color-text-faint); }
	.date { padding-inline: var(--space-6); }
	.chip { background: var(--color-sunken); border-radius: var(--radius-small); padding: var(--space-2) var(--space-6); max-width: 100%; overflow-wrap: anywhere; }
	.docs { min-width: 0; min-height: var(--height-control); display: flex; flex-wrap: wrap; gap: var(--space-4); align-items: center; padding-block: var(--space-2); }
	.doc { min-width: 0; max-width: 100%; display: inline-flex; align-items: center; background: var(--color-sunken); border-radius: var(--radius-control); }
	.link { display: inline-flex; align-items: center; gap: var(--space-4); min-width: 0; padding-inline: var(--space-6); text-align: start; overflow-wrap: anywhere; }
	.empty { color: var(--color-text-faint); }
	.docs > .empty { padding-inline: var(--space-6); }
	.custom { display: flex; min-width: 0; align-items: center; gap: var(--space-4); margin-inline-end: calc(-1 * var(--bleed-icon)); }
	.custom .value { flex: 1; }
	.description { align-items: flex-start; }
	.description-text { display: block; }
	.description-text :global(.text) { font: var(--text-body); }
	.words { overflow-wrap: anywhere; user-select: text; }
	.folded { max-height: 11rem; overflow: hidden; mask-image: linear-gradient(black 60%, transparent); }
	.toggle { color: var(--color-text-soft); text-decoration: underline; font: inherit; }
	.tag-editor { min-width: 0; }
	.imported { color: var(--color-text-soft); }
	.add { align-self: start; display: flex; align-items: center; gap: var(--space-6); min-height: var(--height-control); margin-inline-start: calc(-1 * var(--space-6)); color: var(--color-text-soft); padding-inline: var(--space-6); border-radius: var(--radius-control); }
	.form { display: flex; flex-direction: column; gap: var(--space-8); min-width: 0; padding: var(--space-6); border-radius: var(--radius-control); background: var(--color-sunken); }
	.actions { display: flex; justify-content: flex-end; gap: var(--space-8); }
</style>
