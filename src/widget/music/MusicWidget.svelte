<script lang="ts">
	import { onMount } from "svelte";
	import { commands } from "$/lib/bindings";
	import { widgetArt, widgetTheme, type Snapshot, type Action } from "$/app/musicWidget";
	import AlbumArtFace from "$/ui/AlbumArtFace.svelte";
	import MusicTitle from "$/ui/MusicTitle.svelte";
	import MusicPlayerControls from "$/ui/MusicPlayerControls.svelte";
	import MusicQueueRow from "$/ui/MusicQueueRow.svelte";
	import MusicQueueTools from "$/ui/MusicQueueTools.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { ORDERS } from "$/app/music";
	import MusicSeek from "$/ui/MusicSeek.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import { setLanguage, t } from "$/i18n/index.svelte";
	import { ensureThemeLoaded } from "$/lib/design/themes/load";
	let view = $state.raw<Snapshot | null>(null);
	let busy = $state(false);
	let mini = $state(false);
	let queue = $state<HTMLOListElement>();
	let lastVisible = "";
	let refreshSoon: number;
	function visibleRows() {
		if (!queue || !panel?.listed || mini || !view || busy) return;
		const box = queue.getBoundingClientRect();
		if (!box.height) return;
		const indices: number[] = [];
		for (const row of queue.querySelectorAll<HTMLElement>("[data-widget-row]")) {
			const rect = row.getBoundingClientRect();
			if (rect.bottom > box.top && rect.top < box.bottom) indices.push(Number(row.dataset.widgetRow));
			if (rect.top >= box.bottom || indices.length === 24) break;
		}
		const key = JSON.stringify([view.epoch, panel.revision, indices]);
		if (key === lastVisible) return;
		lastVisible = key;
		void commands.musicWidgetActionV1({ epoch: view.epoch, action: { kind: "visible_rows", revision: panel.revision, indices } })
			.then(accepted => { if (!accepted && key === lastVisible) lastVisible = ""; })
			.catch(() => { lastVisible = ""; });
	}
	function scheduleRows() {
		clearTimeout(refreshSoon);
		refreshSoon = window.setTimeout(visibleRows, 80);
	}
	$effect(() => {
		void query;
		if (queue && panel?.listed && !mini) scheduleRows();
		else lastVisible = "";
		return () => clearTimeout(refreshSoon);
	});
	let alwaysOnTop = $state(false);
	let menu = $state<Menu>();
	let received = 0;
	let pinRevision = 0;
	let shownTheme = "";
	let query = $state<string | null>(null);
	let pressed = $state(-1);
	const panel = $derived(view?.panel ?? null);
	const found = $derived((panel?.rows ?? []).map((row, index) => ({ row, index })).filter(({ row }) => !query?.trim() || [row.title, row.credits].some(words => words.toLocaleLowerCase().includes(query!.trim().toLocaleLowerCase()))));
	const choices = $derived((panel?.choices ?? []).map((label, index) => ({ value: String(index), label })));
	const adds = $derived<MenuItem[]>([{ label: t("music.upload"), icon: "music", disabled: !panel || busy, run: () => void send({ kind: "add_files" }) }]);
	const orders = $derived<MenuItem[]>(ORDERS.map(order => ({ label: t(`music.order.${order}`), checked: panel?.order === order, disabled: !panel || busy, run: () => void send({ kind: "set_order", order }) })));
	// Keep the row and its revision together while a context menu is open.
	let pressedRevision = $state("");
	function context(e: MouseEvent, row = -1) {
		if (e.defaultPrevented || (e as PointerEvent).pointerType === "touch" || (e.target as Element).closest("input, textarea, a, [role=menu]")) return;
		e.preventDefault();
		e.stopPropagation();
		pressed = row;
		pressedRevision = panel?.revision ?? "";
		menu?.openAt(e.clientX, e.clientY);
	}
	function contextKey(e: KeyboardEvent) {
		if (e.defaultPrevented || (e.target instanceof HTMLElement && e.target.closest("input, textarea, a, [role=menu]")) || (e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10"))) return;
		const row = (e.target as HTMLElement | null)?.closest<HTMLElement>("[data-widget-row]")?.dataset.widgetRow;
		pressed = row === undefined ? -1 : Number(row);
		pressedRevision = panel?.revision ?? "";
		menu?.onContextKey(e, true);
	}
	const contextItems = $derived.by((): MenuItem[] => {
		const p = panel;
		const row = pressed;
		const revision = pressedRevision;
		const data = p && revision === p.revision ? (row === -1 ? p.current : p.rows[row]?.context) : null;
		const items: MenuItem[] = [];
		if (data && p) {
			items.push({ label: t("music.revealInFolder"), icon: "folder", run: () => void send({ kind: "song_context", operation: "reveal", row, revision }) });
			items.push({ label: t("music.addToPlaylist"), icon: "plus", items: [
				...p.playlists.map((label, playlist) => ({ label, checked: data.memberships.includes(playlist), run: () => void send({ kind: "add_to_playlist", row, playlist, revision }) })),
				{ label: t("music.newPlaylist"), icon: "plus", run: () => void send({ kind: "song_context", operation: "new_playlist", row, revision }) },
			] });
			items.push({ label: t("music.artReplace"), icon: "image", run: () => void send({ kind: "song_context", operation: "art_replace", row, revision }) });
			items.push({ label: t("music.artPlace"), icon: "edit", run: () => void send({ kind: "song_context", operation: "art_place", row, revision }) });
			if (data.resetArt) items.push({ label: t("music.artReset"), icon: "undo", run: () => void send({ kind: "song_context", operation: "art_reset", row, revision }) });
		}
		items.push({ label: t("music.add"), icon: "plus", items: adds, separated: !!data });
		items.push({ label: t(mini ? "music.fullMode" : "music.miniMode"), icon: mini ? "maximize" : "minimize", disabled: busy, run: () => void send({ kind: "set_mini", enabled: !mini }) });
		items.push({ label: t(alwaysOnTop ? "music.widgetNotAlwaysOnTop" : "music.widgetAlwaysOnTop"), disabled: busy, run: () => void send({ kind: "set_always_on_top", enabled: !alwaysOnTop }) });
		items.push({ label: t("music.widgetClose"), separated: true, disabled: busy, run: () => void send({ kind: "close" }) });
		return items;
	});
	function appearance(next: Snapshot) {
		const theme = widgetTheme(next.theme);
		if (next.language) setLanguage(next.language);
		if (theme === shownTheme) return;
		shownTheme = theme;
		void ensureThemeLoaded(theme).then(() => { if (theme === shownTheme) document.documentElement.dataset.theme = theme; }).catch(() => {});
	}
	async function poll() {
		const revision = pinRevision;
		try {
			const result = await commands.musicWidgetPollV1();
			if (revision === pinRevision && !busy) alwaysOnTop = result.alwaysOnTop;
			const next = result.snapshot;
			if (next) {
				const clean: Snapshot = { ...next, panel: next.panel ?? null, art: widgetArt(next.art ?? null), position: next.position ?? 0, duration: next.duration ?? 0, canSeek: next.canSeek && next.duration !== null };
				view = clean;
				appearance(clean);
				received = performance.now();
			} else view = null;
		}
		catch { view = null; }
	}
	onMount(() => {
		let polling = false;
		const refresh = () => {
			if (polling) return;
			polling = true;
			void poll().finally(() => { polling = false; });
		};
		const timer = setInterval(() => {
			if (performance.now() - received > 3000) view = null;
			refresh();
		}, 500);
		refresh();
		return () => clearInterval(timer);
	});
	async function send(action: Action) {
		const windowAction = action.kind === "set_mini" || action.kind === "close" || action.kind === "set_always_on_top" || action.kind === "drag";
		if (busy || (!windowAction && !view)) return;
		busy = true;
		if (action.kind === "set_always_on_top") pinRevision++;
		try {
			const accepted = await commands.musicWidgetActionV1({ epoch: windowAction ? "" : view?.epoch ?? "", action });
			if (accepted && action.kind === "set_always_on_top") alwaysOnTop = action.enabled;
			if (accepted && action.kind === "set_mini") mini = action.enabled;
			if (accepted && action.kind === "set_listed") window.setTimeout(() => void poll(), 90);
		}
		catch { view = null; }
		finally { if (action.kind === "set_always_on_top") pinRevision++; busy = false; }
	}
	async function showList(enabled: boolean) {
		if (mini) {
			await send({ kind: "set_mini", enabled: false });
			if (mini || panel?.listed) return;
		}
		await send({ kind: "set_listed", enabled });
	}
</script>
<svelte:window onkeydown={contextKey} />
<main data-region="popover" class:mini class:listed={panel?.listed && !mini} oncontextmenu={e => context(e)}>
	<section class="now" aria-label={t("music.player")}>
		<div class="cover" role="presentation" onpointerdown={e => { if (e.button === 0) void send({ kind: "drag" }); }}><AlbumArtFace url={view?.art ?? null} large /></div>
		<div class="body">
			<MusicTitle title={view ? view.title : t("music.widgetIdle")} credits={view ? view.artist : t("music.widgetDisconnected")} />
			<MusicPlayerControls listed={!!panel?.listed && !mini} shuffle={!!panel?.shuffle} repeat={panel?.repeat ?? "off"} muted={!!panel?.muted} volume={panel?.volume ?? 100}
				playing={!!view?.canPause} canPlay={!busy && !!(view?.canPlay || view?.canPause)} canSkip={!busy && !!view?.canSkip} disabled={busy || !view}
				onplay={() => send({ kind: view?.canPause ? "pause" : "play" })} onprevious={() => send({ kind: "previous" })} onnext={() => send({ kind: "next" })}
				onlist={showList} onshuffle={enabled => send({ kind: "set_shuffle", enabled })} onrepeat={repeat => send({ kind: "set_repeat", repeat })}
				onmute={muted => send({ kind: "set_muted", muted })} onvolume={volume => send({ kind: "set_volume", volume })} />
			{#if !mini}<MusicSeek time={view?.position ?? 0} duration={view?.duration ?? 0} disabled={busy || !view?.canSeek} onseek={seconds => send({ kind: "seek", seconds })} />{/if}
		</div>
	</section>
	{#if panel?.listed && !mini}
		<section class="queue" aria-label={t("music.queue")}>
			<div class="tools"><MusicQueueTools chosen={panel.chosen === null ? "" : String(panel.chosen)} {choices} bind:query {orders} disabled={busy} onchoose={id => send({ kind: "choose_queue", revision: panel!.revision, index: Number(id) })} /></div>
			<ol bind:this={queue} onscroll={scheduleRows}>
				{#each found as { row, index } (index)}
					<MusicQueueRow {index} title={row.title} credits={row.credits} current={row.selected} disabled={busy || !row.canPlay} onplay={() => send({ kind: "play_row", revision: panel!.revision, index })} oncontextmenu={e => context(e, index)}>{#snippet art()}<AlbumArtFace url={row.selected && view?.art ? view.art : widgetArt(row.art ?? null)} />{/snippet}</MusicQueueRow>
				{:else}<li class="none">{t("common.noMatch")}</li>{/each}
			</ol>
			<div class="foot"><Menu icon="plus" label={t("music.add")} items={adds} /><Button disabled={busy} onclick={() => send({ kind: "manage" })}><Icon name="library" small />{t("music.manage")}</Button></div>
		</section>
	{/if}
	<Menu bind:this={menu} unseen label={t("music.widget")} items={contextItems} />
</main>
<style>
	:global(html), :global(body) { margin: 0; overflow: hidden; background-color: transparent; }
	main {
		display: grid;
		grid-template-areas: "now";
		grid-template-columns: minmax(0, 1fr);
		height: 100vh;
		overflow: hidden;
		border-radius: var(--radius-card);
		background: var(--color-popover);
		color: var(--color-text);
	}
	.listed {
		grid-template-areas: "queue now";
		grid-template-columns: repeat(2, minmax(0, 1fr));
	}
	.now { grid-area: now; min-width: 0; min-height: 0; display: grid; grid-template-rows: minmax(0, 1fr) auto; }
	.mini .now { position: relative; grid-template-rows: 1fr; }
	.mini .cover { position: absolute; top: var(--space-12); left: var(--space-12); width: var(--space-48); height: var(--space-48); border-radius: var(--radius-small); }
	.mini .body { justify-content: center; padding: var(--space-12); gap: var(--space-6); }
	.mini .body :global(.title) { padding-left: var(--space-48); }
	.body :global(.title b), .body :global(.title span) { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
	.listed .now { border-left: var(--stroke-thin) solid var(--color-line); }
	.cover { overflow: hidden; cursor: move; }
	.cover > :global(.art) { height: 100%; aspect-ratio: auto; }
	.body { display: flex; flex-direction: column; gap: var(--space-12); padding: var(--space-16); }
	.queue {
		grid-area: queue;
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		min-height: 0;
		min-width: 0;
		padding: var(--space-12);
	}
	.tools { display: flex; flex-direction: column; gap: var(--space-8); }
	ol {
		flex: 1;
		min-height: 0;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		scrollbar-width: thin;
		list-style: none;
	}
	.none { padding: var(--space-12) var(--space-8); color: var(--color-text-soft); }
	.foot { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: var(--space-8); }
	@media (max-width: 480px) {
		.listed { grid-template-areas: "now" "queue"; grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr) minmax(0, 1fr); }
		.listed .now { border-left: 0; }
	}
</style>