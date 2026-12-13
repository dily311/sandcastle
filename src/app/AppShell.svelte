<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { invokeListCharacterCast } from "$/features/cast/cast.svelte";
	import CharacterPage from "$/features/character/CharacterPage.svelte";
	import { library } from "$/features/character/library.svelte";
	import ImagesPage from "$/features/images/ImagesPage.svelte";
	import LorebookPage from "$/features/lorebook/LorebookPage.svelte";
	import { memoryStore, type MemoryStore } from "$/features/memory/memoryStore.svelte";
	import PersonaPage from "$/features/persona/PersonaPage.svelte";
	import ChatView from "$/features/scene/ChatView.svelte";
	import NewStoryDialog from "$/features/scene/NewStoryDialog.svelte";
	import { sceneStore, type SceneStore } from "$/features/scene/sceneStore.svelte";
	import type { ActorRef, CreateStoryInput } from "$/features/scene/types";
	import SettingsPage from "$/features/settings/SettingsPage.svelte";
	import { settingsStore, type SettingsRepository } from "$/features/settings/settingsStore";
	import { fade, fly } from "$shared/motion";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { ConfirmHost, ImageViewerHost, Toasts } from "$shared/ui";
	import { titlebarHidden } from "./chrome";
	import DropLayer from "./DropLayer.svelte";
	import { edgeOf, swipeOf } from "./gesture";
	import { layout } from "./layout.svelte";
	import { nav } from "./nav.svelte";
	import { panel } from "./panel.svelte";
	import Sidebar from "./Sidebar.svelte";
	import { theme } from "./theme.svelte";
	import Titlebar from "./Titlebar.svelte";

	interface Props {
		scene?: SceneStore;
		settings?: SettingsRepository;
		memory?: MemoryStore;
	}

	let { scene = sceneStore, settings = settingsStore, memory = memoryStore }: Props = $props();
	const r = $derived(nav.current);
	const hideTitlebar = $derived(titlebarHidden());
	const settingsState = $derived(settings.state);
	const memoryEnabled = $derived($settingsState.plugins.some((p) => p.id === "memory" && p.enabled));

	let newStoryOpen = $state(false);
	let newStoryLoading = $state(false);
	let newStoryChar = $state<{ id: string; name: string } | null>(null);
	let newStoryCastIds = $state<string[]>([]);
	let newStoryPersonas = $state<ActorRef[]>([]);
	let newStoryDefaultPersonaId = $state<string | null>(null);
	let newStoryDefaultPresetId = $state<string | null>(null);
	let newStoryDefaultProfileId = $state<string | null>(null);
	let newStoryDefaultTitle = $state("");

	onMount(() => {
		void theme.init().catch(() => {});
		void appSetting.load().catch(() => {});
		void scene.load().catch(() => {});
		void settings.load().catch(() => {});
	});

	$effect(() => {
		void nav.current;
		layout.closeDrawer();
		layout.chromeHidden = false;
		panel.closeSheet();
	});

	$effect(() => {
		const r = nav.current;
		if (r.page === "scene" && r.storyId && r.storyId !== scene.activeStoryId) {
			void scene.selectStory(r.storyId);
		}
	});

	function goToCharacterList() {
		void nav.go({ page: "character" });
	}

	async function startStoryForCharacter(charId: string) {
		if (!library.loaded) {
			await library.load().catch(() => {});
		}
		const character = library.character(charId);
		const charName = character?.name || charId;

		const [castMembers, options] = await Promise.all([
			invokeListCharacterCast(charId).catch(() => []),
			library.personas.length ? Promise.resolve(null) : scene.loadStoryOptions().catch(() => null),
		]);

		const enabledCastIds = castMembers
			.filter((m) => m.enabled && m.id && m.id !== charId)
			.map((m) => m.id);

		const personas: ActorRef[] = library.personas.length
			? library.personas.map((p) => ({ id: p.id, name: p.name }))
			: (options?.personas ?? []);

		const defaultPersonaId =
			(character?.defaultPersonaId && personas.some((p) => p.id === character.defaultPersonaId)
				? character.defaultPersonaId
				: null) ??
			(library.defaultPersonaId && personas.some((p) => p.id === library.defaultPersonaId)
				? library.defaultPersonaId
				: null) ??
			personas[0]?.id ??
			null;

		const defaultPresetId =
			character?.defaultPromptPresetId || appSetting.value?.selectedPreset || null;
		const defaultProfileId =
			appSetting.value?.selectedApiProfile ||
			options?.profiles.find((p) => p.isDefault)?.id ||
			options?.profiles[0]?.id ||
			null;

		const existingCount = scene.stories.filter((s) => s.people.includes(charId)).length;
		const defaultTitle = $_("charMisc.newConvTitle", {
			values: { name: charName, n: existingCount + 1 },
		});

		if (personas.length === 1 && defaultPersonaId) {
			const created = await scene.createStory({
				title: defaultTitle,
				persona: defaultPersonaId,
				people: [charId, ...enabledCastIds],
				preset: defaultPresetId,
				profile: defaultProfileId,
			});
			void library.load().catch(() => {});
			void nav.go({ page: "scene", storyId: created.id });
			return;
		}

		newStoryChar = { id: charId, name: charName };
		newStoryCastIds = enabledCastIds;
		newStoryPersonas = personas;
		newStoryDefaultPersonaId = defaultPersonaId;
		newStoryDefaultPresetId = defaultPresetId;
		newStoryDefaultProfileId = defaultProfileId;
		newStoryDefaultTitle = defaultTitle;
		newStoryLoading = false;
		newStoryOpen = true;
	}

	async function handleCreateStory(input: CreateStoryInput) {
		const created = await scene.createStory(input);
		newStoryOpen = false;
		void library.load().catch(() => {});
		void nav.go({ page: "scene", storyId: created.id });
	}

	function handleOpenStory(id: string) {
		void scene.selectStory(id);
	}

	async function handleDeleteStory(id: string) {
		await scene.deleteStory(id);
		if (nav.current.page === "scene" && nav.current.storyId === id) {
			void nav.replace({ page: "scene", storyId: scene.activeStoryId ?? undefined });
		}
	}

	let swipe: { x: number; y: number; edge: "left" | "right" | "close-drawer" | "close-panel" } | null = null;
	function isSwipeBlocked(target: EventTarget | null): boolean {
		if (!(target instanceof Element)) return false;
		if (target.closest("input, textarea, select, [contenteditable], dialog[open], .ctx-portal, .fs-portal")) return true;
		for (let el: Element | null = target; el && el !== document.body; el = el.parentElement) {
			if (el.scrollWidth > el.clientWidth + 2) {
				const ox = getComputedStyle(el).overflowX;
				if (ox === "auto" || ox === "scroll") return true;
			}
		}
		return false;
	}
	function touchStart(e: TouchEvent) {
		if (e.touches.length !== 1) {
			swipe = null;
			return;
		}
		const t = e.touches[0];
		if (!layout.narrow) {
			swipe = null;
			return;
		}
		if (layout.drawer) {
			swipe = isSwipeBlocked(e.target) ? null : { x: t.clientX, y: t.clientY, edge: "close-drawer" };
			return;
		}
		if (panel.open) {
			swipe = isSwipeBlocked(e.target) ? null : { x: t.clientX, y: t.clientY, edge: "close-panel" };
			return;
		}
		const edge = edgeOf(t.clientX, window.innerWidth);
		swipe = edge ? { x: t.clientX, y: t.clientY, edge } : null;
	}
	function touchMove(e: TouchEvent) {
		if (!swipe || e.touches.length !== 1) return;
		const t = e.touches[0];
		const dir = swipeOf(swipe, { x: t.clientX, y: t.clientY });
		if (!dir) return;
		if (swipe.edge === "left" && dir === "right") {
			layout.drawer = true;
			swipe = null;
		} else if (swipe.edge === "right" && dir === "left" && panel.tabs.length) {
			panel.toggle();
			swipe = null;
		} else if (swipe.edge === "close-drawer" && dir === "left") {
			layout.closeDrawer();
			swipe = null;
		} else if (swipe.edge === "close-panel" && dir === "right") {
			panel.toggle();
			swipe = null;
		}
	}
	function touchEnd() {
		swipe = null;
	}
</script>

<svelte:window
	ontouchstart={touchStart}
	ontouchmove={touchMove}
	ontouchend={touchEnd}
	ontouchcancel={touchEnd}
	onkeydown={(e) => {
		if (e.key === "Escape" && layout.drawer) {
			layout.closeDrawer();
			return;
		}
		if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "b") {
			e.preventDefault();
			layout.toggleSidebar();
		}
	}}
	onmouseup={(e) => {
		if (e.button === 3) void nav.back();
		if (e.button === 4) void nav.forward();
	}}
/>

<div class="app sc-app" data-page={r.page} class:desktop={!layout.mobile} class:mobile={layout.mobile}>
	{#if !hideTitlebar}<Titlebar {scene} onStartStory={(charId) => void startStoryForCharacter(charId)} />{/if}
	<div class="body" in:fade={{ duration: 160 }}>
		{#if layout.narrow}
			{#if layout.drawer}
				<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
				<div class="scrim" transition:fade={{ duration: 150 }} onclick={() => layout.closeDrawer()}></div>
				<div class="drawer" transition:fly={{ x: -300, duration: 200 }}>
					<Sidebar
						stories={scene.stories}
						activeStoryId={scene.activeStoryId}
						onopen={handleOpenStory}
						oncreate={(charId) => (charId ? void startStoryForCharacter(charId) : goToCharacterList())}
						onrename={(id, title) => void scene.renameStory(id, title)}
						onpin={(id, pinned) => void scene.pinStory(id, pinned)}
						ondelete={(id) => void handleDeleteStory(id)}
					/>
				</div>
			{/if}
		{:else if layout.sidebar}
			<Sidebar
				stories={scene.stories}
				activeStoryId={scene.activeStoryId}
				onopen={handleOpenStory}
				oncreate={(charId) => (charId ? void startStoryForCharacter(charId) : goToCharacterList())}
				onrename={(id, title) => void scene.renameStory(id, title)}
				onpin={(id, pinned) => void scene.pinStory(id, pinned)}
				ondelete={(id) => void handleDeleteStory(id)}
			/>
		{/if}
		<main class="content sc-main">
			{#if r.page === "settings"}
				<SettingsPage store={settings} tab={r.tab} edit={r.edit} managedNav />
			{:else if r.page === "persona"}
				<PersonaPage personaId={r.personaId} />
			{:else if r.page === "character"}
				<CharacterPage
					charId={r.charId}
					edit={r.edit}
					onStartStory={(charId) => void startStoryForCharacter(charId)}
				/>
			{:else if r.page === "lorebook"}
				<LorebookPage bookId={r.bookId} />
			{:else if r.page === "images"}
				<ImagesPage />
			{:else}
				<ChatView
					store={scene}
					{memory}
					{memoryEnabled}
					embedded
					onOpenSettings={() => void nav.go({ page: "settings" })}
					onGoCharacters={goToCharacterList}
				/>
			{/if}
		</main>
	</div>
</div>

<NewStoryDialog
	open={newStoryOpen}
	loading={newStoryLoading}
	character={newStoryChar}
	castIds={newStoryCastIds}
	personas={newStoryPersonas}
	defaultPersonaId={newStoryDefaultPersonaId}
	defaultPresetId={newStoryDefaultPresetId}
	defaultProfileId={newStoryDefaultProfileId}
	defaultTitle={newStoryDefaultTitle}
	onclose={() => (newStoryOpen = false)}
	onsubmit={handleCreateStory}
	onOpenSettings={() => {
		newStoryOpen = false;
		void nav.go({ page: "settings" });
	}}
/>

<DropLayer />
<Toasts narrow={layout.narrow} />
<ConfirmHost />
<ImageViewerHost />

<style>
	.app {
		display: flex;
		flex-direction: column;
		height: 100vh;
		height: 100dvh;
		overflow: hidden;
	}
	.app.mobile {
		padding: var(--safe-top) env(safe-area-inset-right) var(--safe-bottom) env(safe-area-inset-left);
	}
	.scrim {
		position: fixed;
		inset: 0;
		z-index: var(--z-app-drawer);
		background: rgb(0 0 0 / 0.4);
	}
	.drawer {
		position: fixed;
		top: 0;
		bottom: 0;
		left: 0;
		z-index: calc(var(--z-app-drawer) + 1);
		display: flex;
		width: min(84vw, 300px);
		padding-top: var(--safe-top);
		padding-bottom: var(--safe-bottom);
		background: var(--bg);
		box-shadow: var(--shadow-lg);
	}
	.drawer > :global(.sidebar) {
		width: 100%;
		border-right: none;
	}
	.body {
		flex: 1;
		min-height: 0;
		display: flex;
	}
	.content {
		flex: 1;
		min-width: 0;
		min-height: 0;
	}
</style>
