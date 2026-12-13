<script lang="ts">
	import "$/lib/utils/i18n";
	import { _ } from "svelte-i18n";
	import { Settings2 } from "@lucide/svelte";
	import { Button } from "$shared/ui";
	import ChatView from "$/features/scene/ChatView.svelte";
	import SettingsPage from "$/features/settings/SettingsPage.svelte";

	let view = $state<"home" | "settings">("home");
</script>

<div class="app">
	<header class="topbar">
		<a
			href="#home"
			class="brand"
			onclick={(e) => {
				e.preventDefault();
				view = "home";
			}}
		>
			<h1>Sandcastle 2.0</h1>
		</a>
		<nav class="nav">
			<Button
				size="sm"
				variant={view === "settings" ? "soft" : "ghost"}
				active={view === "settings"}
				onclick={() => (view = view === "settings" ? "home" : "settings")}
			>
				{#snippet icon()}<Settings2 />{/snippet}
				{view === "settings" ? $_("nav.home") : $_("nav.settings")}
			</Button>
		</nav>
	</header>

	<main class="content">
		{#if view === "settings"}
			<SettingsPage />
		{:else}
			<ChatView onOpenSettings={() => (view = "settings")} />
		{/if}
	</main>
</div>

<style>
	.app {
		display: grid;
		grid-template-rows: var(--titlebar-height) minmax(0, 1fr);
		height: 100dvh;
		background: var(--bg);
		color: var(--text);
	}
	.topbar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 0 var(--space-4);
		border-bottom: 1px solid var(--border);
		background: var(--bg);
	}
	.brand {
		color: var(--text);
		text-decoration: none;
	}
	.brand:hover {
		text-decoration: none;
	}
	.brand h1 {
		font-size: var(--text-md);
		font-weight: 700;
	}
	.nav {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.content {
		min-height: 0;
		overflow: hidden;
	}
</style>
