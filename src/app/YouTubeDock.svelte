<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { platformOf } from "./music";
	import { useApp } from "./state.svelte";

	const app = useApp();
	const music = app.music;
	const android = platformOf() === "android";
	const browser = app.transport.remoteInfo?.mode === "browser";
	const shown = $derived(music.ytDockOpen && !browser && !!app.settings?.music.allowYoutubeEmbed && (android || music.ytBridgeInfo !== null));
	const youtube = $derived(music.current?.source.kind === "youtube" ? music.current.source : null);
	/** More than half of the player in sight, on a page that is in sight. */
	const HALF = 0.5;

	/** Lives in the top layer, so drawers and the page do not cover it. Pauses once it is mostly hidden. */
	function dock(element: HTMLElement) {
		element.showPopover?.();
		let seen = true;
		const tell = () => music.youtubeVisible(seen && document.visibilityState === "visible");
		const watch =
			typeof IntersectionObserver === "undefined"
				? null
				: new IntersectionObserver(
						entries => {
							const last = entries.at(-1) as (IntersectionObserverEntry & { isVisible?: boolean }) | undefined;
							if (!last) return;
							seen = last.intersectionRatio > HALF && last.isVisible !== false;
							tell();
						},
						{ threshold: [0, HALF, 1], trackVisibility: true, delay: 100 } as IntersectionObserverInit,
					);
		watch?.observe(element);
		document.addEventListener("visibilitychange", tell);
		return () => {
			watch?.disconnect();
			document.removeEventListener("visibilitychange", tell);
		};
	}
	/** On Android a player of the system lies over this place. */
	function screen(element: HTMLElement) {
		if (!android) return;
		const send = () => {
			const box = element.getBoundingClientRect();
			music.setYoutubeBounds({ x: Math.round(box.left), y: Math.round(box.top), width: Math.round(box.width), height: Math.round(box.height) });
		};
		send();
		const watch = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(send);
		watch?.observe(element);
		window.addEventListener("resize", send);
		return () => {
			watch?.disconnect();
			window.removeEventListener("resize", send);
		};
	}
</script>

{#if shown}
	<section class="dock" popover="manual" aria-label={t("music.dock")} data-music-control {@attach dock}>
		<header>
			<b>{music.current?.title ?? t("music.dock")}</b>
			{#if youtube}<IconButton icon="youtube" label={t("music.openExternal")} onclick={() => music.openYoutubeExternal(youtube.videoId, youtube.startSeconds)} />{/if}
			<IconButton icon="close" label={t("music.closeDock")} onclick={() => music.closeYoutube()} />
		</header>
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
