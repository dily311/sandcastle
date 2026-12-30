<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";

	/** A picture of a story or a room is only given to those who may see it there. A lazy one is read only near the screen and let go far from it. */
	let {
		sha256,
		storyId = null,
		channel = null,
		thumbnail = false,
		lazy = false,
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
	const watched = typeof IntersectionObserver !== "undefined";
	let seen = $state(false);
	const near = $derived(!lazy || !watched || seen);
	let found = $state<string | null | undefined>(undefined);

	$effect(() => {
		void app.personaEpoch;
		void nonce;
		found = undefined;
		if (!near) return;
		onstatus?.("loading");
		const lease = app.pictures.acquire(sha256, { storyId, channel }, { thumbnail });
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

	function watch(node: Element) {
		if (!lazy || !watched) return;
		const eye = new IntersectionObserver(([entry]) => entry && (seen = entry.isIntersecting), { rootMargin: "200px" });
		eye.observe(node);
		return () => eye.disconnect();
	}
</script>

{#if found}
	<img src={found} alt={t("story.picture")} draggable="false" {@attach watch} />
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
	}
</style>
