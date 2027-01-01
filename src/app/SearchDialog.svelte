<script lang="ts">
	import type { GlobalSearchHitV1_Serialize as Hit, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { IconName } from "$/ui/icons";
	import { showError } from "$/ui/notices.svelte";
	import Popover from "$/ui/Popover.svelte";
	import { ago } from "$/ui/time";
	import { sorted } from "./listing.svelte";
	import { folderOf, hostIdOf, isNote } from "./people";
	import type { Page, Route, SettingsTab } from "./router.svelte";
	import { settingAvailable, settingIcons, settingsAbout } from "./settingsIndex";
	import { plain } from "./side/moments";
	import { useApp } from "./state.svelte";

	/** Finds anything in the app by its name, and words in what the reader has seen. */
	let { storyId, onclose }: { storyId: string | null; onclose: () => void } = $props();
	const app = useApp();
	const PAUSE = 250;
	const MOST = 200;
	const RECENT = 20;
	const scopes = $derived([...(storyId ? (["here"] as const) : []), "all", "chats", "people", "files", "settings"] as const);
	type Scope = "here" | "all" | "chats" | "people" | "files" | "settings";
	// svelte-ignore state_referenced_locally
	let scope = $state<Scope>(storyId ? "here" : "all");
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	let hits = $state.raw<Hit[]>([]);
	/** What the messages on screen were found for. */
	let done = $state("");
	let turn = 0;
	let field = $state<HTMLInputElement>();
	const readsMessages = $derived(scope === "here" || scope === "all" || scope === "chats");

	$effect(() => void app.library.load().catch(error => showError(t("error.load"), error)));
	$effect(() => {
		const asked = query.trim();
		const mine = ++turn;
		if (!asked || !readsMessages) {
			hits = [];
			done = "";
			return;
		}
		const timer = setTimeout(() => void find(asked, mine), PAUSE);
		return () => clearTimeout(timer);
	});
	async function find(asked: string, mine: number) {
		const readers = [...new Set(app.everyStory.map(s => app.readerOf(s.id)).filter(id => id !== null))];
		try {
			const found = (await Promise.all(readers.map(async id => (await app.commands.storySearchGlobalV1({ query: asked, viewerIds: [id], limit: MOST })).filter(h => app.readerOf(h.storyId) === id)))).flat();
			if (mine !== turn) return;
			hits = found.filter(h => !isNote(h.event.kind)).sort((a, b) => Number(BigInt(b.event.realAtMs) - BigInt(a.event.realAtMs)));
			done = asked;
		} catch (error) {
			if (mine === turn) showError(t("error.load"), error);
		}
	}
	/** The words with a little around them. */
	function around(body: string): [string, string, string] {
		const text = plain(body);
		const at = text.toLocaleLowerCase().indexOf(done.toLocaleLowerCase());
		if (at < 0) return [text.slice(0, 120), "", ""];
		const from = Math.max(0, at - 24);
		return [(from ? "…" : "") + text.slice(from, at), text.slice(at, at + done.length), text.slice(at + done.length, at + done.length + 90)];
	}

	interface Found {
		id: string;
		icon: IconName;
		title: string;
		/** Said beside the title: where it belongs. */
		note?: string;
		noteIcon?: IconName;
		lastViewed?: boolean;
		at?: number;
		/** Words of a message, with the ones that were looked for. */
		body?: [string, string, string];
		open: () => void;
	}
	const go = (route: Route) => () => app.router.go(route);
	const shortcuts: readonly { page: Page; icon: IconName; open: () => void }[] = [
		{ page: "home", icon: "home", open: go({ page: "home" }) },
		{ page: "stories", icon: "stories", open: go({ page: "stories" }) },
		{ page: "characters", icon: "characters", open: go({ page: "characters" }) },
		{ page: "personas", icon: "person", open: go({ page: "personas" }) },
		{ page: "world", icon: "world", open: go({ page: "world" }) },
		{ page: "phone", icon: "phone", open: go({ page: "phone" }) },
		{ page: "library", icon: "library", open: go({ page: "library" }) },
		{ page: "settings", icon: "settings", open: () => app.router.go({ page: "settings", tab: app.layout.narrow ? undefined : app.router.lastSettings }) },
	];
	const places: Partial<Record<Item["kind"], { icon: IconName; route: (id: string) => Route }>> = {
		lorebook: { icon: "world", route: id => ({ page: "world", id }) },
		document: { icon: "overview", route: id => ({ page: "library", id }) },
		user_script: { icon: "code", route: id => ({ page: "library", id }) },
		...Object.fromEntries((Object.entries({ preset: "presets", regex: "regex", status_panel: "status", quick_reply: "quick", story_card: "cards", sticker_pack: "stickers" }) as [Item["kind"], SettingsTab][]).map(([kind, tab]) => [kind, { icon: settingIcons[tab], route: (item: string): Route => ({ page: "settings", tab, item }) }])),
	};
	const has = (name: string) => name.toLocaleLowerCase().includes(words);
	const lastViewed = $derived(app.lastViewedStory);
	const chats = $derived<Found[]>(
		sorted(app.stories, "recent")
			.toSorted((a, b) => Number(b.updatedAtMs) - Number(a.updatedAtMs))
			.filter(s => has(s.title))
			.slice(0, words ? undefined : RECENT)
			.map(s => ({ id: s.id, icon: "stories", title: s.title, lastViewed: !words && s.id === lastViewed, note: folderOf(s) || undefined, noteIcon: "folder", at: Number(s.updatedAtMs), open: go({ page: "story", id: s.id }) })),
	);
	const FACES = 20;
	/** Those of the newest chats, each once. */
	const lately = $derived(
		[...new Set(app.stories.toSorted((a, b) => Number(b.updatedAtMs) - Number(a.updatedAtMs)).flatMap(s => [hostIdOf(s), ...app.castOf(s.id)]))]
			.flatMap(id => (id ? (app.person(id) ?? []) : []))
			.filter(p => p.kind === "character")
			.slice(0, FACES),
	);
	const people = $derived<Found[]>(app.people.filter(p => has(p.name)).map(p => ({ id: p.id, icon: p.kind === "persona" ? "person" : "characters", title: p.name, note: p.kind === "persona" ? t("story.persona") : undefined, open: go({ page: p.kind === "persona" ? "personas" : "characters", id: p.id }) })));
	const files = $derived<Found[]>(
		(Object.keys(places) as (keyof typeof places)[]).flatMap(kind =>
			app.library.all(kind).filter(i => has(i.name)).map((i): Found => ({ id: i.id, icon: places[kind]!.icon, title: i.name, note: t(`library.${kind}` as "library.preset"), open: go(places[kind]!.route(i.id)) })),
		),
	);
	const settings = $derived<Found[]>(settingsAbout(words).filter(tab => settingAvailable(tab, app.transport)).map(tab => ({ id: tab, icon: settingIcons[tab], title: t(`settings.${tab}`), note: scope === "all" ? t("nav.settings") : undefined, open: go({ page: "settings", tab }) })));
	/** Every branch holds what came before it. Once is enough, in the story where it was written. */
	const messages = $derived<Found[]>(
		(scope === "here" ? hits.filter(h => h.storyId === storyId) : hits.filter(h => h.event.ownerStoryId === h.storyId)).map(h => {
			const body = around(h.event.body);
			return { id: `${h.storyId}:${h.event.seq}`, icon: "ask", title: h.event.actorName ?? t("entry.narration"), note: scope === "here" ? undefined : h.storyTitle, at: Number(h.event.realAtMs), body, open: () => app.show(h.storyId, h.event.seq, body[1], h.event.channel) };
		}),
	);
	const groups = $derived.by(() => {
		const part = (label: string, found: Found[]) => ({ label, found });
		const [talks, said] = [part(t(words ? "search.stories" : "search.recent"), chats), part(t("search.found"), messages)];
		const all = { here: words ? [said] : [talks], chats: [talks, said], people: [part(t("search.scope.people"), people)], files: [part(t("search.scope.files"), files)], settings: [part(t("search.scope.settings"), settings)], all: words ? [talks, part(t("search.scope.people"), people), part(t("search.scope.files"), files), part(t("search.scope.settings"), settings), said] : [talks] }[scope];
		let from = 0;
		return all.filter(g => g.found.length).map(g => ({ ...g, from: (from += g.found.length) - g.found.length }));
	});
	const rows = $derived(groups.flatMap(g => g.found));
	/** Messages come a moment after the names. */
	const waiting = $derived(readsMessages && done !== query.trim());

	/** The row that Enter opens. */
	let at = $state(0);
	$effect(() => {
		void [words, scope];
		at = 0;
	});
	const id = $props.id();
	let list = $state<HTMLElement>();
	function open(found: Pick<Found, "open"> | undefined) {
		if (!found) return;
		onclose();
		found.open();
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.isComposing) return;
		const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
		if (e.key === "Enter") {
			e.preventDefault();
			open(rows[at]);
		} else if (step && rows.length) {
			e.preventDefault();
			at = (at + step + rows.length) % rows.length;
			list?.querySelector(`[data-at="${at}"]`)?.scrollIntoView?.({ block: "nearest" });
		}
	}
</script>

<Dialog bare title={t("search.title")} {onclose}>
	<div class="top">
		<div class="scope">
			<Popover label="{t('search.where')}: {t(`search.scope.${scope}`)}" icon="down" role="menu" fit>
				{#snippet button()}<span>{t(`search.scope.${scope}`)}</span>{/snippet}
				{#snippet children(close)}
					{#each scopes as one (one)}
						<button type="button" class="choice sc-press sc-press-inset" role="menuitemradio" aria-checked={one === scope} onclick={() => ((scope = one), close(), field?.focus())}><span>{t(`search.scope.${one}`)}</span>{#if one === scope}<Icon name="check" small />{/if}</button>
					{/each}
				{/snippet}
			</Popover>
		</div>
		<!-- svelte-ignore a11y_autofocus -->
		<input type="search" autofocus autocomplete="off" aria-label={t("search.title")} aria-controls="{id}-found" aria-activedescendant={rows.length ? `${id}-${at}` : undefined} placeholder={t("search.in", { where: t(`search.scope.${scope}`) })} bind:this={field} bind:value={query} {onkeydown} />
	</div>
	<div class="found" id="{id}-found" bind:this={list}>
		{#if !words && (scope === "all" || scope === "here")}
			<section class="group">
				<div class="label" id="{id}-quick">{t("search.quick")}</div>
				<ul class="quick" aria-labelledby="{id}-quick">
					{#each shortcuts as item (item.page)}
						<li>
							<button type="button" class="sc-press sc-press-inset" onclick={() => open({ open: item.open })}>
								<Icon name={item.icon} small />
								<span>{t(`nav.${item.page}`)}</span>
							</button>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
		{#if !words && readsMessages && lately.length}
			<section class="group">
				<div class="label" id="{id}-faces">{t("search.recentPeople")}</div>
				<ul class="faces" aria-labelledby="{id}-faces">
					{#each lately as person (person.id)}
						<li><button type="button" title={person.name} onclick={() => open({ open: go({ page: "characters", id: person.id }) })}><Face {person} size="var(--space-48)" shape="circle" /><span>{person.name}</span></button></li>
					{/each}
				</ul>
			</section>
		{/if}
		{#each groups as group, gi (group.label)}
			<section class="group">
				<div class="label" id="{id}-group-{gi}">{group.label}</div>
				<ul aria-labelledby="{id}-group-{gi}">
					{#each group.found as found, i (found.id)}
						{@const place = group.from + i}
						<li>
							<button type="button" class="row sc-press sc-press-inset" class:on={place === at} id="{id}-{place}" data-at={place} onpointermove={() => (at = place)} onclick={() => open(found)}>
								<Icon name={found.icon} />
								<span class="name"><b>{found.title}</b>{#if found.lastViewed}<small class="last-viewed">{t("search.lastViewed")}</small>{/if}{#if found.note}<small>{#if found.noteIcon}<Icon name={found.noteIcon} small />{/if}{found.note}</small>{/if}{#if found.body}<span class="body">{found.body[0]}<mark>{found.body[1]}</mark>{found.body[2]}</span>{/if}</span>
								{#if found.at}<time>{ago(found.at, language())}</time>{/if}
							</button>
						</li>
					{/each}
				</ul>
			</section>
		{:else}
			{#if !waiting}<p class="empty">{t("common.noMatch")}</p>{/if}
		{/each}
	</div>
</Dialog>

<style>
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		padding: var(--space-8);
		border-bottom: var(--stroke-thin) solid var(--color-line);
	}
	.scope {
		flex: none;
		--height-pick: var(--height-control);
	}
	input {
		flex: 1;
		min-width: 0;
		height: var(--height-control);
		outline: 0;
		background: transparent;
		color: var(--color-text);
	}
	input::-webkit-search-cancel-button {
		display: none;
	}
	.choice {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-row);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		text-align: left;
	}
	.choice > span {
		flex: 1;
	}
	.choice[aria-checked="true"] {
		font: var(--text-body-medium);
	}
	.found {
		height: min(56vh, 30rem);
		padding: var(--space-4) var(--space-8) var(--space-8);
		overflow-y: auto;
		scrollbar-width: thin;
		scrollbar-color: var(--color-line-strong) transparent;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.group + .group {
		margin-top: var(--space-10);
	}
	.label {
		padding: var(--space-6) var(--space-10) var(--space-4);
		color: var(--color-label);
		font: var(--text-group);
	}
	.quick {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-6);
		padding: var(--space-2) var(--space-10) var(--space-4);
	}
	.quick button {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		min-height: var(--height-pill);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		--press-rest: var(--color-sunken);
		color: var(--color-text);
		font: var(--text-caption-medium);
	}
	.faces {
		display: flex;
		gap: var(--space-4);
		padding: var(--space-2) var(--space-4) var(--space-4);
		overflow-x: auto;
		scrollbar-width: none;
	}
	.faces button {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-6);
		width: var(--width-cell);
		padding: var(--space-4) 0;
		border-radius: var(--radius-control);
		font: var(--text-caption);
	}
	.faces button:hover {
		background-color: var(--color-hover);
	}
	.faces span:last-child {
		overflow: hidden;
		max-width: 100%;
		padding: 0 var(--space-4);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.row {
		display: flex;
		align-items: center;
		gap: var(--space-10);
		width: 100%;
		min-height: var(--height-property);
		padding: var(--space-6) var(--space-10);
		border-radius: var(--radius-control);
		text-align: left;
	}
	.on {
		--press-rest: var(--color-sunken);
	}
	.name {
		display: flex;
		flex: 1;
		flex-wrap: wrap;
		align-items: center;
		gap: 0 var(--space-10);
		min-width: 0;
	}
	b {
		overflow: hidden;
		max-width: 100%;
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small {
		display: inline-flex;
		align-items: center;
		gap: var(--space-4);
		color: var(--color-text-faint);
		font: var(--text-body);
	}
	.last-viewed { font: var(--text-caption); color: var(--color-text-soft); background: var(--color-field); border-radius: var(--radius-small); padding: 0 var(--space-4); white-space: nowrap; }
	.body {
		flex: 1 0 100%;
		overflow: hidden;
		color: var(--color-text-soft);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	mark {
		border-radius: var(--radius-small);
		background-color: var(--color-accent-soft);
		color: inherit;
	}
	time {
		flex: none;
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.empty {
		padding: var(--space-48) var(--space-20);
		color: var(--color-text-soft);
		text-align: center;
	}
</style>
