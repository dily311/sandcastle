<script lang="ts">
	import { observeViewport, type ViewportState } from "./viewport";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { hueOf, seed } from "./seed";

	/** Fills its box with the person's picture, or their initial. */
	let { person, lazy = true }: { person: Person; lazy?: boolean } = $props();
	const app = useApp();
	let priority = $state<ViewportState["priority"] | null>(null);
	function watch(node: Element) {
		if (!lazy) return;
		return observeViewport(node, state => priority = state.near ? state.priority : null);
	}
	const avatar = $derived(assetsOf(person).avatar);
	const face = $derived(seed(person.id) % 8);
	let url = $state<string | null>(null);

	$effect(() => {
		url = null;
		if (!avatar || (lazy && !priority)) return;
		const lease = app.pictures.acquire(avatar, {}, { priority: lazy && priority ? priority : "high" });
		let current = true;
		void lease.url.then(found => current && (url = found));
		return () => {
			current = false;
			lease.release();
		};
	});
</script>

{#if url}
	<img {@attach watch} src={url} alt="" draggable="false" loading={lazy ? "lazy" : "eager"} decoding="async" />
{:else}
	<span {@attach watch} aria-hidden="true" style:--face={face} style:background-color="var(--color-{hueOf(person.id)}-soft)" style:color="var(--color-{hueOf(person.id)}-text)"><b>{[...person.name][0] ?? "?"}</b></span>
{/if}

<style>
	img,
	span {
		display: flex;
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: 50% 30%;
	}
	img {
		filter: var(--art-avatar-filter);
	}
	span {
		align-items: center;
		justify-content: center;
		background-image: var(--art-faces);
		background-position: calc(var(--face) * 100% / 7) 0;
		background-size: 800% 100%;
		font-weight: var(--weight-strong);
		image-rendering: var(--art-image-rendering);
		user-select: none;
	}
	b {
		visibility: var(--art-face-letter);
	}
</style>
