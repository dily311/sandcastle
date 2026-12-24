<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { seed } from "./seed";

	/** Fills its box with the person's picture, or their initial. */
	let { person }: { person: Person } = $props();
	const app = useApp();
	const tones = ["--mood-calm", "--mood-happy", "--mood-tense", "--accent-soft"];
	const avatar = $derived(assetsOf(person).avatar);
	const tone = $derived(tones[seed(person.id) % tones.length]);
	let url = $state<string | null>(null);

	$effect(() => {
		url = null;
		if (!avatar) return;
		let current = true;
		void app.pictures.url(avatar).then(found => current && (url = found));
		return () => (current = false);
	});
</script>

{#if url}
	<img src={url} alt="" draggable="false" />
{:else}
	<span aria-hidden="true" style:background="var({tone})" style:color={tone === "--accent-soft" ? "var(--text-primary)" : "var(--mood-ink)"} data-letter={[...person.name][0] ?? "?"}></span>
{/if}

<style>
	img,
	span {
		display: flex;
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: 50% 20%;
	}
	span {
		align-items: center;
		justify-content: center;
		font-weight: var(--fw-heavy);
		user-select: none;
	}
	/* Not part of the text it stands beside. */
	span::before {
		content: attr(data-letter);
	}
</style>
