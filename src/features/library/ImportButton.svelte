<script lang="ts">
	import "$/lib/utils/i18n";
	import { _ } from "svelte-i18n";
	import { Upload } from "@lucide/svelte";
	import type { Imported } from "$/ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Button } from "$shared/ui";

	interface Props {
		size?: "sm" | "md" | "lg";
		variant?: "primary" | "secondary" | "soft" | "ghost" | "danger";
		onimported?: (item: Imported) => void;
	}

	let { size = "sm", variant = "secondary", onimported }: Props = $props();

	let fileInput: HTMLInputElement | undefined = $state();
	let importing = $state(false);

	function kindLabel(kind: string): string {
		switch (kind) {
			case "character":
				return $_("library.kinds.character");
			case "preset":
				return $_("library.kinds.preset");
			case "lorebook":
				return $_("library.kinds.lorebook");
			case "regex":
				return $_("library.kinds.regex");
			case "quick_reply":
				return $_("library.kinds.quick_reply");
			default:
				return kind;
		}
	}

	async function handlePick(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = "";
		if (!file) return;

		importing = true;
		try {
			const bytes = Array.from(new Uint8Array(await file.arrayBuffer()));
			const imported = await call(commands.importFile(file.name, bytes));
			toasts.success(
				$_("library.importSuccess", {
					values: { kind: kindLabel(imported.kind), name: imported.name },
				}),
			);
			onimported?.(imported);
		} catch {
			// error toast handled by IPC client
		} finally {
			importing = false;
		}
	}
</script>

<Button {size} {variant} loading={importing} onclick={() => fileInput?.click()}>
	{#snippet icon()}<Upload />{/snippet}
	{$_("library.importButton")}
</Button>
<input
	bind:this={fileInput}
	type="file"
	accept=".png,.json,image/png,application/json"
	hidden
	onchange={handlePick}
/>
