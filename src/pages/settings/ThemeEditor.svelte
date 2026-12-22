<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { setOwnThemes, shownMode } from "$/app/appearance.svelte";
	import { colorGroups, hardToRead, themeOf } from "$/app/themes";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import TextField from "$/ui/TextField.svelte";

	/** The app itself is the preview: colors change as they are picked. */
	let { item, onclose }: { item: Item; onclose: () => void } = $props();
	const { library } = useApp();
	let name = $state(untrack(() => item.name));
	let theme = $state(untrack(() => themeOf(item)));
	let mode = $state<"light" | "dark">(untrack(shownMode));
	const written = $derived(JSON.stringify(theme));
	const problems = $derived(hardToRead(theme[mode]));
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

<Dialog title={t("theme.edit")} {onclose}>
	<TextField label={t("providers.name")} bind:value={name} />
	<RadioGroup label={t("settings.mode")} value={mode} options={(["light", "dark"] as const).map(value => ({ value, label: t(`settings.mode.${value}`) }))} onchange={value => (mode = value)} />
	{#if mode !== shownMode()}<p>{t("theme.otherMode")}</p>{/if}
	{#each problems as [text, ground] (text + ground)}<p role="alert" class="problem">{t("theme.hardToRead", { text: label(text), ground: label(ground) })}</p>{/each}
	{#each Object.entries(colorGroups) as [group, colors] (group)}
		<fieldset>
			<legend>{t(`theme.group.${group}` as TextKey)}</legend>
			{#each colors as color (color)}
				<label><input type="color" value={theme[mode][color] ?? "#888888"} oninput={e => (theme[mode][color] = e.currentTarget.value)} />{label(color)}</label>
			{/each}
		</fieldset>
	{/each}
</Dialog>

<style>
	p {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.problem {
		color: var(--danger);
	}
	fieldset {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		border: 0;
		font-size: var(--fs-secondary);
	}
	legend {
		margin-bottom: var(--space-1);
		font-weight: var(--fw-bold);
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
