<script lang="ts">
	import "$/lib/utils/i18n";
	import AppShell from "$/app/AppShell.svelte";
	import type { MemoryStore } from "$/features/memory/memoryStore.svelte";
	import type { SceneStore } from "$/features/scene/sceneStore.svelte";
	import type { SettingsRepository } from "$/features/settings/settingsStore";

	let {
		scene,
		settings,
		memory,
	}: { scene?: SceneStore; settings?: SettingsRepository; memory?: MemoryStore } = $props();
</script>

<AppShell {scene} {settings} {memory} />
