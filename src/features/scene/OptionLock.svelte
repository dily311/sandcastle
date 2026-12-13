<script lang="ts">
	import { Lock, LockOpen } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { IconButton } from "$shared/ui";

	let {
		locked,
		from,
		onclick,
		disabled = false,
	}: {
		locked: boolean;
		from: string;
		onclick: () => void;
		disabled?: boolean;
	} = $props();
</script>

<IconButton
	class="sc-option-lock"
	size="sm"
	active={locked}
	aria-pressed={locked}
	label={locked ? $_("uiPolish.lockPinned", { values: { from } }) : $_("uiPolish.lockFollowing", { values: { from } })}
	{disabled}
	{onclick}
>
	{#if locked}<Lock />{:else}<LockOpen />{/if}
</IconButton>
