<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Button, Dialog, Field, Input } from "$shared/ui";

	interface Props {
		open: boolean;
		seq: number | null;
		initialTitle?: string;
		saving?: boolean;
		onclose: () => void;
		onsubmit: (title: string) => void | Promise<void>;
	}

	let {
		open,
		seq,
		initialTitle = "",
		saving = false,
		onclose,
		onsubmit,
	}: Props = $props();

	let title = $state("");

	$effect(() => {
		if (open) {
			title = initialTitle;
		}
	});

	async function submit() {
		const trimmed = title.trim();
		if (!trimmed || saving) return;
		await onsubmit(trimmed);
	}
</script>

<Dialog
	{open}
	title={$_("memory.toc.splitDialogTitle")}
	description={seq !== null ? $_("memory.toc.splitDialogDesc", { values: { seq } }) : undefined}
	size="sm"
	{onclose}
>
	<form
		id="split-chapter-form"
		class="form"
		onsubmit={(e) => {
			e.preventDefault();
			void submit();
		}}
	>
		<Field label={$_("memory.toc.splitTitleLabel")} for="split-chapter-title">
			<Input
				id="split-chapter-title"
				bind:value={title}
				placeholder={$_("memory.toc.splitTitlePlaceholder")}
				disabled={saving}
			/>
		</Field>
	</form>
	{#snippet footer()}
		<Button variant="ghost" onclick={onclose} disabled={saving}>{$_("common.cancel")}</Button>
		<Button
			variant="primary"
			type="submit"
			form="split-chapter-form"
			loading={saving}
			disabled={!title.trim() || saving}
		>
			{$_("memory.toc.splitConfirm")}
		</Button>
	{/snippet}
</Dialog>

<style>
	.form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
</style>
