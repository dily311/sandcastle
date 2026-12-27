<script lang="ts">
	import { untrack } from "svelte";
	import type { CardNodeV1 as Node, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { parse } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import Rendered from "$/pages/story/Rendered.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import TextField from "$/ui/TextField.svelte";

	/** A tag the model may write, and what it looks like. */
	let { item }: { item: Item } = $props();
	const app = useApp();
	const start = untrack(() => parse(item.dataJson));
	const text = (value: unknown) => (typeof value === "string" ? value : "");
	let tag = $state(text(start.tag));
	let description = $state(text(start.description));
	let template = $state(text(start.template));
	let attributes = $state((Array.isArray(start.attributes) ? start.attributes : []).map(a => ({ name: text(a.name), description: text(a.description), default: text(a.default) })));
	const written = $derived(JSON.stringify({ tag: tag.trim(), description, attributes: attributes.map(a => ({ ...a, name: a.name.trim() })), template }));
	const usage = $derived(`<${tag.trim()}${attributes.map(a => ` ${a.name.trim()}="${a.default || a.name.trim()}"`).join("")}>${t("cards.inside")}</${tag.trim()}>`);
	let nodes = $state.raw<Node[] | null>([]);
	let turn = 0;
	let last = untrack(() => written);

	/** The engine says whether the card is valid by drawing it. Only valid ones are saved. */
	async function save() {
		const mine = ++turn;
		const now = written;
		let drawn: Node[] | null = null;
		try {
			drawn = await app.commands.storyCardPreviewV1(now, usage);
		} catch {
			drawn = null;
		}
		if (mine !== turn) return;
		nodes = drawn;
		if (!drawn || now === last) return;
		last = now;
		if (!(await app.library.save(item, { dataJson: now }))) last = "";
	}
	autosave(() => written, save);
</script>

<p>{t("library.story_cardHelp")}</p>
{#if !app.settings?.storyCards}<p>{t("cards.off")} <Button onclick={() => app.router.go({ page: "settings", tab: "chat" })}>{t("cards.turnOn")}</Button></p>{/if}
<TextField label={t("cards.tag")} placeholder="Ticket" bind:value={tag} />
<TextField label={t("cards.when")} placeholder={t("cards.whenPlaceholder")} bind:value={description} />
<section>
	<h3>{t("cards.attributes")}</h3>
	{#each attributes as attribute, i (i)}
		<div class="attribute">
			<TextField label={t("status.name")} bind:value={attribute.name} /><TextField label={t("panel.about")} bind:value={attribute.description} /><TextField label={t("panel.first")} bind:value={attribute.default} />
			<IconButton icon="close" label={t("side.delete", { name: attribute.name })} onclick={() => attributes.splice(i, 1)} />
		</div>
	{/each}
	<div><Button onclick={() => attributes.push({ name: "", description: "", default: "" })}><Icon name="plus" small />{t("cards.addAttribute")}</Button></div>
</section>
<TextField label={t("cards.template")} rows={6} bind:value={template} />
<p>{t("cards.templateHelp")}</p>
<section aria-label={t("card.preview")}>
	<h3>{t("card.preview")}</h3>
	{#if nodes}<Rendered {nodes} />{:else}<p role="alert" class="problem">{t("cards.invalid")}</p>{/if}
</section>

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	h3 {
		font-weight: var(--weight-strong);
	}
	.attribute {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr)) auto;
		align-items: end;
		gap: var(--space-8);
	}
	.problem {
		color: var(--color-danger-text);
	}
</style>
