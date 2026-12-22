<script lang="ts">
	import { shownMode } from "$/app/appearance.svelte";

	/** Shows HTML that was not written by the app. No scripts run in it, and it can reach nothing outside. */
	let { html, title }: { html: string; title: string } = $props();
	let height = $state(0);

	const page = $derived.by(() => {
		void shownMode();
		const style = getComputedStyle(document.documentElement);
		const read = (name: string) => style.getPropertyValue(name);
		return `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:"><style>html{color:${read("--text-primary")};font:${read("--fs-story")}/${read("--lh-story")} ${read("--font-story")};overflow-wrap:anywhere}body{margin:0;display:flow-root}img{max-width:100%}</style>${html}`;
	});
	/** Without scripts inside, the page outside has to look how tall it is. */
	function fit(frame: HTMLIFrameElement) {
		let watch: ResizeObserver | undefined;
		const loaded = () => {
			const inside = frame.contentDocument;
			if (!inside?.body) return;
			const measure = () => (height = Math.ceil(inside.body.getBoundingClientRect().height));
			measure();
			inside.addEventListener("click", e => (e.target as Element | null)?.closest?.("a") && e.preventDefault());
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

<iframe {title} sandbox="allow-same-origin" srcdoc={page} style:height="{height}px" {@attach fit}></iframe>

<style>
	iframe {
		display: block;
		width: 100%;
		border: 0;
		background: transparent;
		color-scheme: normal;
	}
</style>
