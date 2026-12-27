<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { assetsOf, cardText, fillNames, greetingsOf, hostIdOf, isFavorite, parse, tagsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Portrait from "$/ui/Portrait.svelte";
	import StoryGrid from "$/ui/StoryGrid.svelte";
	import { ago } from "$/ui/time";
	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import { personMenu } from "./personMenu.svelte";

	/** A character as someone to meet. What they are made of is on the editing page. */
	let { person }: { person: Person } = $props();
	const app = useApp();
	const assets = $derived(assetsOf(person));
	const fill = (text: string) => fillNames(text, person.name, app.persona?.name ?? "User");
	/** What the maker of the card says to people comes before what the card says to the model. */
	const about = $derived(fill(String(parse(person.metaJson).creator_notes ?? "").trim() || cardText(person, "description").trim()));
	const greetings = $derived(greetingsOf(person).map(fill));
	const stories = $derived(app.stories.filter(s => hostIdOf(s) === person.id || app.castOf(s.id).includes(person.id)));
	const last = $derived(stories[0]);
	const cast = $derived(app.hostCastOf(person.id));
	/** Longer words start out folded. */
	const LONG = 400;
	let whole = $state(false);
	let greeting = $state(0);
	let shown = $state<{ sha256: string; label: string } | null>(null);
	let deleting = $state(false);
	let busy = $state(false);
	async function start(from: number) {
		busy = true;
		await app.startWith(person, from);
		busy = false;
	}
	const edit = () => app.router.go({ page: "characters", id: person.id, edit: true });
</script>

<article>
	{#if assets.background}<div class="banner"><Picture sha256={assets.background} /></div>{/if}
	<header>
		<div class="portrait"><Portrait {person} /></div>
		<div class="head">
			<div class="title">
				<h2>{person.name}</h2>
				<IconButton icon="heart" label={t(isFavorite(person) ? "people.unfavorite" : "people.favorite")} aria-pressed={isFavorite(person)} onclick={() => app.favor(person.id, !isFavorite(person))} />
				<IconButton icon="edit" label={t("people.edit")} onclick={edit} />
				<Menu icon="dots" label={t("stories.menu", { title: person.name })} items={personMenu(app, person, () => (deleting = true)).slice(1)} />
			</div>
			{#if tagsOf(person).length}<p class="tags">{#each tagsOf(person) as tag, i (i)}<span>{tag}</span>{/each}</p>{/if}
			{#if last}<p class="note">{t("people.lastMet", { count: String(stories.length), time: ago(Number(last.updatedAtMs), language()) })}</p>{/if}
			<div class="actions">
				{#if last}<Button look="primary" onclick={() => app.router.go({ page: "story", id: last.id })}><Icon name="stories" small />{t("people.goOn")}</Button>{/if}
				<Button look={last ? undefined : "primary"} disabled={busy} onclick={() => start(0)}><Icon name="plus" small />{t(last ? "people.startNew" : "people.start")}</Button>
				{#if !cast.length}<Button onclick={() => app.writeTo(person.id)}><Icon name="chat" small />{t("people.write")}</Button>{/if}
			</div>
		</div>
	</header>
	<section>
		<h3>{t("people.about")}</h3>
		{#if about}
			<div class="about" class:folded={about.length > LONG && !whole}><Markdown text={about} /></div>
			{#if about.length > LONG}<div><Button onclick={() => (whole = !whole)}>{t(whole ? "people.less" : "people.more")}</Button></div>{/if}
		{:else}
			<p class="note">{t("people.noAbout")}</p>
			<div><Button onclick={edit}><Icon name="edit" small />{t("people.edit")}</Button></div>
		{/if}
	</section>
	{#if cast.length}
		<section>
			<h3>{t("host.cast")}</h3>
			<div class="cast">{#each cast as one (one.id)}<Button onclick={() => app.router.go({ page: "characters", id: one.id, edit: true })}><Face person={one} size="1.5rem" />{one.name}</Button>{/each}</div>
		</section>
	{/if}
	{#if greetings.length}
		<section>
			<div class="line">
				<h3>{t("card.greetings")}</h3>
				{#if greetings.length > 1}
					<span><IconButton icon="back" label={t("people.previousGreeting")} disabled={greeting === 0} onclick={() => greeting--} />{greeting + 1} / {greetings.length}<IconButton icon="forward" label={t("people.nextGreeting")} disabled={greeting === greetings.length - 1} onclick={() => greeting++} /></span>
				{/if}
			</div>
			<div class="greeting"><Markdown text={greetings[greeting]} /></div>
			<div><Button disabled={busy} onclick={() => start(greeting)}>{t("people.startHere")}</Button></div>
		</section>
	{/if}
	{#if stories.length}
		<section>
			<h3>{t("people.stories")}</h3>
			<StoryGrid {stories} />
		</section>
	{/if}
	{#if assets.expressions.length}
		<section>
			<h3>{t("people.expressions")}</h3>
			<ul>
				{#each assets.expressions as one (one.label)}
					<li><button type="button" aria-label={t("pictures.open", { name: one.label })} onclick={() => (shown = { sha256: one.blobSha256, label: one.label })}><Picture sha256={one.blobSha256} /></button><small>{one.label}</small></li>
				{/each}
			</ul>
		</section>
	{/if}
</article>

{#if shown}<Dialog title={shown.label} onclose={() => (shown = null)}><div class="big"><Picture sha256={shown.sha256} /></div></Dialog>{/if}
{#if deleting}<DeletePersonDialog {person} ondeleted={() => app.router.up({ page: "characters" })} onclose={() => (deleting = false)} />{/if}

<style>
	article {
		display: flex;
		flex-direction: column;
		gap: var(--space-24);
		width: 100%;
		max-width: calc(var(--width-form) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-12) var(--space-page) var(--space-32);
	}
	.banner :global(img) {
		width: 100%;
		height: 12rem;
		border-radius: var(--radius-card);
		object-fit: cover;
	}
	header {
		display: flex;
		gap: var(--space-20);
	}
	.portrait {
		flex-shrink: 0;
		align-self: flex-start;
		width: 11rem;
		aspect-ratio: var(--ratio-portrait);
		overflow: hidden;
		border-radius: var(--radius-card);
		background: var(--color-card);
		font: var(--text-title);
	}
	.head {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-12);
		min-width: 0;
	}
	.title,
	.line,
	.line span {
		display: flex;
		align-items: center;
	}
	.line {
		justify-content: space-between;
	}
	.line span {
		color: var(--color-text-soft);
		font: var(--text-body);
		font-variant-numeric: tabular-nums;
	}
	.line :global(button:disabled) {
		opacity: var(--opacity-off);
	}
	.title :global([aria-pressed="true"]) {
		color: var(--color-red-text);
	}
	h2 {
		flex: 1;
		min-width: 0;
		font: var(--text-page);
		overflow-wrap: anywhere;
	}
	h3 {
		font: var(--text-section);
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
	.cast {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.note {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		gap: var(--space-8);
		margin-top: auto;
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.about,
	.greeting {
		overflow-wrap: anywhere;
		user-select: text;
	}
	.folded {
		max-height: 11rem;
		overflow: hidden;
		mask-image: linear-gradient(black 60%, transparent);
	}
	.greeting {
		max-height: 18rem;
		padding: var(--space-16);
		overflow-y: auto;
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(6.5rem, 1fr));
		gap: var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
		text-align: center;
	}
	li button {
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-card);
		aspect-ratio: 1;
	}
	li :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: top;
	}
	small {
		overflow: hidden;
		color: var(--color-text-soft);
		font: var(--text-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.big :global(img) {
		max-width: 100%;
		max-height: 65vh;
		margin: 0 auto;
		border-radius: var(--radius-control);
	}
	@media (max-width: 900px) {
		article {
			gap: var(--space-20);
			padding: var(--space-8) var(--space-16) var(--space-24);
		}
		.portrait {
			width: 7.5rem;
		}
		header {
			flex-wrap: wrap;
			gap: var(--space-16);
		}
	}
</style>
