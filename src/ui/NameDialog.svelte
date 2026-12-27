<script lang="ts">
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";
	import TextField from "./TextField.svelte";

	/** Asks for one name. */
	let { title, label, value, onsave, onclose }: { title: string; label: string; value: string; onsave: (name: string) => void; onclose: () => void } = $props();
	let name = $state(untrack(() => value));
</script>

<Dialog {title} {onclose}>
	<form onsubmit={e => (e.preventDefault(), name.trim() && onsave(name.trim()))}>
		<TextField {label} bind:value={name} />
		<Button look="primary" type="submit" disabled={!name.trim()}>{t("common.save")}</Button>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
</style>
