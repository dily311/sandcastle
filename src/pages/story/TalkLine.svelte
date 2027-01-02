<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { Talk } from "./blocks";

	/** Says that something was said on the phone, and opens it there. */
	let { story, talk, seq, marked = false }: { story: Story; talk: Talk; seq: string; marked?: boolean } = $props();
	const app = useApp();
	const icons = { messages: "phone", call: "call", feed: "heart" } as const;
	const names = $derived([...new Set(talk.events.flatMap(e => e.audienceIds))].flatMap(id => (id === story.personaId ? [] : (app.person(id)?.name ?? []))).join(", ") || t("nav.phone"));
	function open() {
		app.setRoom(story.id, talk.room);
		app.openPanel("phone");
	}
</script>

<button type="button" class="sc-press" class:marked data-seq={seq} onclick={open}><Icon name={icons[talk.kind]} small /><span>{t(`talk.${talk.kind}`, { names, count: String(talk.events.length) })}</span><Icon name="forward" small /></button>

<style>
	button {
		--press-rest: var(--color-card);
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-button);
		padding: var(--space-4) var(--space-12);
		font: var(--text-body-medium);
		text-align: left;
		border-radius: var(--radius-control);
	}
	span {
		flex: 1;
	}
	.marked {
		outline: var(--stroke-focus) solid var(--color-focus);
		outline-offset: var(--space-4);
	}
</style>
