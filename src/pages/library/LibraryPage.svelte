<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Page from "$/ui/Page.svelte";
	import Tabs from "$/ui/Tabs.svelte";
	import Images from "./Images.svelte";
	import ItemList from "./ItemList.svelte";
	import MusicLibrary from "./MusicLibrary.svelte";
	import { kinds, libraryTab } from "./musicTab.svelte";

	let { page, id }: { page: "library" | "world"; id: string | undefined } = $props();
	const { library, router, layout } = useApp();
	const item = $derived(library.get(id));
	const icons = { image: "asset", document: "overview", user_script: "code", music: "music" } as const;
	// Leaving an item goes back to others like it.
	$effect(() => {
		const kind = kinds.find(k => k !== "music" && k === item?.kind);
		if (kind) libraryTab.picked = kind;
	});
	const kind = $derived(page === "world" ? "lorebook" : libraryTab.picked);
	const split = $derived(kind === "document" && !layout.narrow);
	const open = (id: string) => (split && item ? router.replace({ page, id }) : router.go({ page, id }));
</script>

<Page>
	{#if page === "library" && (!item || split)}
		<Tabs label={t("library.kinds")} value={libraryTab.picked} tabs={kinds.map(value => ({ value, icon: icons[value], label: t(`library.${value}`) }))} onchange={kind => ((libraryTab.picked = kind), id && router.up({ page }))} />
	{/if}
	{#if kind === "music"}{#if !item}<MusicLibrary />{/if}
	{:else if kind === "image" && !item}<Images />
	{:else}{#key kind}<ItemList kind={kind === "image" ? "document" : kind} {id} {split} onopen={made => open(made.id)} onleave={() => router.up({ page })} />{/key}{/if}
</Page>
