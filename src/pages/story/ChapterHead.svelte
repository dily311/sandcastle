<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { chapterNotesOf } from "$/app/people";
	import { removeBanner, removeChapter, renameChapter } from "$/app/side/chapters";
	import ArtSlot from "$/app/ArtSlot.svelte";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picture from "$/ui/Picture.svelte";

	/** Where a chapter begins. What comes before the first one is chapter "0". */
	let { story, seq, title, number, at, place = null, fixed }: { story: Story; seq: string; title: string; number: number; at: number | null; place?: string | null; fixed: boolean } = $props();
	const app = useApp();
	const banner = $derived(chapterNotesOf(story).banners[seq]);
	const day = $derived(at === null ? "" : new Date(at).toLocaleString(language(), { month: "long", day: "numeric", ...(place !== null || seq === "0" ? { hour: "numeric", minute: "2-digit" } : {}) }));
	let menu = $state<ReturnType<typeof Menu>>();
	let renaming = $state(false);
	const items = $derived<MenuItem[]>(
		fixed
			? []
			: [
					...(seq === "0" ? [] : [{ label: t("stories.rename"), icon: "edit" as const, run: () => void (renaming = true) }]),
					...(banner ? [{ label: t("chapters.noBanner"), icon: "image" as const, run: () => void removeBanner(app, story, seq) }] : []),
					...(seq === "0" ? [] : [{ label: t("chapters.remove"), icon: "trash" as const, danger: true, run: () => void removeChapter(app, story, seq) }]),
				],
	);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="chapter" data-region="chapter" oncontextmenu={e => menu?.onContext(e)}>
	<ArtSlot slot="chapter" />
	<div class="column" data-part="chapter">
		<div class="number" data-part="chapter-number" data-number={String(number).padStart(2, "0")}>{t("chapters.number", { count: String(number), padded: String(number).padStart(2, "0") })}</div>
		<h2 data-part="chapter-title">{title}</h2>
		{#if day}<div class="place" data-part="chapter-place">{#if place}<span data-part="chapter-where">{place}</span>{", "}{/if}<span data-part="chapter-when">{day}</span></div>{/if}
		{#if items.length}<span class="menu"><Menu bind:this={menu} label={t("chapters.menu", { name: title })} {items} /></span>{/if}
	</div>
	{#if banner}<div class="picture"><Picture sha256={banner} /></div>{/if}
</header>
{#if renaming}<NameDialog title={t("stories.rename")} label={t("chapters.title")} value={title} onsave={name => ((renaming = false), void renameChapter(app, story, seq, name))} onclose={() => (renaming = false)} />{/if}

<style>
	.chapter {
		position: relative;
		min-height: var(--art-chapter-height);
		padding-top: calc(var(--height-bar) + var(--art-chapter-top));
	}
	/* Only the first one lies under the buttons of the page. The others stand between the messages. */
	:global([data-part="messages"]) > .chapter {
		--height-bar: 0px;
		--art-chapter-height: 0px;
	}
	.column,
	.picture {
		position: relative;
		z-index: var(--layer-content);
		max-width: calc(var(--width-story) + var(--space-page) * 2);
		margin: 0 auto;
		padding: 0 var(--space-page) var(--space-24);
	}
	:global([data-part="messages"]) > .chapter > * {
		padding-inline: 0;
		padding-bottom: 0;
	}
	.number {
		color: var(--color-accent-text);
		font: var(--text-chapter);
	}
	h2 {
		padding: var(--space-4) 0;
		font: var(--text-title);
		overflow-wrap: anywhere;
	}
	.place {
		color: var(--color-text-faint);
	}
	.picture :global(img) {
		width: 100%;
		max-height: var(--height-banner);
		border-radius: var(--radius-card);
		filter: var(--art-image-filter);
		object-fit: cover;
	}
	.menu {
		position: absolute;
		top: 0;
		right: calc(var(--space-page) - var(--bleed-icon));
	}
	@media (hover: hover) {
		.menu {
			opacity: 0;
		}
		.chapter:hover .menu,
		.menu:focus-within,
		.menu:has(:global([aria-expanded="true"])) {
			opacity: 1;
		}
	}
</style>
