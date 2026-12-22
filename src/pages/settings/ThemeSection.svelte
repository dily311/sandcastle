<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { ColorModeV1, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { setOwnThemes, themes } from "$/app/appearance.svelte";
	import { paletteOf } from "$/app/themes";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import FontsGroup from "./FontsGroup.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import ThemeEditor from "./ThemeEditor.svelte";
	import ThemeGallery from "./ThemeGallery.svelte";

	const app = useApp();
	const mine = $derived(app.settings ? app.library.all("theme").find(i => i.id === app.settings!.theme) : undefined);
	let editing = $state.raw<Item | null>(null);
	/** A new theme starts as the one in use. */
	async function copy() {
		const from = document.documentElement.dataset.theme!;
		const name = t("stories.copyOf", { title: themes().find(x => x.id === from)?.name ?? "" });
		const made = await app.library.add("theme", name, { light: paletteOf(from, "light"), dark: paletteOf(from, "dark") });
		if (!made) return;
		setOwnThemes(app.library.all("theme"));
		await app.change({ theme: made.id });
		editing = made;
	}
	async function remove() {
		const gone = mine!;
		await app.change({ theme: "sketchbook" });
		await app.library.remove(gone.id);
		setOwnThemes(app.library.all("theme"));
	}
	const modes: ColorModeV1[] = ["system", "light", "dark"];
</script>

<Section title={t("settings.theme")} lead={t("settings.themeLead")}>
	{#if app.settings}
		<Group>
			<Row label={t("settings.mode")} help={t("settings.modeHelp")}>
				<RadioGroup
					label={t("settings.mode")}
					value={app.settings.colorMode}
					options={modes.map(value => ({ value, label: t(`settings.mode.${value}`), icon: value }))}
					onchange={colorMode => app.change({ colorMode })}
				/>
			</Row>
		</Group>
		<Group title={t("settings.gallery")}>
			<ThemeGallery value={app.settings.theme} onchange={theme => app.change({ theme })} />
			<div class="own">
				<Button onclick={copy}><Icon name="plus" small />{t("theme.copy")}</Button>
				{#if mine}
					{@const item = mine}
					<Button onclick={() => (editing = item)}><Icon name="edit" small />{t("theme.edit")}</Button>
					<Button look="danger" onclick={remove}><Icon name="trash" small />{t("stories.deleteConfirm")}</Button>
				{/if}
			</div>
		</Group>
		<FontsGroup />
	{/if}
</Section>
{#if editing}<ThemeEditor item={editing} onclose={() => (editing = null)} />{/if}

<style>
	.own {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		padding-bottom: var(--space-3);
		--bg-sunken: var(--bg-main);
	}
</style>
