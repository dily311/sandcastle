<script lang="ts">
	import "$/lib/utils/i18n";
	import { _ } from "svelte-i18n";
	import { Upload } from "@lucide/svelte";
	import type { Imported } from "$/ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { CARD_FILES, pickFiles } from "$shared/ipc/dialog";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Button } from "$shared/ui";

	interface Props {
		size?: "sm" | "md" | "lg";
		variant?: "primary" | "secondary" | "soft" | "ghost" | "danger";
		onimported?: (item: Imported) => void;
	}

	let { size = "sm", variant = "secondary", onimported }: Props = $props();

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

	export async function importPaths(paths: string[]) {
		if (!paths.length) return;
		importing = true;
		try {
			for (const path of paths) {
				try {
					const imported = await call(commands.importFilePath(path));
					toasts.success(
						$_("library.importSuccess", {
							values: { kind: kindLabel(imported.kind), name: imported.name },
						}),
					);
					onimported?.(imported);
				} catch {
					// error toast handled by IPC client
				}
			}
		} finally {
			importing = false;
		}
	}

	async function handlePick() {
		const paths = await pickFiles([CARD_FILES], true);
		await importPaths(paths);
	}
</script>

<Button {size} {variant} loading={importing} onclick={() => void handlePick()}>
	{#snippet icon()}<Upload />{/snippet}
	{$_("library.importButton")}
</Button>
