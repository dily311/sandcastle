<script lang="ts">
	import { untrack } from "svelte";
	import { shownMode } from "$/app/appearance.svelte";
	import { platformOf } from "$/app/music";
	import { useApp } from "$/app/state.svelte";
	import { frameLook } from "./frameLook";

	/** Shows a page whose own scripts run. They reach nothing but this frame: not the app, not what is kept in it, not the network. */
	let { html, title, onfail }: { html: string; title: string; onfail: () => void } = $props();
	const app = useApp();
	const WAIT = 300;
	const MOST = 20_000;
	let height = $state(0);
	let address = $state<string | null>(null);
	let frame = $state<HTMLIFrameElement>();
	const page = $derived.by(() => {
		void shownMode();
		void app.settings?.theme;
		return frameLook() + html;
	});
	const outside = $derived(app.settings?.externalMedia ?? false);
	/** An old Android WebView lets every frame speak for the app. A newer one has a bridge that listens too. */
	const apart = platformOf() !== "android" || "addEventListener" in ((window as { ipc?: object }).ipc ?? {});
	$effect(() => {
		if (!apart) return void onfail();
		const [whole, open] = [page, outside];
		let current = true;
		const timer = setTimeout(() => void app.commands.htmlScriptViewV1(whole, open).then(url => void (current && (address = url)), () => current && onfail()), untrack(() => address) ? WAIT : 0);
		return () => ((current = false), clearTimeout(timer));
	});
	const heard = (e: MessageEvent) => {
		if (!frame || e.source !== frame.contentWindow) return;
		const told = Number((e.data as { height?: unknown } | null)?.height);
		if (told > 0) height = Math.min(MOST, told);
	};
</script>

<svelte:window onmessage={heard} />
{#if address}<iframe bind:this={frame} {title} sandbox="allow-scripts" referrerpolicy="no-referrer" allow="" src={address} style:height="{height}px"></iframe>{/if}

<style>
	iframe {
		display: block;
		width: 100%;
		border: 0;
		background: transparent;
		color-scheme: normal;
	}
</style>
