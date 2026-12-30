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
	/** Lies over the room that the open player keeps for it, and goes back to the corner when that closes. */
	function follow(element: HTMLElement) {
		const { slot } = youtubePlace;
		if (!slot) return;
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
	<section class="dock" class:raised={!app.layout.narrow} class:aside={!app.layout.narrow && app.layout.open.left} class:placed={youtubePlace.slot} popover="manual" data-over aria-label={t("music.dock")} data-music-control {@attach dock} {@attach follow}>
		{#if !youtubePlace.slot}<header>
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
	/* Over the name of the song and the field for writing. */
	.raised {
		bottom: calc(var(--height-button) + var(--space-48));
	}
	/* The sidebar has room under its menu, where it covers nothing. */
	.aside {
		right: auto;
		bottom: var(--space-10);
		left: var(--space-10);
	}
	.dock.placed {
		right: auto;
		bottom: auto;
		min-width: 0;
		border-radius: var(--radius-control);
		box-shadow: none;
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
