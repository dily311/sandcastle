<script lang="ts">
	import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { chapterNotesOf } from "$/app/people";
	import { removeBanner, removeChapter, renameChapter } from "$/app/side/chapters";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import { moment } from "$/ui/time";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picture from "$/ui/Picture.svelte";

	/** Where a chapter begins. What comes before the first one is chapter "0". */
	let { story, seq, title, number, at, fixed }: { story: Story; seq: string; title: string; number: number; /** What it begins with. */ at?: StoryEvent; fixed: boolean } = $props();
	const app = useApp();
	const banner = $derived(chapterNotesOf(story).banners[seq]);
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
	{#if banner}<div class="banner"><Picture sha256={banner} among={[{ sha256: banner, name: title }]} /></div>{/if}
	<small>{t("chapters.number", { count: String(number) })}</small>
	<div class="title"><h2>{title}</h2>{#if items.length}<span><Menu bind:this={menu} label={t("chapters.menu", { name: title })} {items} /></span>{/if}</div>
	{#if at}<p>{[at.place, moment(Number(at.atMs), language())].filter(Boolean).join(", ")}</p>{/if}
</div>
{#if renaming}<NameDialog title={t("stories.rename")} label={t("chapters.title")} value={title} onsave={name => ((renaming = false), void renameChapter(app, story, seq, name))} onclose={() => (renaming = false)} />{/if}

<style>
	.chapter {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding: var(--space-6) 0 0;
	}
	.banner {
		margin-bottom: var(--space-4);
	}
	.banner > :global(button) {
		width: 100%;
	}
	.banner :global(img) {
		width: 100%;
		max-height: 16rem;
		border-radius: var(--radius-sm);
		object-fit: cover;
	}
	small,
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.title {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	h2 {
		min-width: 0;
		font-family: var(--font-heading);
		font-size: var(--fs-display);
		font-weight: var(--fw-bold);
		line-height: 1.3;
		overflow-wrap: anywhere;
	}
	@media (hover: hover) {
		span {
			opacity: 0;
		}
		.chapter:hover span,
		span:focus-within,
		span:has(:global([aria-expanded="true"])) {
			opacity: 1;
		}
	}
</style>
