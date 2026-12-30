<script lang="ts">
	import { fillNames, introOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import Frame from "$/ui/Frame.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import ScriptFrame from "$/ui/ScriptFrame.svelte";
	import { introPage } from "./introduction";

	/** What the maker of a character says to people. It may be a page of its own, with styles, and with scripts once they are let in. */
	let { person, instead = "" }: { person: Person; /** Shown while the maker said nothing. */ instead?: string } = $props();
	const app = useApp();
	const intro = $derived(introOf(person));
	const page = $derived(introPage(intro.text));
	/** A script could tell others whose name it was told, so it is told none. */
	const filled = $derived(fillNames(page.html ?? intro.text, person.name, page.scripts ? "User" : (app.persona?.name ?? "User")));
	/** The words that could not run. Others may. */
	let refused = $state<string | null>(null);
	const failed = $derived(refused === filled);
	/** Longer words start out folded. */
	const LONG = 320;
	let height = $state(0);
	let whole = $state(false);
	const long = $derived(height > LONG);
	function measure(node: HTMLElement) {
		const look = () => (height = node.clientHeight);
		look();
		if (typeof ResizeObserver === "undefined") return;
		const watch = new ResizeObserver(look);
		watch.observe(node);
		return () => watch.disconnect();
	}
	const title = $derived(t("people.introOf", { name: person.name }));
</script>

<div class="words" class:folded={long && !whole}>
	<div {@attach measure}>
		{#if !page.html}<Markdown text={filled || instead} />
		{:else if page.scripts && intro.scripts && !failed}<ScriptFrame html={filled} {title} onfail={() => (refused = filled)} />
		{:else}<Frame html={filled} {title} />{/if}
	</div>
</div>
{#if long}<div><Button onclick={() => (whole = !whole)}>{t(whole ? "people.less" : "people.more")}</Button></div>{/if}
{#if page.scripts && (failed || !intro.scripts)}
	<div class="ask" role="note"><p>{t(failed ? "people.scriptsFailed" : "people.scriptsAsk")}</p>{#if !failed}<Button onclick={() => app.saveIntro(person.id, { scripts: true })}>{t("people.scriptsOn")}</Button>{/if}</div>
{/if}

<style>
	.words {
		font: var(--text-story);
		overflow-wrap: anywhere;
		user-select: text;
	}
	.folded {
		max-height: 16rem;
		overflow: hidden;
		mask-image: linear-gradient(black 70%, transparent);
	}
	.ask {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
