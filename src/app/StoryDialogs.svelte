<script lang="ts">
	import DeleteStoryDialog from "./DeleteStoryDialog.svelte";
	import FolderDialog from "./FolderDialog.svelte";
	import RenameStoryDialog from "./RenameStoryDialog.svelte";
	import type { Asking } from "./storyActions";

	/** The windows that the menus of a list of stories open. */
	let { asking = $bindable() }: { asking: Asking | null } = $props();
	const onclose = () => (asking = null);
</script>

{#if asking?.what === "rename"}<RenameStoryDialog story={asking.story} {onclose} />{/if}
{#if asking?.what === "folder"}<FolderDialog story={asking.story} {onclose} />{/if}
{#if asking?.what === "delete"}<DeleteStoryDialog story={asking.story} {onclose} />{/if}
