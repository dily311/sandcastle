<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { seed } from "./seed";

	interface Props {
		/** Its first letter stands where the picture is missing. */
		name?: string;
		sha256?: string | null;
		/** In place of a name and a picture. */
		person?: Person;
		/** `fill` takes the size of its box. */
		shape?: "round" | "square" | "cover" | "portrait" | "game" | "fill";
		/** As wide as its place when left out. */
		size?: string;
		/** Shown large, so it is read whole. */
		large?: boolean;
	}
	let { name, sha256, person, shape = "round", size, large = false }: Props = $props();
	const app = useApp();
	const called = $derived((person?.name ?? name ?? "").trim());
	const letter = $derived(/[\p{L}\p{N}]/u.exec(called)?.[0] ?? [...called][0] ?? "?");
	const picture = $derived(person ? assetsOf(person).avatar : (sha256 ?? null));
	let url = $state<string | null>(null);

	$effect(() => {
		url = null;
		if (!picture) return;
		let current = true;
		void (large ? app.pictures.url(picture) : app.pictures.small(picture)).then(found => current && (url = found));
		return () => (current = false);
	});
</script>

<span class="thumb {shape}" style:width={size} style:height={size && shape === "round" ? size : undefined} aria-hidden="true">
	{#if url}<img src={url} alt="" draggable="false" />{:else}<span class="letter" data-letter={letter} style:--hue={seed(called) % 360}></span>{/if}
</span>

<style>
	.thumb {
		display: block;
		flex-shrink: 0;
		width: 100%;
		overflow: hidden;
		border-radius: var(--thumb-radius, var(--radius-md));
		container-type: size;
	}
	.round {
		aspect-ratio: 1;
		border-radius: var(--radius-round);
	}
	.square {
		aspect-ratio: 1;
	}
	.cover {
		aspect-ratio: var(--cover-ratio);
	}
	.portrait {
		aspect-ratio: var(--portrait-ratio);
	}
	.game {
		aspect-ratio: var(--game-ratio);
	}
	.fill {
		height: 100%;
		border-radius: inherit;
	}
	img,
	.letter {
		display: flex;
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: 50% 25%;
	}
	.letter {
		align-items: center;
		justify-content: center;
		background: var(--letter-bg);
		color: var(--letter-ink);
		font-family: var(--font-story);
		font-size: 26cqmin;
		font-weight: var(--fw-bold);
		line-height: 1;
		user-select: none;
	}
	.round .letter {
		font-family: var(--font-ui);
		font-size: 46cqmin;
		font-weight: var(--fw-medium);
	}
	/* Not part of the text it stands beside. */
	.letter::before {
		content: attr(data-letter);
	}
</style>
