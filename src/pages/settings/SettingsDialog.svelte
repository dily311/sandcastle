<script lang="ts">
	import { effectiveNoticePlace } from "$/app/appearance.svelte";
	import { untrack, type Component } from "svelte";
	import { href, insideOf, parentOf, type SettingsRoute, type SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { settingAvailable, settingGroups, settingIcons, settingMatches } from "$/app/settingsIndex";
	import WindowButtons from "$/app/WindowButtons.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { LibraryKindV1 as Kind } from "$/lib/bindings";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { opened } from "$/ui/overlays";
	import Questions from "$/ui/Questions.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import { createStage, provideStage } from "$/ui/stage.svelte";
	import Toasts from "$/ui/Toasts.svelte";
	import BudgetSection from "./BudgetSection.svelte";
	import ChatSection from "./ChatSection.svelte";
	import DataSection from "./DataSection.svelte";
	import DeviceLinkSection from "./DeviceLinkSection.svelte";
	import FilesSection from "./FilesSection.svelte";
	import GeneralSection from "./GeneralSection.svelte";
	import KeysSection from "./KeysSection.svelte";
	import MusicSection from "./MusicSection.svelte";
	import PhoneSection from "./PhoneSection.svelte";
	import ProvidersSection from "./ProvidersSection.svelte";
	import StylesSection from "./StylesSection.svelte";
	import SyncSection from "./SyncSection.svelte";
	import ThemeSection from "./ThemeSection.svelte";
	import ShimejiSection from "./ShimejiSection.svelte";

	/** The settings, over the page they were opened from. A phone gets them as a sheet from below. */
	let { route }: { route: SettingsRoute } = $props();
	const app = useApp();
	const { router, layout, frame } = app;
	const stage = createStage(() => app.layout.narrow);
	provideStage(stage);
	/** A phone shows the list or one section. Where there is room they stand beside each other. */
	const both = $derived(!layout.narrow);
	const current = $derived(route.tab && settingAvailable(route.tab, app.transport) ? route.tab : (both ? "general" : undefined));
	const above = $derived.by(() => {
		const parent = parentOf(route);
		return parent && (!both || (parent.page === "settings" && parent.tab)) ? parent : null;
	});
	const inside = $derived(!both && (above !== null || stage.depth > 0));

	/** Sections that are lists of files. */
	const files: Partial<Record<SettingsTab, Kind>> = { presets: "preset", regex: "regex", status: "status_panel", quick: "quick_reply", cards: "story_card", stickers: "sticker_pack" };
	const views: Partial<Record<SettingsTab, Component<any>>> = { general: GeneralSection, theme: ThemeSection, shimeji: ShimejiSection, keys: KeysSection, providers: ProvidersSection, chat: ChatSection, styles: StylesSection, music: MusicSection, phone: PhoneSection, budget: BudgetSection, sync: SyncSection, link: DeviceLinkSection, data: DataSection };
	const View = $derived(current && views[current]);
	const kind = $derived(current && files[current]);
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	/** A phone has no keyboard of this kind. */
	const touch = window.matchMedia("(pointer: coarse)").matches;
	const shown = $derived(settingGroups.map(g => ({ ...g, tabs: g.tabs.filter(id => settingAvailable(id, app.transport) && settingMatches(id, words) && !(touch && id === "keys")) })).filter(g => g.tabs.length));

	let dialog = $state<HTMLDialogElement>();
	let pane = $state<HTMLElement>();
	// A page inside a section starts at its top.
	$effect(() => {
		void [route.tab, route.item];
		if (pane) pane.scrollTop = 0;
	});
	function show(element: HTMLDialogElement) {
		element.showModal();
		// What has to stay in sight lies in the same layer, and the newest one is on top.
		for (const over of document.querySelectorAll<HTMLElement>("[data-over]")) {
			over.hidePopover?.();
			over.showPopover?.();
		}
		return opened(back);
	}
	/** Fields keep what was written when they are left, so that comes first. */
	const settle = () => (document.activeElement as HTMLElement | null)?.blur();
	function close() {
		settle();
		stage.clear();
		router.closeSettings();
	}
	/** Goes out by one: a screen, a page inside a section, and then the window. */
	function back() {
		settle();
		if (stage.depth) stage.back();
		else if (above) router.up(above);
		else close();
	}
	function open(tab: SettingsTab) {
		settle();
		stage.clear();
		router.go({ page: "settings", tab });
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Escape" || e.isComposing || e.defaultPrevented) return;
		e.preventDefault();
		// The first press only ends the writing.
		if ((e.target as Element).matches("textarea, input:not([type=checkbox], [type=radio], [type=range]), [contenteditable]")) settle();
		else back();
	}
	/** Whether a press began outside, and not on something that opened over the window. */
	let outside = false;
	$effect(() => untrack(() => () => stage.clear()));
</script>

{#snippet list()}
	<div class="list">
		<div class="search"><SearchField label={t("settings.search")} bind:value={query} /></div>
		<nav aria-label={t("settings.list")}>
			{#each shown as group (group.title)}
				<section aria-label={t(group.title)}>
					<h3>{t(group.title)}</h3>
					<div class:sc-rows={!both}>
						{#each group.tabs as id (id)}
							<a
								class="sc-press sc-press-inset"
								href={href({ page: "settings", tab: id })}
								aria-current={both && current && id === (insideOf[current] ?? current) ? "page" : undefined}
								onclick={e => {
									e.preventDefault();
									open(id);
								}}><Icon name={settingIcons[id]} /><span>{t(`settings.${id}`)}</span>{#if !both}<Icon name="forward" small />{/if}</a
							>
						{/each}
					</div>
				</section>
			{:else}
				<p>{t("settings.noMatch")}</p>
			{/each}
		</nav>
	</div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
<dialog
	bind:this={dialog}
	class="sc-over"
	data-region="main"
	data-face="grouped"
	aria-label={t("settings.title")}
	{@attach show}
	{onkeydown}
	oncancel={e => (e.preventDefault(), back())}
	onclose={e => e.target === dialog && close()}
	onpointerdown={e => (outside = e.target === dialog && !stage.depth && !dialog?.querySelector("[popover][data-region=popover]"))}
	onclick={e => outside && e.target === dialog && close()}
>
	<header class:over={both}>
		{#if inside}<IconButton icon="back" label={t("nav.back")} onclick={back} />{/if}
		<span class:sr-only={both}><IconButton icon="close" label={t("settings.close")} onclick={close} /></span>
	</header>
	<div class="settings" class:both>
		{#if both || !current}{@render list()}{/if}
		{#if current}
			<div class="stage" {@attach stage.hold}>
				<div class="pane" data-scroll inert={stage.depth > 0} bind:this={pane}><div class="section">
					{#if kind}{#key current}<FilesSection tab={current} {kind} item={route.item} />{/key}
					{:else if View}{#key current}<View item={route.item} />{/key}{/if}
				</div></div>
			</div>
		{/if}
	</div>
	<!-- The rest of the app cannot be pressed while this is open. These lie under the window, where it does not cover them. -->
	{#if frame.window && !frame.framed}<div class="strip" data-tauri-drag-region></div>{/if}
	<WindowButtons only="pressed" />
	<Questions />
	<Toasts place={effectiveNoticePlace(app.settings)} />
</dialog>

<style>
	dialog {
		display: flex;
		flex-direction: column;
		width: min(var(--width-settings), calc(100vw - var(--space-32)));
		max-width: none;
		height: min(var(--height-settings), calc(100dvh - var(--space-48)));
		max-height: none;
		margin: auto;
		padding: 0;
		/* Going to a part of a section scrolls that section, never the window. */
		overflow: clip;
		border: 0;
		border-radius: var(--radius-dialog);
		outline: 0;
		box-shadow: var(--shadow-popover);
		animation: sc-pop var(--motion-enter) var(--ease-out);
	}
	/* The buttons of the window stay whole over it. */
	:global(:root[data-frameless]) dialog {
		height: min(var(--height-settings), calc(100dvh - var(--height-bar) * 2));
	}
	:global(:root[data-size="small"]) dialog {
		width: 100%;
		height: calc(100% - var(--keyboard) - var(--safe-top) - var(--space-24));
		margin: auto 0 var(--keyboard);
		border-radius: var(--radius-dialog) var(--radius-dialog) 0 0;
		animation-name: sc-sheet;
		animation-duration: var(--motion-panel);
	}
	.strip {
		position: fixed;
		z-index: var(--layer-beneath);
		inset: 0 0 auto;
		height: var(--height-bar);
	}
	header {
		display: flex;
		flex: none;
		align-items: center;
		min-height: calc(var(--height-control) + var(--space-16));
		padding: 0 calc(var(--space-20) - var(--bleed-icon)) 0 var(--space-20);
	}
	header > :global(button:first-child) {
		margin-left: calc(-1 * var(--bleed-icon));
	}
	header > :global(button:last-child) {
		margin-left: auto;
	}
	/* Beside the title of the section, not over it. */
	.over {
		position: absolute;
		z-index: var(--layer-tooltip);
		top: var(--space-16);
		right: calc(var(--space-20) - var(--bleed-icon));
		min-height: 0;
		padding: 0;
	}
	.both .section > :global(header) {
		padding-right: var(--height-control);
	}
	.settings {
		flex: 1;
		min-height: 0;
	}
	.both {
		display: grid;
		grid-template-columns: var(--width-side) minmax(0, 1fr);
		padding-top: var(--space-12);
	}
	/* The list and the section scroll by themselves. */
	.list,
	.pane {
		height: 100%;
		overflow-y: auto;
		overscroll-behavior: contain;
	}
	.list {
		padding: 0 var(--space-page) calc(var(--space-24) + var(--safe-bottom));
	}
	.both > .list {
		padding: 0 var(--space-12) var(--space-24);
		scrollbar-width: none;
	}
	.stage {
		position: relative;
		min-width: 0;
		height: 100%;
		min-height: 0;
	}
	.section {
		padding: 0 var(--space-page) calc(var(--space-48) + var(--safe-bottom));
	}
	.pane {
		/* What is in it stays as wide when it grows longer than the window. */
		scrollbar-gutter: stable;
		scrollbar-width: thin;
		scrollbar-color: var(--color-line-strong) transparent;
	}
	.search {
		position: sticky;
		z-index: var(--layer-bar);
		top: 0;
		display: flex;
		padding: var(--space-4) 0 var(--space-8);
		background-color: var(--color-background);
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: var(--space-section);
		padding-top: var(--space-8);
		/* Lines between the rows begin where the names do. */
		--rule: calc(var(--inset-card) + var(--size-icon) + var(--space-10));
	}
	h3 {
		margin-bottom: var(--space-heading);
		color: var(--color-group, var(--color-label));
		font: var(--text-group, var(--text-section));
	}
	a {
		display: flex;
		align-items: center;
		gap: var(--space-10);
	}
	.both nav {
		gap: var(--space-20);
	}
	.both h3 {
		margin-bottom: var(--space-4);
		padding: 0 var(--space-10);
	}
	.both a {
		min-height: var(--height-row);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
	}
	a[aria-current] {
		font: var(--text-body-medium);
	}
	a > span {
		flex: 1;
	}
	a > :global(span + .icon) {
		color: var(--color-text-faint);
	}
	p {
		color: var(--color-text-soft);
	}
</style>
