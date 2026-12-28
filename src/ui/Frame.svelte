<script lang="ts">
	import { shownMode } from "$/app/appearance.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { pageWith } from "./external";

	/** Shows HTML that was not written by the app. None of its scripts run, and media from other sites wait until they are let in. */
	let { html, title, mode = "content" }: { html: string; title: string; mode?: "content" | "status-panel" } = $props();
	const app = useApp();
	const WAIT = 300;
	const MOST = 20_000;
	const GAUGE_TONES = [
		["accent", "--color-accent"],
		["red", "--color-red-fill"],
		["orange", "--color-orange-fill"],
		["yellow", "--color-yellow-fill"],
		["green", "--color-green-fill"],
		["teal", "--color-teal-fill"],
		["blue", "--color-blue-fill"],
		["purple", "--color-purple-fill"],
		["pink", "--color-pink-fill"],
	] as const;
	let height = $state(0);
	/** Let in for as long as this is on screen. */
	let once = $state(false);
	let address = $state<string | null>(null);
	let frame = $state<HTMLIFrameElement>();
	const statusPanel = $derived(mode === "status-panel");
	const button = (site: string, alt: string) => t("external.once", { site: alt ? `${alt} · ${site}` : site });
	const allowed = $derived(!statusPanel && (once || (app.settings?.externalMedia ?? false)));
	const outside = $derived(allowed ? pageWith(html, true, button) : null);

	const look = $derived.by(() => {
		void shownMode();
		void app.settings?.theme;
		const style = getComputedStyle(document.documentElement);
		const read = (name: string) => style.getPropertyValue(name).trim();
		const tones = GAUGE_TONES.map(([tone, token]) => `.sc-gauge[data-tone="${tone}"]{--sc-gauge-fill:${read(token)}}`).join("");
		return `<style>html{color:${read("--color-text")};font:${read("--text-story")};overflow:hidden;overflow-wrap:anywhere}body{margin:0;display:flow-root}img,video{max-width:100%}audio{width:100%}button[data-external]{padding:${read("--space-8")} ${read("--space-12")};border:0;border-radius:${read("--radius-control")};background:${read("--color-selected")};color:inherit;font:${read("--text-body")};text-align:left;cursor:pointer}.sc-gauge{display:inline-flex;align-items:center;width:100%;min-width:0;vertical-align:middle;--sc-gauge-fill:${read("--color-accent")}}.sc-gauge-track{display:block;width:100%;height:${read("--height-meter")};overflow:hidden;border-radius:${read("--radius-round")};background:${read("--color-line")}}.sc-gauge-fill{display:block;height:100%;border-radius:inherit;background:var(--sc-gauge-fill)}${tones}</style>`;
	});
	const page = $derived(`<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:">${look}${pageWith(html, false, button, !statusPanel).html}`);

	// While a reply is written its page changes with every word. Only one that holds still is asked for.
	const wanted = $derived(!statusPanel && outside?.sites.length ? look + outside.html : null);
	$effect(() => {
		const html = wanted;
		address = null;
		if (statusPanel || html === null) return;
		let current = true;
		const timer = setTimeout(() => void app.commands.htmlViewV1(html).then(url => void (current && (address = url)), () => {}), WAIT);
		return () => ((current = false), clearTimeout(timer));
	});
	const heard = (e: MessageEvent) => {
		if (statusPanel || !address || !frame || e.source !== frame.contentWindow) return;
		const told = Number((e.data as { height?: unknown } | null)?.height);
		if (told > 0) height = Math.min(MOST, told);
	};

	/** Without scripts inside, the page outside has to look how tall it is. */
	function fit(frame: HTMLIFrameElement) {
		let watch: ResizeObserver | undefined;
		const loaded = () => {
			const inside = frame.contentDocument;
			if (!inside?.body) return;
			const measure = () => (height = Math.ceil(inside.body.getBoundingClientRect().height));
			measure();
			inside.addEventListener("click", e => {
				const pressed = e.target as Element | null;
				if (pressed?.closest?.("a")) e.preventDefault();
				if (!statusPanel && pressed?.closest?.("[data-external]")) once = true;
			});
			if (typeof ResizeObserver === "undefined") return;
			watch?.disconnect();
			watch = new ResizeObserver(measure);
			watch.observe(inside.body);
		};
		frame.addEventListener("load", loaded);
		return () => {
			frame.removeEventListener("load", loaded);
			watch?.disconnect();
		};
	}
</script>

<svelte:window onmessage={heard} />
{#if !statusPanel && address}
	<iframe bind:this={frame} {title} sandbox="allow-scripts" referrerpolicy="no-referrer" src={address} style:height="{height}px"></iframe>
{:else}
	<iframe {title} sandbox="allow-same-origin" srcdoc={page} style:height="{height}px" {@attach fit}></iframe>
{/if}

<style>
	iframe {
		display: block;
		width: 100%;
		border: 0;
		background: transparent;
		color-scheme: normal;
	}
</style>
