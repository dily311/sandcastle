<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { drop } from "$/app/drop";
	import { pick } from "$/app/files";
	import { assetsOf, cardText, fillNames, greetingsOf, hostIdOf, introOf, isFavorite, parse, tagsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Back from "$/app/Back.svelte";
	import ImageViewer from "$/ui/ImageViewer.svelte";
	import Heading from "$/ui/Heading.svelte";
	import Page from "$/ui/Page.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Portrait from "$/ui/Portrait.svelte";
	import StoryGrid from "$/ui/StoryGrid.svelte";
	import Tabs from "$/ui/Tabs.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { introPage } from "./introduction";
	import { tick } from "svelte";
	import { ago, displayDate } from "$/ui/time";
	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import Introduction from "./Introduction.svelte";
	import CharacterProperties from "./CharacterProperties.svelte";
	import PersonForm from "./PersonForm.svelte";
	import { personMenu } from "./personMenu.svelte";

	/** A character as someone to meet, and with `edit` as something to write. */
	let { person, edit = false }: { person: Person; edit?: boolean } = $props();
	const app = useApp();
	const assets = $derived(assetsOf(person));
	const fill = (text: string) => fillNames(text, person.name, app.persona?.name ?? "User");
	/** What the card says to the model. What its maker says to people is in a tab of its own. */
	const about = $derived(fill(cardText(person, "description").trim()));
	/** Longer words start out folded. */
	const LONG = 400;
	let whole = $state(false);
	const greetings = $derived(greetingsOf(person).map(fill));
	const stories = $derived(app.stories.filter(s => hostIdOf(s) === person.id || app.castOf(s.id).includes(person.id)));
	const last = $derived(stories[0]);
	const cast = $derived(app.hostCastOf(person.id));
	let greeting = $state(0);
	let busy = $state(false);
	/** Everything there is to see of them. The first is the face. */
	const pictures = $derived([
		{ sha256: assets.avatar, label: person.name },
		...(assets.background ? [{ sha256: assets.background, label: t("pictures.background", { name: person.name }) }] : []),
		...assets.expressions.map(one => ({ sha256: one.blobSha256, label: one.label })),
	]);
	const THUMBS = 5;
	let at = $state(0);
	const now = $derived(pictures[at] ?? pictures[0]);
	const first = $derived(stories.reduce((least, s) => Math.min(least, Number(s.createdAtMs)), Infinity));
	const day = (ms: number) => displayDate(ms, language(), { dateStyle: "medium" });
	const facts = $derived([
		...(stories.length
			? [
					[t("nav.stories"), String(stories.length)],
					[t("people.firstMet"), day(first)],
					[t("people.lastTalk"), ago(Number(last.updatedAtMs), language())],
				]
			: []),
		...(tagsOf(person).length ? [[t("people.tags"), tagsOf(person).join(", ")]] : []),
	]);
	type Tab = "intro" | "greetings" | "edit" | "stories" | "gallery" | "cast";
	let open = $state<Exclude<Tab, "edit">>("intro");
	const tabs = $derived([
		{ value: "intro" as Tab, label: t("people.introText"), icon: "book" as const },
		{ value: "stories" as Tab, label: t("people.stories"), icon: "chat" as const },
		{ value: "gallery" as Tab, label: t("people.gallery"), icon: "image" as const },
		...(greetings.length ? [{ value: "greetings" as Tab, label: t("card.greetings"), icon: "smile" as const }] : []),
		...(cast.length ? [{ value: "cast" as Tab, label: t("host.cast"), icon: "cast" as const }] : []),
	]);
	const tab = $derived<Tab>(edit ? "edit" : tabs.some(one => one.value === open) ? open : "intro");
	const introRaw = $derived.by(() => {
		const text = parse(person.metaJson).creator_notes;
		return typeof text === "string" ? text : "";
	});
	let editingIntro = $state(false);
	let draft = $state("");
	let draftScripts = $state(false);
	let baseText = $state("");
	let baseScripts = $state(false);
	let savingIntro = $state(false);
	const introChanged = $derived(introRaw !== baseText || introOf(person).scripts !== baseScripts);
	let editor = $state<HTMLElement>();
	async function beginIntro() {
		turn("intro");
		if (!editingIntro) {
			baseText = draft = introRaw;
			baseScripts = draftScripts = introOf(person).scripts;
			editingIntro = true;
		}
		await tick();
		editor?.querySelector("textarea")?.focus();
	}
	async function saveIntro() {
		if (savingIntro || introChanged) return;
		savingIntro = true;
		try {
			await app.saveIntro(person.id, { text: draft, ...(draftScripts !== baseScripts ? { scripts: draftScripts } : {}) });
			editingIntro = false;
		} finally { savingIntro = false; }
	}
	/** Editing has an address of its own, so that others can lead to it. */
	function turn(to: Tab) {
		if (to !== "edit") open = to;
		if ((to === "edit") !== edit) app.router.replace({ page: "characters", id: person.id, edit: to === "edit" });
	}
	async function changePicture(given?: File[]) {
		const [file] = given ?? (await pick("image/*", false));
		if (file) await app.setAvatar(person.id, file);
	}
	const items = $derived<MenuItem[]>([
		...(last ? [{ label: t("people.startNew"), icon: "plus" as const, disabled: busy, run: () => void start(0) }] : []),
		...(cast.length ? [] : [{ label: t("people.write"), icon: "chat" as const, run: () => void app.writeTo(person.id) }]),
		...personMenu(app, person, () => (deleting = true)).slice(1),
	]);
	/** Those there is a file of. Without one the face is drawn from the name. */
	const seen = $derived(pictures.flatMap(({ sha256, label }) => (sha256 ? [{ sha256, label }] : [])));
	/** The one that is seen large. */
	let large = $state<number | null>(null);
	const enlarge = (sha256: string | null, label: string) => {
		const i = seen.findIndex(one => one.sha256 === sha256 && one.label === label);
		if (i >= 0) large = i;
	};
	let deleting = $state(false);
	async function start(from: number) {
		busy = true;
		await app.startWith(person, from);
		busy = false;
	}
</script>

<Page>
	<div class="bar"><Back /></div>
	<div class="top">
		{#if edit}<button type="button" class="picture" aria-label={t("people.picture")} title={t("people.picture")} onclick={() => changePicture()} {@attach drop("image/*", changePicture, { over: "[data-region=main]", one: true })}><Portrait {person} /></button>
		{:else}<button type="button" class="picture" aria-label={t("pictures.open", { name: now.label })} onclick={() => enlarge(now.sha256, now.label)}>{#if now.sha256 && at}<Picture sha256={now.sha256} />{:else}<Portrait {person} />{/if}</button>{/if}
		{#if pictures.length > 1 && !edit}
			<div class="thumbs">
				{#each pictures.slice(0, pictures.length > THUMBS ? THUMBS - 1 : THUMBS) as one, i (i)}{@render thumb(one, i)}{/each}
				{#if pictures.length > THUMBS}<button type="button" class="thumb more sc-press" aria-label={t("people.gallery")} onclick={() => turn("gallery")}>+{pictures.length - THUMBS + 1}</button>{/if}
			</div>
		{/if}
		<div class="intro">
			<div class="who">
			<h2>{person.name}</h2>
			{#if facts.length}<dl>{#each facts as [name, value] (name)}<div><dt>{name}</dt><dd>{value}</dd></div>{/each}</dl>{/if}
			</div>
			<div class="about">
				{#if about}
					<div class="words" class:folded={about.length > LONG && !whole}><Markdown text={about} /></div>
					{#if about.length > LONG}<div><button type="button" class="toggle" onclick={() => (whole = !whole)}>{t(whole ? "people.less" : "people.more")}</button></div>{/if}
				{:else}<p class="note">{t("people.noAbout")}</p>{/if}
			</div>
			<div class="properties">{#key person.id}<CharacterProperties {person} />{/key}</div>
			<div class="actions">
				<span class="go">
					{#if last}<Button look="primary" onclick={() => app.router.go({ page: "story", id: last.id })}><Icon name="send" />{t("people.goOn")}</Button>
					{:else}<Button look="primary" disabled={busy} onclick={() => start(0)}><Icon name="send" />{t("people.start")}</Button>{/if}
				</span>
				<Button onclick={() => turn(edit ? "intro" : "edit")}><Icon name="edit" />{t(edit ? "common.close" : "people.edit")}</Button>
				<IconButton icon="heart" label={t(isFavorite(person) ? "people.unfavorite" : "people.favorite")} aria-pressed={isFavorite(person)} onclick={() => app.favor(person.id, !isFavorite(person))} />
				<Menu icon="dots" label={t("stories.menu", { title: person.name })} {items} />
			</div>
		</div>
	</div>
	<Tabs label={person.name} value={tab} {tabs} onchange={turn}>
		{#snippet afterTab(value)}{#if value === "intro"}<IconButton icon="edit" label={t("people.editIntro")} onclick={beginIntro} />{/if}{/snippet}
	</Tabs>
	<div class="body" class:text={tab === "edit" || tab === "greetings" || tab === "intro"} role="tabpanel" aria-label={tab === "edit" ? t("people.edit") : tabs.find(one => one.value === tab)?.label}>
		{#if tab === "edit"}
			<PersonForm {person} />
		{:else if tab === "stories"}
			{#if stories.length}<StoryGrid {stories} shape={{ layout: "list", size: "medium", words: true }} />
			{:else}<p class="note">{t("people.noStories")}</p>{/if}
		{:else if tab === "gallery"}
			{#if seen.length}
				<ul>
					{#each seen as one, i (i)}
						<li><button type="button" aria-label={t("pictures.open", { name: one.label })} onclick={() => (large = i)}><Picture sha256={one.sha256} /></button><small>{one.label}</small></li>
					{/each}
				</ul>
			{:else}<p class="note">{t("people.noPictures")}</p>{/if}
		{:else if tab === "cast"}
			<div class="cast">{#each cast as one (one.id)}<button type="button" onclick={() => app.router.go({ page: "characters", id: one.id, edit: true })}><span><Portrait person={one} /></span><b>{one.name}</b></button>{/each}</div>
		{:else if tab === "greetings"}
			<section aria-label={t("card.greetings")}>
				<Heading title={t("card.greetings")} count={greetings.length}>
					{#if greetings.length > 1}
						<span class="turn"><IconButton icon="back" label={t("people.previousGreeting")} disabled={greeting === 0} onclick={() => greeting--} /><IconButton icon="forward" label={t("people.nextGreeting")} disabled={greeting === greetings.length - 1} onclick={() => greeting++} /></span>
					{/if}
				</Heading>
				<div class="words"><Markdown text={greetings[Math.min(greeting, greetings.length - 1)]} /></div>
				<div class="here"><Button disabled={busy} onclick={() => start(greeting)}>{t("people.startHere")}</Button></div>
			</section>
		{:else if editingIntro}
			<div class="intro-editor" bind:this={editor}>
				<TextField label={t("people.introText")} bare rows={8} disabled={savingIntro} bind:value={draft} />
				{#if introPage(draft).scripts || draftScripts}
					<div class="intro-controls"><span>{t("people.introScripts")}<small>{t("people.introScriptsHelp")}</small></span><Switch label={t("people.introScripts")} checked={draftScripts} disabled={savingIntro} onchange={value => draftScripts = value} /></div>
				{/if}
				{#if introChanged && !savingIntro}<p class="note" role="status">{t("people.introChanged")}</p>{/if}
				<div class="intro-controls end"><Button disabled={savingIntro} onclick={() => editingIntro = false}>{t("common.cancel")}</Button><Button look="primary" disabled={savingIntro || introChanged} onclick={saveIntro}>{t("common.save")}</Button></div>
			</div>
		{:else if introOf(person).text}<Introduction {person} />
		{:else}<p class="note">{t("people.noIntro")}</p>{/if}
	</div>
</Page>

{#snippet thumb(one: { sha256: string | null; label: string }, i: number)}
	<button type="button" class="thumb" class:on={i === at} aria-label={t("people.show", { name: one.label })} aria-pressed={i === at} onclick={() => (at = i)}>{#if one.sha256}<Picture sha256={one.sha256} />{:else}<Portrait {person} />{/if}</button>
{/snippet}
{#if large !== null && seen[large]}<ImageViewer shot={seen[large]} at={large} total={seen.length} onstep={by => (large = (large! + by + seen.length) % seen.length)} onclose={() => (large = null)} />{/if}
{#if deleting}<DeletePersonDialog {person} ondeleted={() => app.router.up({ page: "characters" })} onclose={() => (deleting = false)} />{/if}

<style>
	.bar {
		display: flex;
		align-items: center;
		margin-left: calc(-1 * var(--bleed-icon));
	}
	.top {
		display: grid;
		grid-template: "picture intro" auto "thumbs intro" 1fr / var(--width-portrait) minmax(0, 1fr);
		gap: var(--space-8) var(--space-48);
		padding: var(--space-4) 0 var(--space-24);
	}
	.picture {
		grid-area: picture;
		width: 100%;
		overflow: hidden;
		border-radius: var(--radius-card);
		font: var(--text-title);
		aspect-ratio: var(--ratio-portrait);
	}
	.top :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.thumbs {
		display: grid;
		grid-area: thumbs;
		grid-template-columns: repeat(5, minmax(0, 1fr));
		align-self: start;
		gap: var(--space-8);
	}
	.thumb {
		overflow: hidden;
		border-radius: var(--radius-control);
		aspect-ratio: 1;
	}
	.on {
		outline: var(--stroke-thick) solid var(--color-text);
		outline-offset: var(--stroke-thick);
	}
	.more {
		--press-rest: var(--color-sunken);
		display: grid;
		place-items: center;
		font: var(--text-body-medium);
	}
	.intro {
		display: flex;
		flex-direction: column;
		grid-area: intro;
		gap: var(--space-20);
		min-width: 0;
	}

	h2 {
		font: var(--text-page);
		overflow-wrap: anywhere;
	}
	dl {
		margin: var(--space-12) 0 0;
	}
	dl div {
		display: flex;
		gap: var(--space-10);
		padding: var(--space-4) 0;
	}
	dt {
		flex: 0 0 var(--width-label);
		color: var(--color-text-faint);
	}
	dd {
		margin: 0;
	}
	.about {
		display: flex;
		flex-direction: column;
		grid-area: about;
		gap: var(--space-12);
		min-width: 0;
		max-width: var(--width-story);
	}
	.toggle {
		padding: 0;
		border: 0;
		background: none;
		color: var(--color-accent);
		font: inherit;
		text-decoration: underline;
	}
	.who {
		grid-area: who;
		min-width: 0;
	}
	.properties { grid-area: properties; min-width: 0; }
	.actions {
		--height-control: var(--height-button);
		display: flex;
		align-items: center;
		gap: var(--space-8);
		max-width: calc(var(--width-popover) + var(--space-64) * 2);
	}
	.go {
		display: grid;
		flex: 1;
		min-width: 0;
	}
	.intro-editor {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.intro-controls {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
	}
	.intro-controls.end {
		justify-content: flex-end;
	}
	.intro-controls small {
		white-space: normal;
	}
	.actions :global([aria-pressed="true"]) {
		background-color: transparent;
		color: var(--color-red-text);
	}
	.turn {
		display: flex;
		margin-right: calc(-1 * var(--bleed-icon));
	}
	.note,
	small {
		color: var(--color-text-soft);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-section);
		padding-top: var(--space-20);
	}
	.text {
		max-width: var(--width-story);
	}
	.words {
		font: var(--text-story);
		overflow-wrap: anywhere;
		user-select: text;
	}
	.folded {
		max-height: 11rem;
		overflow: hidden;
		mask-image: linear-gradient(black 60%, transparent);
	}
	.here {
		margin-top: var(--space-12);
	}
	.cast,
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--width-tile-small), 1fr));
		gap: var(--space-16) var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.cast button {
		text-align: left;
	}
	.cast span,
	li button {
		display: block;
		width: 100%;
		overflow: hidden;
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		aspect-ratio: var(--ratio-portrait);
	}
	li button {
		aspect-ratio: 1;
	}
	li :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: top;
	}
	.cast b,
	small {
		display: block;
		margin-top: var(--space-6);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.cast b {
		font: var(--text-body-medium);
	}
	small {
		font: var(--text-caption);
	}
	:global(:root[data-size="large"]) .top {
		grid-template-columns: 2fr 3fr;
		column-gap: var(--space-24);
	}
	:global(:root:is([data-size="small"], [data-size="medium"])) .top {
		grid-template: "picture who" auto "thumbs thumbs" auto "about about" auto "properties properties" auto "go go" auto / 2fr 3fr;
		gap: var(--space-12) var(--space-16);
		padding-bottom: var(--space-24);
	}
	:global(:root:is([data-size="small"], [data-size="medium"])) .intro {
		display: contents;
	}
	:global(:root:is([data-size="small"], [data-size="medium"])) .actions {
		grid-area: go;
		flex-wrap: wrap;
		max-width: none;
		margin-right: calc((var(--size-icon) - var(--height-control)) / 2);
	}
</style>
