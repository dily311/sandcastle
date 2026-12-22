<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { chapterNotesOf } from "$/app/people";
	import { removeBanner, removeChapter, renameChapter } from "$/app/side/chapters";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picture from "$/ui/Picture.svelte";

	/** Where a chapter begins. What comes before the first one is chapter "0". */
	let { story, seq, title, number, fixed }: { story: Story; seq: string; title: string; number: number; fixed: boolean } = $props();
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
	{#if banner}<div class="banner"><Picture sha256={banner} /></div>{/if}
	<small>{t("chapters.number", { count: String(number) })}</small>
	<div class="title"><h2>{title}</h2>{#if items.length}<span><Menu bind:this={menu} label={t("chapters.menu", { name: title })} {items} /></span>{/if}</div>
</div>
{#if renaming}<NameDialog title={t("stories.rename")} label={t("chapters.title")} value={title} onsave={name => ((renaming = false), void renameChapter(app, story, seq, name))} onclose={() => (renaming = false)} />{/if}

<style>
	.chapter {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-1);
		padding: var(--space-6) 0 var(--space-3);
		text-align: center;
	}
	.banner {
		width: 100%;
		margin-bottom: var(--space-3);
	}
	.banner :global(img) {
		width: 100%;
		height: 9rem;
		border-radius: var(--radius-md);
		object-fit: cover;
	}
	small {
		padding: 0.125rem 0.625rem;
		border-radius: 0.375rem;
		background: var(--accent-soft);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
	}
	/* The menu does not push the title off the middle. */
	.title {
		position: relative;
		max-width: 100%;
		padding: 0 var(--space-8);
	}
	h2 {
		font-size: var(--fs-section-heading);
		font-weight: var(--fw-heavy);
		overflow-wrap: anywhere;
	}
	span {
		position: absolute;
		top: 50%;
		right: 0;
		transform: translateY(-50%);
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
