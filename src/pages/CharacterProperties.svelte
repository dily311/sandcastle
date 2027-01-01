<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { propertiesOf, withProperties, listValue, validDate, propertyTypes, MAX_FIELDS, MAX_DOCUMENTS, MAX_NAME, MAX_TEXT, type CharacterProperties, type UserProperty, type PropertyType } from "$/app/characterProperties";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { moment } from "$/ui/time";

	let { person }: { person: Person } = $props();
	const app = useApp();
	const properties = $derived(propertiesOf(person));
	// Only library documents the character can link to; never story-private items or prompt bindings.
	const docs = $derived(app.library.all("document").filter(d => d.scope === "global" || (d.scope === "character" && d.scopeId === person.id)));
	const choices = $derived(docs.filter(d => !properties.documents.includes(d.id)).map(d => ({ value: d.id, label: d.name })));
	const latest = () => app.person(person.id) ?? person;
	const save = (patch: Partial<CharacterProperties>) => app.savePerson(person.id, { metaJson: withProperties(latest(), patch) });
	let editing = $state<"tags" | "new" | string | null>(null);
	let name = $state("");
	let type = $state<PropertyType>("text");
	let value = $state("");
	let busy = $state(false);
	const nameTaken = $derived(properties.fields.some(f => f.id !== editing && f.name.toLocaleLowerCase() === name.trim().toLocaleLowerCase()));
	const valid = $derived(editing === "tags" || (!!name.trim() && !nameTaken && (type !== "date" || !value || validDate(value))));

	function tags() {
		editing = "tags";
		value = properties.tags.join(", ");
	}
	function field(item?: UserProperty) {
		editing = item?.id ?? "new";
		name = item?.name ?? "";
		type = item?.type ?? "text";
		value = Array.isArray(item?.value) ? item.value.join(", ") : (item?.value ?? "");
	}
	async function finish() {
		if (!valid || busy || editing === null) return;
		busy = true;
		try {
			if (editing === "tags") await save({ tags: listValue(value) });
			else {
				const fields = propertiesOf(latest()).fields;
				const id = editing === "new" ? crypto.randomUUID() : editing;
				const next: UserProperty = type === "list" ? { id, name: name.trim(), type, value: listValue(value) } : { id, name: name.trim(), type, value };
				await save({ fields: editing === "new" ? [...fields, next] : fields.map(f => f.id === id ? next : f) });
			}
			editing = null;
		} finally { busy = false; }
	}
	function addDoc(id: string) {
		if (docs.some(d => d.id === id)) void save({ documents: [...propertiesOf(latest()).documents, id] });
	}
	function removeDoc(id: string) { void save({ documents: propertiesOf(latest()).documents.filter(d => d !== id) }); }
	function removeField(id: string) { void save({ fields: propertiesOf(latest()).fields.filter(f => f.id !== id) }); }
</script>

<section aria-label={t("properties.title")} class="properties">
	<h3>{t("properties.title")}</h3>
	<div class="row">
		<span class="label">{t("properties.tags")}</span>
		<button type="button" class="value sc-press sc-press-inset" aria-label={t("properties.editTags")} onclick={tags}>
			{#each properties.tags as tag (tag)}<span class="chip">{tag}</span>{:else}<span class="empty">{t("side.none")}</span>{/each}
			<Icon name="edit" small />
		</button>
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
					<IconButton icon="close" label={t("properties.unlink", { name: doc?.name ?? t("properties.missingDoc") })} onclick={() => removeDoc(id)} />
				</span>
			{/each}
			{#if properties.documents.length < MAX_DOCUMENTS && choices.length}<Picker label={t("properties.linkDoc")} value="" options={choices} onchange={addDoc} />
			{:else if !properties.documents.length}<span class="empty">{t("side.none")}</span>{/if}
		</div>
	</div>
	{#each properties.fields as item (item.id)}
		<div class="row">
			<span class="label">{item.name}</span>
			<div class="custom">
				<button type="button" class="value sc-press sc-press-inset" aria-label={t("properties.edit", { name: item.name })} onclick={() => field(item)}>
					{#if Array.isArray(item.value)}{#each item.value as v (v)}<span class="chip">{v}</span>{:else}<span class="empty">{t("side.none")}</span>{/each}
					{:else}{#if item.value}<span>{item.value}</span>{:else}<span class="empty">{t("side.none")}</span>{/if}{/if}
					<Icon name="edit" small />
				</button>
				<IconButton icon="close" label={t("properties.remove", { name: item.name })} onclick={() => removeField(item.id)} />
			</div>
		</div>
	{/each}
	<button type="button" class="add sc-press sc-press-inset" disabled={properties.fields.length >= MAX_FIELDS} onclick={() => field()}><Icon name="plus" small />{t("properties.add")}</button>
</section>

{#if editing !== null}
	<Dialog title={editing === "tags" ? t("properties.editTags") : editing === "new" ? t("properties.add") : t("properties.edit", { name })} onclose={() => editing = null}>
		<div class="form">
			{#if editing !== "tags"}
				<TextField label={t("properties.name")} bind:value={name} maxlength={MAX_NAME} disabled={busy} />
				<Select label={t("properties.type")} value={type} options={propertyTypes.map(value => ({ value, label: t(`properties.${value}`) }))} onchange={next => { type = next; if (next === "date") value = ""; }} disabled={busy} />
			{/if}
			{#if editing !== "tags" && type === "date"}<TextField type="date" label={t("properties.value")} bind:value disabled={busy} />
			{:else}<TextField label={t("properties.value")} bind:value maxlength={MAX_TEXT} placeholder={editing === "tags" || type === "list" ? t("properties.listHint") : undefined} disabled={busy} />{/if}
			<div class="actions"><Button disabled={busy} onclick={() => editing = null}>{t("common.cancel")}</Button><Button look="primary" disabled={!valid || busy} onclick={finish}>{t("common.save")}</Button></div>
		</div>
	</Dialog>
{/if}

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
	.docs { min-width: 0; display: flex; flex-wrap: wrap; gap: var(--space-4); align-items: center; }
	.doc { min-width: 0; max-width: 100%; display: inline-flex; align-items: center; background: var(--color-sunken); border-radius: var(--radius-control); }
	.link { display: inline-flex; align-items: center; gap: var(--space-4); min-width: 0; padding-inline: var(--space-6); text-align: start; overflow-wrap: anywhere; }
	.empty { color: var(--color-text-faint); padding-inline: var(--space-4); }
	.custom { display: flex; min-width: 0; align-items: center; gap: var(--space-4); }
	.custom .value { flex: 1; }
	.add { align-self: start; display: flex; align-items: center; gap: var(--space-6); min-height: var(--height-control); color: var(--color-text-soft); padding-inline: var(--space-6); border-radius: var(--radius-control); }
	.form { display: flex; flex-direction: column; gap: var(--space-12); }
	.actions { display: flex; justify-content: flex-end; gap: var(--space-8); }
</style>
