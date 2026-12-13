<script lang="ts">
	import "$/lib/utils/i18n";
	import AppShell from "$/app/AppShell.svelte";
	import type { SceneStore } from "$/features/scene/sceneStore.svelte";
	import type { SettingsRepository } from "$/features/settings/settingsStore";

	let { scene, settings }: { scene?: SceneStore; settings?: SettingsRepository } = $props();
</script>

<AppShell {scene} {settings} />
