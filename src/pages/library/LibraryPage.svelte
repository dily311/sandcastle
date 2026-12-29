<script lang="ts" module>
	/** What a person collects. Files that decide how the app works are in the settings. */
	const kinds = ["image", "document", "user_script", "music"] as const;
	/** Stays while the app is open, so coming back finds the same tab. */
	let picked = $state<(typeof kinds)[number]>("image");
	/** The music of this device is what the library shows next. */
	export function openMusicTab() {
		picked = "music";
	}
</script>

<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Page from "$/ui/Page.svelte";
	import Tabs from "$/ui/Tabs.svelte";
	import Images from "./Images.svelte";
	import ItemList from "./ItemList.svelte";
	import MusicLibrary from "./MusicLibrary.svelte";

	let { page, id }: { page: "library" | "world"; id: string | undefined } = $props();
	const { library, router, layout } = useApp();
	const item = $derived(library.get(id));
	const icons = { image: "asset", document: "overview", user_script: "code", music: "music" } as const;
	// Leaving an item goes back to others like it.
	$effect(() => {
		const kind = kinds.find(k => k !== "music" && k === item?.kind);
		if (kind) picked = kind;
	});
	const kind = $derived(page === "world" ? "lorebook" : picked);
	const split = $derived(kind === "document" && !layout.narrow);
	const open = (id: string) => (split && item ? router.replace({ page, id }) : router.go({ page, id }));
</script>

<Page>
	{#if page === "library" && (!item || split)}
		<Tabs label={t("library.kinds")} value={picked} tabs={kinds.map(value => ({ value, icon: icons[value], label: t(`library.${value}`) }))} onchange={kind => ((picked = kind), id && router.up({ page }))} />
	{/if}
	{#if kind === "music"}{#if !item}<MusicLibrary />{/if}
	{:else if kind === "image" && !item}<Images />
	{:else}{#key kind}<ItemList kind={kind === "image" ? "document" : kind} {id} {split} onopen={made => open(made.id)} onleave={() => router.up({ page })} />{/key}{/if}
</Page>
