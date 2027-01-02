<script lang="ts">
	import { drop } from "$/app/drop";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { pick } from "../files";
	import { assetsOf, roomLook, withRoom, type RoomLook } from "../people";
	import { useApp } from "../state.svelte";

	/** The wall behind the messages of one room. */
	let { story, channel, people, onclose }: { story: Story; channel: string; people: string[]; onclose: () => void } = $props();
	const app = useApp();
	const colors = ["red", "pink", "orange", "yellow", "green", "sky", "blue", "purple"] as const;
	const look = $derived(roomLook(story, channel));
	const change = (next: RoomLook) => app.patchStoryMeta(story.id, withRoom(story, channel, { ground: undefined, image: undefined, ...next }));
	const pictures = $derived([
		...new Set(
			[story.personaId, ...people].flatMap(id => {
				const person = app.person(id);
				if (!person) return [];
				const { background, avatar } = assetsOf(person);
				return [background, avatar].filter(sha => sha !== null && sha !== undefined);
			}).concat(look.image ?? []),
		),
	]);
	async function upload(given?: File[]) {
		const [file] = given ?? (await pick("image/*", false));
		const sha = file && (await app.savePicture(file));
		if (sha) await change({ image: sha });
	}
</script>

<Dialog title={t("room.wall")} {onclose}>
	<div class="colors" role="group" aria-label={t("room.color")}>
		<button type="button" class="none" aria-pressed={!look.ground && !look.image} aria-label={t("look.normal")} onclick={() => change({})}><Icon name="close" small /></button>
		{#each colors as color (color)}<button type="button" style:background="var(--color-{color}-soft)" aria-pressed={look.ground === color} aria-label={t(`theme.${color}` as TextKey)} onclick={() => change({ ground: color })}></button>{/each}
	</div>
	{#if pictures.length}
		<div class="pictures">{#each pictures as sha (sha)}<button type="button" aria-label={t("room.picture")} aria-pressed={look.image === sha} onclick={() => change({ image: sha })}><Picture sha256={sha} /></button>{/each}</div>
	{/if}
	<div {@attach drop("image/*", upload, { over: "dialog", one: true })}><Button onclick={() => upload()}><Icon name="image" small />{t("card.upload")}</Button></div>
</Dialog>

<style>
	.colors,
	.pictures {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(2.75rem, 1fr));
		gap: var(--space-8);
	}
	.pictures {
		grid-template-columns: repeat(auto-fill, minmax(5rem, 1fr));
	}
	button {
		display: grid;
		place-items: center;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-control);
	}
	.colors button {
		aspect-ratio: 1;
	}
	.none {
		background: var(--color-sunken);
	}
	.pictures button {
		aspect-ratio: 3 / 4;
	}
	.pictures :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	[aria-pressed="true"] {
		outline: var(--stroke-thick) solid var(--color-text);
		outline-offset: var(--stroke-thick);
	}
</style>
