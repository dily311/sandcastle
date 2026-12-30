<script lang="ts">
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { platformOf } from "./music";
	import { MIN_YOUTUBE_SIDE } from "./music.svelte";
	import { useApp } from "./state.svelte";
	import { youtubePlace } from "./youtubePlace.svelte";

	const app = useApp();
	const music = app.music;
	const android = platformOf() === "android";
	const browser = app.transport.remoteInfo?.mode === "browser";
	const shown = $derived(music.ytDockOpen && !app.notify?.disguiseMode && !browser && !!app.settings?.music.allowYoutubeEmbed && (android || music.ytBridgeInfo !== null));
	const youtube = $derived(music.current?.source.kind === "youtube" ? music.current.source : null);
	/** More than half of the player in sight, on a page that is in sight. */
	const HALF = 0.5;

	/** Lives in the top layer, so drawers and the page do not cover it. Pauses once most of it is off the screen. */
	function dock(element: HTMLElement) {
		element.showPopover?.();
	}

	let measureNow = () => {};
	const EDGE = 8;
	const NUDGE = 16;
	/** Lies over the room that the open player keeps for it. When that closes, it goes back to where the person put it, or to its corner. */
	function place(element: HTMLElement) {
		const { slot } = youtubePlace;
		const { dock: spot } = app.layout;
		if (!slot) {
			if (!spot) return;
			const put = () => {
				const { width, height } = element.getBoundingClientRect();
				const within = (at: number, room: number) => `${Math.max(EDGE, Math.min(at, room - EDGE))}px`;
				Object.assign(element.style, { left: within(spot.x, window.innerWidth - width), top: within(spot.y, window.innerHeight - height), right: "auto", bottom: "auto" });
				untrack(measureNow);
			};
			put();
			window.addEventListener("resize", put);
			return () => {
				window.removeEventListener("resize", put);
				element.removeAttribute("style");
			};
		}
		let last = "";
		let frame = requestAnimationFrame(function step() {
			frame = requestAnimationFrame(step);
			const { left, top, width, height } = slot.getBoundingClientRect();
			const now = [left, top, width, height].join();
			if (now === last) return;
			if (!last) {
				// Over the player, which opened later.
				element.hidePopover?.();
				element.showPopover?.();
			}
			last = now;
			Object.assign(element.style, { left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px` });
			measureNow();
		});
		return () => {
			cancelAnimationFrame(frame);
			element.removeAttribute("style");
		};
	}

	/** The line with the title carries it. */
	function drag(start: PointerEvent & { currentTarget: HTMLElement }) {
		if (start.button || (start.target as Element).closest("button")) return;
		const handle = start.currentTarget;
		const { left, top } = handle.parentElement!.getBoundingClientRect();
		handle.setPointerCapture(start.pointerId);
		const move = (e: PointerEvent) => app.layout.moveDock({ x: left + e.clientX - start.clientX, y: top + e.clientY - start.clientY });
		handle.addEventListener("pointermove", move);
		handle.addEventListener("lostpointercapture", () => handle.removeEventListener("pointermove", move), { once: true });
	}
	function nudge(e: KeyboardEvent & { currentTarget: HTMLElement }) {
		const by = { ArrowLeft: [-NUDGE, 0], ArrowRight: [NUDGE, 0], ArrowUp: [0, -NUDGE], ArrowDown: [0, NUDGE] }[e.key];
		if (!by || e.target !== e.currentTarget) return;
		e.preventDefault();
		const { left, top } = e.currentTarget.parentElement!.getBoundingClientRect();
		app.layout.moveDock({ x: left + by[0], y: top + by[1] });
	}

	/** Only the actual player counts toward visibility, never the header. */
	function screen(element: HTMLElement) {
		let seen = false;
		const viewport = window.visualViewport;
		const measure = () => {
			const box = element.getBoundingClientRect();
			const { width, height } = box;
			const left = viewport?.offsetLeft ?? 0;
			const top = viewport?.offsetTop ?? 0;
			const visibleWidth = Math.max(0, Math.min(box.right, left + (viewport?.width ?? window.innerWidth)) - Math.max(box.left, left));
			const visibleHeight = Math.max(0, Math.min(box.bottom, top + (viewport?.height ?? window.innerHeight)) - Math.max(box.top, top));
			const fits = width >= MIN_YOUTUBE_SIDE && height >= MIN_YOUTUBE_SIDE;
			if (android && fits) {
				// Signed offsets keep the native player aligned when the viewport clips an edge.
				void music.setYoutubeBounds({
					x: Math.round(box.left - left),
					y: Math.round(box.top - top),
					width: Math.round(width),
					height: Math.round(height),
				});
			}
			music.youtubeVisible(seen && document.visibilityState === "visible" && fits && visibleWidth * visibleHeight > HALF * width * height);
		};
		const watch = typeof IntersectionObserver === "undefined" ? null : new IntersectionObserver(entries => {
			const last = entries.at(-1);
			if (!last) return;
			seen = last.intersectionRatio > HALF;
			measure();
		}, { threshold: [0, HALF, HALF + Number.EPSILON, 1] });
		const resize = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
		watch?.observe(element);
		resize?.observe(element);
		measureNow = measure;
		// What it reads there may change without the video having to begin anew.
		untrack(measure);
		document.addEventListener("visibilitychange", measure);
		window.addEventListener("resize", measure);
		viewport?.addEventListener("resize", measure);
		viewport?.addEventListener("scroll", measure);
		return () => {
			measureNow = () => {};
			music.youtubeVisible(false);
			watch?.disconnect();
			resize?.disconnect();
			document.removeEventListener("visibilitychange", measure);
			window.removeEventListener("resize", measure);
			viewport?.removeEventListener("resize", measure);
			viewport?.removeEventListener("scroll", measure);
		};
	}
</script>

{#if shown}
	<section class="dock" class:wide={!app.layout.narrow} class:placed={youtubePlace.slot} popover="manual" data-over aria-label={t("music.dock")} data-music-control {@attach dock} {@attach place}>
		{#if !youtubePlace.slot}
		<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
		<header role="group" aria-label={t("music.moveDock")} title={t("music.moveDock")} tabindex="0" onpointerdown={drag} onkeydown={nudge} ondblclick={() => app.layout.moveDock(null)}>
			<b>{music.current?.title ?? t("music.dock")}</b>
			{#if youtube}<IconButton icon="youtube" label={t("music.openExternal")} onclick={() => music.openYoutubeExternal(youtube.videoId, youtube.startSeconds)} />{/if}
			<IconButton icon="close" label={t("music.closeDock")} onclick={() => music.closeYoutube()} />
		</header>{/if}
		<div class="screen" {@attach screen}>
			{#if !android && music.ytBridgeInfo}
				{@const info = music.ytBridgeInfo}
				<iframe
					src={info.url}
					title={t("music.dock")}
					sandbox="allow-scripts allow-same-origin allow-presentation"
					allow="autoplay; encrypted-media"
					referrerpolicy="strict-origin-when-cross-origin"
					onload={e => music.attachYoutubeFrame(e.currentTarget as HTMLIFrameElement)}
				></iframe>
			{/if}
		</div>
	</section>
{/if}

<style>
	.dock {
		--edge-shadow: var(--shadow-popover);
		position: fixed;
		inset: auto calc(var(--space-12) + var(--safe-right)) calc(var(--space-12) + var(--safe-bottom) + var(--keyboard)) auto;
		z-index: var(--layer-tooltip);
		display: flex;
		flex-direction: column;
		width: var(--size-youtube-dock);
		min-width: var(--size-youtube-dock);
		margin: 0;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-card);
		background-color: var(--color-popover);
		box-shadow: var(--shadow-popover);
		color: var(--color-text);
	}
	/* The sidebar has room under its menu, where it covers nothing. */
	.wide {
		right: auto;
		bottom: var(--space-10);
		left: var(--space-10);
	}
	.dock.placed {
		right: auto;
		bottom: auto;
		min-width: 0;
		border-radius: 0 var(--radius-card) 0 0;
		box-shadow: none;
	}
	:global(:root[data-size="small"]) .dock.placed {
		border-radius: var(--radius-dialog) var(--radius-dialog) 0 0;
	}
	.placed :is(.screen, iframe) {
		width: 100%;
		height: 100%;
		min-height: 0;
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: var(--height-pill);
		padding: 0 var(--space-2) 0 var(--space-8);
		cursor: move;
		touch-action: none;
		user-select: none;
	}
	header > :global(button) {
		width: var(--height-control-small);
		height: var(--height-control-small);
	}
	b {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-caption-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.screen {
		display: flex;
		width: var(--size-youtube-dock);
		height: var(--size-youtube-dock);
		min-height: var(--size-youtube-dock);
		background-color: var(--color-sunken);
	}
	iframe {
		flex: 1;
		width: var(--size-youtube-dock);
		height: var(--size-youtube-dock);
		min-height: var(--size-youtube-dock);
		border: 0;
	}
</style>
