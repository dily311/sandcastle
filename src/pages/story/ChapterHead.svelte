<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { chapterNotesOf } from "$/app/people";
	import { removeBanner, removeChapter, renameChapter } from "$/app/side/chapters";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picture from "$/ui/Picture.svelte";
	import ChapterScene from "./ChapterScene.svelte";

	/** Where a chapter begins. What comes before the first one is chapter "0". */
	let { story, seq, title, number, at, fixed }: { story: Story; seq: string; title: string; number: number; at: number | null; fixed: boolean } = $props();
	const app = useApp();
	const banner = $derived(chapterNotesOf(story).banners[seq]);
	const day = $derived(at === null ? "" : new Date(at).toLocaleDateString(language(), { month: "long", day: "numeric" }));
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
<div class="chapter" oncontextmenu={e => menu?.onContext(e)}>
	<small><span>{t("chapters.number", { count: String(number), padded: String(number).padStart(2, "0") })}</span>{#if day}<span>{day}</span>{/if}</small>
	<div class="title"><h2>{title}</h2>{#if items.length}<span class="menu"><Menu bind:this={menu} label={t("chapters.menu", { name: title })} {items} /></span>{/if}</div>
	<div class="picture"><div class="frame">{#if banner}<Picture sha256={banner} />{:else}<ChapterScene />{/if}</div></div>
</div>
{#if renaming}<NameDialog title={t("stories.rename")} label={t("chapters.title")} value={title} onsave={name => ((renaming = false), void renameChapter(app, story, seq, name))} onclose={() => (renaming = false)} />{/if}

<style>
	.chapter {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-8) 0 var(--space-3);
		text-align: center;
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		letter-spacing: 0.14em;
		text-transform: uppercase;
	}
	small span + span::before {
		content: " · ";
	}
	/* The menu does not push the title off the middle. */
	.title {
		position: relative;
		max-width: 100%;
		padding: 0 var(--space-8);
	}
	h2 {
		font-family: var(--font-chapter);
		font-size: var(--fs-page-heading);
		font-weight: var(--fw-regular);
		line-height: 1.3;
		overflow-wrap: anywhere;
	}
	.picture {
		position: relative;
		width: 100%;
		margin-top: var(--space-4);
	}
	.picture::before {
		position: absolute;
		z-index: 1;
		top: -0.5rem;
		left: 50%;
		width: 4.375rem;
		height: 1.0625rem;
		background: var(--scene-tape);
		content: "";
		transform: translateX(-50%) rotate(-4deg);
	}
	.frame {
		height: 7rem;
		overflow: hidden;
	}
	.frame :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.menu {
		position: absolute;
		top: 50%;
		right: 0;
		transform: translateY(-50%);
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
	@media (max-width: 900px) {
		h2 {
			font-size: 1.75rem;
		}
		/* Low enough that the whole scene fits. */
		.frame {
			height: 5.25rem;
		}
	}
</style>
