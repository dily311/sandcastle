<script lang="ts">
	import { tick, untrack } from "svelte";
	import { SvelteMap, SvelteSet } from "svelte/reactivity";
	import type { ChapterMarkerV1 as ChapterMarker, StoryPictureV1 as StoryPicture, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import ImageViewer from "$/ui/ImageViewer.svelte";
	import type { MenuItem } from "$/ui/Menu.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { moment as when } from "$/ui/time";
	import { saveFile } from "../files";
	import { assetsOf, chapterNotesOf } from "../people";
	import { useApp } from "../state.svelte";
	import { chapterName } from "./chapters";
	import Filters from "./Filters.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const PAGE = 100;
	const filter = $derived(app.collection.picturesScope);
	const chapterFilter = $derived(app.collection.chapterFilter);
	let at = $state<number | null>(null);
	let rootEl = $state<HTMLElement>();

	interface Shot {
		key: string;
		sha256: string;
		label: string;
		/** Pagination event seq; null for character profile pictures. */
		seq: string | null;
		/** Scene anchor seq; null for legacy unanchored illustrations and people pictures. */
		sourceSeq: string | null;
		/** Scene anchor chapter seq; null for legacy unanchored illustrations and people pictures. */
		sourceChapterSeq: string | null;
		channel: string | null;
		chapter: string | null;
		inStory: boolean;
	}
	let chapters = $state.raw<ChapterMarker[]>([]);
	let told = $state.raw<StoryPicture[]>([]);
	let next = $state<string | null>(null);
	let total = $state(0);
	let loaded = $state(false);
	let asked = 0;
	let chaptersAsked = 0;
	let restoredReturn = false;
	const missingShots = new SvelteSet<string>();
	const retryNonces = new SvelteMap<string, number>();

	const stamp = $derived(`${app.personaEpoch}:${app.changes}:${story.id}:${story.updatedAtMs}:${chapterFilter ?? ""}`);
	$effect(() => {
		void stamp;
		untrack(() => {
			void load();
			void loadChapters();
		});
	});

	async function loadChapters() {
		const mine = ++chaptersAsked;
		try {
			const list = await app.commands.chapterListV1(story.id, []);
			if (mine === chaptersAsked) chapters = list;
		} catch {
			// Chapter filter options remain empty if chapter markers fail to load.
		}
	}

	function scrollHost(): HTMLElement | null {
		return rootEl?.closest<HTMLElement>("[role=tabpanel]") ?? null;
	}

	function saveReturnSnapshot() {
		app.collection.savePicturesSnapshot({
			storyId: story.id,
			personaEpoch: app.personaEpoch,
			scrollTop: scrollHost()?.scrollTop ?? 0,
			loadedCount: Math.max(PAGE, told.length),
			filter,
			chapterFilter,
		});
	}

	/** From the newest one, or on from the last one that is here. */
	async function load(onward = false) {
		const mine = ++asked;
		const snap = !onward ? app.collection.peekPicturesSnapshot(story.id) : null;
		const targetLimit = onward ? PAGE : Math.max(PAGE, Math.min(Math.max(told.length, snap?.loadedCount ?? 0), 500));
		try {
			const page = await app.commands.storyPicturesV1(story.id, onward ? next : null, targetLimit, chapterFilter);
			if (mine !== asked) return;
			told = onward ? [...told, ...page.items] : page.items;
			({ next, total } = page);
			loaded = true;
			if (!onward && snap && !restoredReturn) {
				restoredReturn = true;
				await tick();
				const host = scrollHost();
				if (host) host.scrollTop = snap.scrollTop;
				app.collection.consumePicturesSnapshot(story.id);
			}
		} catch (error) {
			if (mine === asked) showError(t("error.load"), error);
		}
	}

	const inStory = $derived(
		told.map(
			(p, i): Shot => ({
				key: `${p.seq}:${p.sha256}:${i}`,
				sha256: p.sha256,
				label: when(Number(p.atMs), language()),
				seq: p.seq,
				sourceSeq: p.sourceSeq ?? null,
				sourceChapterSeq: p.sourceChapterSeq ?? null,
				channel: p.channel,
				chapter: p.chapterSeq,
				inStory: true,
			}),
		),
	);
	const ofPeople = $derived(
		[story.personaId, ...app.castOf(story.id)]
			.flatMap(id => app.person(id) ?? [])
			.flatMap(person => {
				const { avatar, background, expressions } = assetsOf(person);
				const own = [avatar && { sha256: avatar, label: person.name }, background && { sha256: background, label: t("pictures.background", { name: person.name }) }, ...expressions.map(e => ({ sha256: e.blobSha256, label: `${person.name} · ${e.label}` }))].filter(x => !!x);
				return own.map((x, i): Shot => ({ key: `${person.id}:${i}`, seq: null, sourceSeq: null, sourceChapterSeq: null, channel: null, chapter: null, inStory: false, ...x }));
			}),
	);
	const shots = $derived([
		...(filter === "people" && chapterFilter === null ? [] : inStory),
		...(filter === "story" || chapterFilter !== null ? [] : ofPeople),
	]);
	const current = $derived(at === null ? undefined : shots[at]);
	async function step(by: number) {
		// Pictures of people stand after those of the story that are not here yet.
		if (by > 0 && next && (filter !== "people" || chapterFilter !== null) && at === told.length - 1) await load(true);
		if (at !== null && shots.length > 0) at = (at + by + shots.length) % shots.length;
	}
	const notes = $derived(chapterNotesOf(story));
	const scopeOf = (shot: Shot) => (shot.channel ? { storyId: story.id, channel: shot.channel } : {});

	const chapterOptions = $derived([
		{ value: "", label: t("collection.allChapters") },
		{ value: "0", label: chapterName(story, { seq: "0", title: "" }) },
		...chapters.map((c, i) => ({ value: c.seq, label: `${t("chapters.number", { count: String(i + 2) })} · ${chapterName(story, c)}` })),
	]);

	function retryShot(key: string) {
		missingShots.delete(key);
		retryNonces.set(key, (retryNonces.get(key) ?? 0) + 1);
	}

	function itemsOf(shot: Shot): MenuItem[] {
		const bannerChapter = shot.sourceChapterSeq ?? shot.chapter;
		const unanchored = shot.inStory && shot.sourceSeq === null;
		return [
			...(shot.inStory
				? [
						{
							label: t("moment.open"),
							icon: "stories" as const,
							disabled: unanchored,
							run: () => {
								if (!shot.sourceSeq) return;
								saveReturnSnapshot();
								app.show(story.id, shot.sourceSeq);
								at = null;
							},
						},
						{
							label: t("collection.addChapter"),
							icon: "book" as const,
							disabled: unanchored || shot.sourceChapterSeq === null,
							run: () => {
								if (!shot.sourceChapterSeq) return;
								app.collection.openEpub(story, { chapterSeq: shot.sourceChapterSeq });
								at = null;
							},
						},
						{
							label: t("collection.useAsEpubCover"),
							icon: "image" as const,
							disabled: unanchored || shot.sourceChapterSeq === null,
							run: () => {
								if (!shot.sourceChapterSeq) return;
								app.collection.openEpub(story, { chapterSeq: shot.sourceChapterSeq, coverSha256: shot.sha256 });
								at = null;
							},
						},
					]
				: []),
			...(bannerChapter ? [{ label: t("pictures.banner"), icon: "list" as const, disabled: notes.banners[bannerChapter] === shot.sha256, run: () => void app.patchStoryMeta(story.id, { chapters: { ...notes, banners: { ...notes.banners, [bannerChapter]: shot.sha256 } } }) }] : []),
			{ label: t("pictures.cover"), icon: "book", run: () => void app.setCover(story.id, shot.sha256) },
			{ label: t("common.save"), icon: "download", separated: true, run: () => void save(shot) },
		];
	}
	async function save(shot: Shot) {
		try {
			const { mimeType, dataB64 } = await app.commands.blobGetV1({ sha256: shot.sha256, ...scopeOf(shot) });
			const bytes = Uint8Array.from(atob(dataB64), c => c.charCodeAt(0));
			await saveFile(`${shot.sha256.slice(0, 12)}.${mimeType.split("/")[1]?.split("+")[0] ?? "img"}`, new Blob([bytes], { type: mimeType }));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
</script>

<Panel>
	<span class="sr-only" bind:this={rootEl} aria-hidden="true"></span>
	<Filters
			label={t("pictures.show")}
			value={filter}
			options={[
				{ value: "all", label: t("times.all") },
				{ value: "story", label: t("pictures.story") },
				{ value: "people", label: t("pictures.people") },
			]}
			onchange={value => {
				app.collection.setPicturesScope(value);
				at = null;
			}}
		/>
		{#if chapters.length > 0 || chapterFilter !== null}
			<div class="chapter-row">
				<Picker
					label={t("collection.chapterFilter")}
					value={chapterFilter ?? ""}
					options={chapterOptions}
					onchange={value => {
						app.collection.setChapterFilter(value || null);
						at = null;
					}}
				/>
			</div>
		{/if}
		{#if shots.length}
			<ul>
				{#each shots as shot, i (shot.key)}
					<li>
						<button type="button" class="wide" aria-label={t("pictures.open", { name: shot.label })} onclick={() => (at = i)}>
							<Picture
								sha256={shot.sha256}
								{...scopeOf(shot)}
								thumbnail
								lazy
								nonce={retryNonces.get(shot.key) ?? 0}
								onstatus={status => {
									if (status === "missing") missingShots.add(shot.key);
									else missingShots.delete(shot.key);
								}}
							/>
						</button>
						<span>{shot.label}</span>
						{#if missingShots.has(shot.key)}
							<button type="button" class="retry sc-press" onclick={() => retryShot(shot.key)}>
								{t("collection.reverifyImage")}
							</button>
						{/if}
					</li>
				{/each}
			</ul>
			{#if next && (filter !== "people" || chapterFilter !== null)}<Button onclick={() => load(true)}>{t("library.moreImages")}</Button>{/if}
	{:else if loaded}
		<EmptyState icon="image" title={t("pictures.none")} body={t("pictures.noneHelp")} />
	{/if}
</Panel>

{#if current}
	{@const shot = current}
	<ImageViewer
		shot={{ sha256: shot.sha256, label: shot.label, ...scopeOf(shot) }}
		at={at ?? 0}
		total={shots.length + (filter === "people" && chapterFilter === null ? 0 : total - told.length)}
		onstep={step}
		onclose={() => (at = null)}
		items={itemsOf(shot)}
	/>
{/if}

<style>
	.chapter-row {
		width: 100%;
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--width-tile-small), 1fr));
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
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	li > span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	li button.wide {
		width: 100%;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-selected);
		color: var(--color-on-selected);
		aspect-ratio: 4 / 3;
	}
	li button.wide :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.retry {
		align-self: flex-start;
		padding: var(--space-2) var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		color: var(--color-text);
		font: var(--text-caption);
	}
</style>
