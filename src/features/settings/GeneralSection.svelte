<script lang="ts">
	import { onMount } from "svelte";
	import { _, locale } from "svelte-i18n";
	import { AVAILABLE_LOCALES, setAppLocale, type AppLocale } from "$/lib/utils/i18n";
	import { Select } from "$shared/ui";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	onMount(() => {
		void appSetting.load();
	});
	const s = $derived(appSetting.value);
	const LANGUAGE_LABELS: Record<string, string> = { ko: "한국어", en: "English" }; // i18n-ignore: language autonym
	function localeLabel(code: string): string {
		if (LANGUAGE_LABELS[code]) return LANGUAGE_LABELS[code];
		try {
			return new Intl.DisplayNames([code], { type: "language" }).of(code) ?? code;
		} catch {
			return code;
		}
	}
	const languageOptions = $derived(
		[...AVAILABLE_LOCALES]
			.sort((a, b) => (a === "ko" ? -1 : b === "ko" ? 1 : a === "en" ? -1 : b === "en" ? 1 : a.localeCompare(b)))
			.map((code) => ({ value: code, label: localeLabel(code) })),
	);
	const currentLocale = $derived.by<AppLocale>(() => {
		const raw = ($locale ?? "ko").toLowerCase();
		if (AVAILABLE_LOCALES.includes(raw)) return raw;
		const base = raw.split("-")[0];
		return AVAILABLE_LOCALES.includes(base) ? base : "ko";
	});
	async function handleLocaleChange(next: AppLocale) {
		await setAppLocale(next);
		await appSetting.update({ language: next }).catch(() => {});
	}
</script>

<Section title={$_("settings.general.title")} lead={$_("settings.general.lead")}>
	{#if s}
		<Group>
			<Row label={$_("settings.general.language")} desc={$_("settings.general.languageDesc")}>
				<Select
					value={currentLocale}
					options={languageOptions}
					aria-label={$_("settings.general.language")}
					onchange={(e) => void handleLocaleChange(e.currentTarget.value as AppLocale)}
				/>
			</Row>
		</Group>
	{/if}
</Section>
