<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ExternalLink } from "@lucide/svelte";
	import type { CssThemeMeta_Serialize as ThemeMeta } from "$ipc/bindings";
	import { nav } from "$app/nav.svelte";
	import { theme } from "$app/theme.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { pickFiles } from "$shared/ipc/dialog";
	import { Button, Segmented, Slider } from "$shared/ui";
	import BackgroundPicker from "$shared/ui/BackgroundPicker.svelte";
	import { BUILTIN_THEMES, defaultColors, withLegacy, type ColorMap } from "$shared/ui/themes";
	import ScrimColorPicker from "$features/settings/ScrimColorPicker.svelte";
	import ThemeCard from "$features/settings/ThemeCard.svelte";

	let customThemes = $state<ThemeMeta[]>([]);
	onMount(async () => {
		const list = await call(commands.getThemeList(), { source: "theme", silent: true }).catch(() => []);
		for (const t of list) {
			const empty = !Object.keys(t.colors?.light ?? {}).length && !Object.keys(t.colors?.dark ?? {}).length;
			if (!empty || !t.filename) continue;
			const full = await call(commands.loadTheme(t.filename), { source: "theme", silent: true }).catch(() => null);
			if (full?.cssContent) t.colors = withLegacy({ light: {}, dark: {} }, full.cssContent);
		}
		customThemes = [...list];
	});

	const mode = $derived(theme.dark ? "dark" : "light");
	const base = $derived(defaultColors(mode, theme.setting.grayTone ?? "slate", theme.accentId));
	const swatchColors = (c: { light?: ColorMap; dark?: ColorMap } | undefined): ColorMap => {
		const over = Object.fromEntries(Object.entries(c?.[mode] ?? {}).filter(([, v]) => v?.trim()));
		return { ...base, ...over };
	};
	const selected = $derived(theme.setting.selectTheme || "default");
	const hasBg = $derived(!!theme.setting.backgroundImage);

	let bgScrimDraft = $state<string | null>(null);
	const bgScrimVal = () => bgScrimDraft ?? String(Math.round(Math.min(1, Math.max(0, theme.setting.backgroundOpacity ?? 0.35)) * 100));
	const setBgScrimDraft = (v: string) => {
		bgScrimDraft = v;
		const n = Number(v);
		if (!Number.isNaN(n)) {
			document.documentElement.style.setProperty("--chat-bg-scrim-alpha", String(Math.min(1, Math.max(0, n / 100))));
		}
	};
	async function commitBgScrim(v: string) {
		bgScrimDraft = null;
		document.documentElement.style.removeProperty("--chat-bg-scrim-alpha");
		const n = v.trim() === "" ? 35 : Math.min(100, Math.max(0, Number(v) || 0));
		await theme.update({ backgroundOpacity: n / 100 });
	}

	async function uploadBackgrounds() {
		const paths = await pickFiles([{ name: $_("settings.more.imgFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif", "avif"] }], true);
		await theme.addBackgrounds(paths, true);
	}
</script>

<div class="panel-body theme-panel">
	<section>
		<h4>{$_("settings.themeSec.mode")}</h4>
		<Segmented
			label={$_("settings.themeSec.mode")}
			value={theme.setting.mode}
			options={[
				{ value: "system", label: $_("settings.themeSec.modeSystem") },
				{ value: "light", label: $_("settings.themeSec.modeLight") },
				{ value: "dark", label: $_("settings.themeSec.modeDark") },
			]}
			onchange={(v) => theme.update({ mode: v })}
		/>
	</section>

	<section>
		<h4>
			<span>{$_("settings.themeSec.bgGroup")}</span>
		</h4>
		<BackgroundPicker
			label={$_("settings.panels.chatBg")}
			value={theme.setting.backgroundImage ?? null}
			images={theme.setting.backgrounds ?? []}
			onpick={(v) => theme.setBackground(v)}
			onupload={uploadBackgrounds}
			onremove={(p) => theme.removeBackground(p)}
		/>
		{#if hasBg}
			<div class="sub-ctrl">
				<Slider
					label={$_("settings.panels.bgScrimPct")}
					min={0}
					max={100}
					step={5}
					fallback={35}
					unsetLabel="35%"
					bind:value={bgScrimVal, setBgScrimDraft}
					oncommit={commitBgScrim}
				/>
			</div>
			<div class="sub-ctrl">
				<span class="sub-label">{$_("settings.themeSec.bgScrimColor")}</span>
				<ScrimColorPicker />
			</div>
		{/if}
	</section>

	<section>
		<h4>
			<span>{$_("settings.tabs.theme")}</span>
			<button type="button" class="open-settings" onclick={() => nav.go({ page: "settings", tab: "theme" })}>
				{$_("settings.panels.detailSettings")} <ExternalLink />
			</button>
		</h4>
		<div class="theme-grid" role="radiogroup" aria-label={$_("settings.panels.selectThemeAria")}>
			{#each BUILTIN_THEMES as t (t.id)}
				{@const key = t.id === "default" ? "default" : `builtin:${t.id}`}
				<ThemeCard
					name={$_(`uiPolish.builtins.${t.id}`, { default: t.name })}
					colors={swatchColors(t.colors)}
					selected={selected === key}
					onselect={() => theme.update({ selectTheme: key })}
				/>
			{/each}
			{#each customThemes as t (t.filename ?? t.name)}
				{@const key = t.filename ?? "default"}
				<ThemeCard
					name={t.name}
					colors={swatchColors(t.colors)}
					selected={selected === key}
					onselect={() => theme.update({ selectTheme: key })}
				/>
			{/each}
		</div>
	</section>

	<div class="foot">
		<Button size="sm" variant="secondary" onclick={() => nav.go({ page: "settings", tab: "theme" })}>
			{#snippet icon()}<ExternalLink />{/snippet}{$_("settings.panels.openAllThemeSettings")}
		</Button>
	</div>
</div>

<style>
	.sub-ctrl {
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding-top: var(--space-2);
		border-top: 1px solid var(--border);
	}
	.sub-label {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.open-settings {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-text);
		font: inherit;
		font-size: var(--text-xs);
		font-weight: 500;
		cursor: pointer;
	}
	.open-settings:hover {
		text-decoration: underline;
	}
	.open-settings :global(svg) {
		width: 11px;
		height: 11px;
	}
	.theme-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(190px, 45%), 1fr));
		gap: var(--space-3);
		padding: var(--space-4) 0;
	}
	.tname {
		font-size: var(--text-xs);
		font-weight: 500;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.foot {
		display: flex;
		justify-content: stretch;
	}
	.foot :global(button) {
		width: 100%;
		justify-content: center;
	}
</style>
