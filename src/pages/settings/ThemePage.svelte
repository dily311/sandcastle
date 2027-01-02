<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { setOwnThemes, shownMode } from "$/app/appearance.svelte";
	import { cleanAppearance, colorGroups, faceShapes, hardToRead, messageStyles, noticePlaces, themeOf, type ThemeAppearance } from "$/app/themes";
	import { GALLERY } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Slider from "$/ui/Slider.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import ThemePreview from "./ThemePreview.svelte";
	import ThemeSnippets from "./ThemeSnippets.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	let managingSnippets = $state(false);

	let { item }: { item: Item } = $props();
	const app = useApp();
	const { library } = app;
	let name = $state(untrack(() => item.name));
	let theme = $state(untrack(() => themeOf(item)));
	let mode = $state<"light" | "dark">(untrack(shownMode));
	const written = $derived(JSON.stringify({ ...theme, appearance: cleanAppearance(theme.appearance) }));
	const inherit = "inherit" as const;
	const faces = ["characterFace", "personaFace"] as const;
	const inherited = () => ({ value: inherit, label: t("theme.inherit") });
	function changeMessage<K extends keyof NonNullable<ThemeAppearance["message"]>>(key: K, value: NonNullable<ThemeAppearance["message"]>[K] | "inherit") {
		theme.appearance = cleanAppearance({ ...theme.appearance, message: { ...theme.appearance?.message, [key]: value } });
	}
	function changeAppearance(patch: Partial<ThemeAppearance>) {
		theme.appearance = cleanAppearance({ ...theme.appearance, ...patch });
	}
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
		{#if !app.layout.narrow}<Button onclick={() => app.router.up({ page: "settings", tab: "theme", item: GALLERY })}><Icon name="back" small />{t("theme.back")}</Button>{:else}<span></span>{/if}
		<Button look="primary" disabled={worn} onclick={() => app.change({ theme: item.id })}>{t(worn ? "theme.worn" : "theme.wear")}</Button>
	</header>
	<h2>{t("theme.edit")}</h2>
	<TextField label={t("providers.name")} bind:value={name} />
	<section class="preview" aria-label={t("theme.preview")}>
		<div class="head"><h3>{t("theme.preview")}</h3><RadioGroup label={t("theme.previewMode")} value={mode} options={(["light", "dark"] as const).map(value => ({ value, label: t(`settings.mode.${value}`), icon: value }))} onchange={value => (mode = value)} /></div>
		<ThemePreview theme={item.id} {mode} bubbles={theme.appearance?.message?.style === "bubble" || ((!theme.appearance?.message?.style || theme.appearance.message.style === "theme") && theme.bubbles)} />
	</section>
	{#each problems as [text, ground] (text + ground)}<p role="alert">{t("theme.hardToRead", { text: label(text), ground: label(ground) })}</p>{/each}
	<Group><Row label={t("theme.bubbles")} help={t("theme.bubblesHelp")}><Switch label={t("theme.bubbles")} checked={theme.bubbles} onchange={on => (theme.bubbles = on)} /></Row></Group>
	<Group title={t("messages.title")}>
	<Row label={t("messages.style")}><Select label={t("messages.style")} value={theme.appearance?.message?.style ?? inherit} options={[inherited(), ...messageStyles.map(value => ({ value, label: t(`messages.style.${value}`) }))]} onchange={value => changeMessage("style", value)} /></Row>
	{#each faces as face}
		<Row label={t(`messages.${face}`)}><Select label={t(`messages.${face}`)} value={theme.appearance?.message?.[face] ?? inherit} options={[inherited(), ...faceShapes.map(value => ({ value, label: t(`messages.face.${value}`) }))]} onchange={value => changeMessage(face, value)} /></Row>
	{/each}
	<Row label={t("notices.place")}><Select label={t("notices.place")} value={theme.appearance?.noticePlace ?? inherit} options={[inherited(), ...noticePlaces.map(value => ({ value, label: t(`notices.place.${value}`) }))]} onchange={value => changeAppearance({ noticePlace: value === inherit ? undefined : value })} /></Row>
	<Slider label={t("look.size")} bind:value={() => theme.appearance?.textSize ?? null, value => changeAppearance({ textSize: value ?? undefined })} min={80} max={150} step={5} rest={100} unset={t("theme.inherit")} />
</Group>
{#if theme.snippets?.length}
	<Group><Row label={t("theme.snippets")} help={t("theme.snippetCount", { count: String(theme.snippets.length) })}><Button onclick={() => (managingSnippets = true)}>{t("side.manage")}</Button></Row></Group>
	{#if managingSnippets}<Dialog title={t("theme.snippets")} wide onclose={() => (managingSnippets = false)}><ThemeSnippets legacy items={theme.snippets} enabled={theme.snippetsEnabled === true} onapply={(snippets, snippetsEnabled) => { theme.snippets = snippets; theme.snippetsEnabled = snippetsEnabled; }} /></Dialog>{/if}
{/if}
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
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	header,
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
	}
	h2 {
		font: var(--text-section);
	}
	h3 {
		font: var(--text-body-strong);
	}
	/* Colors are picked further down, so the picture of them stays in sight. */
	.preview {
		position: sticky;
		z-index: var(--layer-content);
		top: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-8) 0;
		background: var(--color-main);
	}
	p {
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
	.colors {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr));
		gap: var(--space-8);
		padding: var(--space-8) 0;
		font: var(--text-body);
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		cursor: pointer;
	}
	input {
		width: 2.25rem;
		height: var(--height-property);
		padding: 0;
		border: 0;
		border-radius: var(--radius-small);
		background: none;
		cursor: pointer;
	}
</style>
