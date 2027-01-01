<script lang="ts">
	import { untrack } from "svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import SongActions from "./SongActions.svelte";
	import AlbumArt from "$/ui/AlbumArt.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Range from "$/ui/Range.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import Select from "$/ui/Select.svelte";
	import { DEFAULT_MUSIC, formatDuration, ORDERS, platformOf } from "./music";
	import { creditsOf, itemOf } from "./music.svelte";
	import { musicWidgetMenuItems } from "./musicWidgetHost.svelte";
	import { useApp } from "./state.svelte";
	import { holdYoutube } from "./youtubePlace.svelte";

	let { close }: { close: () => void } = $props();
	const app = useApp();
	const music = app.music;
	const settings = $derived(app.settings?.music ?? DEFAULT_MUSIC);
	const current = $derived(music.manualCurrent);
	const time = $derived(current ? music.currentTime : 0);
	const duration = $derived(current ? music.duration : 0);
	const youtube = $derived(current?.source.kind === "youtube" ? current.source : null);
	const browser = app.transport.remoteInfo?.mode === "browser";
	const playing = $derived(music.manualPlaying);
	const ytErrors: Record<number, TextKey> = { 2: "music.ytError.2", 5: "music.ytError.5", 100: "music.ytError.100", 101: "music.ytError.101", 150: "music.ytError.101", 153: "music.ytError.153" };
	const ytError = $derived(music.ytErrorCode !== null && ytErrors[music.ytErrorCode] ? t(ytErrors[music.ytErrorCode]) : t("music.ytError.other"));
	const repeatNext = { off: "all", all: "one", one: "off" } as const;
	const repeatLabel = { off: "music.repeatOff", all: "music.repeatAll", one: "music.repeatOne" } as const;

	let seeking = $state<number | null>(null);
	const setMusic = (patch: Partial<typeof settings>) => app.change({ music: { ...settings, ...patch } });

	async function allowYoutube() {
		await setMusic({ allowYoutubeEmbed: true });
		if (app.settings?.music.allowYoutubeEmbed) await music.retry();
	}
	const track = $derived(music.trackOf(current));
	let actions = $state<SongActions>();
	let menu = $state<Menu>();
	/** The song that was pressed with the right button. */
	let pressed = $state.raw<typeof track>(undefined);
	function onContext(e: MouseEvent, song: typeof track) {
		e.preventDefault();
		e.stopPropagation();
		pressed = song;
		menu?.openAt(e.clientX, e.clientY);
	}

	const ALL = "all";
	const NOW = "now";
	const RECENT = "recent";
	untrack(() => music.tracks.length || void music.refresh());
	const all = $derived(music.tracks.filter(one => one.available && one.purpose !== "bgm"));
	const allIds = $derived(all.map(one => one.id));
	/** Everything there is, while nothing plays. */
	const idle = $derived(music.manualQueue.length ? [] : all.map(itemOf));
	const rows = $derived(music.manualQueue.length ? music.manualQueue : music.arranged(idle));
	const play = (item: (typeof rows)[number]) => music.playItem(item, music.manualQueue.length ? music.manualQueue : idle);
	const lists = $derived(music.playlists.filter(list => list.purpose !== "bgm").map(({ id, name, trackIds }) => ({ id, name, trackIds: trackIds.filter(one => allIds.includes(one)) })).filter(list => list.trackIds.length));
	/** The list that plays now, known by what is in it. */
	const chosen = $derived.by(() => {
		if (!music.manualQueue.length) return ALL;
		const now = music.manualQueue.map(item => item.key).toSorted().join();
		const same = (ids: string[]) => ids.map(id => `track:${id}`).toSorted().join() === now;
		return lists.find(list => same(list.trackIds))?.id ?? (same(allIds) ? ALL : music.recent.length && music.recent.map(item => item.key).toSorted().join() === now ? RECENT : NOW);
	});
	const choices = $derived([...(chosen === NOW ? [{ value: NOW, label: t("music.queueNow") }] : []), ...(allIds.length ? [{ value: ALL, label: t("music.queueAll") }] : []), ...(music.recent.length ? [{ value: RECENT, label: t("music.recent") }] : []), ...lists.map(({ id, name }) => ({ value: id, label: name }))]);
	function choose(id: string) {
		if (id === ALL) {
			const items = all.map(itemOf);
			void music.playItem(music.arranged(items)[0], items);
		}
		else if (id === RECENT) {
			const items = music.recent;
			if (items.length) void music.playItem(items[0], items);
		}
		else if (id !== NOW) void music.playPlaylist(id);
	}
	/** The list comes beside the player once it is asked for, and stays for the next time. */
	const { layout } = app;
	/** A small phone has no room beside the player, so there the list is a window of its own. */
	const small = document.documentElement.dataset.size === "small";
	let sheet = $state(false);
	/** Android draws the video over everything of the page, so there the list keeps room for it. Elsewhere the list lies over it. */
	const android = platformOf() === "android";
	let video = $state<HTMLElement>();
	const listed = $derived(small ? sheet : layout.player.listed);
	$effect(() => {
		// A video that begins comes on top, so the list makes way for it.
		if (video && !android) sheet = false;
	});
	function toggleList() {
		query = null;
		if (small) sheet = !sheet;
		else layout.setPlayer({ listed: !listed });
	}
	const orders = $derived(ORDERS.map(order => ({ label: t(`music.order.${order}`), checked: layout.player.order === order, run: () => (layout.setPlayer({ order }), music.rearrange()) })));
	/** What is looked for in the list. Null while nobody looks. */
	let query = $state<string | null>(null);
	const found = $derived.by(() => {
		const words = query?.trim().toLocaleLowerCase();
		return rows.map((item, i) => ({ item, i })).filter(({ item }) => !words || [item.title, item.artist, item.album].some(text => text.toLocaleLowerCase().includes(words)));
	});
	/** Only the search ends, not the player. */
	function endSearch(e: KeyboardEvent) {
		if (e.key !== "Escape" || e.isComposing) return;
		e.preventDefault();
		e.stopPropagation();
		query = null;
	}
	const focus = (element: HTMLElement) => element.querySelector("input")?.focus();
	/** The song that plays is in the middle of the list when it opens, and never out of sight when another begins. */
	function follow(list: HTMLElement) {
		let first = true;
		$effect(() => {
			void music.manualQueueIndex;
			const frame = requestAnimationFrame(() => {
				const now = list.querySelector<HTMLElement>("[aria-current]");
				if (!now) return;
				const box = list.closest("dialog") ?? list;
				const [place, view] = [now.getBoundingClientRect(), box.getBoundingClientRect()];
				// In a window of its own, what stays at its top and its foot covers the list.
				const top = box === list ? view.top : (list.previousElementSibling?.getBoundingClientRect().bottom ?? view.top);
				const bottom = box === list ? view.bottom : (list.nextElementSibling?.getBoundingClientRect().top ?? view.bottom);
				if (first || place.top < top || place.bottom > bottom) box.scrollTop += place.top - top - (bottom - top - place.height) / 2;
				first = false;
			});
			return () => cancelAnimationFrame(frame);
		});
	}
	function manage() {
		close();
		app.router.go({ page: "settings", tab: "music" });
	}
</script>

{#snippet queue(watched: boolean)}
		<div class="tools">
		{#if watched}<div class="video low" {@attach holdYoutube}></div>{/if}
		<div class="list"><Select label={t("music.queue")} value={chosen} options={choices} onchange={choose} /><IconButton icon="search" label={t("music.queueSearch")} aria-expanded={query !== null} onclick={() => (query = query === null ? "" : null)} /><Menu icon="sort" label={t("music.order")} items={orders} /></div>
		{#if query !== null}<div class="find" role="presentation" {@attach focus} onkeydown={endSearch}><SearchField label={t("music.queueSearch")} bind:value={query} /></div>{/if}
		</div>
		<ol {@attach follow}>
			{#each found as { item, i } (item.key)}
				<li oncontextmenu={e => onContext(e, music.trackOf(item))}><button type="button" class="sc-press sc-press-inset" aria-current={i === music.manualQueueIndex ? "true" : undefined} onclick={() => play(item)}><AlbumArt of={music.pictureOf(item)} /><span class="words"><span>{item.title}</span>{#if creditsOf(item)}<small>{creditsOf(item)}</small>{/if}</span>{#if i === music.manualQueueIndex}<Icon name="music" small />{/if}</button></li>
			{:else}
				<li class="none">{t("common.noMatch")}</li>
			{/each}
		</ol>
		{#if !watched}<div class="foot"><Button onclick={manage}><Icon name="library" small />{t("music.manage")}</Button></div>{/if}
{/snippet}

<!-- Not a button of it: a mouse opened it, and a ring around one of them would only look like a choice. -->
<div class="player" role="presentation" class:listed={listed && !small} tabindex="-1" data-first data-music-control oncontextmenu={e => { if (!e.defaultPrevented && !(e.target as Element).closest("input, textarea, a, [role=menu]")) onContext(e, track); }} onkeydown={e => { if (e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) { pressed = track; menu?.onContextKey(e, true); } }}>
	<section class="now" aria-label={t("music.player")}>
	{#if youtube && music.ytDockOpen}<div class="video" bind:this={video} {@attach holdYoutube}></div>{:else}
		<div class="cover" role="presentation" oncontextmenu={e => onContext(e, track)}><AlbumArt of={music.pictureOf(current)} large /></div>
	{/if}
	<div class="body">
	<div class="title" role="presentation" oncontextmenu={e => onContext(e, track)}>
		<b title={current?.title}>{current?.title ?? t("music.nothing")}</b>
		{#if current && creditsOf(current)}<span>{creditsOf(current)}</span>{/if}
	</div>

	{#if music.manualStatusKind === "blocked_autoplay"}
		<div class="notice" role="status"><p>{t("music.blocked")}</p><Button onclick={() => music.resume()}><Icon name="play" small />{t("music.play")}</Button></div>
	{:else if music.manualStatusKind === "yt_consent_required"}
		<div class="notice" role="status">
			<p>{t("music.consentNeeded")}</p>
			<div class="actions">
				<Button onclick={allowYoutube}>{t("music.allowYoutube")}</Button>
				{#if youtube}<Button onclick={() => music.openYoutubeExternal(youtube.videoId, youtube.startSeconds)}>{t("music.openExternal")}</Button>{/if}
			</div>
		</div>
	{:else if music.manualStatusKind === "browser_external_only"}
		<div class="notice" role="status">
			<p>{t("music.browserOnly")}</p>
			{#if music.externalUrl}<a class="link" href={music.externalUrl} target="_blank" rel="noopener noreferrer"><Icon name="youtube" small />{t("music.openExternal")}</a>{/if}
		</div>
	{:else if music.manualStatusKind === "file_missing"}
		<div class="notice danger" role="alert"><p>{t("music.fileMissing")}{#if music.errorMessage}<br /><small>{music.errorMessage}</small>{/if}</p></div>
	{:else if music.manualStatusKind === "unsupported_codec"}
		<div class="notice danger" role="alert"><p>{t("music.unsupported")}{#if music.errorMessage}<br /><small>{music.errorMessage}</small>{/if}</p></div>
	{:else if music.manualStatusKind === "io_error"}
		<div class="notice danger" role="alert"><p>{t("music.ioError")}</p><Button onclick={() => music.retry()}><Icon name="refresh" small />{t("music.retry")}</Button></div>
	{:else if music.manualStatusKind === "yt_error"}
		<div class="notice danger" role="alert">
			<p>{ytError}</p>
			{#if youtube && !browser}<Button onclick={() => music.openYoutubeExternal(youtube.videoId, youtube.startSeconds)}>{t("music.openExternal")}</Button>{/if}
		</div>
	{/if}

	<div class="controls">
		<IconButton icon="playlist" label={t("music.queue")} aria-expanded={listed} aria-haspopup={small ? "dialog" : undefined} onclick={toggleList} />
		<IconButton icon="shuffle" label={t("music.shuffle")} aria-pressed={music.shuffle} onclick={() => (music.shuffle = !music.shuffle)} />
		<IconButton icon="prevTrack" label={t("music.previous")} disabled={music.manualQueue.length < 2} onclick={() => music.previousManual()} />
		<IconButton icon={playing ? "pause" : "play"} label={t(playing ? "music.pause" : "music.play")} disabled={!current && !rows.length} onclick={() => (current ? music.toggleManual() : play(rows[0]))} />
		<IconButton icon="stop" label={t("music.stopPlayer")} disabled={!music.manualActive} onclick={() => music.stop()} />
		<IconButton icon="nextTrack" label={t("music.next")} disabled={music.manualQueue.length < 2} onclick={() => music.nextManual()} />
		<IconButton icon={music.repeat === "one" ? "repeatOne" : "repeat"} label={t(repeatLabel[music.repeat])} aria-pressed={music.repeat !== "off"} onclick={() => (music.repeat = repeatNext[music.repeat])} />
		<div class="volume">
			<IconButton icon={settings.muted ? "mute" : "speaker"} label={t(settings.muted ? "music.unmute" : "music.mute")} aria-pressed={settings.muted} onclick={() => setMusic({ muted: !settings.muted })} />
			<div class="slide"><Range label={t("music.volume")} value={settings.volume} max={100} onchange={volume => setMusic({ volume })} /></div>
		</div>
	</div>

	<div class="seek">
		<Range
			label={t("music.seek")}
			value={time}
			max={Math.max(1, duration)}
			disabled={!current || !duration}
			oninput={at => (seeking = at)}
			onchange={at => {
				music.seek(at);
				seeking = null;
			}}
		/>
		<div class="times"><span>{formatDuration(seeking ?? time)}</span><span>{formatDuration(duration)}</span></div>
	</div>
	</div>
	</section>
	{#if listed && !small}<section class="queue" aria-label={t("music.queue")}>{@render queue(false)}</section>{/if}
	{#if sheet}
		<div class="over">
			<Dialog title={t("music.queue")} onclose={() => (sheet = false)}><div class="whole">{@render queue(android && !!youtube && music.ytDockOpen)}</div></Dialog>
		</div>
	{/if}
	<SongActions bind:this={actions} />
	<Menu bind:this={menu} unseen label={pressed ? t("music.trackMenu", { title: pressed.title }) : t("music.player")} items={[...(pressed && actions ? [actions.playlists(pressed), ...actions.art(pressed)] : []), { label: t(layout.player.pinned ? "music.unpinPlayer" : "music.pinPlayer"), separated: !!pressed, run: () => layout.setPlayer({ pinned: !layout.player.pinned }) }, ...musicWidgetMenuItems(app).map(item => ({ ...item, separated: true }))]} />
</div>

<style>
	/* The list on the left once it is open, what plays on the right. It reaches the edges of its window. */
	.player {
		display: grid;
		grid-template-areas: "now";
		grid-template-columns: var(--width-popover);
		max-width: calc(100% + var(--space-8));
		margin: calc(-1 * var(--space-4));
		outline: 0;
	}
	.listed {
		grid-template-areas: "queue now";
		grid-template-columns: var(--width-popover) var(--width-popover);
	}
	.now {
		display: flex;
		flex-direction: column;
		grid-area: now;
		min-width: 0;
	}
	.listed .now {
		border-left: var(--stroke-thin) solid var(--color-line);
	}
	.cover {
		overflow: hidden;
	}
	/* As high for a video as for a picture, so that the buttons stay where they are from song to song. */
	.video,
	.cover > :global(.art) {
		height: var(--width-popover);
		aspect-ratio: auto;
	}
	.video {
		width: 100%;
		background-color: var(--color-sunken);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-16);
	}
	.title {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
	/* Two lines of a long name, and all of it under the pointer. */
	.title > b {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		font: var(--text-song);
		overflow-wrap: anywhere;
	}
	.title > span {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.notice {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-8);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-accent-soft);
		font: var(--text-body);
	}
	.notice.danger {
		background-color: var(--color-danger-soft);
	}
	.notice small {
		color: var(--color-text-soft);
		font: var(--text-caption);
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.link {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		color: var(--color-accent-text);
		font: var(--text-body-medium);
	}
	.seek {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-8) 0 var(--space-4);
	}
	.times {
		display: flex;
		justify-content: space-between;
		color: var(--color-text-soft);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	/* Larger pictures than elsewhere, for these are what is pressed most here. */
	.controls {
		--size-icon: var(--size-icon-medium);
		--size-icon-glyph: var(--size-icon-glyph-medium);
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: var(--space-4) calc(-1 * var(--space-6)) 0;
	}
	/* What is on shows it by a dot, and has no surface of its own. */
	.controls :global(button:is([aria-pressed="true"], [aria-expanded="true"])),
	.list > :global(button[aria-expanded="true"]) {
		--press-selected: transparent;
		--press-selected-ink: var(--color-text);
	}
	.controls :global(button) {
		position: relative;
	}
	.controls :global(button:is([aria-pressed="true"], [aria-expanded="true"])::after) {
		position: absolute;
		bottom: 0;
		left: calc(50% - var(--space-2));
		width: var(--space-4);
		height: var(--space-4);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		content: "";
	}
	.volume {
		position: relative;
		display: flex;
	}
	/* Comes over the button while the mouse or the focus is there. */
	.slide {
		--edge-shadow: var(--shadow-popover);
		position: absolute;
		right: 0;
		bottom: 100%;
		display: flex;
		width: var(--width-tile);
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-popover);
		box-shadow: var(--shadow-popover);
		opacity: 0;
		visibility: hidden;
		transition: opacity var(--motion-hover) var(--ease-in-out);
	}
	.volume:is(:hover, :focus-within) .slide {
		opacity: 1;
		visibility: visible;
	}
	/* A finger does not hover, so there it has a line of its own. */
	@media (hover: none) {
		.controls {
			flex-wrap: wrap;
		}
		.volume {
			flex: 1 0 100%;
			align-items: center;
			gap: var(--space-8);
		}
		.slide {
			position: static;
			flex: 1;
			padding: 0;
			box-shadow: none;
			opacity: 1;
			visibility: visible;
		}
	}
	/* As tall as the player beside it, however long the list is. */
	.queue {
		display: flex;
		flex-direction: column;
		grid-area: queue;
		gap: var(--space-8);
		min-width: 0;
		height: 0;
		min-height: 100%;
		padding: var(--space-12);
	}
	.list {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.list > :global(div:first-child) {
		flex: 1;
		min-width: 0;
	}
	.find {
		display: flex;
	}
	.none {
		padding: var(--space-12) var(--space-8);
		color: var(--color-text-soft);
	}
	.words small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	ol {
		position: relative;
		flex: 1;
		min-height: 0;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		scrollbar-width: thin;
		list-style: none;
	}
	ol button {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-item);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		text-align: left;
	}
	ol button[aria-current] {
		font: var(--text-body-strong);
	}
	ol button[aria-current] > :global(.icon) {
		color: var(--color-accent-text);
	}
	.tools {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.foot {
		display: grid;
	}
	.words {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.words > * {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	:global(:root[data-size="small"]) .player {
		grid-template-areas: "now";
		grid-template-columns: minmax(0, 1fr);
		max-width: none;
		margin: calc(-1 * var(--space-12)) calc(-1 * var(--space-12)) 0;
	}
	:global(:root[data-size="small"]) .listed {
		grid-template-areas: "now" "queue";
	}
	:global(:root[data-size="small"]) .now {
		border-left: 0;
	}
	.over {
		display: contents;
	}
	/* As high as the screen allows, and only the window itself scrolls. */
	:global(:root[data-size="small"]) .over :global(dialog) {
		height: calc(100% - var(--keyboard) - var(--space-24));
	}
	.over :global(dialog > div) {
		min-height: 100%;
	}
	.whole {
		display: flex;
		flex: 1;
		flex-direction: column;
	}
	.low {
		height: var(--size-youtube-dock);
	}
	.over :global(dialog header),
	.whole .tools {
		position: sticky;
		z-index: var(--layer-bar);
		top: 0;
		background-color: var(--color-popover);
	}
	.over :global(dialog header) {
		margin-top: calc(-1 * var(--space-8));
		padding: var(--space-8) 0;
	}
	.whole .tools {
		top: calc(var(--height-control) + var(--space-16));
		padding: var(--space-4) 0 var(--space-8);
	}
	.whole .foot {
		position: sticky;
		bottom: 0;
		padding: var(--space-8) 0;
		background-color: var(--color-popover);
	}
	.whole ol {
		overflow: visible;
	}
</style>
