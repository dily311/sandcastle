<script lang="ts">
	import { observeViewport, type ViewportState } from "./viewport";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";

	/** A picture of a story or a room is only given to those who may see it there. A lazy one is read only near the screen and let go far from it. */
	let {
		sha256,
		storyId = null,
		channel = null,
		thumbnail = false,
		lazy = true,
		nonce = 0,
		onstatus,
	}: {
		sha256: string;
		storyId?: string | null;
		channel?: string | null;
		thumbnail?: boolean;
		lazy?: boolean;
		nonce?: number;
		onstatus?: (status: "loading" | "ready" | "missing") => void;
	} = $props();
	const app = useApp();
	let priority = $state<ViewportState["priority"] | null>(null);
	function watch(node: Element) {
		if (!lazy) return;
		return observeViewport(node, state => priority = state.near ? state.priority : null);
	}
	let found = $state<string | null | undefined>(undefined);

	$effect(() => {
		void app.personaEpoch;
		void nonce;
		found = undefined;
		if (lazy && !priority) return;
		onstatus?.("loading");
		const lease = app.pictures.acquire(sha256, { storyId, channel }, { thumbnail, priority: lazy && priority ? priority : "high" });
		let live = true;
		void lease.url.then(url => {
			if (!live) return;
			found = url;
			onstatus?.(url ? "ready" : "missing");
		});
		return () => {
			live = false;
			lease.release();
		};
	});

</script>

{#if found}
	<img src={found} alt={t("story.picture")} draggable="false" loading={lazy ? "lazy" : "eager"} decoding="async" {@attach watch} />
{:else if found === null}
	<span class="none" {@attach watch}>{t("story.noPicture")}</span>
{:else if lazy}
	<span class="wait" aria-hidden="true" {@attach watch}></span>
{/if}

<style>
	img {
		display: block;
	}
	.none {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.wait {
		display: block;
		width: 100%;
		height: 100%;
		min-width: var(--stroke-thin);
		min-height: var(--stroke-thin);
	}
</style>
