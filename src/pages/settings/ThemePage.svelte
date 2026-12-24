<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { setOwnThemes, shownMode } from "$/app/appearance.svelte";
	import { colorGroups, hardToRead, themeOf } from "$/app/themes";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import ThemePreview from "./ThemePreview.svelte";

	let { item }: { item: Item } = $props();
	const app = useApp();
	const { library } = app;
	let name = $state(untrack(() => item.name));
	let theme = $state(untrack(() => themeOf(item)));
	let mode = $state<"light" | "dark">(untrack(shownMode));
	const written = $derived(JSON.stringify(theme));
	const problems = $derived(hardToRead(theme[mode]));
	const worn = $derived(app.settings?.theme === item.id);
	const label = (color: string) => (color.endsWith("-soft") && color !== "accent-soft" ? t("theme.soft", { color: t(`theme.${color.slice(0, -5)}` as TextKey) }) : t(`theme.${color}` as TextKey));

	$effect(() => {
		const dataJson = written;
		untrack(() => setOwnThemes(library.all("theme").map(i => (i.id === item.id ? { ...i, dataJson } : i))));
	});
	async function save() {
		const now = { name: name.trim() || item.name, dataJson: written };
		const saved = library.get(item.id);
		if (!saved || (now.name === saved.name && now.dataJson === saved.dataJson)) return;
		await library.save(saved, now);
		setOwnThemes(library.all("theme"));
	}
	autosave(() => [name, written], save);
</script>

<div class="page">
	<header>
		<!-- A phone has the arrow above. -->
		{#if !app.layout.narrow}<Button onclick={() => app.router.up({ page: "settings", tab: "theme" })}><Icon name="back" small />{t("theme.back")}</Button>{:else}<span></span>{/if}
		<Button look="primary" disabled={worn} onclick={() => app.change({ theme: item.id })}>{t(worn ? "theme.worn" : "theme.wear")}</Button>
	</header>
	<h2>{t("theme.edit")}</h2>
	<TextField label={t("providers.name")} bind:value={name} />
	<section class="preview" aria-label={t("theme.preview")}>
		<div class="head"><h3>{t("theme.preview")}</h3><RadioGroup label={t("theme.previewMode")} value={mode} options={(["light", "dark"] as const).map(value => ({ value, label: t(`settings.mode.${value}`), icon: value }))} onchange={value => (mode = value)} /></div>
		<ThemePreview theme={item.id} {mode} bubbles={theme.bubbles} />
	</section>
	{#each problems as [text, ground] (text + ground)}<p role="alert">{t("theme.hardToRead", { text: label(text), ground: label(ground) })}</p>{/each}
	<Group><Row label={t("theme.bubbles")} help={t("theme.bubblesHelp")}><Switch label={t("theme.bubbles")} checked={theme.bubbles} onchange={on => (theme.bubbles = on)} /></Row></Group>
	{#each Object.entries(colorGroups) as [group, colors] (group)}
		<Group title={t(`theme.group.${group}` as TextKey)}>
			<div class="colors" role="group" aria-label={t(`theme.group.${group}` as TextKey)}>
				{#each colors as color (color)}
					<label><input type="color" value={theme[mode][color] ?? (color === "bg-chat" ? theme[mode]["bg-main"] : undefined) ?? "#888888"} oninput={e => (theme[mode][color] = e.currentTarget.value)} />{label(color)}</label>
				{/each}
			</div>
		</Group>
	{/each}
</div>

<style>
	.page {
		--field: var(--bg-sunken);
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	header,
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
	}
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-medium);
	}
	h3 {
		font-size: var(--fs-body);
		font-weight: var(--fw-bold);
	}
	/* Colors are picked further down, so the picture of them stays in sight. */
	.preview {
		position: sticky;
		z-index: 1;
		top: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) 0;
		background: var(--bg-main);
	}
	p {
		color: var(--danger);
		font-size: var(--fs-caption);
	}
	.colors {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr));
		gap: var(--space-2);
		padding: var(--space-2) 0;
		font-size: var(--fs-secondary);
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		cursor: pointer;
	}
	input {
		width: 2.25rem;
		height: 2.25rem;
		padding: 0;
		border: 0;
		border-radius: 0.375rem;
		background: none;
		cursor: pointer;
	}
</style>
