<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { byName } from "./listing.svelte";
	import { folderOf } from "./people";
	import { useApp } from "./state.svelte";

	/** A folder exists for as long as a story is in it. */
	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const now = $derived(folderOf(story));
	const folders = $derived([...new Set(app.stories.map(folderOf).filter(Boolean))].sort(byName));
	let name = $state(untrack(() => (folders.length ? "" : t("stories.newFolder"))));
	function put(folder: string) {
		void app.patchStoryMeta(story.id, { folder: folder.trim() || undefined });
		onclose();
	}
</script>

<Dialog title={t("stories.folder")} {onclose}>
	{#if folders.length}
		<div class="folders" role="group" aria-label={t("stories.group.folder")}>
			{#each folders as folder (folder)}<Button aria-pressed={folder === now} onclick={() => put(folder)}>{#if folder === now}<Icon name="check" small />{/if}{folder}</Button>{/each}
		</div>
	{/if}
	<form onsubmit={e => (e.preventDefault(), name.trim() && put(name))}>
		<TextField label={t("stories.newFolder")} bind:value={name} />
		<div>{#if now}<Button onclick={() => put("")}>{t("stories.takeOut")}</Button>{/if}<Button look="primary" type="submit" disabled={!name.trim()}>{t("stories.putIn")}</Button></div>
	</form>
</Dialog>

<style>
	.folders {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	form div {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
