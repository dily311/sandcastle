<script lang="ts">
	import type { MusicArtV1 as Look, MusicTrackV1_Serialize as Track } from "$/lib/bindings";
	import { showError } from "$/ui/notices.svelte";
	import { t } from "$/i18n/index.svelte";
	import AlbumArt from "$/ui/AlbumArt.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import type { MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Range from "$/ui/Range.svelte";
	import { pick } from "./files";
	import { artOf } from "./music.svelte";
	import { useApp } from "./state.svelte";
	import type { SongOperation } from "./musicWidgetQueue";

	/** What can be done with a song, for the menus that belong to it. The file of the song stays as it is. */
	const app = useApp();
	const { music } = app;
	const WHOLE: Look = { blobSha256: null, x: 50, y: 50, zoom: 100 };
	const NUDGE = 5;
	let track = $state.raw<Track | null>(null);
	let look = $state.raw(WHOLE);

	/** The song a new playlist is to begin with, while its name is asked. */
	let first = $state<string | null>(null);
	let widgetGuard: (() => boolean) | null = null;
	export function cancelWidget() { if (widgetGuard) { first = null; track = null; widgetGuard = null; } }
	export function runWidget(of: Track, operation: SongOperation, live: () => boolean) {
		if (!live()) return;
		cancelWidget();
		switch (operation) {
			case "new_playlist": widgetGuard = live; first = of.id; break;
			case "art_place": widgetGuard = live; [track, look] = [of, of.art ?? WHOLE]; break;
			case "art_replace": void replace(of, live); break;
			case "reveal": void app.commands.musicRevealTrackV1(of.id).catch(error => showError(t("music.ioError"), error)); break;
			case "art_reset": void music.setArt(of.id, null); break;
		}
	}

	/** The playlists it can be put in, and those it is in already. */
	export function playlists({ id }: Track): MenuItem {
		const personal = music.playlists.filter(list => list.purpose !== "bgm");
		return {
			label: t("music.addToPlaylist"),
			icon: "plus",
			items: [
				...personal.map(list => ({ label: list.name, checked: list.trackIds.includes(id), run: () => void (list.trackIds.includes(id) || music.upsertPlaylist(list.id, list.name, [...list.trackIds, id])) })),
				{ label: t("music.newPlaylist"), icon: "plus", separated: personal.length > 0, run: () => void (first = id) },
			],
		};
	}
	async function named(name: string) {
		const id = first;
		const live = !widgetGuard || widgetGuard();
		first = null; widgetGuard = null;
		if (id && live) await music.upsertPlaylist(null, name, [id]);
	}
	export function art(of: Track): MenuItem[] {
		return [
			{ label: t("music.artReplace"), icon: "image", run: () => void replace(of) },
			{ label: t("music.artPlace"), icon: "edit", run: () => ([track, look] = [of, of.art ?? WHOLE]) },
			...(of.art ? [{ label: t("music.artReset"), icon: "undo" as const, run: () => void music.setArt(of.id, null) }] : []),
		];
	}
	async function replace(of: Track, live = () => true) {
		const [file] = await pick("image/*", false);
		const blobSha256 = file && live() && (await app.savePicture(file));
		if (blobSha256 && live()) await music.setArt(of.id, { ...WHOLE, blobSha256 });
	}
	async function save() {
		if (track && (!widgetGuard || widgetGuard()) && (await music.setArt(track.id, look))) { track = null; widgetGuard = null; }
	}

	const within = (value: number) => Math.round(Math.min(100, Math.max(0, value)));
	/** The picture goes with the finger, as far as it is larger than its frame. */
	function drag(start: PointerEvent & { currentTarget: HTMLElement }) {
		const frame = start.currentTarget;
		const img = frame.querySelector("img");
		if (!img) return;
		const side = frame.clientWidth;
		const [wide, high] = [img.naturalWidth, img.naturalHeight].map(length => ((length / Math.min(img.naturalWidth, img.naturalHeight)) * side * look.zoom) / 100 - side);
		const from = look;
		frame.setPointerCapture(start.pointerId);
		const along = (at: number, moved: number, room: number) => (room > 1 ? within(at - (moved / room) * 100) : at);
		const move = (e: PointerEvent) => (look = { ...from, x: along(from.x, e.clientX - start.clientX, wide), y: along(from.y, e.clientY - start.clientY, high) });
		frame.addEventListener("pointermove", move);
		frame.addEventListener("lostpointercapture", () => frame.removeEventListener("pointermove", move), { once: true });
	}
	function nudge(e: KeyboardEvent) {
		const by = { ArrowLeft: [-NUDGE, 0], ArrowRight: [NUDGE, 0], ArrowUp: [0, -NUDGE], ArrowDown: [0, NUDGE] }[e.key];
		if (!by) return;
		e.preventDefault();
		look = { ...look, x: within(look.x + by[0]), y: within(look.y + by[1]) };
	}
</script>

{#if first}<NameDialog title={t("music.newPlaylist")} label={t("music.playlistName")} value="" onsave={named} onclose={() => (first = null, widgetGuard = null)} />{/if}
{#if track}
	<Dialog title={t("music.artPlaceTitle")} onclose={() => (track = null, widgetGuard = null)}>
		<button type="button" class="frame" aria-label={t("music.artMove")} onpointerdown={drag} onkeydown={nudge}><AlbumArt of={{ ...artOf(track), look }} large /></button>
		<p>{t("music.artHelp")}</p>
		<div class="size"><span aria-hidden="true">{t("music.artZoom")}</span><Range label={t("music.artZoom")} min={100} max={300} value={look.zoom} oninput={zoom => (look = { ...look, zoom })} onchange={zoom => (look = { ...look, zoom })} /></div>
		<div class="end"><Button onclick={() => (track = null, widgetGuard = null)}>{t("common.cancel")}</Button><Button look="primary" onclick={save}>{t("common.save")}</Button></div>
	</Dialog>
{/if}

<style>
	.frame {
		width: var(--width-options);
		max-width: 100%;
		margin: 0 auto;
		overflow: hidden;
		border-radius: var(--radius-control);
		cursor: move;
		touch-action: none;
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
		text-align: center;
	}
	.size {
		display: flex;
		align-items: center;
		gap: var(--space-12);
	}
	.end {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
