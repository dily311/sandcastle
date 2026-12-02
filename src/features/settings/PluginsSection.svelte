<script lang="ts">
	// 코어 플러그인: 부가 기능을 껐다 켬 (Obsidian의 코어 플러그인처럼). 목록과 기본값은 백엔드 sys/plugins.rs.
	// 기능별 세부 설정은 각자의 설정 탭 (켜져 있을 때만 보임)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Settings2 } from "@lucide/svelte";
	import { Badge, IconButton, Switch } from "$shared/ui";
	import { layout } from "$app/layout.svelte";
	import { nav, type SettingsTab } from "$app/nav.svelte";
	import { plugins, type PluginId } from "$shared/stores/plugins.svelte";
	import { localizeCorePlugin } from "$lib/utils/backendI18n";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	onMount(() => {
		if (!plugins.loaded) void plugins.load();
	});

	const GROUPS = $derived<{ title: string; ids: PluginId[] }[]>([
		{ title: $_("corePlugins.groups.screen"), ids: ["phone", "schedule", "game", "widget"] },
		{ title: $_("corePlugins.groups.chat"), ids: ["chat.images", "html", "regex", "lint", "status"] },
		{ title: $_("corePlugins.groups.ai"), ids: ["translate", "tts", "imagegen", "memory", "summary", "memory_graph", "ghostwrite", "slash"] },
		{ title: $_("corePlugins.groups.data"), ids: ["sync"] },
	]);
	/** 세부 설정 탭이 있는 플러그인 */
	const TAB: Partial<Record<PluginId, { tab: SettingsTab; edit?: string }>> = {
		phone: { tab: "phone" },
		game: { tab: "game" },
		"chat.images": { tab: "cg" },
		widget: { tab: "widget" },
		regex: { tab: "regex" },
		translate: { tab: "translate" },
		tts: { tab: "tts" },
		imagegen: { tab: "imagegen" },
		sync: { tab: "sync" },
		community: { tab: "community" },
		lint: { tab: "lint" },
		memory: { tab: "memory", edit: "search" },
		summary: { tab: "memory", edit: "summary" },
		memory_graph: { tab: "memory", edit: "graph" },
		ghostwrite: { tab: "ghostwrite" },
		slash: { tab: "quickreply" },
		schedule: { tab: "schedule" },
	};
	const byId = (id: string) => plugins.list.find((p) => p.id === id);
	/** 별도 화면에서 켜고 끄는 코어 플러그인 (community=설정 앱 그룹) */
	const SEPARATE_UI_IDS = new Set<string>(["community"]);
	const ungrouped = $derived.by(() => {
		const placed = new Set<string>(GROUPS.flatMap((g) => g.ids));
		return plugins.list.filter((p) => !placed.has(p.id) && !SEPARATE_UI_IDS.has(p.id));
	});
</script>

<Section title={$_("corePlugins.title")}>
	{#each GROUPS as g (g.title)}
		<Group title={g.title}>
			{#each g.ids as id (id)}
				{@const p = byId(id)}
				{@const tab = TAB[id]}
				{#if p}
					{@const loc = localizeCorePlugin(p)}
					<Row label={loc.name} desc={loc.description} nowrap>
						{#if p.desktopOnly && layout.mobile}<Badge>{$_("corePlugins.desktopOnly")}</Badge>{/if}
						{#if tab && p.enabled}<IconButton label="{loc.name} {$_('nav.settings')}" size="sm" onclick={() => nav.go({ page: "settings", tab: tab.tab, edit: tab.edit })}><Settings2 /></IconButton>{/if}
						<Switch checked={p.enabled} label={loc.name} hideLabel disabled={p.desktopOnly && layout.mobile} onchange={(v) => plugins.set(id, v)} />
					</Row>
				{/if}
			{/each}
		</Group>
	{/each}
	{#if ungrouped.length > 0}
		<Group title={$_("corePlugins.groups.ext")}>
			{#each ungrouped as p (p.id)}
				{@const id = p.id as PluginId}
				{@const tab = TAB[id]}
				{@const loc = localizeCorePlugin(p)}
				<Row label={loc.name} desc={loc.description} nowrap>
					{#if p.desktopOnly && layout.mobile}<Badge>{$_("corePlugins.desktopOnly")}</Badge>{/if}
					{#if tab && p.enabled}<IconButton label="{loc.name} {$_('nav.settings')}" size="sm" onclick={() => nav.go({ page: "settings", tab: tab.tab, edit: tab.edit })}><Settings2 /></IconButton>{/if}
					<Switch checked={p.enabled} label={loc.name} hideLabel disabled={p.desktopOnly && layout.mobile} onchange={(v) => plugins.set(id, v)} />
				</Row>
			{/each}
		</Group>
	{/if}
</Section>
